// Blocks reacting to entities that touch, stand on or land on them.

use crate::blocks::touched;
use crate::game::Game;
use crate::survival::{ActiveEffect, add_effect, hazards};
use magnetite_block::ticking::effects::{self, Action, Touch};
use magnetite_block::{EntityRef, Pos};
use magnetite_entity::entity_events::EffectCause;
use magnetite_entity::{Body, DamageSource, Effect, EffectSpec, Vec3};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::{Particle, ParticleOptions};
use parking_lot::Mutex;
use std::sync::Arc;

// Last horizontal position and the fall distance seen last tick.
static MEMORY: Mutex<Vec<(i32, [f64; 2])>> = Mutex::new(Vec::new());

// What one entity touches this tick.
struct Scan {
    memory: (i32, [f64; 2]),
    touches: Vec<Contact>,
    // Blocks an advancement of the player may wait for.
    passed: Vec<(Pos, u32)>,
    step: Option<Contact>,
    land: Option<(Pos, u32, f64, EntityRef, Option<uuid::Uuid>)>,
    brittle: Option<(Pos, EntityRef, Option<uuid::Uuid>)>,
    eggs: Option<Tread>,
}

// An entity on turtle eggs.
struct Tread {
    pos: Pos,
    entity: EntityRef,
    player: Option<uuid::Uuid>,
    landed: bool,
    careful: bool,
}

// Zombies step on turtle eggs but never break them by falling.
const ZOMBIES: [&str; 5] = [
    "minecraft:zombie",
    "minecraft:husk",
    "minecraft:drowned",
    "minecraft:zombie_villager",
    "minecraft:zombified_piglin",
];

struct Contact {
    pos: Pos,
    state: u32,
    entity: EntityRef,
    moved: bool,
    careful: bool,
    burning: bool,
    player: Option<uuid::Uuid>,
}

// True for an entity on fire.
fn burning(e: &crate::game::GameEntity) -> bool {
    let left = match (e.mob(), e.player()) {
        (Some(m), _) => m.x.fire_ticks,
        (_, Some(p)) => p.survival.fire_ticks,
        _ => e.stand_fire().or(e.burn_ticks()).unwrap_or(0),
    };
    left > 0 && !e.fireproof()
}

/// True for sneaking players and ducking cats.
pub(crate) fn steps_carefully(e: &crate::game::GameEntity) -> bool {
    match e.player() {
        Some(p) => {
            let flags = p.host.flags.load(std::sync::atomic::Ordering::Relaxed);
            flags & crate::host::flag::SNEAKING != 0
        }
        None => {
            matches!(e.kind.name, "minecraft:cat" | "minecraft:ocelot")
                && e.pose() == magnetite_entity::pose::CROUCHING
        }
    }
}

impl Game {
    /// True when spawn protection covers a block for a player.
    pub(crate) fn spawn_protected(&self, uuid: uuid::Uuid, pos: Pos) -> bool {
        let (radius, spawn) = self.spawn_shield();
        if radius <= 0 {
            return false;
        }
        let lists = self.lists.lock();
        if lists.ops.is_empty() || lists.level(uuid) > 0 {
            return false;
        }
        let dx = (pos[0] - spawn[0]).abs();
        let dz = (pos[2] - spawn[1]).abs();
        dx.max(dz) <= radius
    }

