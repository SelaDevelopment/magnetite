// Fireballs, small fireballs, dragon fireballs and wither skulls.

use crate::Gone;
use crate::entity::{
    DamageSource, Effect, Entity, Explosion, ExplosionInteraction, GameOp, Level, NearEntity,
};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Vec3, mth};
use crate::missile::Missile;
use crate::potion::{CloudData, EffectSpec};
use crate::thing::{Hit, ThingKind};
use magnetite_data::entity_data::{area_effect_cloud, entity as base, wither_skull};
use magnetite_protocol::types::{MetaValue, Particle, ParticleOptions};
use std::sync::OnceLock;
use uuid::Uuid;

/// Acceleration of a new fireball and of one a hit turned.
pub const START_ACCEL: f64 = 0.1;
/// Share of the acceleration a fireball keeps when something turns it back.
const DEFLECTION_SCALE: f64 = 0.5;

/// True for the projectiles a hit turns around.
pub(crate) fn redirectable(kind: u32) -> bool {
    static IDS: OnceLock<Vec<i32>> = OnceLock::new();
    IDS.get_or_init(|| {
        magnetite_data::network::tags()
            .get("minecraft:entity_type")
            .and_then(|t| t.get("minecraft:redirectable_projectile"))
            .cloned()
            .unwrap_or_default()
    })
    .contains(&(kind as i32))
}

/// True for the types a projectile hits.
pub fn hittable(kind: u32) -> bool {
    if crate::entity::is_living_kind(kind) || redirectable(kind) {
        return true;
    }
    let Some(info) = magnetite_data::entities::by_id(kind) else {
        return false;
    };
    let n = info.name.strip_prefix("minecraft:").unwrap_or(info.name);
    crate::currents::is_boat(n)
        || n.ends_with("minecart")
        || matches!(
            n,
            "item_frame"
                | "glow_item_frame"
                | "painting"
                | "leash_knot"
                | "end_crystal"
                | "shulker_bullet"
                | "tnt"
                | "falling_block"
        )
}

/// True for an entity a projectile flies past.
pub(crate) fn skips(level: &impl Level, shooter: Option<i32>, n: &NearEntity) -> bool {
    shooter.is_some_and(|o| level.same_ride(o, n.id)) || level.untouchable(n.id)
}

// Living entities that are mobs.
fn is_mob_kind(kind: u32) -> bool {
    magnetite_data::entities::by_id(kind).is_some_and(|k| {
        k.is_living()
            && !matches!(
                k.name,
                "minecraft:player" | "minecraft:armor_stand" | "minecraft:mannequin"
            )
    })
}

impl<P> Entity<P> {
    fn fireball_kind(&self) -> Option<(f32, f32, bool, f64, Option<i32>)> {
        match self.thing().map(|t| &t.kind) {
            Some(ThingKind::Fireball {
                power,
                damage,
                skull,
                accel,
                deflected_by,
            }) => Some((*power, *damage, *skull, *accel, *deflected_by)),
            _ => None,
        }
    }

    fn set_fireball_flight(&mut self, accel: f64, deflected_by: Option<i32>) {
        if let Some(ThingKind::Fireball {
            accel: a,
            deflected_by: d,
            ..
        }) = self.thing_mut().map(|t| &mut t.kind)
        {
            *a = accel;
            *d = deflected_by;
        }
    }

    /// Acceleration power of a fireball.
    pub fn fireball_accel(&self) -> Option<f64> {
        self.fireball_kind().map(|k| k.3)
    }

    fn dangerous_skull(&self) -> bool {
        matches!(
            self.meta.get(wither_skull::DATA_DANGEROUS.index),
            Some(MetaValue::Boolean(true))
        )
    }

