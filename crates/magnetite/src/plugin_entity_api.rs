// The Bukkit and Paper entity API of non player entities.

use crate::blocks::ChunkAccess;
use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use crate::host_ops::Pending;
use crate::kept::Held;
use crate::plugin_player::{act, bit, rec};
use crate::view::View;
use magnetite_command::state::WaypointLook;
use magnetite_data::entities::EntityTypeInfo;
use magnetite_data::entity_data::{entity, living_entity, mob};
use magnetite_entity::entity_hooks::Push;
use magnetite_entity::mob::PluginPath;
use magnetite_entity::own::method;
use magnetite_entity::{DamageSource, Effect, GameOp, Vec3};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_lattice::ChunkMap;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;
use magnetite_world::ChunkPos;

/// Fields of the entity record past the shared player fields.
pub(crate) mod field {
    pub const HEAD_YAW: i32 = 44;
    /// Six doubles.
    pub const BOX: i32 = 45;
    pub const EYE: i32 = 51;
    pub const FORWARD: i32 = 52;
    pub const SIDEWAYS: i32 = 53;
    pub const NO_ACTION: i32 = 54;
    pub const LOOT_SEED: i32 = 55;
    pub const PEACEFUL: i32 = 56;
    pub const MOB_FLAGS: i32 = 57;
    pub const PATH_LEFT: i32 = 58;
    pub const FRICTION: i32 = 59;
    pub const LEN: usize = 60;
}

/// Bits of the mob flags field.
pub(crate) mod mob_bit {
    pub const AWARE: i64 = 1;
    pub const LEFT_HANDED: i64 = 1 << 1;
    pub const AGGRESSIVE: i64 = 1 << 2;
    pub const PERSISTENCE_REQUIRED: i64 = 1 << 3;
    pub const PERSIST: i64 = 1 << 4;
    pub const NO_PHYSICS: i64 = 1 << 5;
    pub const JUMPING: i64 = 1 << 6;
    pub const FIXED_POSE: i64 = 1 << 8;
    pub const USING_ITEM: i64 = 1 << 9;
    pub const OFFHAND_USE: i64 = 1 << 10;
    pub const LIVING: i64 = 1 << 11;
    pub const MOB: i64 = 1 << 12;
    pub const NO_AI: i64 = 1 << 13;
}

/// Actions past the shared player actions.
pub(crate) mod action {
    pub const ROTATE: i32 = 23;
    pub const LOOK_AT: i32 = 24;
    pub const PATH_STOP: i32 = 26;
    pub const PATH_FOLLOW: i32 = 27;
    pub const PDC: i32 = 28;
    pub const LOOT_TABLE: i32 = 29;
    pub const DROP_CHANCE: i32 = 30;
    pub const LEASH: i32 = 31;
    pub const WAYPOINT: i32 = 32;
    pub const PATH_RULE: i32 = 33;
    pub const OWN_CLASS: i32 = 34;
    pub const STEER: i32 = 35;
    pub const JUMP: i32 = 36;
    pub const SHOOT: i32 = 37;
}

/// Queries of the entity query op.
pub(crate) mod query {
    pub const TRACKERS: i32 = 0;
    pub const PDC: i32 = 1;
    pub const FACTS: i32 = 2;
    pub const PATH: i32 = 3;
    pub const FIND_PATH: i32 = 4;
    pub const INVULNERABLE_TO: i32 = 5;
    pub const DROP_CHANCES: i32 = 6;
    pub const WAYPOINT: i32 = 7;
    pub const DAYLIGHT: i32 = 8;
    pub const DEPARTURE: i32 = 9;
    pub const PATH_RULES: i32 = 10;
    pub const AS_PARENT: i32 = 11;
    pub const HURT_BY: i32 = 12;
}

/// The host op numbers.
pub(crate) const READ: i32 = 121;
pub(crate) const WRITE: i32 = 122;
pub(crate) const ACT: i32 = 123;
pub(crate) const QUERY: i32 = 124;

/// Saved key of the Bukkit persistent data of an entity.
const BUKKIT_VALUES: &str = "BukkitValues";
/// Saved key of the Paper despawn in peaceful override.
const PEACEFUL_KEY: &str = magnetite_entity::mob::PEACEFUL_OVERRIDE;

/// Writes and actions waiting for the main window or the next plugin sync.
#[derive(Default)]
pub(crate) struct ApiOps {
    queued: Vec<(i32, Op)>,
}

impl ApiOps {
    /// True when changes wait for the main window.
    pub(crate) fn waits(&self, held: &Held) -> bool {
        self.queued.iter().any(|(id, op)| !op.stopped(*id, held))
    }

    /// Drops the changes of an entity.
    pub(crate) fn forget(&mut self, id: i32) {
        self.queued.retain(|(of, _)| *of != id);
    }
}

enum Op {
    Field(i32, i64),
    Act(i32, Vec<i64>, Vec<u8>),
}

impl Op {
    // True while the op has to wait. Nobody rides with an entity that is in no world.
    fn stopped(&self, id: i32, held: &Held) -> bool {
        match self {
            Self::Act(act::MOUNT | act::DISMOUNT, args, _) => {
                held.stops(id, false) || held.stops(arg(args, 0) as i32, false)
            }
            _ => held.stops(id, true),
        }
    }

    // Another entity the op works on.
    fn other(&self) -> Option<i32> {
        match self {
            Self::Act(act::ATTACK | action::LEASH | action::SHOOT, args, _) => {
                Some(arg(args, 0) as i32)
            }
            _ => None,
        }
    }
}

fn dbits(v: f64) -> i64 {
    v.to_bits() as i64
}

fn dval(v: i64) -> f64 {
    f64::from_bits(v as u64)
}

