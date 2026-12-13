// Projectiles, thrown items, fireballs and primed tnt.

use crate::entity::{Body, DamageSource, Effect, Entity, Explosion, GameOp, Level, NearEntity};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::physics::{clip_box, clip_entering};
use crate::sound::{NEUTRAL, sound_packet};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data::{abstract_arrow, primed_tnt, throwable_item_projectile};
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::convert::Infallible;

/// Ticks an arrow stays in the ground before it vanishes.
const ARROW_LIFE: i32 = 1200;
/// Ticks before a projectile can hit its owner.
pub(crate) const OWNER_GRACE: i32 = 5;

/// Who may pick up an arrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pickup {
    /// Nobody.
    No,
    /// Any player.
    Yes,
    /// Creative players only.
    CreativeOnly,
}

/// Throwable items with a hit effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Throwable {
    Snowball,
    /// Egg that may hatch a chick.
    Egg,
    /// Ender pearl that teleports its owner.
    EnderPearl,
    /// Bottle o enchanting.
    ExperienceBottle,
    /// Ice ball that hurts by its speed, like IceBall.
    IceBall,
}

impl Throwable {
    /// The entity type of the thrown item.
    pub fn entity_name(self) -> &'static str {
        match self {
            Throwable::Snowball => "minecraft:snowball",
            Throwable::Egg => "minecraft:egg",
            Throwable::EnderPearl => "minecraft:ender_pearl",
            Throwable::ExperienceBottle => "minecraft:experience_bottle",
            Throwable::IceBall => "minecraft:ice_ball",
        }
    }

    /// The thrown item kind of an entity type, none for other types.
    pub fn of_entity(name: &str) -> Option<Self> {
        Some(match name {
            "minecraft:snowball" => Throwable::Snowball,
            "minecraft:egg" => Throwable::Egg,
            "minecraft:ender_pearl" => Throwable::EnderPearl,
            "minecraft:experience_bottle" => Throwable::ExperienceBottle,
            "minecraft:ice_ball" => Throwable::IceBall,
            _ => return None,
        })
    }
}

/// Kind specific projectile state.
#[derive(Debug, Clone)]
pub enum ThingKind {
    /// Arrow, spectral arrow or trident.
    Arrow {
        /// Stuck in a block.
        in_ground: bool,
        /// Damage per unit of speed.
        base_damage: f64,
        /// Critical hit.
        crit: bool,
        /// Pickup rule.
        pickup: Pickup,
        /// Ticks of shake after landing.
        shake: i32,
        /// Ticks stuck in the ground.
        life: i32,
        /// Thrown trident.
        trident: bool,
        /// Knockback level from Punch.
        punch: i32,
        /// Entities it may still pass through, from Piercing.
        pierce: i32,
        /// Sets targets on fire, from Flame.
        flame: bool,
        /// Loyalty level of a trident.
        loyalty: i32,
        /// A trident that hit and now flies back.
        dealt: bool,
        /// Weapon it was fired from.
        weapon: Option<Box<magnetite_protocol::types::ItemStack>>,
        /// Entities it killed while passing through, kept only for piercing arrows.
        killed: Option<Vec<i32>>,
    },
    /// Primed tnt.
    Tnt {
        /// Ticks until it explodes.
        fuse: i32,
        /// Explosion power.
        power: f32,
    },
    /// Thrown item.
    Thrown(Throwable),
    /// Fireball of a ghast, blaze, dragon or wither.
    Fireball {
        /// Explosion power, zero for small fireballs that only set fire.
        power: f32,
        /// Damage of a direct hit.
        damage: f32,
        /// Wither skull.
        skull: bool,
        /// Speed gained along the flight each tick, like accelerationPower.
        accel: f64,
        /// Entity that last turned it back, it cannot turn it again, like lastDeflectedBy.
        deflected_by: Option<i32>,
    },
    /// Armor stand, item frame, painting and other fixtures without behaviour.
    Static,
    /// End crystal that explodes when hurt.
    Crystal,
    /// Lightning bolt that strikes once.
    Lightning,
    /// Fishing bobber.
    Bobber(Box<crate::bobber::BobberData>),
    /// Vehicles, hanging entities, potions and rockets.
    Ext(Box<crate::ext::Ext>),
}

/// A simple entity such as a projectile.
#[derive(Debug, Clone)]
pub struct Thing {
    /// Entity that fired it.
    pub owner: Option<i32>,
    /// True if the owner is a player.
    pub owner_is_player: bool,
    /// Uuid of the owner, kept while the owner is away and saved.
    pub owner_uuid: Option<uuid::Uuid>,
    /// Ticks lived.
    pub age: i32,
    /// Kind data.
    pub kind: ThingKind,
    /// State the plugin API sets beyond the kind data.
    pub api: ThingApi,
}

/// Projectile state the Bukkit API reads and writes, like fields vanilla keeps on the entity.
#[derive(Debug, Clone, Default)]
pub struct ThingApi {
    /// Left the owner, set by a plugin, else known from the age.
    pub left_owner: Option<bool>,
    /// The shoot game event went out, like Projectile hasBeenShot.
    pub shot: bool,
    /// Entity a plugin made the projectile hit on its next move.
    pub forced_hit: Option<NearEntity>,
    /// Item an arrow gives back when picked up, like pickupItemStack.
    pub item: Option<magnetite_protocol::types::ItemStack>,
    /// Sound of an arrow hitting a block, like AbstractArrow soundEvent.
    pub hit_sound: Option<String>,
    /// Glowing ticks a spectral arrow gives, like SpectralArrow duration.
    pub glow_ticks: Option<i32>,
    /// The explosion sets fires, like the incendiary flag of Bukkit explosives.
    pub incendiary: Option<bool>,
    /// Extra flashes of a lightning bolt before it goes, like LightningBolt flashes.
    pub flashes: i32,
}

impl Thing {
    /// True once the projectile may hit its owner, like Projectile leftOwner.
    pub fn left_owner(&self) -> bool {
        self.api.left_owner.unwrap_or(self.age > OWNER_GRACE)
    }

    /// The block hit sound of an arrow of a type, like getHitGroundSoundEvent.
    pub fn hit_sound_of(&self, type_name: &str) -> String {
        match &self.api.hit_sound {
            Some(s) => s.clone(),
            None if type_name == "minecraft:trident" => "minecraft:item.trident.hit_ground".into(),
            None => "minecraft:entity.arrow.hit".into(),
        }
    }

    /// The item an arrow of a type gives back, the plugin item first, like getPickupItem.
    pub fn arrow_item(&self, type_name: &str) -> magnetite_protocol::types::ItemStack {
        if let Some(i) = &self.api.item {
            return i.clone();
        }
        if let ThingKind::Arrow {
            trident: true,
            weapon: Some(w),
            ..
        } = &self.kind
        {
            return (**w).clone();
        }
        let name = match type_name {
            "minecraft:trident" => "trident",
            "minecraft:spectral_arrow" => "spectral_arrow",
            _ => "arrow",
        };
        let id = magnetite_data::registries::ITEM.id(name).unwrap_or(0);
        magnetite_protocol::types::ItemStack::new(id as i32, 1)
    }