    /// Runs block reactions to entities and applies what they ask for.
    pub(crate) fn block_effects(&mut self) {
        let mut memory = MEMORY.lock();
        // Entries are in id order.
        let old = std::mem::take(&mut *memory);
        let active = self.dims.active;
        let griefing = self.world_info().rules.is_none_or(|r| r.mob_griefing);
        let world = crate::scan::World::new(&self.entities, &self.chunks);
        let ids = self.entities.ids();
        let now = self.tick;
        // Each entity reads only the world.
        let found = crate::scan::each(self.lattice.pool(), &ids, |id| {
            let e = world.entity(id)?;
            if e.dim != active || crate::scan::rests(e, now) {
                return None;
            }
            if !e.feels_blocks() || crate::survival::is_spectator(e) {
                return None;
            }
            let s = world.entities().published(id)?.read();
            if !s.alive {
                return None;
            }
            let kind = magnetite_data::entities::by_id(s.kind)?;
            let careful = steps_carefully(e);
            let mut f = Scan {
                memory: (id, [s.x, s.z]),
                touches: Vec::new(),
                passed: Vec::new(),
                step: None,
                land: None,
                brittle: None,
                eggs: None,
            };
            let last = old
                .binary_search_by_key(&id, |m| m.0)
                .map_or([s.x, s.z], |i| old[i].1);
            let last_fall = if e.landed.0 == now { e.landed.1 } else { 0.0 };
            let moved = (s.x - last[0]).abs() >= 0.003 || (s.z - last[1]).abs() >= 0.003;
            let me = || EntityRef {
                id,
                kind: kind.name.to_owned(),
                pos: [s.x, s.y, s.z],
                living: kind.is_living(),
                spectator: false,
                ignores_triggers: false,
                on_ground: e.on_ground,
            };
            let counts = crate::advancements::listens(e, "minecraft:enter_block");
            let wanted = |s| counts || effects::is_touch_block(s);
            for (pos, state) in touched(e, now, |p| world.state(p), wanted) {
                if counts && !magnetite_data::blocks::is_air_state(state) {
                    f.passed.push((pos, state));
                }
                if !effects::is_touch_block(state) {
                    continue;
                }
                f.touches.push(Contact {
                    pos,
                    state,
                    entity: me(),
                    moved,
                    careful,
                    burning: burning(e),
                    player: e.player().map(|_| e.uuid),
                });
            }
            if s.on_ground {
                let below = e.on_pos(0.2);
                let st = world.state(below);
                if effects::is_step_block(st) {
                    f.step = Some(Contact {
                        pos: below,
                        state: st,
                        entity: me(),
                        moved,
                        careful,
                        burning: false,
                        player: None,
                    });
                }
                let breaks = kind.is_living() && (e.is_player() || griefing);
                let size = s.size.width * s.size.width * s.size.height;
                let heavy = breaks && size > 0.512;
                if magnetite_block::state::is(st, "minecraft:turtle_egg")
                    && breaks
                    && !["minecraft:turtle", "minecraft:bat"].contains(&kind.name)
                    && !crate::survival::is_spectator(e)
                {
                    f.eggs = Some(Tread {
                        pos: below,
                        entity: me(),
                        player: e.player().map(|_| e.uuid),
                        landed: last_fall > 0.0 && !ZOMBIES.contains(&kind.name),
                        careful,
                    });
                }
                if last_fall > 0.0 && effects::is_land_block(st) && heavy {
                    let player = e.player().map(|_| e.uuid);
                    f.land = Some((below, st, last_fall, me(), player));
                }
                // Living entities crack brittle ice.
                if magnetite_block::ticking::is_brittle_ice(st)
                    && kind.is_living()
                    && !crate::survival::is_spectator(e)
                {
                    f.brittle = Some((below, me(), e.player().map(|_| e.uuid)));
                }
            }
            Some(f)
        });
        let mut touches: Vec<(Contact, bool)> = Vec::new();
        let mut steps: Vec<Contact> = Vec::new();
        let mut lands: Vec<(Pos, u32, f64, EntityRef)> = Vec::new();
        let mut brittle: Vec<(Pos, EntityRef, Option<bool>)> = Vec::new();
        let mut eggs: Vec<Tread> = Vec::new();
        memory.reserve(found.len());
        for f in found {
            memory.push(f.memory);
            if !f.passed.is_empty()
                && let Some(e) = self.entities.get_mut(f.memory.0)
            {
                crate::advancements::entered(e, &f.passed);
            }
            for c in f.touches {
                let may = match c.player {
                    Some(u) => c.burning && !self.spawn_protected(u, c.pos),
                    None => griefing,
                };
                touches.push((c, may));
            }
            steps.extend(f.step);
            if let Some((pos, st, fall, by, player)) = f.land
                && !player.is_some_and(|u| self.spawn_protected(u, pos))
            {
                lands.push((pos, st, fall, by));
            }
            if let Some((pos, by, uuid)) = f.brittle {
                brittle.push((pos, by, uuid.map(|u| self.spawn_protected(u, pos))));
            }
            if let Some(t) = f.eggs
                && !t.player.is_some_and(|u| self.spawn_protected(u, t.pos))
            {
                eggs.push(t);
            }
        }
        drop(memory);
        let blocks = touches.is_empty() && steps.is_empty() && lands.is_empty();
        if blocks && brittle.is_empty() && eggs.is_empty() {
            return;
        }
        let actions = self.with_level(|level| {
            let mut out = Vec::new();
            for (c, may_change) in &touches {
                if effects::is_told(c.state) && magnetite_block::plugin::inside(&c.entity, c.pos) {
                    continue;
                }
                let t = Touch {
                    entity: &c.entity,
                    moved: c.moved,
                    burning: c.burning,
                    may_change: *may_change,
                    player: c.player.is_some(),
                    careful: c.careful,
                };
                effects::touch(level, c.state, c.pos, &t, &mut out);
            }
            for c in &steps {
                let t = Touch {
                    entity: &c.entity,
                    moved: c.moved,
                    burning: false,
                    may_change: false,
                    player: c.player.is_some(),
                    careful: c.careful,
                };
                effects::step_on(c.state, c.pos, &t, &mut out);
            }
            for (pos, st, dist, by) in &lands {
                effects::landed(level, *st, *pos, *dist, Some(by));
            }
            for (pos, by, protected) in &brittle {
                magnetite_block::ticking::brittle_ice_step_on(level, *pos, by, *protected);
            }
            for t in &eggs {
                if !t.careful {
                    magnetite_block::ticking::tread_on_eggs(level, t.pos, &t.entity, 100);
                }
                if t.landed {
                    magnetite_block::ticking::tread_on_eggs(level, t.pos, &t.entity, 3);
                }
            }
            out
        });
        for a in actions {
            match a {
                Action::Hurt {
                    id,
                    damage,
                    amount,
                    pos,
                } => self.hurt_entity(id, DamageSource::named(damage).by_block(pos), amount),
                Action::Bubbles {
                    id,
                    pos,
                    down,
                    open,
                } => {
                    let column = magnetite_entity::Column {
                        at: pos,
                        down,
                        open,
                    };
                    let mut fx = Vec::new();
                    if let Some(e) = self
                        .entities
                        .get_mut(id)
                        .filter(|e| !crate::combat::flying(e))
                    {
                        e.ride_bubbles(column, &mut fx);
                    }
                    self.apply_effects(fx);
                }
                Action::Slime { id } => {
                    if let Some(e) = self.entities.get_mut(id).filter(|e| !e.is_player()) {
                        let fall = e.vel.y.abs();
                        if fall < 0.1 {
                            let slow = 0.4 + fall * 0.2;
                            e.vel = e.vel.multiply(slow, 1.0, slow);
                        }
                    }
                }
                Action::Ignite { id, ticks, pos } => {
                    let at = magnetite_block::state::name(self.bs(pos));
                    let lava = matches!(at, "minecraft:lava" | "minecraft:lava_cauldron");
                    let kettle = at == "minecraft:lava_cauldron";
                    let mut fx = Vec::new();
                    if let Some(e) = self.entities.get_mut(id) {
                        hazards::warm(e, &mut fx);
                    }
                    self.apply_effects(fx);
                    // An armor stand burns too.
                    if let Some(e) = self.entities.get_mut(id)
                        && let Some(fire) = e.stand_fire()
                    {
                        if lava && fire > 0 {
                            e.stand_ignite(ticks);
                        } else {
                            let by = magnetite_entity::entity_events::Burner::Block(pos);
                            e.combust_stand(ticks, by);
                        }
                    } else if let Some(e) = self.entities.get_mut(id)
                        && matches!(e.body, Body::Mob(_))
                    {
                        // Fire asks plugins each time and lava only if not burning.
                        if lava && e.mob().is_some_and(|m| m.x.fire_ticks > 0) {
                            e.ignite(ticks);
                        } else {
                            let by = magnetite_entity::entity_events::Burner::Block(pos);
                            e.combust_mob(ticks, by);
                        }
                    } else if let Some(e) = self.entities.get_mut(id).filter(|e| e.is_player()) {
                        if kettle {
                            hazards::touch_lava(e, pos);
                        } else if !lava {
                            hazards::touch_fire(e, pos, now);
                        }
                    } else if let Some(e) = self.entities.get_mut(id) {
                        let by = magnetite_entity::entity_events::Burner::Block(pos);
                        e.combust_thing(ticks, by, lava);
                    }
                }
                Action::PutOut { id } => {
                    let mut fx = Vec::new();
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::vehicles::put_out(e, &mut fx);
                    }
                    self.apply_effects(fx);
                }
                Action::Stick { id, mult, web } => {
                    if let Some(e) = self.entities.get_mut(id) {
                        let weaves = web && e.has_mob_effect("weaving");
                        let mult = if weaves { [0.5, 0.25, 0.5] } else { mult };
                        e.stuck = Vec3::from_array(mult);
                        e.fall_distance = 0.0;
                    }
                }
                Action::Give {
                    id,
                    effect,
                    ticks,
                    why,
                } => self.give_by_block(id, effect, ticks, why),
                Action::Slide { id, pos } => self.slide(id, pos),
                Action::Chill { id } => {
                    let touched = self.entities.get_mut(id);
                    match touched.map(|e| &mut e.body) {
                        Some(Body::Player(p)) => p.survival.snowed = true,
                        Some(Body::Mob(m)) => m.x.snowed = true,
                        _ => {}
                    }
                }
                Action::Flake { id, y } => self.snowflake(id, y),
            }
        }
    }

    // A block gives an effect to what touches it.
    fn give_by_block(&mut self, id: i32, effect: &str, ticks: i32, why: &'static str) {
        let now = self.tick;
        let wither = effect == "wither";
        if crate::survival::rules::difficulty() == 0 {
            return;
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let spared = wither && crate::plugin_entity_api::invulnerable_to(e, "wither", false);
        if spared || !wither && e.has_mob_effect(effect) {
            return;
        }
        let why = EffectCause::of(why);
        let mut fx = Vec::new();
        if e.is_player() {
            if let Some(new) = ActiveEffect::named(effect, 0, ticks) {
                add_effect(e, new, why, now, &mut fx);
            }
        } else if let Some(new) = EffectSpec::named(effect, 0, ticks) {
            e.add_mob_effect_by(new, why);
        }
        self.apply_effects(fx);
    }

    // An entity slides down a honey block.
    fn slide(&mut self, id: i32, pos: Pos) {
        let mut fx = Vec::new();
        let second = self.tick.is_multiple_of(20);
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let slides = if e.is_player() {
            hazards::slide(e, pos, second, &mut fx)
        } else {
            e.slide_down(pos)
        };
        if slides && !e.is_player() {
            e.slide_effects(&mut fx);
        }
        self.apply_effects(fx);
    }

    // Snow flies up where an entity wades through it.
    fn snowflake(&mut self, id: i32, y: f64) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let mut side = || (e.rng.next_float() * 2.0 - 1.0) * 0.083_333_336;
        let (x_max_speed, z_max_speed) = (side(), side());
        let pos = Vec3::new(e.pos.x, y, e.pos.z);
        let Some(kind) = magnetite_data::registries::PARTICLE_TYPE.id("minecraft:snowflake") else {
            return;
        };
        let packet = LevelParticles {
            particle: Particle {
                kind: kind as i32,
                options: ParticleOptions::None,
            },
            override_limiter: false,
            always_show: false,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            x_dist: 0.0,
            y_dist: 0.0,
            z_dist: 0.0,
            x_max_speed,
            y_max_speed: 0.05,
            z_max_speed,
            count: 1,
            randomization: 1,
        };
        self.apply_effects(vec![Effect::Sound {
            pos,
            packet: Arc::new(packet.to_bytes()),
        }]);
    }
}

#[cfg(test)]
#[path = "block_effects_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "block_feel_tests.rs"]
mod feel_tests;
#[cfg(test)]
#[path = "way_tests.rs"]
mod way_tests;

#[cfg(test)]
#[path = "item_fire_tests.rs"]
mod item_fire_tests;
