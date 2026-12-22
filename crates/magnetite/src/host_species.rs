// Species and riding state of non player entities by property name.

use crate::game::{Game, GameEntity};
use crate::shown_rides::Ride;
use magnetite_data::entity_data::{
    abstract_horse, armor_stand, cat, creeper, enderman, entity, horse, iron_golem, sheep,
    tamable_animal, villager, wolf, zombie_villager,
};
use magnetite_entity::{Effect, VehicleOp};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;
use std::cell::RefCell;

#[path = "host_species_act.rs"]
mod act;
#[path = "host_species_figure.rs"]
mod figure;
#[path = "host_species_herd.rs"]
mod herd;
#[path = "host_species_items.rs"]
mod items;
#[path = "host_species_memory.rs"]
mod memory;
#[path = "host_species_state.rs"]
mod state;
#[path = "host_species_table.rs"]
mod table;

pub(crate) use figure::{read_bar, write_bar};
pub(crate) use table::{put_tag, tag};

thread_local! {
    // Effects a write made.
    static FX: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
}

/// One property value on the wire. An item only waits in the queue.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    None,
    Long(i64),
    Double(f64),
    Text(String),
    Item(magnetite_protocol::types::ItemStack),
}

impl Val {
    pub(crate) fn read(r: &mut WireReader<'_>) -> Option<Self> {
        Some(match r.int()? {
            0 => Self::None,
            1 => Self::Long(r.long()?),
            2 => Self::Double(f64::from_bits(r.long()? as u64)),
            3 => Self::Text(r.str()?.to_owned()),
            _ => return None,
        })
    }

    pub(crate) fn write(&self, w: &mut WireWriter) {
        match self {
            Self::None => {
                w.int(0);
            }
            Self::Long(v) => {
                w.int(1).long(*v);
            }
            Self::Double(v) => {
                w.int(2).double(*v);
            }
            Self::Text(s) => {
                w.int(3).str(s);
            }
            Self::Item(_) => {
                w.int(0);
            }
        }
    }

    fn long(&self) -> Option<i64> {
        match self {
            Self::Long(v) => Some(*v),
            Self::Double(v) => Some(*v as i64),
            _ => None,
        }
    }

