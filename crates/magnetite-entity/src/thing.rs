// Projectiles, thrown items, fireballs and primed tnt.

use crate::Gone;
use crate::birth::SpawnReason;
use crate::edge::Stop;
use crate::entity::{Body, DamageSource, Effect, Entity, Explosion, GameOp, Level, NearEntity};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::mob_hooks::Hatch;
use crate::physics::clip_entering;
use crate::sound::{NEUTRAL, sound_packet};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data::{abstract_arrow, chicken, primed_tnt, throwable_item_projectile};
use magnetite_nbt::Tag;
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
    /// Ice ball that hurts by its speed.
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

    /// The thrown item kind of an entity type.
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
        /// Entities it may still pass through.
        pierce: i32,
        /// Sets targets on fire.
        flame: bool,
        /// Loyalty level of a trident.
        loyalty: i32,
        /// A trident that hit and now flies back.
        dealt: bool,
        /// Weapon it was fired from.
        weapon: Option<Box<magnetite_protocol::types::ItemStack>>,
        /// Entities it killed while passing through.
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
        /// Explosion power.
        power: f32,
        /// Damage of a direct hit.
        damage: f32,
        /// Wither skull.
        skull: bool,
        /// Speed gained along the flight each tick.
        accel: f64,
        /// Entity that last turned it back.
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
    /// Uuid of the owner.
    pub owner_uuid: Option<uuid::Uuid>,
    /// Ticks lived.
    pub age: i32,
    /// Kind data.
    pub kind: ThingKind,
    /// State the plugin API sets beyond the kind data.
    pub api: ThingApi,
}

/// Projectile state the Bukkit API reads and writes.
#[derive(Debug, Clone, Default)]
pub struct ThingApi {
    /// Left the owner.
    pub left_owner: Option<bool>,
    /// The shoot game event went out.
    pub shot: bool,
    /// Entity a plugin made the projectile hit on its next move.
    pub forced_hit: Option<NearEntity>,
    /// Item an arrow gives back when picked up.
    pub item: Option<magnetite_protocol::types::ItemStack>,
    /// Sound of an arrow hitting a block.
    pub hit_sound: Option<String>,
    /// Glowing ticks a spectral arrow gives.
    pub glow_ticks: Option<i32>,
    /// The explosion sets fires.
    pub incendiary: Option<bool>,
    /// Blast power a plugin gave to a projectile that does not explode.
    pub idle_power: Option<f32>,
    /// Entities a piercing arrow met.
    pub struck: Vec<i32>,
    /// Flashes of a lightning bolt before it goes.
    pub flashes: i32,
    /// Ticks until a lightning bolt may flash again.
    pub life: i32,
}

impl Thing {
    /// True once the projectile may hit its owner.
    pub fn left_owner(&self) -> bool {
        self.api.left_owner.unwrap_or(self.age > OWNER_GRACE)
    }

    /// The block hit sound of an arrow of a type.
    pub fn hit_sound_of(&self, type_name: &str) -> String {
        match &self.api.hit_sound {
            Some(s) => s.clone(),
            None if type_name == "minecraft:trident" => "minecraft:item.trident.hit_ground".into(),
            None => "minecraft:entity.arrow.hit".into(),
        }
    }

    /// The item an arrow of a type gives back.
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