fn meta_byte(e: &GameEntity, index: u8) -> i8 {
    match e.meta.get(index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

fn meta_int(e: &GameEntity, index: u8, default: i32) -> i32 {
    match e.meta.get(index) {
        Some(MetaValue::Int(v)) => *v,
        _ => default,
    }
}

fn set_meta_bit(e: &mut GameEntity, index: u8, bit: i8, on: bool) {
    let cur = meta_byte(e, index);
    let next = if on { cur | bit } else { cur & !bit };
    e.meta.set(index, MetaValue::Byte(next));
}

fn dimensions(e: &GameEntity) -> ([f64; 6], f64) {
    let b = e.bbox();
    (
        [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z],
        e.eye_height(),
    )
}

// The chance of this tick that the sun burns a mob where it stands.
fn in_daylight(g: &Game, e: &GameEntity) -> bool {
    let Some(chunks) = g.chunk_map_of(e.dim) else {
        return false;
    };
    let level = Outside {
        game: g,
        chunks,
        dim: e.dim,
    };
    e.is_alive() && e.sun_burns(&level, &mut magnetite_entity::entity_rng())
}

// The blocks and the sky of a loaded world.
struct Outside<'a> {
    game: &'a Game,
    chunks: &'a ChunkMap,
    dim: u8,
}

impl Outside<'_> {
    // Sky light and block light.
    fn light(&self, p: [i32; 3]) -> Option<(i32, i32)> {
        let c = self.chunks.chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
        let (x, z) = ((p[0] & 15) as usize, (p[2] & 15) as usize);
        let light = [c.light.sky_at(x, p[1], z), c.light.block_at(x, p[1], z)];
        Some((i32::from(light[0]), i32::from(light[1])))
    }
}

impl magnetite_entity::BlockView for Outside<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let c = self.chunks.chunk(ChunkPos::new(x >> 4, z >> 4));
        c.map_or(0, |c| c.block((x & 15) as usize, y, (z & 15) as usize))
    }
}

impl magnetite_entity::Level for Outside<'_> {
    fn tick(&self) -> u64 {
        self.game.tick
    }

    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<magnetite_entity::NearPlayer> {
        None
    }

    fn player(&self, _id: i32) -> Option<magnetite_entity::NearPlayer> {
        None
    }

    fn sees_sky(&self, x: i32, y: i32, z: i32) -> bool {
        self.light([x, y, z]).is_some_and(|(sky, _)| sky == 15)
    }

    fn brightness(&self, x: i32, y: i32, z: i32) -> f32 {
        let Some((sky, block)) = self.light([x, y, z]) else {
            return 0.0;
        };
        let w = self.game.world.sky_of(crate::dimension::name(self.dim)).1;
        let storm = if crate::dimension::has_weather(self.dim) {
            [w.rain_level, w.thunder_level]
        } else {
            [0.0; 2]
        };
        let day = self.game.day_time_of(self.dim);
        let dark = crate::environment::sky_darken(self.dim, day, storm[0], storm[1]);
        crate::entities::brightness_of(self.dim, (sky - dark).max(block))
    }

    fn rain_at(&self, x: i32, y: i32, z: i32) -> bool {
        let raining = self.game.storms_in(self.dim)[0];
        let d = self.game.worlds.get(self.dim);
        let sea = d.map_or(63, |d| crate::worlds::sea_level(&d.generator));
        crate::blocks::rain_falls(self.chunks, raining, [x, y, z], sea)
    }

    fn weather_at(&self, x: i32, y: i32, z: i32) -> bool {
        let raining = self.game.storms_in(self.dim)[0];
        crate::blocks::precipitation_falls(self.chunks, raining, [x, y, z])
    }

    fn monsters_burn(&self, pos: Vec3) -> bool {
        let biome = |p: [i32; 3]| {
            let c = self.chunks.chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
            crate::spawning::original::chunk_biome(c, p)
        };
        let Some(attr) = crate::entities::burn_attribute() else {
            return self.game.bright_outside(self.dim);
        };
        let at = self.game.moment_in(self.dim);
        crate::environment::flag_at(self.dim, attr, pos.to_array(), at, &biome)
    }
}

/// True for a thing that moves without the shared gravity.
pub(crate) fn floats(e: &GameEntity) -> bool {
    let asked = e.meta.get(entity::DATA_NO_GRAVITY.index);
    e.no_gravity && e.thing().is_some() && !matches!(asked, Some(MetaValue::Boolean(true)))
}

/// True when an entity was told not to fall.
pub(crate) fn shows_no_gravity(e: &GameEntity) -> bool {
    e.no_gravity && !floats(e)
}