    pub(crate) fn gravity(&self) -> f64 {
        match &self.kind {
            ThingKind::Arrow { .. } => 0.05,
            ThingKind::Tnt { .. } => 0.04,
            ThingKind::Thrown(t) => match t {
                Throwable::ExperienceBottle => 0.07,
                _ => 0.03,
            },
            ThingKind::Fireball { .. } | ThingKind::Static | ThingKind::Crystal => 0.0,
            ThingKind::Lightning | ThingKind::Bobber(_) => 0.0,
            ThingKind::Ext(x) => x.gravity(),
        }
    }
}

fn kind_of(name: &str) -> &'static EntityTypeInfo {
    entities::by_name(name).unwrap_or_else(|| panic!("entity type {name}"))
}

fn finish(
    mut e: Entity<Infallible>,
    owner: Option<i32>,
    by_player: bool,
    kind: ThingKind,
) -> Entity<Infallible> {
    e.body = Body::Thing(Box::new(Thing {
        owner,
        owner_is_player: by_player,
        owner_uuid: None,
        age: 0,
        kind,
        api: ThingApi::default(),
    }));
    e
}

fn set_rotation(e: &mut Entity<Infallible>, v: Vec3) {
    let h = v.horizontal_distance_sqr().sqrt();
    e.yaw = (v.x.atan2(v.z) * 57.2957763671875) as f32;
    e.pitch = (v.y.atan2(h) * 57.2957763671875) as f32;
    e.head_yaw = e.yaw;
}

/// Velocity of a shot like vanilla Projectile shoot, with random spread.
pub fn shot_velocity(rng: &mut Rng, dir: Vec3, power: f32, uncertainty: f32) -> Vec3 {
    let d = dir.normalize();
    let spread = 0.0075 * uncertainty as f64;
    let v = Vec3::new(
        d.x + rng.next_gaussian() * spread,
        d.y + rng.next_gaussian() * spread,
        d.z + rng.next_gaussian() * spread,
    );
    v * power as f64
}

/// Arrow, spectral arrow or trident fired from a position, like vanilla shoot.
#[allow(clippy::too_many_arguments)]
pub fn shoot_arrow(
    id: i32,
    name: &str,
    pos: Vec3,
    dir: Vec3,
    power: f32,
    uncertainty: f32,
    owner: Option<i32>,
    by_player: bool,
    pickup: Pickup,
    crit: bool,
    mut rng: Rng,
) -> Entity<Infallible> {
    let vel = shot_velocity(&mut rng, dir, power, uncertainty);
    let trident = name.ends_with("trident");
    let mut e = Entity::new(kind_of(name), id, pos, rng, Body::Thing(Box::default()));
    e.vel = vel;
    set_rotation(&mut e, vel);
    e.sync_velocity = true;
    if crit {
        e.meta
            .init(abstract_arrow::ID_FLAGS.index, MetaValue::Byte(1));
    }
    finish(
        e,
        owner,
        by_player,
        ThingKind::Arrow {
            in_ground: false,
            base_damage: if trident { 8.0 } else { 2.0 },
            crit,
            pickup,
            shake: 0,
            life: 0,
            trident,
            punch: 0,
            pierce: 0,
            flame: false,
            loyalty: 0,
            dealt: false,
            weapon: None,
            killed: None,
        },
    )
}

/// Thrown snowball, egg, ender pearl, experience bottle or ice ball.
#[allow(clippy::too_many_arguments)]
pub fn throw_item(
    id: i32,
    what: Throwable,
    pos: Vec3,
    yaw: f32,
    pitch: f32,
    power: f32,
    owner: Option<i32>,
    by_player: bool,
    rng: Rng,
) -> Entity<Infallible> {
    let dir = mth::view_vector(yaw, pitch);
    throw_item_along(id, what, (pos, dir), (power, 1.0), owner, by_player, rng)
}

/// A thrown item shot from a point along a direction with a power and spread, like spawnProjectileUsingShoot.
pub fn throw_item_along(
    id: i32,
    what: Throwable,
    (pos, dir): (Vec3, Vec3),
    (power, uncertainty): (f32, f32),
    owner: Option<i32>,
    by_player: bool,
    mut rng: Rng,
) -> Entity<Infallible> {
    let vel = shot_velocity(&mut rng, dir, power, uncertainty);
    let mut e = Entity::new(
        kind_of(what.entity_name()),
        id,
        pos,
        rng,
        Body::Thing(Box::default()),
    );
    e.vel = vel;
    set_rotation(&mut e, vel);
    e.sync_velocity = true;
    finish(e, owner, by_player, ThingKind::Thrown(what))
}

/// The item a thrown entity carries, its plain item until one is set, like ThrowableItemProjectile getItem.
pub fn thrown_item<P>(e: &Entity<P>, what: Throwable) -> ItemStack {
    match e.meta.get(throwable_item_projectile::DATA_ITEM_STACK.index) {
        Some(MetaValue::ItemStack(s)) if !s.is_empty() => s.clone(),
        _ => {
            let id = magnetite_data::registries::ITEM
                .id(what.entity_name())
                .unwrap_or(0);
            ItemStack::new(id as i32, 1)
        }
    }
}

/// Sets one of a stack as the item a thrown entity carries and shows, like ThrowableItemProjectile setItem.
pub fn set_thrown_item<P>(e: &mut Entity<P>, stack: &ItemStack) {
    let mut one = stack.clone();
    one.count = 1;
    e.meta.init(
        throwable_item_projectile::DATA_ITEM_STACK.index,
        MetaValue::ItemStack(one),
    );
}

/// Primed tnt with the vanilla random hop.
pub fn new_tnt(
    id: i32,
    pos: Vec3,
    fuse: i32,
    owner: Option<i32>,
    by_player: bool,
    mut rng: Rng,
) -> Entity<Infallible> {
    let a = rng.next_double() * std::f64::consts::TAU;
    let mut e = Entity::new(
        kind_of("minecraft:tnt"),
        id,
        pos,
        rng,
        Body::Thing(Box::default()),
    );
    e.vel = Vec3::new(-(a.sin()) * 0.02, 0.2, -(a.cos()) * 0.02);
    if fuse != 80 {
        e.meta
            .init(primed_tnt::DATA_FUSE_ID.index, MetaValue::Int(fuse));
    }
    finish(e, owner, by_player, ThingKind::Tnt { fuse, power: 4.0 })
}

/// Fireball, small fireball or wither skull flying along a direction.
pub fn new_fireball(
    id: i32,
    name: &str,
    pos: Vec3,
    dir: Vec3,
    owner: Option<i32>,
    by_player: bool,
    rng: Rng,
) -> Entity<Infallible> {
    let (power, damage, skull) = match name {
        "minecraft:small_fireball" => (0.0, 5.0, false),
        "minecraft:wither_skull" => (1.0, 8.0, true),
        _ => (1.0, 6.0, false),
    };
    let mut e = Entity::new(kind_of(name), id, pos, rng, Body::Thing(Box::default()));
    e.vel = dir.normalize() * crate::fireball::START_ACCEL;
    set_rotation(&mut e, dir);
    e.no_gravity = true;
    e.sync_velocity = true;
    finish(
        e,
        owner,
        by_player,
        ThingKind::Fireball {
            power,
            damage,
            skull,
            accel: crate::fireball::START_ACCEL,
            deflected_by: None,
        },
    )
}

