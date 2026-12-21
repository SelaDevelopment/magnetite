// Wind charge bursts.

use crate::explosion::{Reader, exploded_positions_with, outcome, seen_percent};
use crate::game::{Game, GameEntity};
use magnetite_command::GameMode;
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::gameevent::{Emission, GameEvent, Source};
use magnetite_entity::{
    Aabb, Body, DamageSource, Effect, Explosion, ExplosionInteraction, Ext, PLAYERS, Rng, Vec3,
    mth, sound_id, sound_packet,
};
use magnetite_protocol::packets::play::{Explode, ExplosionBlockParticle, WorldVec3};
use magnetite_protocol::types::{Holder, Particle, ParticleOptions};

/// Radius of a player or dispenser wind charge burst.
const SMALL: f32 = 1.2;
/// Radius of a breeze wind charge burst.
const LARGE: f32 = 3.0;
/// Knockback multiplier of a player wind charge.
const PLAYER_KNOCKBACK: f64 = 1.22;
/// Ticks a launched player keeps the fall damage rule of its burst.
const IMPULSE_GRACE: i32 = 40;

/// Burst data a wind charge hands to the world.
#[derive(Debug, Clone)]
pub(crate) struct Burst {
    pub pos: Vec3,
    pub source: i32,
    pub owner: Option<i32>,
    pub breeze: bool,
    /// Radius and fires a plugin saw.
    pub size: Option<(f32, bool)>,
    /// Settings of an enchantment explosion such as wind burst.
    pub custom: Option<BurstSpec>,
}

/// Radius, knockback, sound and particles of an enchantment explosion.
#[derive(Debug, Clone)]
pub(crate) struct BurstSpec {
    pub radius: f32,
    pub knockback: Option<f32>,
    pub sound: i32,
    /// Shown when it breaks nothing or is small.
    pub small: Option<Particle>,
    /// Shown by every other one.
    pub large: Option<Particle>,
    /// Particles of the blocks it reaches.
    pub blocks: Vec<ExplosionBlockParticle>,
    /// Damage it deals to entities.
    pub damage: Option<DamageSource>,
    /// Block ids that stop the rays.
    pub immune: Option<Vec<u32>>,
    /// What it does to blocks.
    pub interaction: ExplosionInteraction,
    /// Sets fires.
    pub fire: bool,
}

impl BurstSpec {
    // True when it breaks blocks.
    fn destroys(&self) -> bool {
        matches!(
            self.interaction,
            ExplosionInteraction::Block | ExplosionInteraction::Mob | ExplosionInteraction::Tnt
        )
    }
}

// Blocks in this tag stop the rays.
fn wind_resistance(state: u32) -> Option<f32> {
    magnetite_block::ticking::in_tag(state, "minecraft:blocks_wind_charge_explosions")
        .then_some(3_600_000.0)
}

pub(crate) fn creative_flying(e: &GameEntity) -> bool {
    e.player().is_some_and(|p| {
        matches!(p.game_mode, GameMode::Creative | GameMode::Spectator)
            && p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::FLYING
                != 0
    })
}

// Entities a wind burst leaves alone.
fn ignores_wind(e: &GameEntity, destroys: bool) -> bool {
    if e.warden_hidden() || e.kind.name == "minecraft:creaking" && !e.creaking_can_move() {
        return true;
    }
    if destroys {
        return false;
    }
    if e.item().is_some() || e.kind.name == "minecraft:armor_stand" {
        return true;
    }
    match e.ext() {
        Some(Ext::Frame(_) | Ext::Painting(_) | Ext::Knot | Ext::Stand(_)) => true,
        Some(Ext::Missile(m)) => matches!(**m, magnetite_entity::Missile::Wind(_)),
        _ => false,
    }
}

/// A player hit on a wind charge or fireball. True when it took the hit.
pub(crate) fn player_hit(
    p: &GameEntity,
    victim: &mut GameEntity,
    sprinting: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    let look = mth::view_vector(p.yaw, p.pitch);
    let turned = if victim.deflect_fireball(p.id, p.is_player(), look) {
        true
    } else if matches!(victim.missile(), Some(magnetite_entity::Missile::Wind(_))) {
        victim.deflect_wind_charge(p.id, p.is_player(), look)
    } else {
        return false;
    };
    let mut sound = |name: &str| {
        if let Some(packet) = sound_packet(name, PLAYERS, p.pos, 1.0, 1.0, victim.rng.next_long()) {
            fx.push(Effect::Sound { pos: p.pos, packet });
        }
    };
    if !turned && sprinting {
        sound("minecraft:entity.player.attack.knockback");
    }
    sound("minecraft:entity.player.attack.nodamage");
    true
}