// Builds the record from the live entity.
fn record_of(g: &Game, e: &GameEntity) -> [i64; field::LEN] {
    let mut r = [0i64; field::LEN];
    let set = |r: &mut [i64; field::LEN], f: i32, v: i64| r[f as usize] = v;
    let m = e.mob();
    let pl = e.plugin_state();
    set(
        &mut r,
        rec::FIRE,
        i64::from(m.map_or(0, |m| m.x.fire_ticks)),
    );
    set(
        &mut r,
        rec::FREEZE,
        i64::from(meta_int(e, entity::DATA_TICKS_FROZEN.index, 0)),
    );
    set(&mut r, rec::AIR, i64::from(e.air_supply()));
    set(&mut r, rec::MAX_AIR, i64::from(e.max_air_supply()));
    set(&mut r, rec::NO_DAMAGE, i64::from(e.no_damage_ticks()));
    set(
        &mut r,
        rec::MAX_NO_DAMAGE,
        i64::from(e.max_no_damage_ticks()),
    );
    set(
        &mut r,
        rec::LAST_DAMAGE,
        dbits(f64::from(e.last_hurt_amount())),
    );
    set(&mut r, rec::ABSORPTION, dbits(f64::from(e.absorption())));
    let shared = meta_byte(e, entity::DATA_SHARED_FLAGS_ID.index);
    let living = meta_byte(e, living_entity::DATA_LIVING_ENTITY_FLAGS.index);
    let invulnerable = match m {
        Some(m) => m.invulnerable,
        None => matches!(e.kept("Invulnerable"), Some(Tag::Byte(1))),
    };
    let mut flags = 0;
    for (on, b) in [
        (invulnerable, bit::INVULNERABLE),
        (shared & 64 != 0, bit::GLOWING),
        (shared & 32 != 0, bit::INVISIBLE),
        (
            matches!(
                e.meta.get(entity::DATA_SILENT.index),
                Some(MetaValue::Boolean(true))
            ),
            bit::SILENT,
        ),
        (shows_no_gravity(e), bit::NO_GRAVITY),
        (shared & (1 << 7) != 0, bit::GLIDING),
        (shared & (1 << 4) != 0, bit::SWIMMING),
        (living & 4 != 0, bit::RIPTIDE),
        (e.in_lava, bit::IN_LAVA),
        (shared & 1 != 0, bit::ON_FIRE),
        (m.is_some_and(|m| m.x.equip.pickup), bit::CAN_PICKUP),
        (pl.is_none_or(|p| p.collidable), bit::COLLIDABLE),
        (!e.is_alive(), bit::DEAD),
        (
            matches!(
                e.meta.get(entity::DATA_CUSTOM_NAME_VISIBLE.index),
                Some(MetaValue::Boolean(true))
            ),
            bit::NAME_VISIBLE,
        ),
        (pl.is_some_and(|p| p.freeze_locked), bit::FREEZE_LOCKED),
        (e.in_water, bit::IN_WATER),
        (shared & 64 != 0, bit::SHOWS_GLOWING),
        (shared & 32 != 0, bit::SHOWS_INVISIBLE),
        (shared & 2 != 0, bit::SNEAKING),
        (shared & 8 != 0, bit::SPRINTING),
    ] {
        if on {
            flags |= b;
        }
    }
    flags |= crate::plugin_player::environment(g, e);
    set(&mut r, rec::FLAGS, flags);
    set(
        &mut r,
        rec::VISUAL_FIRE,
        i64::from(pl.map_or(-1, |p| p.visual_fire)),
    );
    set(&mut r, rec::TICKS_LIVED, i64::from(e.lived()));
    set(
        &mut r,
        rec::PORTAL_COOLDOWN,
        i64::from(g.portal_cooldown(e.id)),
    );
    set(
        &mut r,
        rec::ARROWS,
        i64::from(meta_int(e, living_entity::DATA_ARROW_COUNT_ID.index, 0)),
    );
    set(
        &mut r,
        rec::STINGERS,
        i64::from(meta_int(e, living_entity::DATA_STINGER_COUNT_ID.index, 0)),
    );
    set(
        &mut r,
        rec::ARROW_TIMER,
        i64::from(pl.map_or(0, |p| p.arrow_timer)),
    );
    set(
        &mut r,
        rec::STINGER_TIMER,
        i64::from(pl.map_or(0, |p| p.stinger_timer)),
    );
    set(&mut r, rec::KILLER, i64::from(e.killer().unwrap_or(-1)));
    set(&mut r, rec::BODY_YAW, dbits(f64::from(e.body_yaw)));
    set(&mut r, rec::USE_HAND, -1);
    let pose = match e.meta.get(entity::DATA_POSE.index) {
        Some(MetaValue::Pose(v)) => *v,
        _ => 0,
    };
    set(&mut r, rec::POSE, i64::from(pose));
    set(&mut r, rec::FALL_DISTANCE, dbits(e.fall_distance));
    set(&mut r, rec::VEHICLE, i64::from(e.vehicle.unwrap_or(-1)));
    set(&mut r, field::HEAD_YAW, dbits(f64::from(e.head_yaw)));
    let (bx, eye) = dimensions(e);
    for (i, v) in bx.iter().enumerate() {
        r[field::BOX as usize + i] = dbits(*v);
    }
    set(&mut r, field::EYE, dbits(eye));
    let (forward, side) = e.mob_movement();
    set(&mut r, field::FORWARD, dbits(f64::from(forward)));
    set(&mut r, field::SIDEWAYS, dbits(f64::from(side)));
    set(&mut r, field::NO_ACTION, i64::from(e.no_action_ticks()));
    set(&mut r, field::LOOT_SEED, e.death_loot_seed());
    set(
        &mut r,
        field::PEACEFUL,
        e.kept(PEACEFUL_KEY).and_then(Tag::as_i64).unwrap_or(-1),
    );
    let mob_flags = meta_byte(e, mob::DATA_MOB_FLAGS_ID.index);
    let mut mf = 0;
    for (on, b) in [
        (e.plugin_aware(), mob_bit::AWARE),
        (mob_flags & 2 != 0, mob_bit::LEFT_HANDED),
        (m.is_some_and(|m| m.x.aggressive), mob_bit::AGGRESSIVE),
        (
            m.is_some_and(|m| m.x.persistent),
            mob_bit::PERSISTENCE_REQUIRED,
        ),
        (e.persists(), mob_bit::PERSIST),
        (e.no_physics(), mob_bit::NO_PHYSICS),
        (e.mob_jumping(), mob_bit::JUMPING),
        (pl.is_some_and(|p| p.fixed_pose), mob_bit::FIXED_POSE),
        (living & 1 != 0, mob_bit::USING_ITEM),
        (living & 2 != 0, mob_bit::OFFHAND_USE),
        (e.kind.is_living(), mob_bit::LIVING),
        (m.is_some(), mob_bit::MOB),
        (m.is_some_and(|m| m.x.no_ai), mob_bit::NO_AI),
    ] {
        if on {
            mf |= b;
        }
    }
    set(&mut r, field::MOB_FLAGS, mf);
    set(&mut r, field::PATH_LEFT, e.plugin_path_left() as i64);
    let friction = i64::from(pl.map_or(-1, |p| p.friction));
    set(&mut r, field::FRICTION, friction);
    r
}