impl Default for Thing {
    fn default() -> Self {
        Self {
            owner: None,
            owner_is_player: false,
            owner_uuid: None,
            age: 0,
            kind: ThingKind::Tnt {
                fuse: 80,
                power: 4.0,
            },
            api: ThingApi::default(),
        }
    }
}

pub(crate) enum Hit {
    Block(f64),
    Entity(f64, NearEntity),
}

impl<P> Entity<P> {
    /// Projectile data, if this is one.
    pub fn thing(&self) -> Option<&Thing> {
        match &self.body {
            Body::Thing(t) => Some(t),
            _ => None,
        }
    }

    /// Mutable projectile data, if this is one.
    pub fn thing_mut(&mut self) -> Option<&mut Thing> {
        match &mut self.body {
            Body::Thing(t) => Some(t),
            _ => None,
        }
    }

    fn t(&mut self) -> &mut Thing {
        self.thing_mut().expect("thing entity")
    }

    fn sound_at(&mut self, name: &str, volume: f32, pitch: f32, fx: &mut Vec<Effect>) {
        let seed = self.rng.next_long();
        if let Some(packet) = sound_packet(name, NEUTRAL, self.pos, volume, pitch, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    // Closest hit along this tick's movement, blocks and living entities.
    pub(crate) fn find_hit(&mut self, level: &impl Level, to: Vec3, grace: bool) -> Option<Hit> {
        self.find_hit_with(level, to, grace, 0.3, false)
    }

    // Like find_hit with a margin around entities. Entering counts only boxes entered by a face.
    pub(crate) fn find_hit_with(
        &mut self,
        level: &impl Level,
        to: Vec3,
        grace: bool,
        margin: f64,
        entering: bool,
    ) -> Option<Hit> {
        let from = self.pos;
        if let Some(n) = self.thing_mut().and_then(|t| t.api.forced_hit.take()) {
            return Some(Hit::Entity(0.0, n));
        }
        let block = self.clip(level, from, to).map(Hit::Block);
        let mut near = Vec::new();
        let area = Aabb::new(
            Vec3::new(from.x.min(to.x), from.y.min(to.y), from.z.min(to.z)),
            Vec3::new(from.x.max(to.x), from.y.max(to.y), from.z.max(to.z)),
        )
        .inflate(1.0, 1.0, 1.0);
        // A trident that dealt its hit finds no more entities, like ThrownTrident findHitEntity.
        let dealt = matches!(
            self.thing().map(|t| &t.kind),
            Some(ThingKind::Arrow {
                trident: true,
                dealt: true,
                ..
            })
        );
        if !dealt {
            level.entities_near(&area, &mut near);
        }
        let owner = self.thing().and_then(|t| t.owner);
        // A player arrow passes through players its owner may not harm, like canHitEntity.
        let player_arrow = self
            .thing()
            .is_some_and(|t| t.owner_is_player && matches!(t.kind, ThingKind::Arrow { .. }));
        let mut best: Option<(f64, NearEntity)> = None;
        for n in near {
            if n.id == self.id || !n.alive || (grace && Some(n.id) == owner) {
                continue;
            }
            if player_arrow
                && n.is_player
                && let Some(o) = owner
                && !level.can_harm_player(o, n.id)
            {
                continue;
            }
            let Some(info) = entities::by_id(n.kind) else {
                continue;
            };
            if !crate::fireball::hittable(n.kind) || (n.is_player && !n.attackable) {
                continue;
            }
            let b = Aabb::of_entity(n.pos, info.width, info.height).inflate(margin, margin, margin);
            // A projectile that bounced off another starts on its box, so boxes count when entered.
            let t = if entering || crate::fireball::redirectable(n.kind) {
                clip_entering(from, to, &b)
            } else {
                clip_box(from, to, &b)
            };
            if let Some(t) = t
                && best.as_ref().is_none_or(|(bt, _)| t < *bt)
            {
                best = Some((t, n));
            }
        }
        match (block, best) {
            (Some(Hit::Block(bt)), Some((et, n))) => Some(if et <= bt {
                Hit::Entity(et, n)
            } else {
                Hit::Block(bt)
            }),
            (Some(b), None) => Some(b),
            (None, Some((t, n))) => Some(Hit::Entity(t, n)),
            _ => None,
        }
    }

    /// One tick of a projectile or primed tnt.
    pub fn tick_thing(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.old_pos = self.pos;
        self.t().age += 1;
        self.resolve_thing_owner(level);
        self.shot_event(fx);
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(fx);
            return;
        }
        if matches!(self.thing().map(|t| &t.kind), Some(ThingKind::Ext(_))) {
            self.tick_ext(level, fx);
            return;
        }
        if matches!(self.thing().map(|t| &t.kind), Some(ThingKind::Bobber(_))) {
            self.tick_bobber(level, fx);
            return;
        }
        match self.thing().map(|t| t.kind.clone()) {
            Some(ThingKind::Tnt { fuse, power }) => self.tick_tnt(level, fuse, power, fx),
            Some(ThingKind::Arrow { .. }) => self.tick_arrow(level, fx),
            Some(ThingKind::Thrown(w)) => self.tick_thrown(level, w, fx),
            Some(ThingKind::Fireball { .. }) => self.tick_fireball(level, fx),
            Some(ThingKind::Lightning) => self.tick_lightning(level, fx),
            Some(ThingKind::Crystal) => self.crystal_tick(level, fx),
            Some(ThingKind::Static | ThingKind::Bobber(_) | ThingKind::Ext(_)) | None => {}
        }
    }

    fn tick_tnt(&mut self, level: &impl Level, fuse: i32, power: f32, fx: &mut Vec<Effect>) {
        self.update_fluids(level);
        self.apply_gravity();
        self.move_self(level, self.vel, 0.0, false);
        self.vel = self.vel * 0.98;
        if self.on_ground {
            self.vel = self.vel.multiply(0.7, -0.5, 0.7);
        }
        let fuse = fuse - 1;
        if let ThingKind::Tnt { fuse: f, .. } = &mut self.t().kind {
            *f = fuse;
        }
        self.meta
            .set(primed_tnt::DATA_FUSE_ID.index, MetaValue::Int(fuse));
        if fuse <= 0 {
            // Like Paper, a cancelled prime event still uses up the tnt.
            let incendiary = self.thing().and_then(|t| t.api.incendiary) == Some(true);
            let Some((power, fire)) = crate::life_events::prime_entity(self, power, incendiary)
            else {
                self.remove(fx);
                return;
            };
            let t = self.thing().map(|t| (t.owner, t.owner_is_player));
            let (src, by_player) = t.unwrap_or((None, false));
            fx.push(Effect::Explode(Explosion {
                pos: self.pos + Vec3::new(0.0, self.kind.height as f64 * 0.0625, 0.0),
                power,
                fire,
                breaks_blocks: true,
                source: src.or(Some(self.id)),
                direct: Some(self.id),
                by_player,
                damage_kind: DamageSource::kind_of("minecraft:explosion"),
                interaction: crate::entity::ExplosionInteraction::Tnt,
            }));
            self.remove(fx);
        } else {
            self.needs_sync = self.needs_sync || self.vel.length_sqr() > 0.0001;
        }
    }

    fn drag_and_gravity(&mut self, drag: f64, water_drag: f64, gravity: f64) {
        let d = if self.in_water { water_drag } else { drag };
        self.vel = self.vel * d;
        self.vel.y -= gravity;
    }

    pub(crate) fn point_along_velocity(&mut self) {
        let v = self.vel;
        let h = v.horizontal_distance_sqr().sqrt();
        let (ty, tp) = (
            (v.x.atan2(v.z) * 57.2957763671875) as f32,
            (v.y.atan2(h) * 57.2957763671875) as f32,
        );
        self.yaw = self.yaw + mth::wrap_degrees(ty - self.yaw) * 0.2;
        self.pitch = self.pitch + mth::wrap_degrees(tp - self.pitch) * 0.2;
        self.head_yaw = self.yaw;
    }

    fn tick_arrow(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let (in_ground, life, shake) = match &self.thing().map(|t| &t.kind) {
            Some(ThingKind::Arrow {
                in_ground,
                life,
                shake,
                ..
            }) => (*in_ground, *life, *shake),
            _ => return,
        };
        if self.tick_trident_return(level, fx) {
            return;
        }
        self.douse_arrow(level);
        if shake > 0
            && let ThingKind::Arrow { shake, .. } = &mut self.t().kind
        {
            *shake -= 1;
        }
        if in_ground {
            let area = self.bbox().inflate(0.06, 0.06, 0.06);
            if self.no_collision(level, &area) {
                self.set_in_ground(false);
                let r = &mut self.rng;
                let k = Vec3::new(
                    r.next_float() as f64,
                    r.next_float() as f64,
                    r.next_float() as f64,
                );
                self.vel = self.vel.multiply(k.x * 0.2, k.y * 0.2, k.z * 0.2);
                self.needs_sync = true;
                self.sync_velocity = true;
            } else {
                let life = life + 1;
                if life >= ARROW_LIFE {
                    self.remove(fx);
                } else if let ThingKind::Arrow { life: l, .. } = &mut self.t().kind {
                    *l = life;
                }
            }
            return;
        }
        self.update_fluids(level);
        let to = self.pos + self.vel;
        let grace = self.thing().is_some_and(|t| !t.left_owner());
        match self.find_hit(level, to, grace) {
            Some(Hit::Entity(t, n)) => {
                let hit_pos = self.pos + (to - self.pos) * t;
                self.pos = hit_pos;
                // A cancelled hit leaves the arrow at the spot and flying, like Paper.
                if crate::projectile_hooks::hit(self, Some(n.id), || None) {
                    self.arrow_inertia();
                    return;
                }
                self.game_event_at(GameEvent::ProjectileLand, hit_pos.to_array(), None, fx);
                if self.redirect_hit(&n, fx) {
                    // A projectile takes no damage, the arrow bounces off and flies on.
                    self.arrow_bounce(fx);
                    if !self.removed {
                        self.arrow_inertia();
                    }
                    return;
                }
                self.arrow_hits_entity(n, fx);
                return;
            }
            Some(Hit::Block(t)) => {
                let delta = to - self.pos;
                let from = self.pos;
                let block = || crate::projectile_hooks::block_hit(level, from, to);
                if crate::projectile_hooks::hit(self, None, block) {
                    self.pos = from + delta * t;
                    self.arrow_inertia();
                    return;
                }
                self.land_event(level, self.pos + delta * t, delta, fx);
                fx.push(Effect::BlockHit {
                    hit: self.pos + delta * t,
                    dir: delta.normalize(),
                    kind: self.kind.name,
                    owner: self.thing().and_then(|t| t.owner),
                    projectile: self.id,
                });
                self.pos = self.pos + delta * t - delta.normalize() * 0.05;
                self.vel = Vec3::ZERO;
                self.set_in_ground(true);
                if let ThingKind::Arrow { shake, crit, .. } = &mut self.t().kind {
                    *shake = 7;
                    *crit = false;
                }
                self.meta
                    .set(abstract_arrow::ID_FLAGS.index, MetaValue::Byte(0));
                let sound = self.arrow_hit_sound();
                self.sound_at(&sound, 1.0, 1.2, fx);
                self.needs_sync = true;
                self.sync_velocity = true;
                return;
            }
            None => {}
        }
        self.pos = to;
        self.point_along_velocity();
        self.arrow_inertia();
    }

    // Water and rain put out a burning arrow for good, like AbstractArrow tick with clearFire.
    fn douse_arrow(&mut self, level: &impl Level) {
        if !self.projectile_burning() {
            return;
        }
        let (x, z) = (mth::floor(self.pos.x), mth::floor(self.pos.z));
        let top = mth::floor(self.pos.y + f64::from(self.kind.height));
        let wet = self.in_water
            || level.rain_at(x, mth::floor(self.pos.y), z)
            || level.rain_at(x, top, z);
        if !wet {
            return;
        }
        if let ThingKind::Arrow { flame, .. } = &mut self.t().kind {
            *flame = false;
        }
        if let Some(MetaValue::Byte(b)) = self.meta.get(0).cloned()
            && b & 1 != 0
        {
            self.meta.set(0, MetaValue::Byte(b & !1));
        }
    }

    // Drag and gravity after an arrow moved.
    fn arrow_inertia(&mut self) {
        let drag = if self.in_water { 0.6 } else { 0.99 };
        self.vel = self.vel * drag;
        if !self.no_gravity {
            self.vel.y -= 0.05;
        }
    }

    // An arrow whose hit hurt nothing turns back slowly and drops near a stop, like onHitEntity.
    fn arrow_bounce(&mut self, fx: &mut Vec<Effect>) {
        let Some(ThingKind::Arrow {
            trident,
            pierce,
            pickup,
            ..
        }) = self.thing().map(|t| t.kind.clone())
        else {
            return;
        };
        if trident {
            if let ThingKind::Arrow { dealt, .. } = &mut self.t().kind {
                *dealt = true;
            }
            self.sound_at("minecraft:item.trident.hit", 1.0, 1.0, fx);
            self.reverse(Vec3::new(0.02, 0.2, 0.02));
            return;
        }
        if pierce > 0
            && let ThingKind::Arrow { pierce: p, .. } = &mut self.t().kind
        {
            *p -= 1;
        }
        self.reverse(Vec3::new(0.2, 0.2, 0.2));
        if self.vel.length_sqr() >= 1.0e-7 {
            return;
        }
        if pickup == Pickup::Yes
            && let Some(stack) = self.thing().map(|t| t.arrow_item(self.kind.name))
        {
            let at = self.pos + Vec3::new(0.0, 0.1, 0.0);
            let drop = crate::item::new_item(0, at, stack, None, 10, crate::entity::entity_rng());
            fx.push(Effect::Spawn(Box::new(drop)));
        }
        self.remove(fx);
    }

    // A loyal trident that hit flies back to its owner and lands at their feet to be picked up.
    fn tick_trident_return(&mut self, level: &impl Level, _fx: &mut Vec<Effect>) -> bool {
        let (loyalty, dealt, in_ground, owner) = match self.thing() {
            Some(Thing {
                owner,
                kind:
                    ThingKind::Arrow {
                        loyalty,
                        dealt,
                        in_ground,
                        trident: true,
                        ..
                    },
                ..
            }) => (*loyalty, *dealt, *in_ground, *owner),
            _ => return false,
        };
        if loyalty <= 0 || !(dealt || in_ground) || owner.is_none() {
            return false;
        }
        let Some(o) = owner.and_then(|id| level.player(id)) else {
            // No owner nearby, so it stays where it is.
            return false;
        };
        if let ThingKind::Arrow { dealt, .. } = &mut self.t().kind {
            *dealt = true;
        }
        let to = Vec3::new(o.pos.x, o.pos.y + o.eye_height * 0.5, o.pos.z) - self.pos;
        if to.length_sqr() < 1.5 {
            self.vel = Vec3::ZERO;
            if let ThingKind::Arrow {
                dealt, shake, life, ..
            } = &mut self.t().kind
            {
                *dealt = false;
                *shake = 0;
                *life = 0;
            }
            self.set_in_ground(true);
            // Hold here for the player to pick up, skipping the normal flight.
            return true;
        }
        self.set_in_ground_flag_off();
        let l = loyalty as f64;
        self.pos.y += to.y * 0.015 * l;
        self.vel = self.vel * 0.95 + to.normalize() * 0.05 * l;
        self.pos = self.pos + self.vel;
        self.needs_sync = true;
        self.sync_velocity = true;
        true
    }

    fn set_in_ground_flag_off(&mut self) {
        if let ThingKind::Arrow { in_ground, .. } = &mut self.t().kind
            && *in_ground
        {
            *in_ground = false;
            self.meta
                .set(abstract_arrow::IN_GROUND.index, MetaValue::Boolean(false));
        }
    }

    fn arrow_hit_sound(&self) -> String {
        self.thing()
            .map_or_else(String::new, |t| t.hit_sound_of(self.kind.name))
    }

    fn set_in_ground(&mut self, v: bool) {
        if let ThingKind::Arrow { in_ground, .. } = &mut self.t().kind {
            *in_ground = v;
        }
        self.meta
            .set(abstract_arrow::IN_GROUND.index, MetaValue::Boolean(v));
        self.on_ground = v;
    }

    // Sends a projectile back with a turn, like ProjectileDeflection REVERSE.
    pub(crate) fn reverse(&mut self, power: Vec3) {
        let rot = 170.0 + self.rng.next_float() * 20.0;
        self.vel = self
            .vel
            .multiply(-power.x * 0.5, -power.y * 0.5, -power.z * 0.5);
        self.yaw += rot;
        self.head_yaw = self.yaw;
        self.needs_sync = true;
        self.sync_velocity = true;
    }

    // A breeze turns projectiles back, like Breeze deflection with the reverse rule.
    pub(crate) fn deflected_by(&mut self, n: &NearEntity, fx: &mut Vec<Effect>) -> bool {
        if !crate::ext::in_entity_tag(n.kind, "minecraft:deflects_projectiles") {
            return false;
        }
        self.reverse(Vec3::new(1.0, 1.0, 1.0));
        let seed = self.rng.next_long();
        if let Some(packet) =
            sound_packet("minecraft:entity.breeze.deflect", 5, n.pos, 1.0, 1.0, seed)
        {
            fx.push(Effect::Sound { pos: n.pos, packet });
        }
        true
    }

    fn arrow_hits_entity(&mut self, n: NearEntity, fx: &mut Vec<Effect>) {
        if self.deflected_by(&n, fx) {
            return;
        }
        let (owner, by_player, base, crit, trident, punch, pierce, flame, loyalty) =
            match self.thing() {
                Some(Thing {
                    owner,
                    owner_is_player,
                    kind:
                        ThingKind::Arrow {
                            base_damage,
                            crit,
                            trident,
                            punch,
                            pierce,
                            flame,
                            loyalty,
                            ..
                        },
                    ..
                }) => (
                    *owner,
                    *owner_is_player,
                    *base_damage,
                    *crit,
                    *trident,
                    *punch,
                    *pierce,
                    *flame,
                    *loyalty,
                ),
                _ => return,
            };
        let speed = self.vel.length();
        let mut damage = (speed * base).clamp(0.0, i32::MAX as f64).ceil() as i64;
        if crit {
            damage += self.rng.next_int((damage / 2 + 2) as i32) as i64;
        }
        let name = if trident {
            "minecraft:trident"
        } else {
            "minecraft:arrow"
        };
        let src = DamageSource::projectile(name, owner, by_player, self.pos).dealt_by(self.id);
        fx.push(Effect::Hurt {
            target: n.id,
            src,
            amount: damage as f32,
        });
        // A spectral arrow makes a living target glow, like SpectralArrow doPostHurtEffects.
        if self.kind.name == "minecraft:spectral_arrow"
            && entities::by_id(n.kind).is_some_and(|k| k.is_living())
            && let Some(glowing) = magnetite_data::registries::MOB_EFFECT.id("glowing")
        {
            let ticks = self.thing().and_then(|t| t.api.glow_ticks).unwrap_or(200);
            fx.push(Effect::MobEffect(crate::potion::EffectApply {
                target: n.id,
                spec: crate::potion::EffectSpec {
                    effect: glowing as i32,
                    amplifier: 0,
                    duration: ticks,
                    ambient: false,
                    visible: true,
                    icon: true,
                },
                scale: 1.0,
                source: owner,
                origin: Some(self.id),
                cause: crate::entity_events::cause::ARROW,
            }));
        }
        if let (true, Some(owner)) = (by_player, owner) {
            fx.push(Effect::ArrowHit {
                arrow: self.id,
                owner,
                victim: n.id,
            });
        }
        let sound = if trident {
            "minecraft:item.trident.hit"
        } else {
            "minecraft:entity.arrow.hit"
        };
        let pitch = 1.2 / (self.rng.next_float() * 0.2 + 0.9);
        self.sound_at(sound, 1.0, pitch, fx);
        if flame && let Some(seconds) = crate::entity_events::combust_by(self, &n, 5.0) {
            fx.push(Effect::Ignite {
                target: n.id,
                seconds,
            });
        }
        if trident && let Some(owner) = owner.filter(|_| by_player) {
            let channeling = matches!(
                self.thing().map(|t| &t.kind),
                Some(ThingKind::Arrow { weapon: Some(w), .. })
                    if crate::item_info::enchantment_level(w, "channeling") > 0
            );
            if channeling {
                fx.push(Effect::Game(GameOp::Channel {
                    pos: self.pos,
                    owner,
                }));
            }
        }
        if trident && loyalty > 0 {
            // A loyal trident bounces off and flies back to its thrower.
            if let ThingKind::Arrow { dealt, .. } = &mut self.t().kind {
                *dealt = true;
            }
            self.vel = self.vel.multiply(-0.01, -0.1, -0.01);
            self.needs_sync = true;
            self.sync_velocity = true;
            return;
        }
        if punch > 0 {
            let h = Vec3::new(self.vel.x, 0.0, self.vel.z);
            if h.length_sqr() > 0.0 {
                let k = h.normalize() * (punch as f64 * 0.6);
                fx.push(Effect::Push {
                    target: n.id,
                    vel: Vec3::new(k.x, 0.1, k.z),
                });
            }
        }
        if pierce > 0 {
            if let ThingKind::Arrow { pierce: p, .. } = &mut self.t().kind {
                *p -= 1;
            }
            return;
        }
        self.remove(fx);
    }

    fn tick_thrown(&mut self, level: &impl Level, what: Throwable, fx: &mut Vec<Effect>) {
        self.update_fluids(level);
        let to = self.pos + self.vel;
        let grace = self.thing().is_some_and(|t| !t.left_owner());
        let from = self.pos;
        let hit = self.find_hit(level, to, grace);
        let cancelled = match &hit {
            Some(Hit::Entity(_, n)) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            Some(Hit::Block(_)) => crate::projectile_hooks::hit(self, None, || {
                crate::projectile_hooks::block_hit(level, from, to)
            }),
            None => false,
        };
        if cancelled && let Some(Hit::Entity(t, _) | Hit::Block(t)) = hit {
            // A cancelled hit stops the move at the spot and the item flies on, like Paper.
            self.pos = from + (to - from) * t;
            let gravity = if self.no_gravity {
                0.0
            } else {
                self.gravity_of()
            };
            self.drag_and_gravity(0.99, 0.8, gravity);
            return;
        }
        match hit {
            Some(Hit::Entity(t, n)) => {
                self.pos = self.pos + (to - self.pos) * t;
                if self.deflected_by(&n, fx) {
                    return;
                }
                self.redirect_hit(&n, fx);
                self.game_event_at(GameEvent::ProjectileLand, self.pos.to_array(), None, fx);
                self.thrown_hit(what, Some(n), fx);
            }
            Some(Hit::Block(t)) => {
                let delta = to - self.pos;
                self.land_event(level, self.pos + delta * t, delta, fx);
                // Targets and other blocks react to every projectile, like vanilla onHitBlock.
                fx.push(Effect::BlockHit {
                    hit: self.pos + delta * t,
                    dir: delta.normalize(),
                    kind: self.kind.name,
                    owner: self.thing().and_then(|t| t.owner),
                    projectile: self.id,
                });
                self.pos = self.pos + delta * t;
                self.thrown_hit(what, None, fx);
            }
            None => {
                self.pos = to;
                self.point_along_velocity();
                let gravity = if self.no_gravity {
                    0.0
                } else {
                    self.gravity_of()
                };
                self.drag_and_gravity(0.99, 0.8, gravity);
            }
        }
    }

    fn gravity_of(&self) -> f64 {
        self.thing().map_or(0.0, Thing::gravity)
    }

    fn thrown_hit(&mut self, what: Throwable, entity: Option<NearEntity>, fx: &mut Vec<Effect>) {
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        match what {
            Throwable::Snowball | Throwable::IceBall => {
                if let Some(n) = entity {
                    let src =
                        DamageSource::projectile("minecraft:thrown", owner, by_player, self.pos)
                            .dealt_by(self.id);
                    let amount = ball_damage(what, &n, self.vel);
                    // A hurting ball runs the enchantments of its own item, like ThrowableBallProjectile onHitEntity.
                    if amount > 0.0 {
                        fx.push(Effect::ItemHit(Box::new(crate::entity::ItemHit {
                            target: n.id,
                            src,
                            amount,
                            direct: self.id,
                            item: thrown_item(self, what),
                        })));
                    } else {
                        fx.push(Effect::Hurt {
                            target: n.id,
                            src,
                            amount,
                        });
                    }
                }
                // Item particles on every client, like ThrowableBallProjectile onHit.
                self.broadcast_event(3, fx);
                if what == Throwable::IceBall && !self.is_silent() {
                    let pitch = 0.4 / (self.rng.next_float() * 0.4 + 0.8);
                    self.sound_at("minecraft:entity.ice_ball.break", 0.5, pitch, fx);
                }
            }
            Throwable::Egg => {
                if let Some(n) = entity {
                    let src =
                        DamageSource::projectile("minecraft:thrown", owner, by_player, self.pos)
                            .dealt_by(self.id);
                    fx.push(Effect::Hurt {
                        target: n.id,
                        src,
                        amount: 0.0,
                    });
                }
                if self.rng.next_int(8) == 0 {
                    let mut n = 1;
                    if self.rng.next_int(32) == 0 {
                        n = 4;
                    }
                    for _ in 0..n {
                        if let Some(kind) = entities::by_name("minecraft:chicken")
                            && let Some(mut c) =
                                crate::mob::new_mob(0, kind, self.pos, crate::entity::entity_rng())
                        {
                            c.apply_age(-24000);
                            c.yaw = self.yaw;
                            fx.push(Effect::Spawn(Box::new(c)));
                        }
                    }
                }
            }
            Throwable::EnderPearl => {
                if let Some(o) = owner {
                    fx.push(Effect::Teleport {
                        target: o,
                        pos: self.pos,
                    });
                    let src =
                        DamageSource::projectile("minecraft:ender_pearl", None, false, self.pos);
                    fx.push(Effect::Hurt {
                        target: o,
                        src,
                        amount: 5.0,
                    });
                }
                self.sound_at("minecraft:entity.player.teleport", 1.0, 1.0, fx);
            }
            Throwable::ExperienceBottle => {
                let amount = 3 + self.rng.next_int(5) + self.rng.next_int(5);
                self.award_xp(amount, fx);
            }
        }
        self.remove(fx);
    }
}

/// Damage of a ball projectile, three to blazes for a snowball and the speed for an ice ball.
pub fn ball_damage(what: Throwable, hit: &NearEntity, vel: Vec3) -> f32 {
    match what {
        Throwable::IceBall => {
            // Like Mth ceil of the speed times the base damage.
            let pow = vel.length() as f32;
            (pow * 1.3).clamp(0.0, 2.147_483_6e9).ceil()
        }
        _ if entities::by_id(hit.kind).is_some_and(|k| k.name == "minecraft:blaze") => 3.0,
        _ => 0.0,
    }
}

impl<P> Entity<P> {
    // The first tick of a projectile tells listeners it was shot, like vanilla Projectile tick.
    fn shot_event(&mut self, fx: &mut Vec<Effect>) {
        let Some(t) = self.thing() else {
            return;
        };
        let projectile = matches!(
            t.kind,
            ThingKind::Arrow { .. } | ThingKind::Thrown(_) | ThingKind::Fireball { .. }
        ) || matches!(
            self.kind.name,
            "minecraft:splash_potion"
                | "minecraft:lingering_potion"
                | "minecraft:firework_rocket"
                | "minecraft:wind_charge"
                | "minecraft:breeze_wind_charge"
                | "minecraft:llama_spit"
                | "minecraft:shulker_bullet"
        );
        if t.api.shot || t.age < 1 || !projectile {
            return;
        }
        let owner = t.owner;
        if let Some(t) = self.thing_mut() {
            t.api.shot = true;
        }
        fx.push(Effect::GameEvent(Box::new(
            crate::gameevent::Emission::new(GameEvent::ProjectileShoot, self.pos.to_array())
                .by(owner.map(crate::gameevent::Source::by_id)),
        )));
    }