    pub(crate) fn int(&self) -> Option<i32> {
        self.long()
            .map(|v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    }

    fn flag(&self) -> Option<bool> {
        self.long().map(|v| v != 0)
    }

    fn double(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            Self::Long(v) => Some(*v as f64),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }
}

fn bool_val(b: bool) -> Val {
    Val::Long(i64::from(b))
}

fn meta_byte(e: &GameEntity, index: u8) -> i8 {
    match e.meta.get(index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    }
}

fn meta_bool(e: &GameEntity, index: u8) -> bool {
    matches!(e.meta.get(index), Some(MetaValue::Boolean(true)))
}

fn meta_int(e: &GameEntity, index: u8, default: i32) -> i32 {
    match e.meta.get(index) {
        Some(MetaValue::Int(v)) => *v,
        _ => default,
    }
}

fn set_bit(e: &mut GameEntity, index: u8, bit: i8, on: bool) {
    let cur = meta_byte(e, index);
    let next = if on { cur | bit } else { cur & !bit };
    e.meta.set(index, MetaValue::Byte(next));
}

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

fn tamable(e: &GameEntity) -> bool {
    magnetite_entity::mob::nbt::is_tamable(e.kind.name)
}

pub(crate) fn horse_like(e: &GameEntity) -> bool {
    matches!(
        kind(e),
        "horse"
            | "donkey"
            | "mule"
            | "skeleton_horse"
            | "zombie_horse"
            | "camel"
            | "camel_husk"
            | "llama"
            | "trader_llama"
    )
}

// Armor stand pose fields by property name.
fn pose_index(key: &str) -> Option<u8> {
    Some(match key {
        "pose_head" => armor_stand::DATA_HEAD_POSE.index,
        "pose_body" => armor_stand::DATA_BODY_POSE.index,
        "pose_left_arm" => armor_stand::DATA_LEFT_ARM_POSE.index,
        "pose_right_arm" => armor_stand::DATA_RIGHT_ARM_POSE.index,
        "pose_left_leg" => armor_stand::DATA_LEFT_LEG_POSE.index,
        "pose_right_leg" => armor_stand::DATA_RIGHT_LEG_POSE.index,
        _ => return None,
    })
}

// Vanilla default armor stand poses in degrees.
fn default_pose(key: &str) -> [f32; 3] {
    match key {
        "pose_left_arm" => [-10.0, 0.0, -10.0],
        "pose_right_arm" => [-15.0, 0.0, 10.0],
        "pose_left_leg" => [-1.0, 0.0, -1.0],
        "pose_right_leg" => [1.0, 0.0, 1.0],
        _ => [0.0; 3],
    }
}

// The villager data slot.
fn villager_slot(e: &GameEntity) -> u8 {
    if kind(e) == "zombie_villager" {
        zombie_villager::DATA_VILLAGER_DATA.index
    } else {
        villager::DATA_VILLAGER_DATA.index
    }
}

fn villager_data(e: &GameEntity) -> Option<magnetite_protocol::types::VillagerData> {
    match e.meta.get(villager_slot(e)) {
        Some(MetaValue::VillagerData(d)) => Some(d.clone()),
        _ => None,
    }
}

/// Reads one property of an entity.
pub(crate) fn read(game: &Game, e: &GameEntity, key: &str) -> Option<Val> {
    let m = e.mob();
    let name = kind(e);
    Some(match key {
        "glowing" => bool_val(meta_byte(e, entity::DATA_SHARED_FLAGS_ID.index) & 64 != 0),
        "invisible" => bool_val(meta_byte(e, entity::DATA_SHARED_FLAGS_ID.index) & 32 != 0),
        "saved" => bool_val(e.persists()),
        "hurt_direction" => Val::Double(f64::from(e.player()?.plugin.hurt_direction)),
        "exemptions" => {
            let all = e.plugin_state().map(|p| &p.exempt).into_iter().flatten();
            let ids: Vec<String> = all.map(ToString::to_string).collect();
            Val::Text(ids.join(","))
        }
        "silent" => bool_val(meta_bool(e, entity::DATA_SILENT.index)),
        "gravity" => bool_val(!crate::plugin_entity_api::shows_no_gravity(e)),
        "invulnerable" => bool_val(match m {
            Some(m) => m.invulnerable,
            None => matches!(
                e.nbt_rest.as_ref().and_then(|r| r.get("Invulnerable")),
                Some(Tag::Byte(1))
            ),
        }),
        "fire_ticks" => Val::Long(i64::from(match m {
            Some(m) => m.x.fire_ticks,
            None => e.stand_fire().or_else(|| e.burn_ticks())?,
        })),
        "spawn_reason" => Val::Text(e.birth.reason.name().to_owned()),
        "from_spawner" => bool_val(e.birth.from_spawner),
        "origin" => {
            let [x, y, z] = e.birth.origin?;
            let dim = e.birth.origin_dim.unwrap_or(e.dim);
            Val::Text(format!("{dim},{x},{y},{z}"))
        }
        "freeze_ticks" => Val::Long(i64::from(meta_int(e, entity::DATA_TICKS_FROZEN.index, 0))),
        "fall_distance" => Val::Double(e.fall_distance),
        "persistent" => bool_val(m?.x.persistent),
        "vehicle" => Val::Long(i64::from(e.vehicle.unwrap_or(-1))),
        "passengers" => Val::Text(id_list(&e.passengers)),
        "leash_holder" => Val::Long(i64::from(e.leash.unwrap_or(-1))),
        "shooter" => Val::Long(i64::from(e.thing()?.owner.unwrap_or(-1))),
        "powered" if name == "creeper" => bool_val(m?.x.powered),
        "ignited" if name == "creeper" => bool_val(m?.x.ignited),
        "fuse_ticks" if name == "creeper" => Val::Long(i64::from(m?.x.swell)),
        "max_fuse" if name == "creeper" => Val::Long(i64::from(m?.x.max_swell)),
        "explosion_radius" if name == "creeper" => Val::Long(i64::from(m?.x.blast_radius)),
        "sheared" if name == "sheep" => bool_val(m?.sheared),
        "wool_color" if name == "sheep" => Val::Long(i64::from(m?.sheep_color)),
        "tamed" if horse_like(e) => bool_val(e.horse_tamed()),
        "tamed" if tamable(e) => {
            bool_val(meta_byte(e, tamable_animal::DATA_FLAGS_ID.index) & 4 != 0)
        }
        "owner" if horse_like(e) => {
            Val::Text(e.horse_owner().map_or_else(String::new, |u| u.to_string()))
        }
        "owner" if tamable(e) => {
            Val::Text(e.owner_uuid().map_or_else(String::new, |u| u.to_string()))
        }
        "sitting" if tamable(e) => bool_val(e.is_sitting()),
        "collar_color" if name == "wolf" => {
            Val::Long(i64::from(meta_int(e, wolf::DATA_COLLAR_COLOR.index, 14)))
        }
        "collar_color" if name == "cat" => {
            Val::Long(i64::from(meta_int(e, cat::DATA_COLLAR_COLOR.index, 14)))
        }
        "interested" if name == "wolf" => bool_val(meta_bool(e, wolf::DATA_INTERESTED_ID.index)),
        "angry" if name == "wolf" => {
            let end = match e.meta.get(wolf::DATA_ANGER_END_TIME.index) {
                Some(MetaValue::Long(t)) => *t,
                _ => -1,
            };
            bool_val(end > game.world.game_time)
        }
        "horse_variant" if name == "horse" => {
            Val::Long(i64::from(meta_int(e, horse::DATA_ID_TYPE_VARIANT.index, 0)))
        }
        "domestication" if horse_like(e) => Val::Long(i64::from(e.horse_temper())),
        "jump_strength" if horse_like(e) => {
            Val::Double(e.mob_attribute("jump_strength").map_or(0.7, |(_, v)| v))
        }
        "profession" | "villager_type" | "villager_level"
            if matches!(name, "villager" | "zombie_villager") =>
        {
            let d = villager_data(e)?;
            match key {
                "profession" => Val::Text(
                    magnetite_data::registries::VILLAGER_PROFESSION
                        .name(d.profession as u32)?
                        .to_owned(),
                ),
                "villager_type" => Val::Text(
                    magnetite_data::registries::VILLAGER_TYPE
                        .name(d.kind as u32)?
                        .to_owned(),
                ),
                _ => Val::Long(i64::from(d.level)),
            }
        }
        "villager_xp" if name == "villager" => {
            Val::Long(i64::from(m?.x.trading.as_deref().map_or(0, |t| t.xp)))
        }
        "carried_block" if name == "enderman" => {
            Val::Long(match e.meta.get(enderman::DATA_CARRY_STATE.index) {
                Some(MetaValue::OptionalBlockState(s)) => i64::from(*s),
                _ => 0,
            })
        }
        "screaming" if name == "enderman" => bool_val(meta_bool(e, enderman::DATA_CREEPY.index)),
        "stared_at" if name == "enderman" => bool_val(meta_bool(e, enderman::DATA_STARED_AT.index)),
        "stand_flags" if name == "armor_stand" => Val::Long(i64::from(meta_byte(
            e,
            armor_stand::DATA_CLIENT_FLAGS.index,
        ))),
        k if name == "armor_stand" && pose_index(k).is_some() => {
            let [x, y, z] = match e.meta.get(pose_index(k)?) {
                Some(MetaValue::Rotations(x, y, z)) => [*x, *y, *z],
                _ => default_pose(k),
            };
            Val::Text(format!("{x},{y},{z}"))
        }
        "size" if matches!(name, "slime" | "magma_cube" | "sulfur_cube") => {
            Val::Long(i64::from(m?.x.size))
        }
        "player_created" if name == "iron_golem" => {
            bool_val(meta_byte(e, iron_golem::DATA_FLAGS_ID.index) & 1 != 0)
        }
        "raid" if table::RAIDERS.contains(&name) => {
            Val::Long(game.raids.membership(e.id).map_or(-1, |m| i64::from(m.0)))
        }
        _ => {
            return state::read(e, key, game.world.game_time)
                .or_else(|| table::read(e, key))
                .or_else(|| figure::read(e, key))
                .or_else(|| act::warden_read(game, e, key));
        }
    })
}

// Parses three comma separated numbers.
fn triple(s: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = s
        .split(',')
        .map(|p| p.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .ok()?;
    (v.len() == 3 && v.iter().all(|f| f.is_finite())).then(|| [v[0], v[1], v[2]])
}

fn uuid_of(v: &Val) -> Option<Option<uuid::Uuid>> {
    let s = v.text()?;
    if s.is_empty() {
        return Some(None);
    }
    uuid::Uuid::parse_str(s).ok().map(Some)
}

// Nothing rides a kind that no world saves.
const NEVER_RIDDEN: &[&str] = &[
    "minecraft:fishing_bobber",
    "minecraft:leash_knot",
    "minecraft:lightning_bolt",
];

// Riding changes run through the vehicle effects.
fn ride(game: &mut Game, id: i32, key: &str, v: &Val) -> Option<()> {
    let vehicle = game.entities.get(id)?.kind.name;
    if matches!(key, "ride" | "seat") && NEVER_RIDDEN.contains(&vehicle) {
        return None;
    }
    let op = |passenger: i32| VehicleOp::Dismount { passenger };
    let ops: Vec<VehicleOp> = match key {
        "ride" => {
            let passenger = v.int()?;
            if passenger == id || game.entities.get(passenger).is_none() {
                return None;
            }
            vec![VehicleOp::Mount {
                passenger,
                vehicle: id,
                force: true,
            }]
        }
        "seat" => {
            let passenger = v.int()?;
            game.entities.get(passenger)?;
            vec![VehicleOp::Seat {
                passenger,
                vehicle: id,
            }]
        }
        "unride" => {
            let passenger = v.int()?;
            let rides = game
                .entities
                .get(passenger)
                .is_some_and(|p| p.vehicle == Some(id));
            if !rides {
                return None;
            }
            vec![op(passenger)]
        }
        "eject" => game
            .entities
            .get(id)?
            .passengers
            .iter()
            .map(|&p| op(p))
            .collect(),
        _ => {
            game.entities.get(id)?.vehicle?;
            vec![op(id)]
        }
    };
    game.apply_effects(ops.into_iter().map(Effect::Vehicle).collect());
    Some(())
}

// Puts a raider into a raid by id.
fn join_raid(game: &mut Game, id: i32, v: &Val) -> Option<()> {
    let raid = v.int().filter(|r| *r >= 0)?;
    let e = game.entities.get(id)?;
    if !table::RAIDERS.contains(&kind(e)) {
        return None;
    }
    let wave = table::tag(e, "Wave").and_then(Tag::as_i64).unwrap_or(0) as i32;
    let leader = table::tag(e, "PatrolLeader").and_then(Tag::as_i64) == Some(1);
    let dim = e.dim;
    game.raids.rejoin(dim, raid, wave, id, leader).then_some(())
}

/// What a write may need beyond the entity.
pub(crate) struct Ctx {
    now: i64,
    players: Vec<(uuid::Uuid, i32)>,
}

impl Ctx {
    pub(crate) fn of(game: &Game) -> Self {
        Self {
            now: game.world.game_time,
            players: game
                .views
                .keys()
                .filter_map(|&p| game.ent(p).map(|e| (e.uuid, p)))
                .collect(),
        }
    }
}

/// True for the properties that change who rides what.
pub(crate) fn riding(key: &str) -> bool {
    matches!(key, "ride" | "seat" | "unride" | "eject" | "leave")
}

/// The riding change a write asks for.
pub(crate) fn ride_of(id: i32, key: &str, v: &Val) -> Option<Ride> {
    Some(match key {
        "ride" | "seat" => Ride::Mount {
            rider: v.int()?,
            vehicle: id,
        },
        "unride" => Ride::Drop {
            rider: v.int()?,
            vehicle: id,
        },
        "eject" => Ride::Empty { vehicle: id },
        "leave" => Ride::Leave { rider: id },
        _ => return None,
    })
}

// The ids of a list as text.
fn id_list(ids: &[i32]) -> String {
    ids.iter().map(i32::to_string).collect::<Vec<_>>().join(",")
}

/// Writes one property of an entity.
pub(crate) fn apply(game: &mut Game, id: i32, key: &str, v: &Val) -> Option<()> {
    if riding(key) {
        return ride(game, id, key, v);
    }
    if key == "raid" {
        return join_raid(game, id, v);
    }
    if herd::is_link(key) {
        return herd::link(game, id, key, v);
    }
    let ctx = Ctx::of(game);
    let done = apply_to(game.entities.get_mut(id)?, key, v, &ctx);
    let fx = FX.with(|f| std::mem::take(&mut *f.borrow_mut()));
    if !fx.is_empty() {
        game.apply_effects(fx);
    }
    // Bar changes reach the players at once.
    if done.is_some() && figure::is_bar(key) {
        crate::bosses::sync_wither(game, id);
    }
    done
}

/// Writes one property of an entity that is not yet in the world.
pub(crate) fn apply_to(e: &mut GameEntity, key: &str, v: &Val, ctx: &Ctx) -> Option<()> {
    let (now, players) = (ctx.now, &ctx.players);
    let name = kind(e);
    if key.starts_with(items::SLOT) {
        return items::slot_write(key, v, e);
    }
    match key {
        "glowing" => {
            let on = v.flag()?;
            e.set_shared_flag(6, on);
            e.nbt_rest
                .get_or_insert_with(Default::default)
                .insert("Glowing".into(), Tag::from(on));
        }
        "invisible" => {
            e.plugin_state_mut().invisible = v.flag()?;
            e.set_shared_flag(5, v.flag()?);
            e.sync_mob_effects();
        }
        "saved" => e.plugin_state_mut().persist = v.flag()?,
        "hurt_direction" => e.player_mut()?.plugin.hurt_direction = v.double()? as f32,
        "exempt" | "unexempt" => e.exempt(v.text()?.parse().ok()?, key == "exempt"),
        "silent" => e
            .meta
            .set(entity::DATA_SILENT.index, MetaValue::Boolean(v.flag()?)),
        "gravity" => {
            let on = v.flag()?;
            if !crate::plugin_entity_api::floats(e) {
                e.no_gravity = !on;
            }
            e.meta
                .set(entity::DATA_NO_GRAVITY.index, MetaValue::Boolean(!on));
        }
        "invulnerable" => {
            let on = v.flag()?;
            match e.mob_mut() {
                Some(m) => m.invulnerable = on,
                None => {
                    e.nbt_rest
                        .get_or_insert_with(Default::default)
                        .insert("Invulnerable".into(), Tag::from(on));
                }
            }
        }
        "fire_ticks" => {
            let t = v.int()?;
            if !e.set_stand_fire(t) && !e.set_burn(t) {
                e.mob_mut()?.x.fire_ticks = t;
                e.set_shared_flag(0, t > 0);
            }
        }
        "freeze_ticks" => {
            let t = v.int()?.max(0);
            e.meta
                .set(entity::DATA_TICKS_FROZEN.index, MetaValue::Int(t));
        }
        "fall_distance" => e.fall_distance = v.double()?,
        "persistent" => e.mob_mut()?.x.persistent = v.flag()?,
        "shooter" => {
            let owner = v.int()?;
            let is_player = players.iter().any(|p| p.1 == owner);
            let t = e.thing_mut()?;
            t.owner = (owner >= 0).then_some(owner);
            t.owner_is_player = is_player;
        }
        "powered" if name == "creeper" => {
            let on = v.flag()?;
            e.mob_mut()?.x.powered = on;
            e.meta
                .set(creeper::DATA_IS_POWERED.index, MetaValue::Boolean(on));
        }
        "ignited" if name == "creeper" => {
            let on = v.flag()?;
            e.mob_mut()?.x.ignited = on;
            e.meta
                .set(creeper::DATA_IS_IGNITED.index, MetaValue::Boolean(on));
        }
        "fuse_ticks" if name == "creeper" => {
            let m = e.mob_mut()?;
            m.x.swell = v.int()?.clamp(0, m.x.max_swell.max(0));
        }
        "max_fuse" if name == "creeper" => e.mob_mut()?.x.max_swell = v.int()?.max(0),
        "explosion_radius" if name == "creeper" => {
            e.mob_mut()?.x.blast_radius = v.int()?.clamp(0, 127)
        }
        "sheared" | "wool_color" if name == "sheep" => {
            let m = e.mob_mut()?;
            if key == "sheared" {
                m.sheared = v.flag()?;
            } else {
                m.sheep_color = u8::try_from(v.int()?).ok().filter(|c| *c < 16)?;
            }
            let wool = m.sheep_color as i8 | if m.sheared { 16 } else { 0 };
            e.meta.set(sheep::DATA_WOOL_ID.index, MetaValue::Byte(wool));
        }
        "tamed" if horse_like(e) => {
            if v.flag()? && !e.horse_tamed() {
                let owner = e.horse_owner().unwrap_or(uuid::Uuid::nil());
                let mut fx = Vec::new();
                e.tame_horse(owner, &mut fx);
            } else if !v.flag()? {
                set_bit(e, abstract_horse::DATA_ID_FLAGS.index, 2, false);
            }
        }
        "tamed" if tamable(e) => {
            let on = v.flag()?;
            if !on {
                e.mob_mut()?.x.owner = None;
                e.meta.set(
                    tamable_animal::DATA_OWNERUUID_ID.index,
                    MetaValue::OptionalLivingEntity(None),
                );
            }
            e.set_tame(on);
        }
        "owner" if horse_like(e) => {
            let owner = uuid_of(v)?;
            let temper = e.horse_temper();
            e.load_horse(temper, owner);
            if let Some(u) = owner {
                let mut fx = Vec::new();
                e.tame_horse(u, &mut fx);
            }
        }
        "owner" if tamable(e) => match uuid_of(v)? {
            Some(u) => {
                e.set_owner_uuid(u);
                e.set_tame(true);
                e.mob_mut()?.x.owner = players.iter().find(|p| p.0 == u).map(|p| p.1);
            }
            None => {
                e.mob_mut()?.x.owner = None;
                e.meta.set(
                    tamable_animal::DATA_OWNERUUID_ID.index,
                    MetaValue::OptionalLivingEntity(None),
                );
                e.set_tame(false);
            }
        },
        "sitting" if tamable(e) => {
            let on = v.flag()?;
            e.sit_pose(on);
            e.order_sit(on);
        }
        "collar_color" if matches!(name, "wolf" | "cat") => {
            let c = v.int()?.clamp(0, 15);
            let index = if name == "wolf" {
                wolf::DATA_COLLAR_COLOR.index
            } else {
                cat::DATA_COLLAR_COLOR.index
            };
            e.meta.set(index, MetaValue::Int(c));
        }
        "interested" if name == "wolf" => e.meta.set(
            wolf::DATA_INTERESTED_ID.index,
            MetaValue::Boolean(v.flag()?),
        ),
        "angry" if name == "wolf" => {
            // Twenty to thirty nine seconds of anger.
            let end = if v.flag()? {
                now + i64::from(20 + e.rng.next_int(20)) * 20
            } else {
                -1
            };
            e.set_anger_end(end);
        }
        "horse_variant" if name == "horse" => {
            let variant = v.int()?;
            let (color, style) = (variant & 0xff, (variant >> 8) & 0xff);
            if !(0..7).contains(&color) || !(0..5).contains(&style) {
                return None;
            }
            e.meta
                .set(horse::DATA_ID_TYPE_VARIANT.index, MetaValue::Int(variant));
        }
        "domestication" if horse_like(e) => {
            let owner = e.horse_owner();
            e.load_horse(v.int()?, owner);
        }
        "jump_strength" if horse_like(e) => {
            if !e.set_mob_attribute_base("jump_strength", v.double()?.clamp(0.0, 32.0)) {
                return None;
            }
        }
        "profession" if name == "villager" => {
            let p = v.text()?;
            let short = p.strip_prefix("minecraft:").unwrap_or(p);
            magnetite_data::registries::VILLAGER_PROFESSION.id(short)?;
            e.set_profession(short);
        }
        "profession" | "villager_type" | "villager_level"
            if matches!(name, "villager" | "zombie_villager") =>
        {
            let mut d = villager_data(e)?;
            if key == "profession" {
                // A zombie villager only changes its synched data.
                let p = v.text()?;
                d.profession = magnetite_data::registries::VILLAGER_PROFESSION
                    .id(p.strip_prefix("minecraft:").unwrap_or(p))?
                    as i32;
            } else if key == "villager_type" {
                let t = v.text()?;
                d.kind = magnetite_data::registries::VILLAGER_TYPE
                    .id(t.strip_prefix("minecraft:").unwrap_or(t))? as i32;
            } else {
                let level = v.int()?;
                if !(1..=5).contains(&level) {
                    return None;
                }
                d.level = level;
                if let Some(t) = e.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
                    t.level = level;
                }
            }
            e.meta.set(villager_slot(e), MetaValue::VillagerData(d));
        }
        "villager_xp" if name == "villager" => {
            let xp = v.int()?.max(0);
            e.mob_mut()?.x.trading.as_deref_mut()?.xp = xp;
        }
        "carried_block" if name == "enderman" => {
            let s = v.int()?.max(0);
            if s != 0 && magnetite_data::blocks::block_of_state(s as u32).is_none() {
                return None;
            }
            e.meta.set(
                enderman::DATA_CARRY_STATE.index,
                MetaValue::OptionalBlockState(s),
            );
        }
        "screaming" if name == "enderman" => e
            .meta
            .set(enderman::DATA_CREEPY.index, MetaValue::Boolean(v.flag()?)),
        "stared_at" if name == "enderman" => e.meta.set(
            enderman::DATA_STARED_AT.index,
            MetaValue::Boolean(v.flag()?),
        ),
        "stand_flags" if name == "armor_stand" => {
            let f = v.int()? & 0x1d;
            e.meta.set(
                armor_stand::DATA_CLIENT_FLAGS.index,
                MetaValue::Byte(f as i8),
            );
        }
        k if name == "armor_stand" && pose_index(k).is_some() => {
            let [x, y, z] = triple(v.text()?)?;
            e.meta.set(pose_index(k)?, MetaValue::Rotations(x, y, z));
        }
        "size" if matches!(name, "slime" | "magma_cube" | "sulfur_cube") => {
            // Clamped to the vanilla limits.
            e.set_cube_size(v.int()?.clamp(1, 127));
        }
        "player_created" if name == "iron_golem" => {
            set_bit(e, iron_golem::DATA_FLAGS_ID.index, 1, v.flag()?);
        }
        _ => {
            return state::write(e, key, v, now)
                .or_else(|| table::write(e, key, v))
                .or_else(|| figure::write(e, key, v));
        }
    }
    Some(())
}

impl crate::host::GameHost {
    // A value with the riding changes that wait until a running event ends.
    fn with_rides(&self, id: i32, key: &str, v: Val) -> Val {
        match (key, v) {
            ("vehicle", Val::Long(now)) => Val::Long(i64::from(self.vehicle_shown(id, now as i32))),
            ("passengers", Val::Text(now)) => {
                let now = now.split(',').filter_map(|i| i.parse().ok()).collect();
                Val::Text(id_list(&self.riders_shown(id, now)))
            }
            (_, v) => v,
        }
    }