// Shows a queued field write on a record.
fn overlay(r: &mut [i64; field::LEN], f: i32, v: i64) {
    if f == rec::FLAGS || f == field::MOB_FLAGS {
        let (b, on) = (v >> 1, v & 1 != 0);
        let flags = &mut r[f as usize];
        *flags = if on { *flags | b } else { *flags & !b };
        return;
    }
    if let Some(slot) = usize::try_from(f).ok().filter(|&i| i < field::LEN) {
        r[slot] = v;
    }
}

// Sets one shared flag bit of the record flags.
fn apply_flag(e: &mut GameEntity, b: i64, on: bool) {
    match b {
        bit::SNEAKING => e.set_shared_flag(1, on),
        bit::SPRINTING => e.set_shared_flag(3, on),
        bit::SWIMMING => e.set_shared_flag(4, on),
        bit::GLIDING => e.set_shared_flag(7, on),
        bit::RIPTIDE => set_meta_bit(e, living_entity::DATA_LIVING_ENTITY_FLAGS.index, 4, on),
        bit::NAME_VISIBLE => e.meta.set(
            entity::DATA_CUSTOM_NAME_VISIBLE.index,
            MetaValue::Boolean(on),
        ),
        bit::CAN_PICKUP => {
            if let Some(m) = e.mob_mut() {
                m.x.equip.pickup = on;
            }
        }
        bit::COLLIDABLE => e.plugin_state_mut().collidable = on,
        bit::FREEZE_LOCKED => e.plugin_state_mut().freeze_locked = on,
        _ => {}
    }
}

// Sets one mob flag bit.
fn apply_mob_flag(e: &mut GameEntity, b: i64, on: bool) {
    match b {
        mob_bit::AWARE => e.set_plugin_aware(on),
        mob_bit::LEFT_HANDED => set_meta_bit(e, mob::DATA_MOB_FLAGS_ID.index, 2, on),
        mob_bit::AGGRESSIVE => e.set_mob_aggressive(on),
        mob_bit::PERSISTENCE_REQUIRED => {
            if let Some(m) = e.mob_mut() {
                m.x.persistent = on;
            }
        }
        mob_bit::PERSIST => e.plugin_state_mut().persist = on,
        mob_bit::NO_PHYSICS => e.set_no_physics(on),
        mob_bit::JUMPING => e.set_mob_jumping(on),
        mob_bit::FIXED_POSE => e.plugin_state_mut().fixed_pose = on,
        mob_bit::USING_ITEM | mob_bit::OFFHAND_USE => {
            // The using item flags of the living entity.
            let index = living_entity::DATA_LIVING_ENTITY_FLAGS.index;
            if b == mob_bit::USING_ITEM {
                set_meta_bit(e, index, 1, on);
            } else {
                set_meta_bit(e, index, 2, on);
            }
        }
        _ => {}
    }
}

/// Writes one field of an entity.
fn apply_field(g: &mut Game, id: i32, f: i32, v: i64) -> bool {
    if f == rec::PORTAL_COOLDOWN {
        g.set_portal_cooldown(id, v.clamp(0, i64::from(i32::MAX)) as i32);
        return true;
    }
    let Some(e) = g.entities.get_mut(id) else {
        return false;
    };
    write_field(e, f, v)
}

fn write_field(e: &mut GameEntity, f: i32, v: i64) -> bool {
    let int = v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    match f {
        rec::FIRE => {
            let Some(m) = e.mob_mut() else {
                return false;
            };
            m.x.fire_ticks = int;
            let shown = e.fire_shown(int > 0);
            e.set_shared_flag(0, shown);
        }
        rec::FREEZE => e
            .meta
            .set(entity::DATA_TICKS_FROZEN.index, MetaValue::Int(int.max(0))),
        rec::AIR => e
            .meta
            .set(entity::DATA_AIR_SUPPLY_ID.index, MetaValue::Int(int)),
        rec::MAX_AIR => e.set_plugin_max_air(Some(int.max(0))),
        rec::NO_DAMAGE => e.set_no_damage_ticks(int.max(0)),
        rec::MAX_NO_DAMAGE => e.plugin_state_mut().max_no_damage = int.max(0),
        rec::LAST_DAMAGE => e.set_last_hurt_amount(dval(v) as f32),
        rec::ABSORPTION => e.set_plugin_absorption(dval(v) as f32),
        rec::FLAGS => apply_flag(e, v >> 1, v & 1 != 0),
        rec::VISUAL_FIRE => {
            e.plugin_state_mut().visual_fire = int.clamp(-1, 1) as i8;
            let burning = e.mob().is_some_and(|m| m.x.fire_ticks > 0);
            let shown = e.fire_shown(burning);
            e.set_shared_flag(0, shown);
        }
        rec::TICKS_LIVED => e.set_lived(int),
        rec::ARROWS => e.meta.set(
            living_entity::DATA_ARROW_COUNT_ID.index,
            MetaValue::Int(int.max(0)),
        ),
        rec::STINGERS => e.meta.set(
            living_entity::DATA_STINGER_COUNT_ID.index,
            MetaValue::Int(int.max(0)),
        ),
        rec::ARROW_TIMER => e.plugin_state_mut().arrow_timer = int,
        rec::STINGER_TIMER => e.plugin_state_mut().stinger_timer = int,
        rec::KILLER => e.set_killer((int >= 0).then_some(int)),
        rec::BODY_YAW => {
            e.body_yaw = dval(v) as f32;
            e.needs_sync = true;
        }
        rec::POSE => {
            if !(0..=18).contains(&int) {
                return false;
            }
            e.meta.set(entity::DATA_POSE.index, MetaValue::Pose(int));
        }
        rec::FALL_DISTANCE => e.fall_distance = dval(v).max(0.0),
        field::HEAD_YAW => {
            e.head_yaw = dval(v) as f32;
            e.needs_sync = true;
        }
        field::NO_ACTION => e.set_no_action_ticks(int),
        field::LOOT_SEED => e.set_death_loot_seed(v),
        field::PEACEFUL => {
            let t = int.clamp(-1, 1);
            e.set_kept(PEACEFUL_KEY, (t >= 0).then_some(Tag::Byte(t as i8)));
        }
        field::MOB_FLAGS => apply_mob_flag(e, v >> 1, v & 1 != 0),
        field::FRICTION => e.plugin_state_mut().friction = int.clamp(-1, 1) as i8,
        _ => return false,
    }
    true
}

