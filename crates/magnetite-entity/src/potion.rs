// Thrown potions and area effect clouds.

use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::ext::{Ext, make};
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::clip_box;
use magnetite_data::entities;
use magnetite_protocol::types::{ItemStack, MetaValue, Particle, ParticleOptions};
use std::convert::Infallible;

const CLOUD_RADIUS: u8 = 8;
const CLOUD_WAITING: u8 = 9;
const CLOUD_PARTICLE: u8 = 10;
const POTION_ITEM: u8 = 8;

/// One mob effect with its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectSpec {
    /// Mob effect registry id.
    pub effect: i32,
    /// Level minus one.
    pub amplifier: i32,
    /// Ticks.
    pub duration: i32,
    /// From a beacon.
    pub ambient: bool,
    /// Shows particles.
    pub visible: bool,
    /// Shows the icon.
    pub icon: bool,
}

/// An effect to put on an entity in the commit phase.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectApply {
    /// Entity that gets it.
    pub target: i32,
    /// The effect.
    pub spec: EffectSpec,
    /// Share of full strength for instant effects.
    pub scale: f64,
    /// Entity that caused it.
    pub source: Option<i32>,
    /// Entity the effect came from, the potion or cloud.
    pub origin: Option<i32>,
    /// Bukkit cause name of the potion event.
    pub cause: &'static str,
}

/// A potion that broke, handled in the commit phase where item data is known.
#[derive(Debug, Clone)]
pub struct SplashHit {
    /// Where it broke.
    pub pos: Vec3,
    /// The potion item.
    pub item: ItemStack,
    /// Thrower.
    pub owner: Option<i32>,
    /// A player threw it.
    pub by_player: bool,
    /// Lingering potion.
    pub lingering: bool,
    /// Entity it hit directly.
    pub hit: Option<i32>,
    /// Id of the potion entity, the direct source of its effects.
    pub potion: i32,
    /// Block and face it broke on, known only while a plugin listens to splashes.
    pub block: Option<([i32; 3], i32)>,
}

/// A potion flying through the air.
#[derive(Debug, Clone)]
pub struct PotionData {
    /// The potion item.
    pub item: ItemStack,
    /// Lingering potion.
    pub lingering: bool,
}

/// Effects of a base potion by name, set by the game that knows the potion table.
static POTION_TABLE: std::sync::OnceLock<fn(&str) -> Vec<EffectSpec>> = std::sync::OnceLock::new();

/// Sets the function that lists the effects of a base potion.
pub fn set_potion_table(f: fn(&str) -> Vec<EffectSpec>) {
    let _ = POTION_TABLE.set(f);
}

/// The effects of a base potion, none before the game set the table.
pub fn base_potion_effects(name: &str) -> Vec<EffectSpec> {
    POTION_TABLE.get().map_or_else(Vec::new, |f| f(name))
}

/// An area effect cloud.
#[derive(Debug, Clone)]
pub struct CloudData {
    /// Radius in blocks.
    pub radius: f32,
    /// Ticks to live after the wait, minus one for forever.
    pub duration: i32,
    /// Ticks before the cloud works.
    pub wait_time: i32,
    /// Ticks before an entity is affected again.
    pub reapply_delay: i32,
    /// Duration change per affected entity.
    pub duration_on_use: i32,
    /// Radius change per affected entity.
    pub radius_on_use: f32,
    /// Radius change per tick.
    pub radius_per_tick: f32,
    /// Effects the cloud applies before the duration scale, those of the base potion first.
    pub effects: Vec<EffectSpec>,
    /// Base potion name, like the potion of PotionContents.
    pub potion: Option<String>,
    /// How many leading effects come from the base potion.
    pub base: usize,
    /// Factor on the effect durations, like potionDurationScale.
    pub scale: f32,
    /// Particle color.
    pub color: i32,
    /// Entity that made it.
    pub owner: Option<i32>,
    /// Entities affected lately with the tick they are free again.
    pub victims: Vec<(i32, i32)>,
    /// Particle registry id.
    pub particle: i32,
}