/// True when a breeze shrugs off damage a breeze caused.
pub(crate) fn breeze_immune(game: &Game, target: i32, src: &DamageSource) -> bool {
    let Some(breeze) = magnetite_data::entities::by_name("minecraft:breeze") else {
        return false;
    };
    let kind = |id: i32| game.entities.published(id).map(|p| p.read().kind);
    kind(target) == Some(breeze.id) && src.attacker.and_then(kind) == Some(breeze.id)
}

pub(crate) fn redirectable(e: &GameEntity) -> bool {
    matches!(
        e.kind.name,
        "minecraft:fireball" | "minecraft:wind_charge" | "minecraft:breeze_wind_charge"
    )
}

// A burst as the explosion plugins and blocks see.
fn burst_blast(b: &Burst, radius: f32) -> Explosion {
    let spec = b.custom.as_ref();
    let damage = spec.and_then(|c| c.damage);
    Explosion {
        pos: b.pos,
        power: radius,
        fire: false,
        breaks_blocks: false,
        source: b.owner,
        direct: (b.source >= 0).then_some(b.source),
        by_player: damage.is_some_and(|d| d.by_player),
        damage_kind: damage.map_or(0, |d| d.kind),
        interaction: spec.map_or(ExplosionInteraction::Trigger, |c| c.interaction),
        block: None,
    }
}

impl Game {
    /// Carries out a wind burst.
    pub(crate) fn wind_burst(&mut self, b: Burst) {
        let radius = match &b.custom {
            Some(c) => c.radius,
            None if b.size.is_some() => b.size.map_or(0.0, |s| s.0),
            None if b.breeze => LARGE,
            None => SMALL,
        };
        self.queue_game_event(
            Emission::new(GameEvent::Explode, b.pos.to_array()).by(Some(Source::by_id(b.source))),
        );
        let mut rng = Rng::new(self.tick ^ b.pos.x.to_bits() ^ b.pos.z.to_bits().rotate_left(29));
        let immune = b.custom.as_ref().and_then(|c| c.immune.as_deref());
        let resistance = |state: u32| match (&b.custom, immune) {
            (None, _) => wind_resistance(state),
            (Some(_), Some(ids)) => ids
                .contains(&magnetite_block::state::block_id(state))
                .then_some(3_600_000.0),
            (Some(_), None) => crate::explosion::block_resistance(state),
        };
        let set = exploded_positions_with(
            &Reader(&self.chunks),
            magnetite_data::dims::y_range(self.dims.active),
            b.pos,
            radius,
            &mut rng,
            resistance,
        );
        let mut cells: Vec<[i32; 3]> = set.into_iter().collect();
        cells.sort_unstable();
        let count = cells.len();
        self.wind_push(&b, radius);
        if let Some(c) = b.custom.as_ref().filter(|c| c.destroys() || c.fire) {
            if self.burst_blocks(&b, c, radius, cells, &mut rng) {
                self.send_burst(&b, radius, count);
            }
            return;
        }
        let none = b
            .custom
            .as_ref()
            .is_some_and(|c| c.interaction == ExplosionInteraction::None);
        if !none {
            for i in (1..cells.len()).rev() {
                let j = rng.next_int(i as i32 + 1) as usize;
                cells.swap(i, j);
            }
            let ex = burst_blast(&b, radius);
            let Some((_, cells)) = self.ask_blocks(&ex, cells, 1.0, outcome::TRIGGER) else {
                return;
            };
            let griefing = self
                .world
                .cmd
                .rules
                .bool(magnetite_command::rules::id::MOB_GRIEFING);
            let works = !b.breeze || griefing;
            self.with_level(|lvl| {
                for &p in cells.iter().filter(|_| works) {
                    if magnetite_block::blocks::wind_toggle(lvl, p)
                        || magnetite_block::blocks::wind_extinguish(lvl, p)
                    {
                        continue;
                    }
                    magnetite_block::redstone::explosion_hit(lvl, p);
                }
            });
            if b.size.is_some_and(|s| s.1) {
                let ex = Explosion {
                    fire: true,
                    ..burst_blast(&b, radius)
                };
                self.blow_blocks(&ex, &cells, 1.0, false);
            }
            // Bees mind the wind on their hive.
            for p in cells {
                if magnetite_data::block_data::is_a(self.bs(p), "BeehiveBlock") {
                    self.anger_bees(p);
                }
            }
        }
        self.send_burst(&b, radius, count);
    }