// Reads blocks for path planning in the main window.
struct HostLevel {
    dim: u8,
    tick: u64,
    solid: u32,
}

impl HostLevel {
    fn of(g: &Game, dim: u8) -> Self {
        let solid = magnetite_data::blocks::default_state("minecraft:stone").unwrap_or(1);
        Self {
            dim,
            tick: g.tick,
            solid,
        }
    }
}

impl magnetite_entity::BlockView for HostLevel {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let mut out = self.solid;
        crate::world_access::read_blocks_dim(self.dim, &[[x, y, z]], |_, r| {
            if let crate::world_access::Read::State(s) = r {
                out = s;
            }
        });
        out
    }
}

impl magnetite_entity::Level for HostLevel {
    fn tick(&self) -> u64 {
        self.tick
    }

    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<magnetite_entity::NearPlayer> {
        None
    }

    fn player(&self, _id: i32) -> Option<magnetite_entity::NearPlayer> {
        None
    }
}

fn arg(args: &[i64], i: usize) -> i64 {
    args.get(i).copied().unwrap_or(0)
}

// Reads the persistent data of an entity as network NBT.
fn pdc_bytes(e: &GameEntity) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(Tag::Compound(c)) = e.kept(BUKKIT_VALUES)
        && !c.is_empty()
    {
        magnetite_nbt::write_network(&mut out, Some(&Tag::Compound(c.clone())));
    }
    out
}

impl Game {
    /// Runs one entity action a plugin asked for.
    fn entity_action(&mut self, id: i32, kind: i32, args: &[i64], item: &[u8]) {
        if let Some(e) = self.entities.get_mut(id)
            && state_act(e, kind, args, item)
        {
            return;
        }
        match kind {
            action::PATH_FOLLOW => {
                let level = HostLevel::of(self, self.dim_of(id));
                if let Some(e) = self.entities.get_mut(id) {
                    follow(e, &level, args);
                }
            }
            act::SWING
            | act::HURT_ANIMATION
            | act::ENTITY_EVENT
            | act::PICKUP_ANIMATION
            | act::SLOT_BREAK
            | act::DAMAGE_ITEM
            | act::MOUNT
            | act::DISMOUNT => self.apply_player_action(id, kind, args, item),
            act::HEAL => {
                if let Some(e) = self.entities.get_mut(id) {
                    let reason = std::str::from_utf8(item).unwrap_or("CUSTOM");
                    e.heal_mob(dval(arg(args, 0)) as f32, reason);
                }
            }
            act::KNOCKBACK => {
                if let Some(e) = self.entities.get_mut(id) {
                    let why = Push::new(None, "UNKNOWN");
                    let [power, x, z] = [0, 1, 2].map(|i| dval(arg(args, i)));
                    e.knockback(power, x, z, why);
                    e.sync_velocity = true;
                }
            }
            act::ATTACK => {
                let target = arg(args, 0) as i32;
                let Some(damage) = self.entities.get(id).map(|e| e.melee_damage()) else {
                    return;
                };
                if target == id || self.entities.get(target).is_none() {
                    return;
                }
                // The plugin class of the attacker may know of the strike already.
                let asked = arg(args, 1) != 0 && self.hush(id, method::ATTACK, true);
                self.apply_effects(vec![Effect::Game(GameOp::Melee {
                    attacker: id,
                    target,
                    damage,
                })]);
                if asked {
                    self.hush(id, method::ATTACK, false);
                }
            }
            action::SHOOT => {
                // The plugin class of the shooter knows of the shot already.
                let asked = self.hush(id, method::SHOOT, true);
                self.mob_shoots(id, arg(args, 0) as i32, dval(arg(args, 1)) as f32);
                if asked {
                    self.hush(id, method::SHOOT, false);
                }
            }
            action::WAYPOINT => {
                // The locator bar icon.
                let Some(uuid) = self.entities.get(id).map(|e| e.uuid) else {
                    return;
                };
                let color = arg(args, 0);
                let style = std::str::from_utf8(item).unwrap_or("");
                let icon = (
                    (color >= 0).then_some(color as i32 & 0xff_ffff),
                    (!style.is_empty()).then(|| style.to_owned()),
                );
                self.world.cmd.set_icon(uuid, icon);
            }
            action::LEASH => {
                // The lead is not dropped.
                let holder = arg(args, 0) as i32;
                if holder >= 0 && self.entities.get(holder).is_none_or(|h| !h.is_alive()) {
                    return;
                }
                let mut fx = Vec::new();
                let save = self.lead_save(holder);
                if let Some(e) = self.entities.get_mut(id) {
                    if holder < 0 {
                        e.unleash(false, &mut fx);
                    } else {
                        e.leash_to(holder, &mut fx);
                        e.leash_save = save;
                    }
                }
                self.apply_effects(fx);
            }
            _ => {}
        }
    }