/// False when an entity type shrugs off an effect by its immunity tag, players included, like canBeAffected.
pub fn kind_can_be_affected(kind: u32, effect: i32) -> bool {
    let name = magnetite_data::registries::MOB_EFFECT
        .name(effect as u32)
        .unwrap_or("");
    let tag = match name {
        "minecraft:infested" => "minecraft:immune_to_infested",
        "minecraft:freezing" => "minecraft:immune_to_freezing",
        "minecraft:oozing" => "minecraft:immune_to_oozing",
        "minecraft:regeneration" => "minecraft:immune_to_regeneration",
        "minecraft:poison" => "minecraft:immune_to_poison",
        "minecraft:wither" => "minecraft:immune_to_wither",
        "minecraft:weakness" => "minecraft:immune_to_weakness",
        _ => return true,
    };
    !crate::ext::in_entity_tag(kind, tag)
}

// True when a cloud may affect an entity it found, a living one not touched lately in its radius.
fn cloud_reaches(at: Vec3, c: &CloudData, n: &crate::entity::NearEntity, radius: f32) -> bool {
    if !n.alive || c.victims.iter().any(|v| v.0 == n.id) {
        return false;
    }
    let Some(kind) = entities::by_id(n.kind).filter(|k| k.is_living()) else {
        return false;
    };
    // Armor stands take no potions and a victim must take one of the effects, like AreaEffectCloud.
    if kind.name == "minecraft:armor_stand"
        || !c
            .effects
            .iter()
            .any(|e| kind_can_be_affected(n.kind, e.effect))
    {
        return false;
    }
    let (xd, zd) = (n.pos.x - at.x, n.pos.z - at.z);
    xd * xd + zd * zd <= (radius * radius) as f64
}

/// A thrown splash or lingering potion.
#[allow(clippy::too_many_arguments)]
pub fn throw_potion(
    id: i32,
    item: ItemStack,
    lingering: bool,
    pos: Vec3,
    yaw: f32,
    pitch: f32,
    owner: Option<i32>,
    by_player: bool,
    mut rng: Rng,
) -> Entity<Infallible> {
    let name = if lingering {
        "minecraft:lingering_potion"
    } else {
        "minecraft:splash_potion"
    };
    let dir = mth::view_vector(yaw, pitch);
    let vel = crate::thing::shot_velocity(&mut rng, dir, 0.5, 1.0);
    let mut e = make(
        name,
        id,
        pos,
        rng,
        Ext::Potion(Box::new(PotionData {
            item: item.clone(),
            lingering,
        })),
    );
    e.no_gravity = false;
    e.vel = vel;
    e.yaw = (vel.x.atan2(vel.z) * 57.295_776_367_187_5) as f32;
    e.pitch = (vel.y.atan2(vel.horizontal_distance_sqr().sqrt()) * 57.295_776_367_187_5) as f32;
    e.sync_velocity = true;
    e.meta.init(POTION_ITEM, MetaValue::ItemStack(item));
    if let Some(t) = e.thing_mut() {
        t.owner = owner;
        t.owner_is_player = by_player;
    }
    e
}

/// An area effect cloud with effects at a position.
pub fn new_cloud(id: i32, pos: Vec3, data: CloudData, rng: Rng) -> Entity<Infallible> {
    let radius = data.radius;
    let color = data.color;
    let kind = data.particle;
    let owner = data.owner;
    let mut e = make(
        "minecraft:area_effect_cloud",
        id,
        pos,
        rng,
        Ext::Cloud(Box::new(data)),
    );
    e.meta.init(CLOUD_RADIUS, MetaValue::Float(radius));
    e.meta.init(CLOUD_WAITING, MetaValue::Boolean(false));
    e.meta.init(
        CLOUD_PARTICLE,
        MetaValue::Particle(Particle {
            kind,
            options: ParticleOptions::Color(color),
        }),
    );
    if let Some(t) = e.thing_mut() {
        t.owner = owner;
        t.owner_is_player = false;
    }
    e
}