    /// Reads or writes one property.
    pub(crate) fn mob_state(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        use crate::host_ops::Pending;
        let id = r.int().ok_or(-1)?;
        let key = r.str().ok_or(-1)?.to_owned();
        if r.int().ok_or(-1)? == 0 {
            let live = crate::world_access::entity(id, |g, e| read(g, e, &key)).ok_or(-2)?;
            let v = match live {
                Some(v) => v,
                // An entity a plugin spawned this tick waits in the queue.
                None => crate::world_access::game(|g| {
                    self.ops.lock().pending.iter().find_map(|p| match p {
                        Pending::Spawn(_, e) if e.id == id => read(g, e, &key),
                        _ => None,
                    })
                })
                .ok_or(-2)?,
            }
            .ok_or(-1)?;
            self.with_rides(id, &key, v).write(w);
            return Ok(());
        }
        let v = Val::read(r).ok_or(-1)?;
        let ctx = crate::world_access::game(Ctx::of);
        // So does the entity a running event is about.
        if let (false, Some(ctx)) = (riding(&key), &ctx)
            && let Some(done) = crate::lent::with(id, |e| apply_to(e, &key, &v, ctx))
        {
            FX.with(|f| f.borrow_mut().clear());
            return done.ok_or(-1);
        }
        if riding(&key) {
            let other = matches!(key.as_str(), "ride" | "unride")
                .then(|| v.int())
                .flatten();
            let mut ops = self.ops.lock();
            if ops.waits_for(id) || other.is_some_and(|o| ops.waits_for(o)) {
                ops.pending.push(Pending::MobState(id, key, v));
                return Ok(());
            }
        } else if let Some(ctx) = &ctx
            && let Some(done) = self.change_queued(id, |_, e| apply_to(e, &key, &v, ctx))
        {
            // An entity that is not in the world yet makes no sound.
            FX.with(|f| f.borrow_mut().clear());
            return done.ok_or(-1);
        }
        // In the main window the write lands at once.
        match crate::world_access::game_mut(|g| apply(g, id, &key, &v)) {
            Some(Some(())) => Ok(()),
            Some(None) => Err(-1),
            None => {
                self.ops.lock().pending.push(Pending::MobState(id, key, v));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
#[path = "host_species_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "host_species_values_tests.rs"]
mod values_tests;