    /// Applies the entity writes and actions plugins queued.
    pub(crate) fn apply_entity_api_ops(&mut self) {
        let held = self.host.held();
        let ready = |(id, op): &mut (i32, Op)| !op.stopped(*id, &held);
        let queued: Vec<(i32, Op)> = {
            let mut api = self.host.entity_api.lock();
            api.queued.extract_if(.., ready).collect()
        };
        for (id, op) in queued {
            let ids: Vec<i32> = [Some(id), op.other()].into_iter().flatten().collect();
            match op {
                Op::Field(f, v) => {
                    self.visiting(&ids, |g| apply_field(g, id, f, v));
                }
                Op::Act(kind, args, item) => {
                    self.on_entities(&ids, |g| g.entity_action(id, kind, &args, &item));
                }
            }
        }
    }
}

// Actions that call no plugin back.
fn immediate(kind: i32) -> bool {
    matches!(
        kind,
        action::PDC
            | action::LOOT_TABLE
            | action::DROP_CHANCE
            | action::ROTATE
            | action::LOOK_AT
            | action::PATH_STOP
            | action::PATH_FOLLOW
            | action::PATH_RULE
            | action::OWN_CLASS
            | action::STEER
            | action::JUMP
            | action::WAYPOINT
            | act::USE_START
            | act::USE_STOP
            | act::USE_COMPLETE
    )
}

// Walks the path of a plugin.
fn follow(e: &mut GameEntity, level: &HostLevel, args: &[i64]) {
    let numbers: Vec<i32> = args.iter().skip(1).map(|n| *n as i32).collect();
    if let Some(path) = PluginPath::of_numbers(&numbers) {
        e.plugin_follow_path(level, path, dval(arg(args, 0)));
    }
}

// Writes of entity state.
fn state_act(e: &mut GameEntity, kind: i32, args: &[i64], item: &[u8]) -> bool {
    match kind {
        action::LOOK_AT => {
            let at = Vec3::new(dval(arg(args, 0)), dval(arg(args, 1)), dval(arg(args, 2)));
            e.plugin_look_at(at, dval(arg(args, 3)) as f32, dval(arg(args, 4)) as f32);
        }
        action::PATH_STOP => e.plugin_stop_path(),
        action::STEER if args.len() == 2 => {
            e.plugin_strafe(dval(arg(args, 0)) as f32, dval(arg(args, 1)) as f32);
        }
        action::STEER => {
            let to = Vec3::new(dval(arg(args, 0)), dval(arg(args, 1)), dval(arg(args, 2)));
            e.plugin_steer(to, dval(arg(args, 3)));
        }
        action::JUMP => e.plugin_jump(),
        action::PATH_RULE => e.set_plugin_path_rule(arg(args, 0) as usize, arg(args, 1) != 0),
        action::OWN_CLASS => e.plugin_state_mut().own.answers = arg(args, 0) as i32,
        act::USE_START | act::USE_STOP | act::USE_COMPLETE => {
            // The using item flags.
            let using = kind == act::USE_START;
            let index = living_entity::DATA_LIVING_ENTITY_FLAGS.index;
            set_meta_bit(e, index, 1, using);
            set_meta_bit(e, index, 2, using && arg(args, 0) != 0);
        }
        action::ROTATE => {
            // The head turns with the body.
            let (yaw, pitch) = (dval(arg(args, 0)) as f32, dval(arg(args, 1)) as f32);
            if !yaw.is_finite() || !pitch.is_finite() {
                return true;
            }
            e.yaw = yaw;
            e.pitch = pitch.clamp(-90.0, 90.0);
            e.head_yaw = yaw;
            e.needs_sync = true;
        }
        action::PDC => {
            let tag = if item.is_empty() {
                None
            } else {
                let mut b = item;
                match magnetite_nbt::read_network(&mut b) {
                    Ok(Some(Tag::Compound(c))) => (!c.is_empty()).then_some(Tag::Compound(c)),
                    other => {
                        tracing::error!("plugin data of an entity did not read: {other:?}");
                        return true;
                    }
                }
            };
            e.set_kept(BUKKIT_VALUES, tag);
        }
        action::LOOT_TABLE => {
            let table = std::str::from_utf8(item).unwrap_or("");
            e.set_death_loot_table((!table.is_empty()).then_some(table));
            e.set_death_loot_seed(arg(args, 0));
        }
        action::DROP_CHANCE => {
            if let (Some(m), Ok(slot)) = (e.mob_mut(), usize::try_from(arg(args, 0)))
                && let Some(d) = m.x.equip.drop.get_mut(slot)
            {
                *d = dval(arg(args, 1)) as f32;
            }
        }
        _ => return false,
    }
    true
}

// Vanilla isInvulnerableToBase for a damage type.
pub(crate) fn invulnerable_to(e: &GameEntity, kind: &str, creative: bool) -> bool {
    let mut src = magnetite_entity::DamageSource::plain(kind);
    if src.kind < 0 {
        return false;
    }
    src.creative = creative;
    let invulnerable = e.mob().map_or_else(
        || matches!(e.kept("Invulnerable"), Some(Tag::Byte(1))),
        |m| m.invulnerable,
    );
    e.removed
        || invulnerable && !src.is("minecraft:bypasses_invulnerability") && !creative
        || e.unharmed_by(&src)
}