    // A projectile hit a block, the event sits at the block center, like vanilla onHit.
    pub(crate) fn land_event(
        &self,
        level: &impl Level,
        hit: Vec3,
        dir: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        let d = dir.normalize();
        let p = [
            mth::floor(hit.x + d.x * 0.01),
            mth::floor(hit.y + d.y * 0.01),
            mth::floor(hit.z + d.z * 0.01),
        ];
        let state = level.block(p[0], p[1], p[2]);
        self.game_event_at(
            GameEvent::ProjectileLand,
            crate::gameevent::center(p),
            Some(state),
            fx,
        );
    }
}

/// Fixture, end crystal or lightning bolt of a type at a position.
pub fn new_static(id: i32, name: &str, pos: Vec3, rng: Rng) -> Option<Entity<Infallible>> {
    if name.strip_prefix("minecraft:").unwrap_or(name) == "armor_stand" {
        return Some(crate::stand::new_stand(id, pos, rng));
    }
    let kind = match name.strip_prefix("minecraft:").unwrap_or(name) {
        "end_crystal" => ThingKind::Crystal,
        "lightning_bolt" => ThingKind::Lightning,
        "armor_stand" | "item_frame" | "glow_item_frame" | "painting" | "leash_knot"
        | "interaction" | "marker" | "block_display" | "item_display" | "text_display"
        | "area_effect_cloud" => ThingKind::Static,
        _ => return None,
    };
    let info = entities::by_name(name)?;
    let mut e = Entity::new(info, id, pos, rng, Body::Thing(Box::default()));
    e.no_gravity = true;
    Some(finish(e, None, false, kind))
}

impl<P> Entity<P> {
    fn tick_lightning(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let age = self.thing().map_or(0, |t| t.age);
        // A visual only bolt flashes and rumbles but hits nothing, like setVisualOnly.
        if age == 1 && self.lightning_visual_only() {
            self.sound_at("minecraft:entity.lightning_bolt.thunder", 10000.0, 0.8, fx);
            self.sound_at("minecraft:entity.lightning_bolt.impact", 2.0, 0.5, fx);
            self.game_event(GameEvent::LightningStrike, fx);
        } else if age == 1 {
            // The vanilla strike box, three blocks around and nine above.
            let area = Aabb::new(
                self.pos - Vec3::new(3.0, 3.0, 3.0),
                self.pos + Vec3::new(3.0, 9.0, 3.0),
            );
            let mut near = Vec::new();
            level.entities_near(&area, &mut near);
            // The area query may return more than the box touches.
            near.retain(|n| {
                entities::by_id(n.kind)
                    .is_some_and(|k| Aabb::of_entity(n.pos, k.width, k.height).intersects(&area))
            });
            if let Some(cause) = self
                .thing()
                .and_then(|t| t.owner.filter(|_| t.owner_is_player))
            {
                let victims = near
                    .iter()
                    .filter(|n| n.alive && n.id != self.id)
                    .map(|n| n.id)
                    .collect();
                fx.push(Effect::Trigger {
                    player: cause,
                    trigger: "minecraft:channeled_lightning",
                    args: vec![("victims", crate::entity::TArg::Ents(victims))],
                });
            }
            for n in near.iter().filter(|n| n.alive && n.id != self.id) {
                // Pigs, villagers, mooshrooms and creepers have their own thunderHit.
                if self.lightning_reacts(n, level, fx) {
                    continue;
                }
                let src =
                    DamageSource::projectile("minecraft:lightning_bolt", None, false, self.pos);
                fx.push(Effect::Hurt {
                    target: n.id,
                    src,
                    amount: 5.0,
                });
                // Like vanilla, struck entities burn for eight seconds.
                if let Some(seconds) = crate::entity_events::combust_by(self, n, 8.0) {
                    fx.push(Effect::Ignite {
                        target: n.id,
                        seconds,
                    });
                }
            }
            self.sound_at("minecraft:entity.lightning_bolt.thunder", 10000.0, 0.8, fx);
            self.sound_at("minecraft:entity.lightning_bolt.impact", 2.0, 0.5, fx);
            self.game_event(GameEvent::LightningStrike, fx);
        }
        if age >= 8 && self.thing().is_some_and(|t| t.api.flashes > 0) {
            // Each extra flash keeps the bolt a few ticks longer.
            let wait = self.rng.next_int(10);
            if let Some(t) = self.thing_mut() {
                t.api.flashes -= 1;
                t.age = (6 - wait).max(2);
            }
        } else if age >= 8 {
            fx.push(Effect::Game(GameOp::LightningEnd {
                bolt: self.id,
                pos: self.pos,
            }));
            self.remove(fx);
        }
    }