    /// True when a projectile burns. Wither skulls never do.
    pub fn projectile_burning(&self) -> bool {
        if self.kind.name == "minecraft:wither_skull" {
            return false;
        }
        let flag = matches!(self.meta.get(0), Some(MetaValue::Byte(b)) if b & 1 != 0);
        match self.thing().map(|t| &t.kind) {
            Some(ThingKind::Arrow { flame, .. }) => *flame || flag,
            Some(ThingKind::Fireball { .. }) => {
                flag || matches!(
                    self.kind.name,
                    "minecraft:fireball" | "minecraft:small_fireball"
                )
            }
            _ => flag,
        }
    }

    // Speeds up along the flight and slows by the drag before the move.
    fn fireball_inertia(&mut self, accel: f64, skull: bool) {
        let inertia = if self.in_water {
            0.8f32
        } else if skull && self.dangerous_skull() {
            0.73
        } else {
            0.95
        };
        self.vel = (self.vel + self.vel.normalize() * accel) * f64::from(inertia);
    }

    /// One tick of a fireball. Only a missing chunk ends it.
    pub(crate) fn tick_fireball(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some((power, damage, skull, accel, last)) = self.fireball_kind() else {
            return;
        };
        self.fireball_inertia(accel, skull);
        if !level.has_chunk_at(mth::floor(self.pos.x), mth::floor(self.pos.z)) {
            self.remove(Gone::Despawn, fx);
            return;
        }
        let from = self.pos;
        let to = from + self.vel;
        let age = self.thing().map_or(0, |t| t.age);
        // Entities grow a margin over the first ticks.
        let margin = f64::from(((age - 2) as f32 / 20.0).clamp(0.0, 0.3));
        let grace = !self.thing().is_some_and(|t| t.left_owner());
        let hit = self.find_hit_with(level, to, grace, margin, true);
        self.point_along_velocity();
        self.pos = match &hit {
            Some(Hit::Block(t) | Hit::Entity(t, _)) => from + (to - from) * *t,
            None => to,
        };
        self.base_fluids(level);
        let Some(hit) = hit else {
            return;
        };
        // A cancelled hit leaves the fireball at the spot.
        let cancelled = match &hit {
            Hit::Entity(_, n) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            Hit::Block(_) => crate::projectile_hooks::hit(self, None, || {
                crate::projectile_hooks::block_hit(level, from, to)
            }),
        };
        if cancelled {
            return;
        }
        // A breeze sends it back once.
        if let Hit::Entity(_, n) = &hit
            && crate::ext::in_entity_tag(n.kind, "minecraft:deflects_projectiles")
        {
            if last != Some(n.id) && self.deflected_by(n, fx) {
                self.set_fireball_flight(accel * DEFLECTION_SCALE, Some(n.id));
            }
            return;
        }
        let kind = FireballHit {
            power,
            damage,
            skull,
        };
        self.fireball_hit(level, hit, (from, to), kind, fx);
    }