impl<P> Entity<P> {
    /// Adds a mob effect or combines it with a running one, like vanilla addEffect.
    pub fn add_mob_effect(&mut self, new: EffectSpec) {
        if !self.can_be_affected(new.effect) {
            return;
        }
        match self.mob_effects.iter_mut().find(|e| e.effect == new.effect) {
            Some(old) => {
                if new.amplifier > old.amplifier
                    || (new.amplifier == old.amplifier && new.duration > old.duration)
                {
                    *old = new;
                }
            }
            None => self.mob_effects.push(new),
        }
        self.apply_speed_effects();
        self.sync_mob_effects();
    }

    /// False for an effect the type shrugs off by its immunity tag, like canBeAffected.
    pub fn can_be_affected(&self, effect: i32) -> bool {
        kind_can_be_affected(self.kind.id, effect)
    }

    // Speed and slowness scale the movement speed, like their attribute modifiers.
    pub(crate) fn apply_speed_effects(&mut self) {
        if self.mob().is_none() {
            return;
        }
        let mut factor = 1.0;
        for f in &self.mob_effects {
            let name = magnetite_data::registries::MOB_EFFECT
                .name(f.effect as u32)
                .unwrap_or("");
            let level = f64::from(f.amplifier + 1);
            match name {
                "minecraft:speed" => factor *= 1.0 + 0.2 * level,
                "minecraft:slowness" => factor *= (1.0 - 0.15 * level).max(0.0),
                _ => {}
            }
        }
        if (factor - self.speed_factor).abs() > 1.0e-9 {
            let old = self.speed_factor;
            let m = self.m();
            let base = m.movement_speed() / old;
            m.set_cube_speed(base * factor);
            self.speed_factor = factor;
        }
    }

    /// Runs mob effects for a tick, regeneration, poison and wither act on a timer.
    pub fn tick_mob_effects(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        if self.mob_effects.is_empty() {
            return;
        }
        let list = self.mob_effects.clone();
        for f in &list {
            let name = magnetite_data::registries::MOB_EFFECT
                .name(f.effect as u32)
                .unwrap_or("");
            let interval = |base: i32| {
                let i = base >> f.amplifier.clamp(0, 30);
                i <= 0 || f.duration % i == 0
            };
            match name {
                "minecraft:regeneration" if interval(50) => {
                    self.heal_mob(1.0, crate::entity_events::regain::MAGIC_REGEN)
                }
                "minecraft:poison"
                    if interval(25) && self.mob().is_some_and(|m| m.health > 1.0) =>
                {
                    let src = DamageSource::named("magic");
                    self.hurt(&src, 1.0, tick, fx);
                }
                "minecraft:wither" if interval(40) => {
                    let src = DamageSource::named("wither");
                    self.hurt(&src, 1.0, tick, fx);
                }
                _ => {}
            }
        }
        for f in &mut self.mob_effects {
            if f.duration > 0 {
                f.duration -= 1;
            }
        }
        if self.expire_mob_effects() {
            self.sync_mob_effects();
        }
        self.apply_speed_effects();
    }

    /// Restores mob health up to its maximum, like LivingEntity heal with the regain event.
    pub fn heal_mob(&mut self, amount: f32, reason: &str) {
        let Some(m) = self.mob() else { return };
        if m.health <= 0.0 {
            return;
        }
        let who = crate::entity_events::Who::of(self);
        let Some(amount) = crate::entity_events::regain_health(who, amount, reason, false) else {
            return;
        };
        let Some(m) = self.mob() else { return };
        let h = (m.health + amount).min(m.max_health);
        self.m().health = h;
        self.meta.set(
            magnetite_data::entity_data::living_entity::DATA_HEALTH_ID.index,
            MetaValue::Float(h),
        );
    }