    /// Damage to a fixture or crystal, like vanilla hurtServer of those entities.
    pub(crate) fn hurt_thing(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if matches!(self.thing().map(|t| &t.kind), Some(ThingKind::Ext(_))) {
            return self.hurt_ext(src, amount, tick, fx);
        }
        if self.removed || src.is("minecraft:is_fire") && !self.is_crystal() {
            return false;
        }
        match self.thing().map(|t| &t.kind) {
            Some(ThingKind::Crystal) if src.is("minecraft:is_explosion") => {
                // An explosion only breaks a crystal, like vanilla hurtServer.
                self.remove(fx);
                true
            }
            Some(ThingKind::Crystal) => {
                // Like Paper, a cancelled prime event keeps the crystal whole.
                let Some((power, fire)) = crate::life_events::prime_entity(self, 6.0, false) else {
                    return false;
                };
                fx.push(Effect::Explode(Explosion {
                    pos: self.pos,
                    power,
                    fire,
                    breaks_blocks: true,
                    source: None,
                    direct: Some(self.id),
                    by_player: src.by_player,
                    damage_kind: DamageSource::kind_of("minecraft:explosion"),
                    interaction: crate::entity::ExplosionInteraction::Block,
                }));
                self.remove(fx);
                true
            }
            Some(ThingKind::Static) => {
                let item = match self.kind.name {
                    "minecraft:armor_stand" => Some("armor_stand"),
                    "minecraft:item_frame" => Some("item_frame"),
                    "minecraft:glow_item_frame" => Some("glow_item_frame"),
                    "minecraft:painting" => Some("painting"),
                    _ => None,
                };
                let Some(item) = item else {
                    return false;
                };
                if src.attacker.is_none() && !src.is("minecraft:is_explosion") {
                    return false;
                }
                if let Some(id) = magnetite_data::registries::ITEM.id(item) {
                    let stack = magnetite_protocol::types::ItemStack::new(id as i32, 1);
                    let drop = crate::item::new_item(
                        0,
                        self.pos,
                        stack,
                        None,
                        10,
                        Rng::new(self.age as u64 + 7),
                    );
                    fx.push(Effect::Spawn(Box::new(drop)));
                }
                self.remove(fx);
                true
            }
            _ => false,
        }
    }