    // What a fireball does where it lands.
    fn fireball_hit(
        &mut self,
        level: &impl Level,
        hit: Hit,
        path: (Vec3, Vec3),
        k: FireballHit,
        fx: &mut Vec<Effect>,
    ) {
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        let small = !k.skull && k.power == 0.0;
        match &hit {
            Hit::Block(_) => {
                // The block hears the hit first.
                let dir = path.1 - path.0;
                fx.push(Effect::BlockHit {
                    hit: self.pos,
                    dir: dir.normalize(),
                    speed: dir.length(),
                    kind: self.kind.name,
                    owner,
                    projectile: self.id,
                });
                if small {
                    self.kindle(level, path, owner, fx);
                }
                self.land_event(level, self.pos, self.vel, fx);
            }
            Hit::Entity(_, n) => {
                self.redirect_hit(n, fx);
                self.game_event_at(GameEvent::ProjectileLand, self.pos.to_array(), None, fx)
            }
        }
        if self.kind.name == "minecraft:dragon_fireball" {
            // A dragon fireball passes its own dragon.
            if matches!(&hit, Hit::Entity(_, n) if Some(n.id) == owner) {
                return;
            }
            self.dragon_breath_cloud(level, owner, fx);
            self.remove(Gone::Hit, fx);
            return;
        }
        if let Hit::Entity(_, n) = hit {
            if k.skull {
                // The game hurts first.
                fx.push(Effect::Game(GameOp::SkullHit {
                    target: n.id,
                    skull: self.id,
                    owner,
                    by_player,
                    pos: self.pos,
                }));
            } else {
                let (name, attacker) = if owner.is_some() {
                    ("minecraft:fireball", owner)
                } else {
                    ("minecraft:unattributed_fireball", None)
                };
                // A small fireball sets the target alight before it burns. Projectiles take no damage.
                if small
                    && !redirectable(n.kind)
                    && let Some(seconds) = crate::entity_events::combust_by(self, &n, 5.0)
                {
                    fx.push(Effect::Ignite {
                        target: n.id,
                        seconds,
                    });
                }
                let by = by_player && attacker.is_some();
                let src = DamageSource::projectile(name, attacker, by, self.pos).dealt_by(self.id);
                fx.push(Effect::Hurt {
                    target: n.id,
                    src,
                    amount: k.damage,
                });
            }
        }
        // The prime event sees the fire a mob fireball sets. A cancel still uses it up.
        let fire = self
            .thing()
            .and_then(|t| t.api.incendiary)
            .unwrap_or(!k.skull && level.mob_griefing());
        let primed = if k.power > 0.0 {
            crate::life_events::prime_entity(self, k.power, fire)
        } else {
            None
        };
        if let Some((power, fire)) = primed {
            fx.push(Effect::Explode(Explosion {
                pos: self.pos,
                power,
                fire,
                breaks_blocks: true,
                source: owner,
                direct: Some(self.id),
                by_player,
                damage_kind: DamageSource::kind_of("minecraft:explosion"),
                interaction: ExplosionInteraction::Mob,
                block: None,
            }));
        }
        self.remove(Gone::Hit, fx);
    }

    // A small fireball sets fire before the hit face unless a mob owner may not grief.
    fn kindle(
        &self,
        level: &impl Level,
        path: (Vec3, Vec3),
        owner: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        let mob_owner = owner
            .and_then(|o| level.kind_of(o))
            .is_some_and(is_mob_kind);
        if mob_owner && !level.mob_griefing() {
            return;
        }
        let Some((_, normal, cell)) =
            crate::missile::clip_face(level, path.0, path.1, &self.shaper())
        else {
            return;
        };
        let pos = [
            cell[0] + normal.x as i32,
            cell[1] + normal.y as i32,
            cell[2] + normal.z as i32,
        ];
        if magnetite_data::blocks::is_air_state(level.block(pos[0], pos[1], pos[2])) {
            fx.push(Effect::Game(GameOp::Kindle { pos, by: self.id }));
        }
    }