    /// True for an arrow that sticks in a block.
    pub(crate) fn stuck_in_ground(&self) -> bool {
        matches!(
            self.kind,
            ThingKind::Arrow {
                in_ground: true,
                ..
            }
        )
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

/// Sets a projectile off in a direction.
pub fn aim_shot(e: &mut Entity<Infallible>, dir: Vec3, power: f32, uncertainty: f32) {
    let vel = shot_velocity(&mut e.rng, dir, power, uncertainty);
    e.vel = vel;
    set_rotation(e, vel);
}

/// Velocity of a shot.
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

/// Arrow, spectral arrow or trident fired from a position.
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

/// A thrown item shot from a point along a direction with a power and spread.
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

/// The item a thrown entity carries.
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

/// Sets one of a stack as the item a thrown entity carries and shows.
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

/// What the world border leaves of the speed of arrows and bobbers.
pub(crate) const BORDER_BOUNCE: Vec3 = Vec3 {
    x: 0.2,
    y: 0.2,
    z: 0.2,
};

pub(crate) enum Hit {
    Block(Stop),
    Entity(Vec3, NearEntity),
}

impl<P> Entity<P> {
    /// Projectile data.
    pub fn thing(&self) -> Option<&Thing> {
        match &self.body {
            Body::Thing(t) => Some(t),
            _ => None,
        }
    }

    /// Mutable projectile data.
    pub fn thing_mut(&mut self) -> Option<&mut Thing> {
        match &mut self.body {
            Body::Thing(t) => Some(t),
            _ => None,
        }
    }

    fn t(&mut self) -> &mut Thing {
        self.thing_mut().expect("thing entity")
    }

    pub(crate) fn sound_at(&mut self, name: &str, volume: f32, pitch: f32, fx: &mut Vec<Effect>) {
        let seed = self.rng.next_long();
        if let Some(packet) = sound_packet(name, NEUTRAL, self.pos, volume, pitch, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    /// How far around entities a projectile hits. It grows over the first ticks.
    pub(crate) fn hit_margin(&self) -> f64 {
        let age = self.thing().map_or(0, |t| t.age);
        f64::from(((age - 2) as f32 / 20.0).clamp(0.0, 0.3))
    }

    // Closest hit along this tick's movement.
    pub(crate) fn find_hit(&mut self, level: &impl Level, to: Vec3, grace: bool) -> Option<Hit> {
        let margin = self.hit_margin();
        let from = self.pos;
        if let Some(n) = self.thing_mut().and_then(|t| t.api.forced_hit.take()) {
            return Some(Hit::Entity(from, n));
        }
        let stop = self.flight_stop(level, from, to);
        let end = stop.map_or(to, |s| s.at);
        let mut near = Vec::new();
        let area = Aabb::new(
            Vec3::new(from.x.min(to.x), from.y.min(to.y), from.z.min(to.z)),
            Vec3::new(from.x.max(to.x), from.y.max(to.y), from.z.max(to.z)),
        )
        .inflate(1.0, 1.0, 1.0);
        // A trident that dealt its hit finds no more entities.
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
            level.parts_near(&area, &mut near);
        }
        let owner = self.thing().and_then(|t| t.owner);
        // A player arrow passes through players its owner may not harm.
        let player_arrow = self
            .thing()
            .is_some_and(|t| t.owner_is_player && matches!(t.kind, ThingKind::Arrow { .. }));
        let bobber = self.bobber_data().is_some();
        let mut best: Option<(f64, NearEntity)> = None;
        for n in near {
            if n.id == self.id || !n.alive {
                continue;
            }
            if self.thing().is_some_and(|t| t.api.struck.contains(&n.id)) {
                continue;
            }
            // Neither the shooter nor its mount is hit at first.
            if crate::fireball::skips(level, owner.filter(|_| grace), &n)
                || crate::fireball::flies_through(level, self.kind.name, &n)
            {
                continue;
            }
            if player_arrow
                && n.is_player
                && let Some(o) = owner
                && !level.can_harm_player(o, n.id)
            {
                continue;
            }
            let item = bobber && crate::bobber::is_item(n.kind);
            if !item && !crate::fireball::hittable(n.kind) || (n.is_player && !n.attackable) {
                continue;
            }
            let b = n.bbox().inflate(margin, margin, margin);
            // A projectile that starts inside a box flies on out of it.
            if let Some(t) = clip_entering(from, end, &b)
                && best.as_ref().is_none_or(|(bt, _)| t < *bt)
            {
                best = Some((t, n));
            }
        }
        match best {
            Some((t, n)) => Some(Hit::Entity(from + (end - from) * t, n)),
            None => stop.map(Hit::Block),
        }
    }

    /// One tick of a projectile or primed tnt.
    pub fn tick_thing(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.start_way();
        self.age += 1;
        self.t().age += 1;
        self.tick_burn(level, fx);
        if self.removed {
            return;
        }
        self.resolve_thing_owner(level);
        self.shot_event(fx);
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(Gone::OutOfWorld, fx);
            return;
        }
        self.tick_body(level, fx);
        if !self.removed {
            self.splash_events(fx);
        }
    }

    fn tick_body(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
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
        self.apply_gravity();
        let (_, landed) = self.move_self(level, self.vel, 0.0, false);
        let landed = self.count_landing(landed, level.tick());
        self.landing_events(level, landed, fx);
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
            // A cancelled prime event still uses up the tnt.
            let incendiary = self.thing().and_then(|t| t.api.incendiary) == Some(true);
            let Some((power, fire)) = crate::life_events::prime_entity(self, power, incendiary)
            else {
                self.remove(Gone::Explode, fx);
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
                block: None,
            }));
            self.remove(Gone::Explode, fx);
        } else {
            self.base_fluids(level);
            self.needs_sync = self.needs_sync || self.vel.length_sqr() > 0.0001;
        }
    }

    /// Gravity and then drag before a thrown item moves.
    pub(crate) fn thrown_inertia(&mut self, gravity: f64) {
        if !self.no_gravity {
            self.vel.y -= gravity;
        }
        let drag = if self.in_water { 0.8f32 } else { 0.99f32 };
        self.vel = self.vel * f64::from(drag);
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
                    self.remove(Gone::Despawn, fx);
                } else if let ThingKind::Arrow { life: l, .. } = &mut self.t().kind {
                    *l = life;
                }
            }
            return;
        }
        self.arrow_flight(level, fx);
        if !self.removed {
            self.base_fluids(level);
        }
    }

    // One move of a flying arrow with what it hits on the way.
    fn arrow_flight(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let to = self.pos + self.vel;
        let grace = self.thing().is_some_and(|t| !t.left_owner());
        let hit = match self.no_physics() {
            true => None,
            false => self.find_hit(level, to, grace),
        };
        match hit {
            Some(Hit::Entity(hit_pos, n)) => {
                self.pos = hit_pos;
                // A cancelled hit leaves the arrow at the spot and flying.
                if crate::projectile_hooks::hit(self, Some(n.id), || None) {
                    self.arrow_inertia();
                    return;
                }
                self.game_event_at(GameEvent::ProjectileLand, hit_pos.to_array(), None, fx);
                if self.redirect_hit(&n, fx) {
                    // A projectile takes no damage.
                    self.arrow_bounce(fx);
                    if !self.removed {
                        self.arrow_inertia();
                    }
                    return;
                }
                self.arrow_hits_entity(n, fx);
                return;
            }
            Some(Hit::Block(stop)) => {
                let from = self.pos;
                let delta = to - from;
                if crate::projectile_hooks::hit(self, None, || stop.block(level, from, to)) {
                    self.pos = stop.at;
                    self.arrow_inertia();
                    return;
                }
                if stop.border.is_some() {
                    self.pos = stop.at;
                    self.reverse(BORDER_BOUNCE);
                    self.arrow_inertia();
                    return;
                }
                self.strike_block(level, &stop, delta, fx);
                self.pos = stop.at - delta.normalize() * 0.05;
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

    // Water and rain put out a burning arrow for good.
    fn douse_arrow(&mut self, level: &impl Level) {
        if !self.projectile_burning() {
            return;
        }
        if self.wet(level) {
            self.set_burn(0);
        }
    }

    // Drag and gravity after an arrow moved.
    pub(crate) fn arrow_inertia(&mut self) {
        // A trident glides through water.
        let trident = self.kind.name == "minecraft:trident";
        let drag = if self.in_water && !trident {
            0.6f32
        } else {
            0.99f32
        };
        self.vel = self.vel * f64::from(drag);
        if !self.no_gravity {
            self.vel.y -= 0.05;
        }
    }

    // An arrow whose hit hurt nothing turns back slowly and drops near a stop.
    pub(crate) fn arrow_bounce(&mut self, fx: &mut Vec<Effect>) {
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
            self.drop_by(drop, fx);
        }
        self.remove(Gone::Hit, fx);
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
            // No owner nearby.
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
            // Hold here for the player to pick up.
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

    pub(crate) fn arrow_hit_sound(&self) -> String {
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

    // Sends a projectile back with a turn.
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

    // A breeze turns projectiles back.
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
        // Primed tnt and falling blocks take no harm.
        if entities::by_id(n.kind)
            .is_some_and(|k| matches!(k.name, "minecraft:tnt" | "minecraft:falling_block"))
        {
            self.arrow_bounce(fx);
            if !self.removed {
                self.arrow_inertia();
            }
            return;
        }
        self.strikes(&n, fx);
    }

    fn tick_thrown(&mut self, level: &impl Level, what: Throwable, fx: &mut Vec<Effect>) {
        self.thrown_inertia(self.gravity_of());
        let to = self.pos + self.vel;
        let grace = self.thing().is_some_and(|t| !t.left_owner());
        let from = self.pos;
        let hit = self.find_hit(level, to, grace);
        let cancelled = match &hit {
            Some(Hit::Entity(_, n)) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            Some(Hit::Block(stop)) => {
                crate::projectile_hooks::hit(self, None, || stop.block(level, from, to))
            }
            None => false,
        };
        if cancelled && let Some(Hit::Entity(at, _) | Hit::Block(Stop { at, .. })) = hit {
            // A cancelled hit stops the move at the spot and the item flies on.
            self.pos = at;
            self.base_fluids(level);
            return;
        }
        match hit {
            Some(Hit::Entity(at, n)) => {
                self.pos = at;
                if self.deflected_by(&n, fx) {
                    return;
                }
                self.redirect_hit(&n, fx);
                self.game_event_at(GameEvent::ProjectileLand, self.pos.to_array(), None, fx);
                self.thrown_hit(what, Some(n), None, fx);
            }
            Some(Hit::Block(stop)) => {
                self.strike_block(level, &stop, to - from, fx);
                self.pos = stop.at;
                let block = stop.block(level, from, to);
                self.thrown_hit(what, None, block, fx);
            }
            None => {
                self.pos = to;
                self.point_along_velocity();
                self.base_fluids(level);
            }
        }
    }

    fn gravity_of(&self) -> f64 {
        self.thing().map_or(0.0, Thing::gravity)
    }

    fn thrown_hit(
        &mut self,
        what: Throwable,
        entity: Option<NearEntity>,
        block: Option<([i32; 3], i32)>,
        fx: &mut Vec<Effect>,
    ) {
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        // Eggs and pearls only annoy whom they hit.
        if matches!(what, Throwable::Egg | Throwable::EnderPearl)
            && let Some(n) = entity
        {
            let src = DamageSource::projectile("minecraft:thrown", owner, by_player, self.pos)
                .dealt_by(self.id)
                .flying(self.vel);
            fx.push(Effect::Hurt {
                target: n.id,
                src,
                amount: 0.0,
            });
        }
        match what {
            Throwable::Snowball | Throwable::IceBall => {
                if let Some(n) = entity {
                    let mut src =
                        DamageSource::projectile("minecraft:thrown", owner, by_player, self.pos)
                            .dealt_by(self.id)
                            .flying(self.vel);
                    src.note.pushes = what == Throwable::Snowball;
                    let amount = ball_damage(what, &n, self.vel);
                    // A hurting ball runs the enchantments of its own item.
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
                // Item particles on every client.
                self.broadcast_event(3, fx);
                if what == Throwable::IceBall && !self.is_silent() {
                    let pitch = 0.4 / (self.rng.next_float() * 0.4 + 0.8);
                    self.sound_at("minecraft:entity.ice_ball.break", 0.5, pitch, fx);
                }
            }
            Throwable::Egg => {
                self.egg_breaks(owner.filter(|_| by_player), fx);
            }
            Throwable::EnderPearl => {
                if let Some(owner) = owner {
                    fx.push(Effect::Game(GameOp::PearlLanded {
                        pearl: self.id,
                        owner,
                        to: self.old_pos,
                    }));
                }
            }
            Throwable::ExperienceBottle => {
                let amount = 3 + self.rng.next_int(5) + self.rng.next_int(5);
                let victim = entity.map(|n| n.id);
                let (amount, splash) = crate::mob_hooks::exp_bottle(self, victim, block, amount);
                let cell = crate::gameevent::containing(self.pos.to_array());
                let mut show = |event, data| {
                    fx.push(Effect::Game(GameOp::LevelEvent {
                        event,
                        pos: cell,
                        data,
                    }));
                };
                if splash {
                    show(POTION_SPLASH, EXPERIENCE_COLOR);
                }
                if !self.is_silent() {
                    show(GLASS_BREAKS, 0);
                }
                // The orbs fly away from what the bottle hit.
                let way = match block {
                    Some((_, face)) => crate::projectile_hooks::face_normal(face),
                    None => self.vel * -1.0,
                };
                let award = crate::Award {
                    way,
                    ..crate::Award::new(self.pos, amount, crate::OrbReason::ExpBottle)
                        .by(owner, Some(self.uuid))
                };
                fx.push(Effect::Game(GameOp::Award(award)));
            }
        }
        self.remove(Gone::Hit, fx);
    }
}

impl<P> Entity<P> {
    // One egg in eight hatches and one of those in thirty two hatches four.
    fn egg_breaks(&mut self, thrower: Option<i32>, fx: &mut Vec<Effect>) {
        let hatching = self.rng.next_int(8) == 0;
        let count = match hatching {
            true if self.rng.next_int(32) == 0 => 4,
            true => 1,
            false => 0,
        };
        let hatch = Hatch {
            hatching,
            count,
            kind: "minecraft:chicken".into(),
        };
        let hatch = crate::mob_hooks::egg_hatch(self, thrower, hatch);
        let Some(kind) = entities::by_name(&hatch.kind).filter(|_| hatch.hatching) else {
            return;
        };
        let variant = self.egg_variant();
        for _ in 0..hatch.count {
            let Some(mut c) = crate::mob::new_mob(0, kind, self.pos, crate::entity::entity_rng())
            else {
                return;
            };
            c.apply_age(-24000);
            c.yaw = self.yaw;
            c.birth.reason = SpawnReason::Egg;
            if kind.name == "minecraft:chicken"
                && let Some(v) = variant
            {
                c.meta
                    .set(chicken::DATA_VARIANT_ID.index, MetaValue::ChickenVariant(v));
            }
            fx.push(Effect::Spawn(Box::new(c)));
        }
    }

    // The chicken variant the thrown egg item names.
    fn egg_variant(&self) -> Option<i32> {
        let item = thrown_item(self, Throwable::Egg);
        let tag = crate::item_nbt::item_to_nbt(&item);
        let own = tag
            .get("components")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("minecraft:chicken/variant"))
            .and_then(Tag::as_str);
        let name = match own {
            Some(name) => name,
            None => crate::item_info::default_component(&item, "chicken/variant")?.as_str()?,
        };
        let known = magnetite_data::network::registry("minecraft:chicken_variant")?;
        known.id_of(name).map(|id| id as i32)
    }
}

/// Level event of a breaking potion.
const POTION_SPLASH: i32 = 2002;
/// Color of a breaking bottle of experience.
const EXPERIENCE_COLOR: i32 = -13083194;
/// Level event of the sound of a breaking bottle.
const GLASS_BREAKS: i32 = 1053;

/// Damage of a ball projectile.
pub fn ball_damage(what: Throwable, hit: &NearEntity, vel: Vec3) -> f32 {
    match what {
        Throwable::IceBall => {
            // The speed times the base damage.
            let pow = vel.length() as f32;
            (pow * 1.3).clamp(0.0, 2.147_483_6e9).ceil()
        }
        _ if entities::by_id(hit.kind).is_some_and(|k| k.name == "minecraft:blaze") => 3.0,
        _ => 0.0,
    }
}

impl<P> Entity<P> {
    // The first tick of a projectile tells listeners it was shot.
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

    /// A block reacts to the projectile that hit it.
    pub(crate) fn strike_block(
        &self,
        level: &impl Level,
        stop: &Stop,
        dir: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        self.jolt_block(stop, dir, fx);
        self.land_on(level, stop, dir, fx);
    }

    // Lets a block feel the hit. The air at the world border feels nothing.
    pub(crate) fn jolt_block(&self, stop: &Stop, dir: Vec3, fx: &mut Vec<Effect>) {
        if stop.border.is_some() {
            return;
        }
        fx.push(Effect::BlockHit {
            hit: stop.at,
            dir: dir.normalize(),
            speed: dir.length(),
            kind: self.kind.name,
            owner: self.owner_info().0,
            projectile: self.id,
        });
    }

    // The landing on a block or at the world border.
    pub(crate) fn land_on(&self, level: &impl Level, stop: &Stop, dir: Vec3, fx: &mut Vec<Effect>) {
        let Some((cell, _)) = stop.border else {
            self.land_event(level, stop.at, dir, fx);
            return;
        };
        let state = level.block(cell[0], cell[1], cell[2]);
        let at = crate::gameevent::center(cell);
        self.game_event_at(GameEvent::ProjectileLand, at, Some(state), fx);
    }

    // A projectile hit a block.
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

// Life a lightning bolt starts with.
const BOLT_LIFE: i32 = 2;

// Entities a lightning bolt does nothing to.
const UNSTRUCK: [&str; 5] = [
    "minecraft:armor_stand",
    "minecraft:glow_item_frame",
    "minecraft:item_frame",
    "minecraft:leash_knot",
    "minecraft:painting",
];

/// Fixture.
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
    let flashes = e.rng.next_int(3) + 1;
    let mut e = finish(e, None, false, kind);
    if let Some(t) = e
        .thing_mut()
        .filter(|t| matches!(t.kind, ThingKind::Lightning))
    {
        (t.api.flashes, t.api.life) = (flashes, BOLT_LIFE);
    }
    Some(e)
}

impl<P> Entity<P> {
    fn tick_lightning(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let visual = self.lightning_visual_only();
        let Some((mut life, mut flashes)) = self.thing().map(|t| (t.api.life, t.api.flashes))
        else {
            return;
        };
        let fire = |first: bool, fx: &mut Vec<Effect>| {
            if !visual {
                fx.push(Effect::Game(GameOp::LightningFire {
                    bolt: self.id,
                    pos: self.pos,
                    first,
                }));
            }
        };
        if life == BOLT_LIFE {
            fire(true, fx);
        }
        life -= 1;
        let mut ends = false;
        if life < 0 {
            if flashes == 0 {
                ends = true;
            } else if life < -self.rng.next_int(10) {
                flashes -= 1;
                life = 1;
                fire(false, fx);
            }
        }
        if life == BOLT_LIFE - 1 && self.age <= 1 {
            self.sound_at("minecraft:entity.lightning_bolt.thunder", 10000.0, 0.8, fx);
            self.sound_at("minecraft:entity.lightning_bolt.impact", 2.0, 0.5, fx);
            self.game_event(GameEvent::LightningStrike, fx);
        }
        if let Some(t) = self.thing_mut() {
            (t.api.life, t.api.flashes) = (life, flashes);
        }
        // A visual only bolt hits nothing.
        if life >= 0 && !visual {
            // The vanilla strike box.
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
                let name = crate::entity::kind_name(n.kind);
                if UNSTRUCK.contains(&name) {
                    continue;
                }
                // Pigs, villagers, mooshrooms and creepers react in their own way.
                let mut reaction = Vec::new();
                if self.lightning_reacts(n, level, &mut reaction) {
                    fx.append(&mut reaction);
                    continue;
                }
                fx.push(Effect::Singe { target: n.id });
                let src =
                    DamageSource::projectile("minecraft:lightning_bolt", None, false, self.pos)
                        .shown_as(self.id);
                fx.push(Effect::Hurt {
                    target: n.id,
                    src,
                    amount: if name == "minecraft:turtle" {
                        f32::MAX
                    } else {
                        5.0
                    },
                });
                fx.append(&mut reaction);
            }
        }
        if ends {
            fx.push(Effect::Game(GameOp::LightningEnd {
                bolt: self.id,
                pos: self.pos,
            }));
            self.remove(Gone::Despawn, fx);
        }
    }

    /// Damage to a fixture or crystal.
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
                // An explosion only breaks a crystal.
                self.remove(Gone::Death, fx);
                self.crystal_gone(src, fx);
                true
            }
            Some(ThingKind::Crystal) => {
                // A cancelled prime event keeps the crystal whole.
                let Some((power, fire)) = crate::life_events::prime_entity(self, 6.0, false) else {
                    return false;
                };
                fx.push(Effect::Explode(Explosion {
                    pos: self.pos,
                    power,
                    fire,
                    breaks_blocks: true,
                    source: src.attacker,
                    direct: Some(self.id),
                    by_player: src.by_player,
                    damage_kind: DamageSource::kind_of("minecraft:explosion"),
                    interaction: crate::entity::ExplosionInteraction::Block,
                    block: None,
                }));
                self.remove(Gone::Explode, fx);
                self.crystal_gone(src, fx);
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
                self.remove(Gone::Death, fx);
                true
            }
            _ => false,
        }
    }

    // Tells the dragon fight about a broken crystal.
    fn crystal_gone(&self, src: &DamageSource, fx: &mut Vec<Effect>) {
        fx.push(Effect::Game(GameOp::CrystalBroke {
            id: self.id,
            uuid: self.uuid,
            pos: self.pos,
            src: *src,
        }));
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
    // An arrow without saved pickup rules stays where it lands.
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
#[path = "thing_event_tests.rs"]
mod event_tests;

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
            size: crate::Size::of_id(cow.id),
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
            if fx.iter().any(|f| matches!(f, Effect::Strike(_))) {
                break;
            }
        }
        assert!(!a.removed, "the target decides first");
        let hurt = fx.iter().find_map(|f| match f {
            Effect::Strike(s) => Some((s.target, s.speed * s.base)),
            _ => None,
        });
        let (target, amount) = hurt.expect("a hit");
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
            size: crate::Size::of_id(cow.id),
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
        assert!(!fx.iter().any(|f| matches!(f, Effect::Strike(_))));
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
