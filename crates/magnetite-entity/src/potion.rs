// Thrown potions and area effect clouds.

use crate::Gone;
use crate::birth::SpawnReason;
use crate::damage_source::hit_cause;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::ext::{Ext, make};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::clip_entering;
use magnetite_data::{entities, registries};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::UpdateMobEffect;
use magnetite_protocol::types::{
    ComponentValue, EffectDetails, ItemStack, MetaValue, Particle, ParticleOptions,
};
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
    /// A weaker effect of the same kind that lasts longer.
    pub hidden: Option<Box<EffectSpec>>,
}

impl EffectSpec {
    /// New visible effect by name.
    pub fn named(name: &str, amplifier: i32, duration: i32) -> Option<Self> {
        let id = magnetite_data::registries::MOB_EFFECT.id(name)?;
        Some(Self::new(id as i32, amplifier, duration))
    }

    /// New visible effect by registry id.
    pub fn new(effect: i32, amplifier: i32, duration: i32) -> Self {
        Self {
            effect,
            amplifier: amplifier.clamp(0, 255),
            duration,
            ambient: false,
            visible: true,
            icon: true,
            hidden: None,
        }
    }

    /// An effect of an item or a save with everything it hides.
    pub fn of_details(effect: i32, d: &EffectDetails) -> Self {
        Self {
            effect,
            amplifier: d.amplifier.clamp(0, 255),
            duration: d.duration,
            ambient: d.ambient,
            visible: d.show_particles,
            icon: d.show_icon,
            hidden: d
                .hidden
                .as_deref()
                .map(|h| Box::new(Self::of_details(effect, h))),
        }
    }

    /// The saved form.
    pub fn to_nbt(&self) -> Compound {
        let mut c = self.details_nbt();
        c.insert(
            "id".into(),
            Tag::String(format!("minecraft:{}", self.name())),
        );
        c
    }

    fn details_nbt(&self) -> Compound {
        let mut c = Compound::new();
        // Values a reader takes anyway are left out.
        if self.amplifier != 0 {
            c.insert("amplifier".into(), Tag::Byte(self.amplifier as i8));
        }
        if self.duration != 0 {
            c.insert("duration".into(), Tag::Int(self.duration));
        }
        if self.ambient {
            c.insert("ambient".into(), Tag::from(true));
        }
        if !self.visible {
            c.insert("show_particles".into(), Tag::from(false));
        }
        c.insert("show_icon".into(), Tag::from(self.icon));
        if let Some(h) = &self.hidden {
            c.insert("hidden_effect".into(), Tag::Compound(h.details_nbt()));
        }
        c
    }

    /// Update packet for the player that has the effect.
    pub fn packet(&self, entity: i32) -> UpdateMobEffect {
        UpdateMobEffect {
            entity_id: entity,
            effect: self.effect,
            amplifier: self.amplifier,
            duration: self.duration,
            flags: u8::from(self.ambient) | u8::from(self.visible) << 1 | u8::from(self.icon) << 2,
        }
    }

    /// Registry name without namespace.
    pub fn name(&self) -> &'static str {
        let n = magnetite_data::registries::MOB_EFFECT
            .name(self.effect as u32)
            .unwrap_or("minecraft:speed");
        n.strip_prefix("minecraft:").unwrap_or(n)
    }

    fn shorter_than(&self, other: &Self) -> bool {
        self.duration != -1 && (self.duration < other.duration || other.duration == -1)
    }

    /// Combines a new effect of the same kind into this one. False when nothing showed.
    pub fn update(&mut self, new: &Self) -> bool {
        let mut changed = false;
        if new.amplifier > self.amplifier {
            if new.shorter_than(self) {
                self.hidden = Some(Box::new(self.clone()));
            }
            self.amplifier = new.amplifier;
            self.duration = new.duration;
            changed = true;
        } else if self.shorter_than(new) {
            if new.amplifier == self.amplifier {
                self.duration = new.duration;
                changed = true;
            } else if let Some(h) = &mut self.hidden {
                h.update(new);
            } else {
                self.hidden = Some(Box::new(Self {
                    hidden: None,
                    ..new.clone()
                }));
            }
        }
        if !new.ambient && self.ambient || changed {
            self.ambient = new.ambient;
            changed = true;
        }
        if new.visible != self.visible {
            self.visible = new.visible;
            changed = true;
        }
        if new.icon != self.icon {
            self.icon = new.icon;
            changed = true;
        }
        changed
    }

    /// Counts one tick down. True when the weaker effect took over.
    pub fn tick_down(&mut self) -> bool {
        let mut next = Some(&mut *self);
        while let Some(f) = next {
            if f.duration > 0 {
                f.duration -= 1;
            }
            next = f.hidden.as_deref_mut();
        }
        if self.duration != 0 {
            return false;
        }
        let Some(h) = self.hidden.take() else {
            return false;
        };
        *self = *h;
        true
    }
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
    /// Entity the effect came from.
    pub origin: Option<i32>,
    /// Bukkit cause name of the potion event.
    pub cause: &'static str,
}