    /// One tick of a thrown potion, it breaks on the first hit.
    pub(crate) fn tick_potion(
        &mut self,
        view: &impl Level,
        data: &mut PotionData,
        fx: &mut Vec<Effect>,
    ) {
        self.old_pos = self.pos;
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(fx);
            return;
        }
        self.update_fluids(view);
        let to = self.pos + self.vel;
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        let grace = !self.thing().is_some_and(|t| t.left_owner());
        let forced = self.thing_mut().and_then(|t| t.api.forced_hit.take());
        let block = self.clip(view, self.pos, to).filter(|_| forced.is_none());
        let mut near = Vec::new();
        let area = Aabb::new(
            Vec3::new(
                self.pos.x.min(to.x),
                self.pos.y.min(to.y),
                self.pos.z.min(to.z),
            ),
            Vec3::new(
                self.pos.x.max(to.x),
                self.pos.y.max(to.y),
                self.pos.z.max(to.z),
            ),
        )
        .inflate(1.0, 1.0, 1.0);
        view.entities_near(&area, &mut near);
        let mut best: Option<(f64, crate::entity::NearEntity)> = None;
        for n in near {
            if n.id == self.id || !n.alive || (grace && Some(n.id) == owner) {
                continue;
            }
            let Some(info) = entities::by_id(n.kind) else {
                continue;
            };
            if !crate::fireball::hittable(n.kind) || (n.is_player && !n.attackable) {
                continue;
            }
            let b = Aabb::of_entity(n.pos, info.width, info.height).inflate(0.3, 0.3, 0.3);
            if let Some(t) = clip_box(self.pos, to, &b)
                && best.as_ref().is_none_or(|(bt, _)| t < *bt)
            {
                best = Some((t, n));
            }
        }
        if let Some(n) = forced {
            best = Some((0.0, n));
        }
        let hit = match (block, best) {
            (Some(bt), Some((et, n))) if et <= bt => Some((et, Some(n))),
            (Some(bt), _) => Some((bt, None)),
            (None, Some((et, n))) => Some((et, Some(n))),
            _ => None,
        };
        let Some((t, entity)) = hit else {
            self.pos = to;
            let h = self.vel.horizontal_distance_sqr().sqrt();
            self.yaw = self.yaw
                + mth::wrap_degrees(
                    (self.vel.x.atan2(self.vel.z) * 57.295_776_367_187_5) as f32 - self.yaw,
                ) * 0.2;
            self.pitch = self.pitch
                + mth::wrap_degrees(
                    (self.vel.y.atan2(h) * 57.295_776_367_187_5) as f32 - self.pitch,
                ) * 0.2;
            let drag = if self.in_water { 0.8 } else { 0.99 };
            self.vel = self.vel * drag;
            if !self.no_gravity {
                self.vel.y -= 0.05;
            }
            return;
        };
        let from = self.pos;
        let cancelled = match &entity {
            Some(n) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            None => crate::projectile_hooks::hit(self, None, || {
                crate::projectile_hooks::block_hit(view, from, to)
            }),
        };
        if cancelled {
            // A cancelled hit stops the move at the spot and the potion flies on, like Paper.
            self.pos = from + (to - from) * t;
            self.vel = self.vel * if self.in_water { 0.8 } else { 0.99 };
            if !self.no_gravity {
                self.vel.y -= 0.05;
            }
            return;
        }
        // The splash events name the block a potion broke on.
        let block = if entity.is_none() && crate::projectile_hooks::splash_listening() {
            crate::projectile_hooks::block_hit(view, from, to)
        } else {
            None
        };
        if let Some(n) = &entity {
            self.redirect_hit(n, fx);
        }
        let entity = entity.map(|n| (n.id, n.pos));
        let at = self.pos + (to - self.pos) * t;
        // A lingering cloud forms where an entity stood, at its feet.
        let pos = match (entity, data.lingering) {
            (Some((_, p)), true) => p,
            _ => at,
        };
        fx.push(Effect::Splash(Box::new(SplashHit {
            pos,
            item: data.item.clone(),
            owner,
            by_player,
            lingering: data.lingering,
            hit: entity.map(|e| e.0),
            potion: self.id,
            block,
        })));
        self.remove(fx);
    }

    /// One tick of an area effect cloud on the server.
    pub(crate) fn tick_cloud(
        &mut self,
        view: &impl Level,
        c: &mut CloudData,
        fx: &mut Vec<Effect>,
    ) {
        self.old_pos = self.pos;
        let age = self.thing().map_or(0, |t| t.age);
        if c.duration != -1 && age - c.wait_time >= c.duration {
            self.remove(fx);
            return;
        }
        let waiting = age < c.wait_time;
        self.meta.set(CLOUD_WAITING, MetaValue::Boolean(waiting));
        if waiting {
            return;
        }
        let mut radius = c.radius;
        if c.radius_per_tick != 0.0 {
            radius += c.radius_per_tick;
            if radius < 0.5 {
                self.remove(fx);
                return;
            }
            c.radius = radius;
            self.meta.set(CLOUD_RADIUS, MetaValue::Float(radius));
        }
        if age % 5 != 0 {
            return;
        }
        c.victims.retain(|&(_, until)| age < until);
        if c.effects.is_empty() {
            c.victims.clear();
            return;
        }
        let area = Aabb::new(self.pos, self.pos).inflate(radius as f64, 0.5, radius as f64);
        let mut near = Vec::new();
        view.entities_near(&area, &mut near);
        // With a listener the entities are picked first and plugins may trim them, like Paper.
        let asked = !near.is_empty() && crate::projectile_hooks::splash_listening();
        if asked {
            let at = self.pos;
            let picked: Vec<_> = near
                .iter()
                .filter(|n| cloud_reaches(at, c, n, radius))
                .copied()
                .collect();
            let names: Vec<_> = picked
                .iter()
                .map(|n| crate::projectile_hooks::Named {
                    id: n.id,
                    kind: entities::by_id(n.kind).map_or("", |k| k.name),
                    pos: n.pos,
                })
                .collect();
            let Some(kept) = crate::projectile_hooks::cloud_apply(
                crate::projectile_hooks::Named::of(self),
                &names,
            ) else {
                return;
            };
            near = kept
                .iter()
                .filter_map(|id| picked.iter().find(|n| n.id == *id).copied())
                .collect();
        }
        for n in near {
            if !asked && !cloud_reaches(self.pos, c, &n, radius) {
                continue;
            }
            c.victims.push((n.id, age + c.reapply_delay));
            for spec in &c.effects {
                let mut spec = spec.clone();
                // Durations scale but stay at least a tick, like withScaledDuration.
                if spec.duration > 0 {
                    spec.duration = ((spec.duration as f32 * c.scale).floor() as i32).max(1);
                }
                fx.push(Effect::MobEffect(EffectApply {
                    target: n.id,
                    spec,
                    scale: 0.5,
                    source: c.owner,
                    origin: Some(self.id),
                    cause: crate::entity_events::cause::AREA_EFFECT_CLOUD,
                }));
            }
            if c.radius_on_use != 0.0 {
                radius += c.radius_on_use;
                if radius < 0.5 {
                    self.remove(fx);
                    return;
                }
                c.radius = radius;
                self.meta.set(CLOUD_RADIUS, MetaValue::Float(radius));
            }
            if c.duration_on_use != 0 && c.duration != -1 {
                c.duration += c.duration_on_use;
                if c.duration <= 0 {
                    self.remove(fx);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod immunity_tests {
    use super::kind_can_be_affected;

    fn kind(name: &str) -> u32 {
        magnetite_data::entities::by_name(name).unwrap().id
    }

    fn effect(name: &str) -> i32 {
        magnetite_data::registries::MOB_EFFECT
            .id(&format!("minecraft:{name}"))
            .unwrap() as i32
    }

    #[test]
    fn immunity_tags_decide_for_mobs_and_players_alike() {
        assert!(!kind_can_be_affected(kind("spider"), effect("poison")));
        assert!(
            !kind_can_be_affected(kind("zombie"), effect("poison")),
            "undead are in the tag"
        );
        assert!(!kind_can_be_affected(
            kind("wither_skeleton"),
            effect("wither")
        ));
        assert!(kind_can_be_affected(kind("player"), effect("poison")));
        assert!(kind_can_be_affected(kind("player"), effect("wither")));
        assert!(
            kind_can_be_affected(kind("spider"), effect("speed")),
            "untagged effects always apply"
        );
    }
}