impl GameHost {
    // Runs a read on the live entity or one a plugin spawned this tick.
    fn read_entity<R>(&self, id: i32, f: impl Fn(&Game, &GameEntity) -> R) -> Result<R, i32> {
        let live = crate::world_access::entity(id, |g, e| (!e.is_player()).then(|| f(g, e)));
        if let Some(found) = live.ok_or(-2)? {
            return found.ok_or(-1);
        }
        crate::world_access::game(|g| {
            self.ops.lock().pending.iter().find_map(|p| match p {
                Pending::Spawn(_, e) if e.id == id => Some(f(g, e)),
                _ => None,
            })
        })
        .ok_or(-2)?
        .ok_or(-1)
    }

    // Ties or frees an entity that is in no world yet. False when there is none.
    fn lead_waiting(&self, id: i32, holder: i32) -> bool {
        let save = crate::world_access::game(|g| g.lead_save(holder)).flatten();
        self.change_queued(id, |_, e| {
            let mut fx = Vec::new();
            if holder < 0 {
                e.unleash(false, &mut fx);
            } else {
                e.leash_to(holder, &mut fx);
                e.leash_save = save;
            }
        })
        .is_some()
    }

    // Changes an entity a plugin spawned this tick or one an event is about.
    pub(crate) fn edit_queued<R>(
        &self,
        id: i32,
        f: impl FnOnce(u8, &mut GameEntity) -> R,
    ) -> Option<R> {
        let mut f = Some(f);
        let lent = crate::lent::with(id, |e| f.take().map(|f| f(e.dim, e)));
        if let Some(r) = lent {
            return r;
        }
        self.change_queued(id, f?)
    }