    // Breaks and lights blocks for a destroying enchantment explosion. False when plugins stop it.
    fn burst_blocks(
        &mut self,
        b: &Burst,
        c: &BurstSpec,
        radius: f32,
        mut cells: Vec<[i32; 3]>,
        rng: &mut Rng,
    ) -> bool {
        use magnetite_command::rules::id as rule;
        let rules = &self.world.cmd.rules;
        let (breaks, decay) = match c.interaction {
            ExplosionInteraction::Block => (true, rules.bool(rule::BLOCK_EXPLOSION_DROP_DECAY)),
            ExplosionInteraction::Mob => (
                rules.bool(rule::MOB_GRIEFING),
                rules.bool(rule::MOB_EXPLOSION_DROP_DECAY),
            ),
            ExplosionInteraction::Tnt => (true, rules.bool(rule::TNT_EXPLOSION_DROP_DECAY)),
            _ => (false, false),
        };
        let tnt_chains = rules.bool(rule::TNT_EXPLODES);
        for i in (1..cells.len()).rev() {
            let j = rng.next_int(i as i32 + 1) as usize;
            cells.swap(i, j);
        }
        let ex = Explosion {
            fire: c.fire,
            breaks_blocks: breaks,
            ..burst_blast(b, radius)
        };
        let (mut keep, result) = if decay {
            (1.0 / radius, outcome::DECAY)
        } else {
            (1.0, outcome::DESTROY)
        };
        if breaks {
            let Some(left) = self.ask_blocks(&ex, cells, keep, result) else {
                return false;
            };
            (keep, cells) = left;
        }
        self.blow_blocks(&ex, &cells, keep, tnt_chains);
        true
    }