    fn is_crystal(&self) -> bool {
        matches!(self.thing().map(|t| &t.kind), Some(ThingKind::Crystal))
    }
}

/// Arrow, spectral arrow or trident from saved data.
pub(crate) fn thing_from_nbt(
    name: &str,
    pos: Vec3,
    tag: &magnetite_nbt::Compound,
    id: i32,
) -> Option<Entity<Infallible>> {
    if !matches!(
        name,
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident"
    ) {
        return new_static(id, name, pos, crate::entity::entity_rng());
    }
    let get = |k: &str| tag.get(k).and_then(|t| t.as_i64());
    // An arrow without saved pickup rules stays where it lands, like vanilla.
    let pickup = match get("pickup") {
        Some(1) => Pickup::Yes,
        Some(2) => Pickup::CreativeOnly,
        _ => Pickup::No,
    };
    let mut e = shoot_arrow(
        id,
        name,
        pos,
        Vec3::new(0.0, 0.0, 0.0),
        0.0,
        0.0,
        None,
        false,
        pickup,
        get("crit").is_some_and(|c| c != 0),
        crate::entity::entity_rng(),
    );
    if let Some(Thing {
        kind:
            ThingKind::Arrow {
                in_ground,
                base_damage,
                ..
            },
        ..
    }) = e.thing_mut()
    {
        *in_ground = get("inGround").is_some_and(|g| g != 0);
        if let Some(magnetite_nbt::Tag::Double(d)) = tag.get("damage") {
            *base_damage = *d;
        }
    }
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::physics::tests::TestWorld;

    struct Target(NearEntity);

    struct WorldWith(TestWorld, Vec<NearEntity>);

    impl crate::physics::BlockView for WorldWith {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            self.0.block(x, y, z)
        }
    }