/// A potion that broke.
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
    /// Id of the potion entity.
    pub potion: i32,
    /// Block and face it broke on.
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

/// Effects of a base potion by name.
static POTION_TABLE: std::sync::OnceLock<fn(&str) -> Vec<EffectSpec>> = std::sync::OnceLock::new();

/// Sets the function that lists the effects of a base potion.
pub fn set_potion_table(f: fn(&str) -> Vec<EffectSpec>) {
    let _ = POTION_TABLE.set(f);
}

/// The effects of a base potion.
pub fn base_potion_effects(name: &str) -> Vec<EffectSpec> {
    POTION_TABLE.get().map_or_else(Vec::new, |f| f(name))
}

/// Every effect a potion item gives to who drinks it.
pub fn drunk_effects(item: &ItemStack) -> Vec<EffectSpec> {
    let contents = crate::item_info::potion_contents(item);
    let name = contents
        .potion
        .as_ref()
        .and_then(|p| magnetite_data::registries::POTION.name(p.0 as u32));
    let mut out = name.map_or_else(Vec::new, |n| {
        base_potion_effects(n.strip_prefix("minecraft:").unwrap_or(n))
    });
    let custom = contents.custom_effects.iter();
    out.extend(custom.map(|s| EffectSpec::of_details(s.effect, &s.details)));
    if let Some(ComponentValue::Float(scale)) =
        crate::item_info::patched(item, "potion_duration_scale")
    {
        for e in out.iter_mut().filter(|e| e.duration > 0) {
            e.duration = mth::floor(f64::from(e.duration as f32 * scale)).max(1);
        }
    }
    out
}

/// An area effect cloud.
#[derive(Debug, Clone)]
pub struct CloudData {
    /// Radius in blocks.
    pub radius: f32,
    /// Ticks to live after the wait.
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
    /// Effects the cloud applies before the duration scale.
    pub effects: Vec<EffectSpec>,
    /// Base potion name.
    pub potion: Option<String>,
    /// How many leading effects come from the base potion.
    pub base: usize,
    /// Factor on the effect durations.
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

/// True when an effect acts on this tick. An endless effect counts the age of the entity.
pub fn effect_acts(name: &str, duration: i32, age: u32, amplifier: i32) -> bool {
    let left = if duration < 0 { age as i32 } else { duration };
    let every = |base: i32| {
        let interval = base >> amplifier.clamp(0, 30);
        interval <= 0 || left % interval == 0
    };
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "regeneration" => every(50),
        "poison" => every(25),
        "wither" => every(40),
        "raid_omen" => left == 1,
        "absorption" | "bad_omen" | "freezing" | "hunger" => true,
        "saturation" | "instant_health" | "instant_damage" => left >= 1,
        _ => false,
    }
}

/// False when an entity type shrugs off an effect by its immunity tag.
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