    // Pushes entities away from the burst.
    fn wind_push(&mut self, b: &Burst, radius: f32) {
        let diameter = radius as f64 * 2.0;
        let area = Aabb::new(
            Vec3::new(
                mth::floor(b.pos.x - diameter - 1.0) as f64,
                mth::floor(b.pos.y - diameter - 1.0) as f64,
                mth::floor(b.pos.z - diameter - 1.0) as f64,
            ),
            Vec3::new(
                mth::floor(b.pos.x + diameter + 1.0) as f64,
                mth::floor(b.pos.y + diameter + 1.0) as f64,
                mth::floor(b.pos.z + diameter + 1.0) as f64,
            ),
        );
        let ids = self.ids_in(&area);
        let mut players = Vec::new();
        let destroys = b.custom.as_ref().is_some_and(BurstSpec::destroys);
        let damage = b.custom.as_ref().and_then(|c| c.damage);
        let tick = self.tick;
        let mut fx = Vec::new();
        for id in ids {
            if id == b.source {
                continue;
            }
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            if e.removed || !e.bbox().intersects(&area) || ignores_wind(e, destroys) {
                continue;
            }
            let dist = e.pos.distance_sqr(b.pos).sqrt() / diameter;
            if dist > 1.0 {
                continue;
            }
            let origin = if e.kind.name == "minecraft:tnt" {
                e.pos
            } else {
                Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z)
            };
            let dir = (origin - b.pos).normalize();
            let flying = creative_flying(e);
            let mult = if let Some(k) = &b.custom {
                if flying {
                    0.0
                } else {
                    k.knockback.map_or(1.0, f64::from)
                }
            } else if flying {
                0.0
            } else if b.breeze {
                1.0
            } else {
                PLAYER_KNOCKBACK as f32 as f64
            };
            let seen = if mult == 0.0 && damage.is_none() {
                0.0
            } else {
                seen_percent(&Reader(&self.chunks), b.pos, &e.bbox()) as f64
            };
            // Damage first.
            if let Some(src) = damage
                && !e.player().is_some_and(|p| p.creative)
            {
                let pow = (1.0 - dist) * seen;
                let amount = ((pow * pow + pow) / 2.0 * 7.0 * diameter + 1.0) as f32;
                e.hurt(&src, amount, tick, &mut fx);
            }
            let resist = match &e.body {
                Body::Mob(_) => e
                    .mob_attribute("explosion_knockback_resistance")
                    .map_or(0.0, |(_, v)| v),
                Body::Player(p) => p.survival.attrs.value("explosion_knockback_resistance"),
                _ => 0.0,
            };
            let power = (1.0 - dist) * seen * mult * (1.0 - resist);
            let mut push = dir * power;
            if e.kind.is_living() && e.vehicle.is_none() && !flying {
                let why = Push::blast((b.source >= 0).then_some(b.source), b.owner);
                push = entity_hooks::push(e, why, power, push).unwrap_or(Vec3::ZERO);
            }
            if redirectable(e) {
                if let Some(t) = e.thing_mut() {
                    t.owner = b.owner;
                    t.owner_uuid = None;
                }
            } else if e.is_player() {
                let spectator = e
                    .player()
                    .is_some_and(|p| matches!(p.game_mode, GameMode::Spectator));
                if !spectator && !flying {
                    players.push((id, push));
                }
                crate::advancements::explosion_hit(e, Some(b.source));
                let at = e.pos;
                if b.custom.is_some()
                    && let Some(st) = crate::survival::state(e)
                {
                    st.impulse_grace = 0;
                } else if !b.breeze
                    && let Some(st) = crate::survival::state(e)
                {
                    st.impulse_grace = st.impulse_grace.max(IMPULSE_GRACE);
                    st.impulse_at = Some(at);
                }
            }
            if !e.is_player() && push.length_sqr() > 0.0 && push.x.is_finite() {
                e.vel = e.vel + push;
                e.needs_sync = true;
                e.sync_velocity = true;
            }
            let state = e.pub_state();
            if let Some(p) = self.entities.published(id) {
                p.publish(&state);
            }
        }
        self.apply_effects(fx);
        for (id, push) in players {
            if let Some(v) = self.views.get(&id) {
                v.link.send(&crate::explosion::add_motion(id, push));
            }
            if let Some(e) = self.entities.get_mut(id) {
                crate::player_events::motion_waits(e);
            }
        }
    }

    // Sends the burst particle and sound to players within range.
    fn send_burst(&mut self, b: &Burst, radius: f32, count: usize) {
        let sound = if b.breeze {
            "minecraft:entity.breeze.wind_burst"
        } else {
            "minecraft:entity.wind_charge.wind_burst"
        };
        let sound = b
            .custom
            .as_ref()
            .map_or_else(|| sound_id(sound).unwrap_or(0), |c| c.sound);
        let particle = if radius < 2.0 {
            "minecraft:gust_emitter_small"
        } else {
            "minecraft:gust_emitter_large"
        };
        let particle = match &b.custom {
            Some(c) if radius < 2.0 || c.interaction == ExplosionInteraction::None => {
                c.small.clone()
            }
            Some(c) => c.large.clone(),
            None => Some(Particle::named(particle, ParticleOptions::None)),
        };
        let blocks = b
            .custom
            .as_ref()
            .map_or_else(Vec::new, |c| c.blocks.clone());
        let silent = self.ent(b.source).is_some_and(|e| {
            matches!(
                e.meta
                    .get(magnetite_data::entity_data::entity::DATA_SILENT.index),
                Some(magnetite_protocol::types::MetaValue::Boolean(true))
            )
        });
        for (id, v) in self.world_views() {
            let Some(p) = self.entities.published(*id).map(|p| p.read()) else {
                continue;
            };
            if Vec3::new(p.x, p.y, p.z).distance_sqr(b.pos) >= 4096.0 {
                continue;
            }
            let packet = Explode {
                center: WorldVec3 {
                    x: b.pos.x,
                    y: b.pos.y,
                    z: b.pos.z,
                },
                radius,
                block_count: count as i32,
                particle: particle.clone(),
                sound: (!silent).then_some(Holder::Reference(sound)),
                block_particles: blocks.clone(),
            };
            v.link.send(&packet);
        }
    }
}

#[cfg(test)]
#[path = "wind_tests.rs"]
mod tests;