    impl Level for WorldWith {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, _: i32) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
            out.extend(self.1.iter().copied());
        }
    }

    #[test]
    fn arrow_hits_a_cow_and_deals_damage() {
        let cow = entities::by_name("minecraft:cow").unwrap();
        let t = Target(NearEntity {
            id: 7,
            kind: cow.id,
            pos: Vec3::new(10.5, 0.0, 0.5),
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        });
        let w = WorldWith(TestWorld::default(), vec![t.0]);
        let mut a: Entity<()> = spawned(shoot_arrow(
            1,
            "minecraft:arrow",
            Vec3::new(0.5, 0.7, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            3.0,
            0.0,
            Some(99),
            true,
            Pickup::Yes,
            false,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        for _ in 0..20 {
            a.tick_thing(&w, &mut fx);
            if a.removed {
                break;
            }
        }
        assert!(a.removed);
        let hurt = fx.iter().find_map(|f| match f {
            Effect::Hurt { target, amount, .. } => Some((*target, *amount)),
            _ => None,
        });
        let (target, amount) = hurt.expect("a hurt effect");
        assert_eq!(target, 7);
        assert!(amount >= 5.0, "damage {amount}");
    }

    #[test]
    fn a_cancelled_hit_leaves_the_arrow_flying() {
        use crate::plugin_hooks::{CANCELLED, fake, ids};
        fake::listen();
        fake::answer(ids::PROJECTILE_HIT, vec![CANCELLED]);
        let cow = entities::by_name("minecraft:cow").unwrap();
        let near = NearEntity {
            id: 7,
            kind: cow.id,
            pos: Vec3::new(10.5, 0.0, 0.5),
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        };
        let w = WorldWith(TestWorld::default(), vec![near]);
        let mut a: Entity<()> = spawned(shoot_arrow(
            1,
            "minecraft:arrow",
            Vec3::new(0.5, 0.7, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            3.0,
            0.0,
            Some(99),
            true,
            Pickup::Yes,
            false,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        for _ in 0..10 {
            a.tick_thing(&w, &mut fx);
        }
        assert!(!a.removed);
        assert!(!fx.iter().any(|f| matches!(f, Effect::Hurt { .. })));
        assert!(a.vel.x > 0.0, "it still flies");
        let fired = fake::fired();
        let (kind, payload) = fired.first().expect("a hit event");
        assert_eq!(*kind, ids::PROJECTILE_HIT);
        let mut r = fake::read(payload);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str().as_deref(), Some("minecraft:arrow"));
        let _ = (r.double(), r.double(), r.double());
        assert_eq!(r.int(), Some(7), "the cow it hit");
        assert_eq!(r.int(), Some(0), "no block");
        assert_eq!(r.int(), Some(99), "who shot it");
        fake::clear_answers();
    }

    #[test]
    fn arrow_sticks_in_a_wall() {
        let mut w = TestWorld::default();
        let stone = magnetite_data::blocks::default_state("stone").unwrap();
        for y in -1..3 {
            for z in -1..2 {
                w.blocks.insert([5, y, z], stone);
            }
        }
        let w = WorldWith(w, Vec::new());
        let mut a: Entity<()> = spawned(shoot_arrow(
            1,
            "minecraft:arrow",
            Vec3::new(0.5, 0.7, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            3.0,
            0.0,
            None,
            false,
            Pickup::Yes,
            false,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        for _ in 0..10 {
            a.tick_thing(&w, &mut fx);
        }
        assert!(!a.removed);
        assert!(a.pos.x > 4.5 && a.pos.x < 5.0, "{:?}", a.pos);
        assert_eq!(a.vel, Vec3::ZERO);
    }

    struct Owner(TestWorld);

    impl crate::physics::BlockView for Owner {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            self.0.block(x, y, z)
        }
    }

    impl Level for Owner {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, id: i32) -> Option<crate::entity::NearPlayer> {
            (id == 5).then_some(crate::entity::NearPlayer {
                id: 5,
                pos: Vec3::new(0.5, 0.0, 0.5),
                eye_height: 1.62,
                attackable: true,
            })
        }
    }

    #[test]
    fn loyal_trident_flies_back_to_its_owner() {
        let w = Owner(TestWorld::default());
        let mut t: Entity<()> = spawned(shoot_arrow(
            1,
            "minecraft:trident",
            Vec3::new(12.5, 0.2, 0.5),
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            0.0,
            Some(5),
            true,
            Pickup::Yes,
            false,
            Rng::new(1),
        ));
        if let Some(Thing {
            kind: ThingKind::Arrow {
                loyalty, in_ground, ..
            },
            ..
        }) = t.thing_mut()
        {
            *loyalty = 3;
            *in_ground = true;
        }
        let mut fx = Vec::new();
        for _ in 0..120 {
            t.tick_thing(&w, &mut fx);
        }
        assert!(t.pos.x < 2.0, "trident at {:?}", t.pos);
    }

    #[test]
    fn tnt_explodes_after_the_fuse() {
        let w = TestWorld::default();
        let mut t: Entity<()> = spawned(new_tnt(
            1,
            Vec3::new(0.5, 0.0, 0.5),
            5,
            None,
            false,
            Rng::new(3),
        ));
        let mut fx = Vec::new();
        for _ in 0..5 {
            t.tick_thing(&w, &mut fx);
        }
        assert!(t.removed);
        assert!(
            fx.iter()
                .any(|f| matches!(f, Effect::Explode(e) if e.power == 4.0))
        );
    }
}