    // A lingering cloud of harming where a dragon fireball lands.
    fn dragon_breath_cloud(
        &mut self,
        level: &impl Level,
        owner: Option<i32>,
        fx: &mut Vec<Effect>,
    ) {
        let (Some(harm), Some(particle)) = (
            magnetite_data::registries::MOB_EFFECT.id("instant_damage"),
            magnetite_data::registries::PARTICLE_TYPE.id("dragon_breath"),
        ) else {
            return;
        };
        let area = self.bbox().inflate(4.0, 2.0, 4.0);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        near.retain(|n| {
            n.alive
                && crate::entity::is_living_kind(n.kind)
                && magnetite_data::entities::by_id(n.kind)
                    .is_some_and(|k| Aabb::of_entity(n.pos, k.width, k.height).intersects(&area))
        });
        // The cloud settles on the first living thing within four blocks.
        let at = near
            .iter()
            .map(|n| n.pos)
            .find(|p| p.distance_sqr(self.pos) < 16.0)
            .unwrap_or(self.pos);
        let radius = 3.0f32;
        let duration = 600;
        let data = CloudData {
            radius,
            duration,
            wait_time: 20,
            reapply_delay: 20,
            duration_on_use: 0,
            radius_on_use: 0.0,
            radius_per_tick: (7.0 - radius) / duration as f32,
            effects: vec![EffectSpec {
                effect: harm as i32,
                amplifier: 1,
                duration: 1,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            }],
            potion: None,
            base: 0,
            scale: 1.0,
            color: -1,
            owner: owner.filter(|&o| level.living(o).is_some()),
            victims: Vec::new(),
            particle: particle as i32,
        };
        let mut cloud = crate::potion::new_cloud(0, at, data, crate::entity::entity_rng());
        cloud.birth.reason = crate::birth::SpawnReason::Explosion;
        cloud.meta.init(
            area_effect_cloud::DATA_PARTICLE.index,
            MetaValue::Particle(Particle {
                kind: particle as i32,
                options: ParticleOptions::Power(1.0),
            }),
        );
        let targets: Vec<i32> = near.iter().map(|n| n.id).collect();
        let Some(cloud) = crate::mob_hooks::dragon_fireball(self, cloud, &targets) else {
            return;
        };
        let silent = matches!(
            self.meta.get(base::DATA_SILENT.index),
            Some(MetaValue::Boolean(true))
        );
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 2006,
            pos: crate::gameevent::containing(self.pos.to_array()),
            data: if silent { -1 } else { 1 },
        }));
        fx.push(Effect::Spawn(Box::new(cloud)));
    }

    /// Asks the game to turn a redirectable projectile this one hit.
    pub(crate) fn redirect_hit(&self, target: &NearEntity, fx: &mut Vec<Effect>) -> bool {
        if !redirectable(target.kind) {
            return false;
        }
        let (owner, owner_uuid, by_player) = self.thing().map_or((None, None, false), |t| {
            (t.owner, t.owner_uuid, t.owner_is_player)
        });
        fx.push(Effect::Game(GameOp::Redirect {
            target: target.id,
            owner,
            owner_uuid,
            by_player,
        }));
        true
    }

    /// Turns a ghast fireball or wind charge that was hit. False when it cannot turn.
    pub fn redirect_projectile(
        &mut self,
        owner: Option<i32>,
        owner_uuid: Option<Uuid>,
        by_player: bool,
        look: Option<Vec3>,
    ) -> bool {
        if self.removed || !redirectable(self.kind.id) {
            return false;
        }
        match self.missile_mut() {
            Some(Missile::Wind(w)) => {
                // Only the player wind charge waits its noDeflectTicks.
                if !w.breeze && w.no_deflect > 0 {
                    return false;
                }
                w.accel = START_ACCEL;
            }
            Some(_) => return false,
            None => {
                let Some(last) = self.fireball_kind().map(|k| k.4) else {
                    return false;
                };
                self.set_fireball_flight(START_ACCEL, last);
            }
        }
        if let Some(look) = look {
            self.vel = look;
            self.needs_sync = true;
            self.sync_velocity = true;
        }
        if let Some(t) = self.thing_mut() {
            t.owner = owner;
            t.owner_is_player = by_player;
            t.owner_uuid = owner_uuid;
        }
        true
    }

    /// A melee hit turns a ghast fireball along the hitter view and gives the hitter ownership.
    pub fn deflect_fireball(&mut self, hitter: i32, by_player: bool, look: Vec3) -> bool {
        self.fireball_kind().is_some()
            && self.redirect_projectile(Some(hitter), None, by_player, Some(look))
    }
}

// Numbers of the fireball kind that landed.
#[derive(Debug, Clone, Copy)]
struct FireballHit {
    power: f32,
    damage: f32,
    skull: bool,
}

#[cfg(test)]
#[path = "fireball_tests.rs"]
mod tests;
