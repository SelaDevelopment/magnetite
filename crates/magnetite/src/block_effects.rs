// Blocks reacting to entities that touch, stand on or land on them.

use crate::game::Game;
use magnetite_block::ticking::effects::{self, Action, Touch};
use magnetite_block::{EntityRef, Pos};
use magnetite_entity::{Body, DamageSource, Vec3};
use parking_lot::Mutex;

// Last horizontal position and the fall distance seen last tick.
static MEMORY: Mutex<Vec<(i32, [f64; 2])>> = Mutex::new(Vec::new());

// What one entity touches this tick.
struct Scan {
    memory: (i32, [f64; 2]),
    touches: Vec<Contact>,
    step: Option<Contact>,
    land: Option<(Pos, u32, f64, EntityRef)>,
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
    vel: [f64; 3],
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

impl Game {
    // True when spawn protection covers a block for a player.
    fn spawn_protected(&self, uuid: uuid::Uuid, pos: Pos) -> bool {
        let radius = self.config.spawn_protection;
        if radius <= 0 || self.dims.active != magnetite_data::dims::OVERWORLD {
            return false;
        }
        let lists = self.lists.lock();
        if lists.ops.is_empty() || lists.level(uuid) > 0 {
            return false;
        }
        let dx = (pos[0] - self.spawn[0].floor() as i32).abs();
        let dz = (pos[2] - self.spawn[2].floor() as i32).abs();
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
            if e.dim != active || !e.feels_blocks() {
                return None;
            }
            let s = world.entities().published(id)?.read();
            if !s.alive {
                return None;
            }
            let kind = magnetite_data::entities::by_id(s.kind)?;
            let careful = e.player().is_some_and(|p| {
                p.host.flags.load(std::sync::atomic::Ordering::Relaxed)
                    & crate::host::flag::SNEAKING
                    != 0
            });
            let mut f = Scan {
                memory: (id, [s.x, s.z]),
                touches: Vec::new(),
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
            };
            let hw = f64::from(s.size.width) / 2.0 - 1.0e-5;
            let (x0, x1) = ((s.x - hw).floor() as i32, (s.x + hw).floor() as i32);
            let (z0, z1) = ((s.z - hw).floor() as i32, (s.z + hw).floor() as i32);
            let top = s.y + f64::from(s.size.height) - 1.0e-5;
            let (y0, y1) = ((s.y + 1.0e-5).floor() as i32, top.floor() as i32);
            let (low, high) = ([s.x - hw, s.y, s.z - hw], [s.x + hw, top, s.z + hw]);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        let st = world.state([x, y, z]);
                        if effects::is_touch_block(st) && effects::reaches(st, [x, y, z], low, high)
                        {
                            f.touches.push(Contact {
                                pos: [x, y, z],
                                state: st,
                                entity: me(),
                                vel: [s.vx, s.vy, s.vz],
                                moved,
                                careful,
                                burning: burning(e),
                                player: e.player().map(|_| e.uuid),
                            });
                        }
                    }
                }
            }
            if s.on_ground {
                let below = [
                    s.x.floor() as i32,
                    (s.y - 0.2).floor() as i32,
                    s.z.floor() as i32,
                ];
                let st = world.state(below);
                if effects::is_step_block(st) {
                    f.step = Some(Contact {
                        pos: below,
                        state: st,
                        entity: me(),
                        vel: [s.vx, s.vy, s.vz],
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
                    f.land = Some((below, st, last_fall, me()));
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
            for c in f.touches {
                let may = c.burning
                    && match c.player {
                        Some(u) => !self.spawn_protected(u, c.pos),
                        None => griefing,
                    };
                touches.push((c, may));
            }
            steps.extend(f.step);
            lands.extend(f.land);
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
                if magnetite_block::plugin::inside(&c.entity, c.pos) {
                    continue;
                }
                let t = Touch {
                    entity: &c.entity,
                    vel: c.vel,
                    moved: c.moved,
                    burning: c.burning,
                    may_change: *may_change,
                    careful: c.careful,
                };
                effects::touch(level, c.state, c.pos, &t, &mut out);
            }
            for c in &steps {
                let t = Touch {
                    entity: &c.entity,
                    vel: c.vel,
                    moved: c.moved,
                    burning: false,
                    may_change: false,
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
                Action::Push { id, vel } => self.push_entity(id, Vec3::new(vel[0], vel[1], vel[2])),
                Action::Ignite { id, ticks, pos } => {
                    let at = magnetite_block::state::name(self.bs(pos));
                    let lava = matches!(at, "minecraft:lava" | "minecraft:lava_cauldron");
                    let kettle = at == "minecraft:lava_cauldron";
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
                    } else if let Some(e) = self.entities.get_mut(id) {
                        if kettle {
                            crate::survival::hazards::touch_lava(e, pos);
                        }
                        let by = magnetite_entity::entity_events::Burner::Block(pos);
                        e.combust_thing(ticks, by, lava);
                    }
                }
                Action::PutOut { id } => {
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::vehicles::put_out(e);
                    }
                }
                Action::Stick { id, mult, web } => {
                    if let Some(e) = self.entities.get_mut(id) {
                        let weaves = web && e.has_mob_effect("weaving");
                        let mult = if weaves { [0.5, 0.25, 0.5] } else { mult };
                        e.stuck = Vec3::from_array(mult);
                        e.fall_distance = 0.0;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "block_effects_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "item_fire_tests.rs"]
mod item_fire_tests;