    /// Ops 121 to 124.
    pub(crate) fn entity_api(
        &self,
        op: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        match op {
            READ => {
                let mut rec = self.read_entity(id, record_of)?;
                for (who, q) in &self.entity_api.lock().queued {
                    if let (true, Op::Field(f, v)) = (*who == id, q) {
                        overlay(&mut rec, *f, *v);
                    }
                }
                for v in rec {
                    w.long(v);
                }
            }
            WRITE => {
                let f = r.int().ok_or(-1)?;
                let v = r.long().ok_or(-1)?;
                if !(0..field::LEN as i32).contains(&f) {
                    return Err(-1);
                }
                if self.edit_queued(id, |_, e| write_field(e, f, v)).is_some() {
                    return Ok(());
                }
                match crate::world_access::game_mut(|g| apply_field(g, id, f, v)) {
                    Some(true) => {}
                    Some(false) => return Err(-1),
                    None => self.entity_api.lock().queued.push((id, Op::Field(f, v))),
                }
            }
            ACT => {
                let kind = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut args = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    args.push(r.long().ok_or(-1)?);
                }
                let item = r.bytes().unwrap_or_default().to_vec();
                if kind == action::LEASH && self.lead_waiting(id, arg(&args, 0) as i32) {
                    return Ok(());
                }
                // State actions land at once.
                if immediate(kind) {
                    let queued = self.edit_queued(id, |dim, e| {
                        if kind != action::PATH_FOLLOW {
                            return state_act(e, kind, &args, &item);
                        }
                        // The way leads through the blocks of the world the entity joins.
                        crate::world_access::game(|g| HostLevel::of(g, dim))
                            .map(|level| follow(e, &level, &args))
                            .is_some()
                    });
                    match queued {
                        Some(true) => return Ok(()),
                        Some(false) => {}
                        None => {
                            if crate::world_access::game_mut(|g| {
                                g.entity_action(id, kind, &args, &item)
                            })
                            .is_some()
                            {
                                return Ok(());
                            }
                        }
                    }
                }
                self.entity_api
                    .lock()
                    .queued
                    .push((id, Op::Act(kind, args, item)));
            }
            QUERY => self.entity_query(id, r, w)?,
            _ => return Err(-1),
        }
        Ok(())
    }

    // The locator bar icon of an entity.
    fn icon_of(&self, id: i32) -> Result<Option<WaypointLook>, i32> {
        let icon = |g: &Game, uuid| g.world.cmd.waypoint_icons.get(&uuid).cloned();
        let waits = self.ops.lock().uuid_of(id);
        crate::world_access::game(|g| {
            let uuid = waits.or_else(|| Some(g.ent(id)?.uuid));
            uuid.and_then(|uuid| icon(g, uuid))
        })
        .ok_or(-2)
    }

    // A damage source a plugin made with the entities behind it.
    fn named_source(&self, kind: &str, r: &mut WireReader<'_>) -> Result<DamageSource, i32> {
        let (attacker, direct) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
        let mut src = DamageSource::named(kind);
        let by = crate::world_access::entity(attacker, |_, e| (e.pos, e.is_player())).flatten();
        if let Some((pos, player)) = by {
            src = src.caused_by(attacker, pos, player);
        }
        if direct >= 0 && direct != attacker {
            src = src.dealt_by(direct);
        }
        Ok(src)
    }

    fn entity_query(&self, id: i32, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            query::TRACKERS => {
                // Nobody sees an entity that is in no world.
                let left = self.left.lock().has(id);
                let kept = self.ops.lock().kept.contains(&id);
                let ids = if left || kept {
                    Vec::new()
                } else {
                    let queued = self.edit_queued(id, |dim, e| (dim, e.pos, e.kind));
                    crate::world_access::game(|g| g.seen_by(id, queued)).ok_or(-2)?
                };
                w.int(ids.len() as i32);
                for v in ids {
                    w.int(v);
                }
            }
            query::PDC => {
                // A write queued outside the main window shows in reads before it lands.
                let queued =
                    self.entity_api
                        .lock()
                        .queued
                        .iter()
                        .rev()
                        .find_map(|(who, q)| match q {
                            Op::Act(action::PDC, _, b) if *who == id => Some(b.clone()),
                            _ => None,
                        });
                let bytes = match queued {
                    Some(b) => b,
                    None => self.read_entity(id, |_, e| pdc_bytes(e))?,
                };
                w.bytes(&bytes);
            }
            query::FACTS => {
                let facts = self.read_entity(id, |_, e| {
                    let [ambient, hurt, death] = e.voices();
                    (
                        e.kind.category.to_owned(),
                        [ambient.to_owned(), hurt.to_owned(), death.to_owned()],
                        e.death_loot_table().unwrap_or_default(),
                        e.voice_volume(),
                    )
                })?;
                w.str(&facts.0);
                for s in &facts.1 {
                    w.str(s);
                }
                w.str(&facts.2);
                w.long(dbits(f64::from(facts.3)));
                let xp = crate::world_access::game_mut(|g| {
                    g.entities.get_mut(id).map_or(0, |e| e.mob_xp_reward())
                })
                .unwrap_or(0);
                w.int(xp);
            }
            query::HURT_BY => {
                let by = self.read_entity(id, |_, e| e.plugin_hurt_by())?;
                let (by, tick) = by.unwrap_or((-1, 0));
                w.int(by).long(tick as i64);
            }
            query::PATH => {
                let path = self.read_entity(id, |_, e| e.plugin_path())?;
                write_path(w, &path.unwrap_or_default());
            }
            query::PATH_RULES => {
                let rules = self.read_entity(id, |_, e| e.plugin_path_rules())?;
                for on in rules.ok_or(-1)? {
                    w.int(i32::from(on));
                }
            }
            query::FIND_PATH => {
                let mut next = || r.int().ok_or(-1);
                let to = [next()?, next()?, next()?];
                let (reach, of) = (next()?, next()?);
                let of = (of >= 0).then_some(of);
                let live = crate::world_access::game_mut(|g| {
                    let level = HostLevel::of(g, g.dim_of(id));
                    let e = g.entities.get_mut(id)?;
                    Some(e.plugin_find_path(&level, to, of, reach))
                })
                .ok_or(-2)?;
                // An entity spawned this tick plans on the world it joins.
                let path = match live {
                    Some(p) => p,
                    None => self
                        .edit_queued(id, |dim, e| {
                            let level = crate::world_access::game(|g| HostLevel::of(g, dim))?;
                            e.plugin_find_path(&level, to, of, reach)
                        })
                        .flatten(),
                }
                .ok_or(-1)?;
                write_path(w, &path);
            }
            query::INVULNERABLE_TO => {
                let kind = r.str().ok_or(-1)?.to_owned();
                let creative = r.int().ok_or(-1)? != 0;
                let v = self.read_entity(id, |_, e| invulnerable_to(e, &kind, creative))?;
                w.int(i32::from(v));
            }
            query::DROP_CHANCES => {
                let chances = self.read_entity(id, |_, e| e.mob().map(|m| m.x.equip.drop))?;
                let chances = chances.unwrap_or([0.0; 8]);
                w.int(chances.len() as i32);
                for c in chances {
                    w.long(dbits(f64::from(c)));
                }
            }
            query::DAYLIGHT => {
                let v = self.read_entity(id, in_daylight)?;
                w.int(i32::from(v));
            }
            query::DEPARTURE => {
                let (why, reason) = self.departures.lock().of(id).ok_or(-2)?;
                w.int(reason).str(why.cause().unwrap_or(""));
            }
            query::AS_PARENT => {
                let what = r.int().ok_or(-1)?;
                let amount = r.double().ok_or(-1)? as f32;
                let other = match r.str() {
                    Some(kind) if !kind.is_empty() => Some(self.named_source(kind, r)?),
                    _ => None,
                };
                let done = crate::lent::with(id, |e| e.as_parent(what, amount, other));
                w.int(i32::from(done.flatten().ok_or(-1)?));
            }
            query::WAYPOINT => {
                let icon = self.icon_of(id)?;
                let (color, style) = icon.unwrap_or((None, None));
                w.int(color.unwrap_or(-1))
                    .str(style.as_deref().unwrap_or(""));
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    // The players that see an entity. A new one is seen by everybody in its range.
    fn seen_by(&self, id: i32, queued: Option<(u8, Vec3, &'static EntityTypeInfo)>) -> Vec<i32> {
        let new = queued.or_else(|| {
            let e = self.ent(id).filter(|_| !self.trackers.contains_key(&id))?;
            Some((e.dim, e.pos, e.kind))
        });
        let sees = |v: i32, view: &View| match new {
            Some((dim, at, kind)) => {
                let percent = self.config.entity_broadcast_range_percentage;
                v != id
                    && kind.client_tracking_range > 0
                    && self.dim_of(v) == dim
                    && self
                        .ent(v)
                        .is_some_and(|p| view.reaches(p.pos, at, kind, percent))
            }
            None => v != id && view.tracks(id),
        };
        let views = self.views.iter().filter(|(v, view)| sees(**v, view));
        views.map(|(v, _)| *v).collect()
    }
}

fn write_path(w: &mut WireWriter, path: &PluginPath) {
    let numbers = path.numbers();
    w.int(numbers.len() as i32);
    for n in numbers {
        w.int(n);
    }
}

#[cfg(test)]
#[path = "plugin_entity_api_tests.rs"]
mod tests;