// True when a cloud may affect an entity it found.
fn cloud_reaches(at: Vec3, c: &CloudData, n: &crate::entity::NearEntity, radius: f32) -> bool {
    if !n.alive || c.victims.iter().any(|v| v.0 == n.id) {
        return false;
    }
    let Some(kind) = entities::by_id(n.kind).filter(|k| k.is_living()) else {
        return false;
    };
    // Armor stands take no potions and a victim must take one of the effects.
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
    dir: Vec3,
    owner: Option<i32>,
    by_player: bool,
    mut rng: Rng,
) -> Entity<Infallible> {
    let name = if lingering {
        "minecraft:lingering_potion"
    } else {
        "minecraft:splash_potion"
    };
    let vel = crate::missile::shoot_velocity(&mut rng, dir, 0.5, 1.0);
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

/// The cloud a creeper leaves with its effects.
pub(crate) fn creeper_cloud(pos: Vec3, effects: Vec<EffectSpec>) -> Entity<Infallible> {
    const RADIUS: f32 = 2.5;
    const DURATION: i32 = 300;
    let particle = magnetite_data::registries::PARTICLE_TYPE.id("entity_effect");
    let data = CloudData {
        radius: RADIUS,
        duration: DURATION,
        wait_time: 10,
        reapply_delay: 20,
        duration_on_use: 0,
        radius_on_use: -0.5,
        radius_per_tick: -RADIUS / DURATION as f32,
        color: crate::effect_fx::mix_effects(&effects) | 0xff00_0000_u32 as i32,
        effects,
        potion: None,
        base: 0,
        scale: 0.25,
        owner: None,
        victims: Vec::new(),
        particle: particle.unwrap_or(0) as i32,
    };
    let mut cloud = new_cloud(0, pos, data, crate::entity::entity_rng());
    cloud.birth.reason = SpawnReason::Explosion;
    cloud
}

impl<P> Entity<P> {
    /// Adds a mob effect or combines it with a running one.
    pub fn add_mob_effect(&mut self, new: EffectSpec) -> bool {
        if !self.can_be_affected(new.effect) {
            return false;
        }
        let (effect, amplifier) = (new.effect, new.amplifier);
        let changed = match self.mob_effects.iter_mut().find(|e| e.effect == effect) {
            Some(old) => old.update(&new),
            None => {
                self.mob_effects.push(new);
                true
            }
        };
        if changed {
            self.apply_effect_modifiers(effect);
        }
        if registries::MOB_EFFECT.name(effect as u32) == Some("minecraft:absorption") {
            let hearts = (4 * (1 + amplifier)) as f32;
            self.set_absorption(self.absorption().max(hearts));
        }
        self.sync_mob_effects();
        changed
    }

    /// False for an effect the type shrugs off by its immunity tag.
    pub fn can_be_affected(&self, effect: i32) -> bool {
        // These two take no effects at all.
        let bosses = ["minecraft:wither", "minecraft:ender_dragon"];
        !bosses.contains(&self.kind.name) && kind_can_be_affected(self.kind.id, effect)
    }

    /// Runs mob effects for a tick.
    pub fn tick_mob_effects(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        if self.mob_effects.is_empty() {
            return;
        }
        let list = self.mob_effects.clone();
        for f in &list {
            let name = magnetite_data::registries::MOB_EFFECT
                .name(f.effect as u32)
                .unwrap_or("");
            // Frost asks for freezing itself.
            if name == "minecraft:freezing"
                || !effect_acts(name, f.duration, self.age, f.amplifier)
                || crate::body_hooks::effect(self, name, f.amplifier)
            {
                continue;
            }
            let Some(m) = self.mob() else { return };
            match name {
                "minecraft:regeneration" if m.health < m.max_health => {
                    self.heal_mob(1.0, crate::entity_events::regain::MAGIC_REGEN)
                }
                "minecraft:poison" if m.health > 1.0 => {
                    let src = DamageSource::named("magic").with_cause(hit_cause::POISON);
                    self.hurt(&src, 1.0, tick, fx);
                }
                "minecraft:wither" => {
                    let src = DamageSource::named("wither");
                    self.hurt(&src, 1.0, tick, fx);
                }
                "minecraft:instant_health" | "minecraft:instant_damage" => {
                    let heal = name == "minecraft:instant_health";
                    self.heal_or_harm(heal, f.amplifier, tick, fx);
                }
                _ => {}
            }
        }
        let spent = self.absorption() <= 0.0;
        let mut weaker = Vec::new();
        for f in &mut self.mob_effects {
            // Absorption ends with its last heart.
            if spent && f.name() == "absorption" {
                f.duration = 1;
            }
            if f.tick_down() {
                weaker.push(f.effect);
            }
        }
        for effect in weaker {
            self.apply_effect_modifiers(effect);
        }
        if self.expire_mob_effects() {
            self.sync_mob_effects();
        }
    }

    // Heals or harms a mob by a tick of an instant effect. Undead swap the two.
    fn heal_or_harm(&mut self, heal: bool, amplifier: i32, tick: u64, fx: &mut Vec<Effect>) {
        let inverted =
            crate::ext::in_entity_tag(self.kind.id, "minecraft:inverted_healing_and_harm");
        let base = if heal != inverted { 4i64 } else { 6 } << amplifier.clamp(0, 30);
        if heal != inverted {
            self.heal_mob(base as f32, crate::entity_events::regain::MAGIC);
        } else {
            self.hurt(&DamageSource::named("magic"), base as f32, tick, fx);
        }
    }

    /// Restores mob health up to its maximum.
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

    /// Heals a mob that has lost health.
    pub fn heal_naturally(&mut self, amount: f32, reason: &str) {
        if self.mob().is_some_and(|m| m.health < m.max_health) {
            self.heal_mob(amount, reason);
        }
    }

    /// One tick of a thrown potion.
    pub(crate) fn tick_potion(
        &mut self,
        view: &impl Level,
        data: &mut PotionData,
        fx: &mut Vec<Effect>,
    ) {
        self.start_way();
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(Gone::OutOfWorld, fx);
            return;
        }
        self.thrown_inertia(0.05);
        let to = self.pos + self.vel;
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        let grace = !self.thing().is_some_and(|t| t.left_owner());
        let forced = self.thing_mut().and_then(|t| t.api.forced_hit.take());
        let stop = self.flight_stop(view, self.pos, to);
        let stop = stop.filter(|_| forced.is_none());
        let end = stop.map_or(to, |s| s.at);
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
        let margin = self.hit_margin();
        let mut best: Option<(f64, crate::entity::NearEntity)> = None;
        for n in near {
            if n.id == self.id
                || !n.alive
                || crate::fireball::skips(view, owner.filter(|_| grace), &n)
            {
                continue;
            }
            if !crate::fireball::hittable(n.kind) || (n.is_player && !n.attackable) {
                continue;
            }
            let b = n.bbox().inflate(margin, margin, margin);
            if let Some(t) = clip_entering(self.pos, end, &b)
                && best.as_ref().is_none_or(|(bt, _)| t < *bt)
            {
                best = Some((t, n));
            }
        }
        if let Some(n) = forced {
            best = Some((0.0, n));
        }
        let from = self.pos;
        let hit = match (best, stop) {
            (Some((t, n)), _) => Some((from + (end - from) * t, Some(n))),
            (None, Some(s)) => Some((s.at, None)),
            _ => None,
        };
        let Some((at, entity)) = hit else {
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
            self.base_fluids(view);
            return;
        };
        let struck = || stop.and_then(|s| s.block(view, from, to));
        let cancelled = match &entity {
            Some(n) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            None => crate::projectile_hooks::hit(self, None, struck),
        };
        if cancelled {
            // A cancelled hit stops the move at the spot and the potion flies on.
            self.pos = at;
            self.base_fluids(view);
            return;
        }
        // The splash events name the block a potion broke on.
        let block = if entity.is_none() && crate::projectile_hooks::splash_listening() {
            struck()
        } else {
            None
        };
        if let Some(n) = &entity {
            self.redirect_hit(n, fx);
        }
        let entity = entity.map(|n| (n.id, n.pos));
        match (entity, stop) {
            (None, Some(s)) => self.strike_block(view, &s, to - from, fx),
            _ => self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx),
        }
        // A lingering cloud forms where an entity stood.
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
        self.remove(Gone::Hit, fx);
    }

    /// One tick of an area effect cloud on the server.
    pub(crate) fn tick_cloud(
        &mut self,
        view: &impl Level,
        c: &mut CloudData,
        fx: &mut Vec<Effect>,
    ) {
        self.start_way();
        let age = self.thing().map_or(0, |t| t.age);
        if c.duration != -1 && age - c.wait_time >= c.duration {
            self.remove(Gone::Despawn, fx);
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
                self.remove(Gone::Despawn, fx);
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
        let area = Aabb::of_entity(self.pos, radius * 2.0, 0.5);
        let mut near = Vec::new();
        view.entities_near(&area, &mut near);
        near.retain(|n| {
            entities::by_id(n.kind).is_some_and(|k| k.is_living()) && n.bbox().intersects(&area)
        });
        // With a listener the entities are picked first and plugins may trim them.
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
                // Durations scale but stay at least a tick.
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
                    self.remove(Gone::Despawn, fx);
                    return;
                }
                c.radius = radius;
                self.meta.set(CLOUD_RADIUS, MetaValue::Float(radius));
            }
            if c.duration_on_use != 0 && c.duration != -1 {
                c.duration += c.duration_on_use;
                if c.duration <= 0 {
                    self.remove(Gone::Despawn, fx);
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
