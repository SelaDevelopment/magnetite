// Species properties that are one synched data slot or one saved field, by type and name.

use super::Val;
use crate::game::GameEntity;
use magnetite_data::entity_data as ed;
use magnetite_nbt::Tag;
use magnetite_protocol::types::{BlockPos, MetaValue};

/// How a slot value crosses the wire.
#[derive(Clone, Copy)]
enum Enc {
    Bool,
    // An int slot within bounds.
    Int(i32, i32),
    // A byte slot within bounds.
    Byte(i32, i32),
    // One bit of a byte slot.
    Bit(i8),
    // An int slot holding the index of a vanilla name.
    Names(&'static [&'static str]),
    // A byte slot holding the index of a vanilla name.
    ByteNames(&'static [&'static str]),
    // A registry holder slot, sent as the entry key.
    Holder(&'static str, fn(i32) -> MetaValue),
    // A direction slot, sent as the vanilla three dimensional data value.
    Dir,
    // An optional block position slot, sent as x,y,z or empty.
    Pos,
    // An optional entity id slot, sent as the id or minus one.
    EntityId,
    // An optional living entity uuid slot, sent as the uuid or empty.
    Uuid,
}

struct Prop {
    kinds: &'static [&'static str],
    key: &'static str,
    slot: u8,
    enc: Enc,
    // Value when the slot was never set.
    default: i64,
}

const fn p(kinds: &'static [&'static str], key: &'static str, slot: u8, enc: Enc) -> Prop {
    Prop {
        kinds,
        key,
        slot,
        enc,
        default: 0,
    }
}

const fn pd(
    kinds: &'static [&'static str],
    key: &'static str,
    slot: u8,
    enc: Enc,
    default: i64,
) -> Prop {
    Prop {
        kinds,
        key,
        slot,
        enc,
        default,
    }
}

const FISH: &[&str] = &["cod", "salmon", "pufferfish", "tropical_fish", "tadpole"];
const HORSES: &[&str] = &[
    "horse",
    "donkey",
    "mule",
    "llama",
    "trader_llama",
    "skeleton_horse",
    "zombie_horse",
    "camel",
    "camel_husk",
];
const CHESTED: &[&str] = &["donkey", "mule", "llama", "trader_llama"];
const LLAMAS: &[&str] = &["llama", "trader_llama"];
const PIGLINS: &[&str] = &["piglin", "piglin_brute"];
const GUARDIANS: &[&str] = &["guardian", "elder_guardian"];
const NAUTILI: &[&str] = &["nautilus", "zombie_nautilus"];
pub(super) const RAIDERS: &[&str] = &[
    "evoker",
    "illusioner",
    "pillager",
    "ravager",
    "vindicator",
    "witch",
];
const VILLAGERS: &[&str] = &["villager", "wandering_trader"];
const GENES: &[&str] = &[
    "normal",
    "lazy",
    "worried",
    "playful",
    "brown",
    "weak",
    "aggressive",
];

fn wolf_variant(i: i32) -> MetaValue {
    MetaValue::WolfVariant(i)
}
fn wolf_sound(i: i32) -> MetaValue {
    MetaValue::WolfSoundVariant(i)
}
fn cat_variant(i: i32) -> MetaValue {
    MetaValue::CatVariant(i)
}
fn cat_sound(i: i32) -> MetaValue {
    MetaValue::CatSoundVariant(i)
}
fn frog_variant(i: i32) -> MetaValue {
    MetaValue::FrogVariant(i)
}
fn pig_variant(i: i32) -> MetaValue {
    MetaValue::PigVariant(i)
}
fn pig_sound(i: i32) -> MetaValue {
    MetaValue::PigSoundVariant(i)
}
fn cow_variant(i: i32) -> MetaValue {
    MetaValue::CowVariant(i)
}
fn cow_sound(i: i32) -> MetaValue {
    MetaValue::CowSoundVariant(i)
}
fn chicken_variant(i: i32) -> MetaValue {
    MetaValue::ChickenVariant(i)
}
fn chicken_sound(i: i32) -> MetaValue {
    MetaValue::ChickenSoundVariant(i)
}
fn nautilus_variant(i: i32) -> MetaValue {
    MetaValue::ZombieNautilusVariant(i)
}

// Slots of the Bukkit species methods, like the vanilla accessors they read and write.
const PROPS: &[Prop] = &[
    p(
        &["wolf"],
        "variant",
        ed::wolf::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:wolf_variant", wolf_variant),
    ),
    p(
        &["wolf"],
        "sound_variant",
        ed::wolf::DATA_SOUND_VARIANT_ID.index,
        Enc::Holder("minecraft:wolf_sound_variant", wolf_sound),
    ),
    p(
        &["cat"],
        "variant",
        ed::cat::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:cat_variant", cat_variant),
    ),
    p(
        &["cat"],
        "sound_variant",
        ed::cat::DATA_SOUND_VARIANT_ID.index,
        Enc::Holder("minecraft:cat_sound_variant", cat_sound),
    ),
    p(&["cat"], "lying", ed::cat::IS_LYING.index, Enc::Bool),
    p(
        &["cat"],
        "relaxed",
        ed::cat::RELAX_STATE_ONE.index,
        Enc::Bool,
    ),
    p(
        &["frog"],
        "variant",
        ed::frog::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:frog_variant", frog_variant),
    ),
    p(
        &["frog"],
        "tongue_target",
        ed::frog::DATA_TONGUE_TARGET_ID.index,
        Enc::EntityId,
    ),
    p(
        &["pig"],
        "variant",
        ed::pig::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:pig_variant", pig_variant),
    ),
    p(
        &["pig"],
        "sound_variant",
        ed::pig::DATA_SOUND_VARIANT_ID.index,
        Enc::Holder("minecraft:pig_sound_variant", pig_sound),
    ),
    p(
        &["cow"],
        "variant",
        ed::cow::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:cow_variant", cow_variant),
    ),
    p(
        &["cow"],
        "sound_variant",
        ed::cow::DATA_SOUND_VARIANT_ID.index,
        Enc::Holder("minecraft:cow_sound_variant", cow_sound),
    ),
    p(
        &["chicken"],
        "variant",
        ed::chicken::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:chicken_variant", chicken_variant),
    ),
    p(
        &["chicken"],
        "sound_variant",
        ed::chicken::DATA_SOUND_VARIANT_ID.index,
        Enc::Holder("minecraft:chicken_sound_variant", chicken_sound),
    ),
    p(
        &["zombie_nautilus"],
        "variant",
        ed::zombie_nautilus::DATA_VARIANT_ID.index,
        Enc::Holder("minecraft:zombie_nautilus_variant", nautilus_variant),
    ),
    p(
        &["mooshroom"],
        "variant",
        ed::mushroom_cow::DATA_TYPE.index,
        Enc::Names(&["red", "brown"]),
    ),
    p(
        &["axolotl"],
        "variant",
        ed::axolotl::DATA_VARIANT.index,
        Enc::Int(0, 4),
    ),
    p(
        &["axolotl"],
        "from_bucket",
        ed::axolotl::FROM_BUCKET.index,
        Enc::Bool,
    ),
    p(
        FISH,
        "from_bucket",
        ed::abstract_fish::FROM_BUCKET.index,
        Enc::Bool,
    ),
    p(
        &["sulfur_cube"],
        "from_bucket",
        ed::sulfur_cube::FROM_BUCKET.index,
        Enc::Bool,
    ),
    p(
        &["sulfur_cube"],
        "max_fuse",
        ed::sulfur_cube::MAX_FUSE.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["pufferfish"],
        "puff_state",
        ed::pufferfish::PUFF_STATE.index,
        Enc::Int(0, 2),
    ),
    p(
        &["salmon"],
        "variant",
        ed::salmon::DATA_TYPE.index,
        Enc::Names(&["small", "medium", "large"]),
    ),
    p(
        &["tropical_fish"],
        "variant",
        ed::tropical_fish::DATA_ID_TYPE_VARIANT.index,
        Enc::Int(i32::MIN, i32::MAX),
    ),
    p(
        &["fox"],
        "variant",
        ed::fox::DATA_TYPE_ID.index,
        Enc::Names(&["red", "snow"]),
    ),
    p(
        &["fox"],
        "sitting",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(1),
    ),
    p(
        &["fox"],
        "crouching",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(4),
    ),
    p(
        &["fox"],
        "interested",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(8),
    ),
    p(
        &["fox"],
        "leaping",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(16),
    ),
    p(
        &["fox"],
        "sleeping",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(32),
    ),
    p(
        &["fox"],
        "faceplanted",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(64),
    ),
    p(
        &["fox"],
        "defending",
        ed::fox::DATA_FLAGS_ID.index,
        Enc::Bit(-128),
    ),
    p(
        &["fox"],
        "trusted_0",
        ed::fox::DATA_TRUSTED_ID_0.index,
        Enc::Uuid,
    ),
    p(
        &["fox"],
        "trusted_1",
        ed::fox::DATA_TRUSTED_ID_1.index,
        Enc::Uuid,
    ),
    p(
        &["panda"],
        "unhappy_ticks",
        ed::panda::UNHAPPY_COUNTER.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["panda"],
        "sneeze_ticks",
        ed::panda::SNEEZE_COUNTER.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["panda"],
        "eat_ticks",
        ed::panda::EAT_COUNTER.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["panda"],
        "main_gene",
        ed::panda::MAIN_GENE_ID.index,
        Enc::ByteNames(GENES),
    ),
    p(
        &["panda"],
        "hidden_gene",
        ed::panda::HIDDEN_GENE_ID.index,
        Enc::ByteNames(GENES),
    ),
    p(
        &["panda"],
        "sneezing",
        ed::panda::DATA_ID_FLAGS.index,
        Enc::Bit(2),
    ),
    p(
        &["panda"],
        "rolling",
        ed::panda::DATA_ID_FLAGS.index,
        Enc::Bit(4),
    ),
    p(
        &["panda"],
        "sitting",
        ed::panda::DATA_ID_FLAGS.index,
        Enc::Bit(8),
    ),
    p(
        &["panda"],
        "on_back",
        ed::panda::DATA_ID_FLAGS.index,
        Enc::Bit(16),
    ),
    p(
        &["parrot"],
        "variant",
        ed::parrot::DATA_VARIANT_ID.index,
        Enc::Int(0, 4),
    ),
    pd(
        LLAMAS,
        "strength",
        ed::llama::DATA_STRENGTH_ID.index,
        Enc::Int(1, 5),
        1,
    ),
    p(
        LLAMAS,
        "variant",
        ed::llama::DATA_VARIANT_ID.index,
        Enc::Int(0, 3),
    ),
    p(
        CHESTED,
        "carrying_chest",
        ed::abstract_chested_horse::DATA_ID_CHEST.index,
        Enc::Bool,
    ),
    p(
        HORSES,
        "eating_haystack",
        ed::abstract_horse::DATA_ID_FLAGS.index,
        Enc::Bit(16),
    ),
    p(
        HORSES,
        "rearing",
        ed::abstract_horse::DATA_ID_FLAGS.index,
        Enc::Bit(32),
    ),
    p(
        HORSES,
        "mouth_open",
        ed::abstract_horse::DATA_ID_FLAGS.index,
        Enc::Bit(64),
    ),
    p(
        &["ocelot"],
        "trusting",
        ed::ocelot::DATA_TRUSTING.index,
        Enc::Bool,
    ),
    p(
        &["goat"],
        "screaming",
        ed::goat::DATA_IS_SCREAMING_GOAT.index,
        Enc::Bool,
    ),
    p(
        &["goat"],
        "left_horn",
        ed::goat::DATA_HAS_LEFT_HORN.index,
        Enc::Bool,
    ),
    p(
        &["goat"],
        "right_horn",
        ed::goat::DATA_HAS_RIGHT_HORN.index,
        Enc::Bool,
    ),
    p(
        &["dolphin"],
        "got_fish",
        ed::dolphin::GOT_FISH.index,
        Enc::Bool,
    ),
    pd(
        &["dolphin"],
        "moistness",
        ed::dolphin::MOISTNESS_LEVEL.index,
        Enc::Int(i32::MIN, i32::MAX),
        2400,
    ),
    p(
        &["glow_squid"],
        "dark_ticks",
        ed::glow_squid::DATA_DARK_TICKS_REMAINING.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["turtle"],
        "laying_egg",
        ed::turtle::LAYING_EGG.index,
        Enc::Bool,
    ),
    p(
        &["hoglin"],
        "immune_zombification",
        ed::hoglin::DATA_IMMUNE_TO_ZOMBIFICATION.index,
        Enc::Bool,
    ),
    p(
        PIGLINS,
        "immune_zombification",
        ed::abstract_piglin::DATA_IMMUNE_TO_ZOMBIFICATION.index,
        Enc::Bool,
    ),
    p(
        &["piglin"],
        "charging_crossbow",
        ed::piglin::DATA_IS_CHARGING_CROSSBOW.index,
        Enc::Bool,
    ),
    p(
        &["piglin"],
        "dancing",
        ed::piglin::DATA_IS_DANCING.index,
        Enc::Bool,
    ),
    p(
        &["pillager"],
        "charging_crossbow",
        ed::pillager::IS_CHARGING_CROSSBOW.index,
        Enc::Bool,
    ),
    p(
        &["bogged"],
        "sheared",
        ed::bogged::DATA_SHEARED.index,
        Enc::Bool,
    ),
    p(
        &["phantom"],
        "size",
        ed::phantom::ID_SIZE.index,
        Enc::Int(0, 64),
    ),
    p(
        &["shulker"],
        "attach_face",
        ed::shulker::DATA_ATTACH_FACE_ID.index,
        Enc::Dir,
    ),
    pd(
        &["shulker"],
        "color",
        ed::shulker::DATA_COLOR_ID.index,
        Enc::Byte(0, 16),
        16,
    ),
    pd(
        &["snow_golem"],
        "pumpkin",
        ed::snow_golem::DATA_PUMPKIN_ID.index,
        Enc::Bit(16),
        16,
    ),
    p(
        &["bat"],
        "resting",
        ed::bat::DATA_ID_FLAGS.index,
        Enc::Bit(1),
    ),
    p(
        &["vex"],
        "charging",
        ed::vex::DATA_FLAGS_ID.index,
        Enc::Bit(1),
    ),
    p(
        &["ghast"],
        "charging",
        ed::ghast::DATA_IS_CHARGING.index,
        Enc::Bool,
    ),
    p(
        GUARDIANS,
        "moving",
        ed::guardian::DATA_ID_MOVING.index,
        Enc::Bool,
    ),
    p(
        GUARDIANS,
        "laser_target",
        ed::guardian::DATA_ID_ATTACK_TARGET.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        RAIDERS,
        "celebrating",
        ed::raider::IS_CELEBRATING.index,
        Enc::Bool,
    ),
    p(
        &["strider"],
        "shivering",
        ed::strider::DATA_SUFFOCATING.index,
        Enc::Bool,
    ),
    p(
        &["polar_bear"],
        "standing",
        ed::polar_bear::DATA_STANDING_ID.index,
        Enc::Bool,
    ),
    p(
        &["rabbit"],
        "variant",
        ed::rabbit::DATA_TYPE_ID.index,
        Enc::Int(0, 99),
    ),
    pd(
        &["creaking"],
        "can_move",
        ed::creaking::CAN_MOVE.index,
        Enc::Bool,
        1,
    ),
    p(
        &["creaking"],
        "active",
        ed::creaking::IS_ACTIVE.index,
        Enc::Bool,
    ),
    p(
        &["creaking"],
        "home",
        ed::creaking::HOME_POS.index,
        Enc::Pos,
    ),
    p(
        &["allay"],
        "can_duplicate",
        ed::allay::DATA_CAN_DUPLICATE.index,
        Enc::Bool,
    ),
    p(
        NAUTILI,
        "dashing",
        ed::abstract_nautilus::DASH.index,
        Enc::Bool,
    ),
    p(
        &["warden"],
        "anger_level",
        ed::warden::CLIENT_ANGER_LEVEL.index,
        Enc::Int(0, 150),
    ),
    p(
        &["wither"],
        "target_center",
        ed::wither_boss::DATA_TARGET_A.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["wither"],
        "target_left",
        ed::wither_boss::DATA_TARGET_B.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["wither"],
        "target_right",
        ed::wither_boss::DATA_TARGET_C.index,
        Enc::Int(0, i32::MAX),
    ),
    p(
        &["witch"],
        "drinking",
        ed::witch::DATA_USING_ITEM.index,
        Enc::Bool,
    ),
    p(
        &["happy_ghast"],
        "stays_still",
        ed::happy_ghast::STAYS_STILL.index,
        Enc::Bool,
    ),
    p(
        &["mannequin"],
        "immovable",
        ed::mannequin::DATA_IMMOVABLE.index,
        Enc::Bool,
    ),
    p(
        VILLAGERS,
        "unhappy_ticks",
        ed::abstract_villager::DATA_UNHAPPY_COUNTER.index,
        Enc::Int(0, i32::MAX),
    ),
];

/// How a saved field is stored.
#[derive(Clone, Copy)]
enum Tg {
    Bool,
    Int,
    Byte,
    // A block position as three ints, sent as x,y,z or empty.
    Pos,
    // A uuid as four ints, sent as text or empty.
    Uuid,
    // A list of item keys, sent as comma separated keys.
    Items,
}

struct Saved {
    kinds: &'static [&'static str],
    key: &'static str,
    tag: &'static str,
    tg: Tg,
    default: i64,
}

const fn s(
    kinds: &'static [&'static str],
    key: &'static str,
    tag: &'static str,
    tg: Tg,
    default: i64,
) -> Saved {
    Saved {
        kinds,
        key,
        tag,
        tg,
        default,
    }
}

pub(super) const ZOMBIES: &[&str] = &[
    "zombie",
    "husk",
    "drowned",
    "frostbite",
    "zombie_villager",
    "zombified_piglin",
];

// Fields the server keeps with the entity data under the vanilla names, for unmodelled state.
const SAVED: &[Saved] = &[
    s(ZOMBIES, "can_break_doors", "CanBreakDoors", Tg::Bool, 0),
    s(&["piglin"], "cannot_hunt", "CannotHunt", Tg::Bool, 0),
    s(
        &["hoglin"],
        "cannot_be_hunted",
        "CannotBeHunted",
        Tg::Bool,
        0,
    ),
    s(
        &["bee"],
        "cannot_enter_hive_ticks",
        "CannotEnterHiveTicks",
        Tg::Int,
        0,
    ),
    s(
        &["bee"],
        "ticks_since_pollination",
        "TicksSincePollination",
        Tg::Int,
        0,
    ),
    s(
        &["bee"],
        "crops_grown",
        "CropsGrownSincePollination",
        Tg::Int,
        0,
    ),
    s(RAIDERS, "wave", "Wave", Tg::Int, 0),
    s(RAIDERS, "can_join_raid", "CanJoinRaid", Tg::Bool, 0),
    s(RAIDERS, "patrol_leader", "PatrolLeader", Tg::Bool, 0),
    s(RAIDERS, "patrolling", "Patrolling", Tg::Bool, 0),
    s(RAIDERS, "patrol_target", "patrol_target", Tg::Pos, 0),
    s(&["vindicator"], "johnny", "Johnny", Tg::Bool, 0),
    s(&["chicken"], "egg_lay_time", "EggLayTime", Tg::Int, 6000),
    s(
        &["chicken"],
        "chicken_jockey",
        "IsChickenJockey",
        Tg::Bool,
        0,
    ),
    s(&["ghast"], "explosion_power", "ExplosionPower", Tg::Byte, 1),
    s(&["endermite"], "lifetime", "Lifetime", Tg::Int, 0),
    s(&["vex"], "bound", "bound_pos", Tg::Pos, 0),
    s(&["phantom"], "anchor", "anchor_pos", Tg::Pos, 0),
    s(
        HORSES,
        "max_domestication",
        "Bukkit.MaxDomestication",
        Tg::Int,
        100,
    ),
    s(
        &["ender_dragon"],
        "death_ticks",
        "DragonDeathTime",
        Tg::Int,
        0,
    ),
    // Paper fields its own saves keep, the armor stand tick override only once a plugin set it.
    s(
        &["armor_stand"],
        "can_tick",
        "Paper.CanTickOverride",
        Tg::Bool,
        1,
    ),
    s(
        &["slime", "magma_cube", "sulfur_cube"],
        "can_wander",
        "Paper.canWander",
        Tg::Bool,
        1,
    ),
    s(
        &["phantom"],
        "spawning_entity",
        "Paper.SpawningEntity",
        Tg::Uuid,
        0,
    ),
    s(
        &["piglin"],
        "barter_list",
        "Bukkit.BarterList",
        Tg::Items,
        0,
    ),
    s(
        &["piglin"],
        "interest_list",
        "Bukkit.InterestList",
        Tg::Items,
        0,
    ),
];

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

fn prop(e: &GameEntity, key: &str) -> Option<&'static Prop> {
    let k = kind(e);
    PROPS.iter().find(|p| p.key == key && p.kinds.contains(&k))
}

fn saved(e: &GameEntity, key: &str) -> Option<&'static Saved> {
    let k = kind(e);
    SAVED.iter().find(|s| s.key == key && s.kinds.contains(&k))
}

fn holder_id(v: &MetaValue) -> Option<i32> {
    Some(match v {
        MetaValue::WolfVariant(i)
        | MetaValue::WolfSoundVariant(i)
        | MetaValue::CatVariant(i)
        | MetaValue::CatSoundVariant(i)
        | MetaValue::FrogVariant(i)
        | MetaValue::PigVariant(i)
        | MetaValue::PigSoundVariant(i)
        | MetaValue::CowVariant(i)
        | MetaValue::CowSoundVariant(i)
        | MetaValue::ChickenVariant(i)
        | MetaValue::ChickenSoundVariant(i)
        | MetaValue::ZombieNautilusVariant(i) => *i,
        _ => return None,
    })
}

fn full(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// A block position as x,y,z.
pub(super) fn pos_text(p: Option<[i32; 3]>) -> Val {
    Val::Text(p.map_or_else(String::new, |[x, y, z]| format!("{x},{y},{z}")))
}

/// A block position from x,y,z, none inside for an empty text.
pub(super) fn pos_of(v: &Val) -> Option<Option<[i32; 3]>> {
    let s = v.text()?;
    if s.is_empty() {
        return Some(None);
    }
    let parts: Vec<i32> = s
        .split(',')
        .map(|p| p.trim().parse::<i32>())
        .collect::<Result<_, _>>()
        .ok()?;
    (parts.len() == 3).then(|| Some([parts[0], parts[1], parts[2]]))
}

fn number(v: &MetaValue) -> Option<i64> {
    Some(match v {
        MetaValue::Byte(b) => i64::from(*b),
        MetaValue::Int(i) => i64::from(*i),
        MetaValue::Long(l) => *l,
        MetaValue::Boolean(b) => i64::from(*b),
        MetaValue::Direction(d) => i64::from(*d),
        _ => return None,
    })
}

fn read_prop(e: &GameEntity, p: &Prop) -> Option<Val> {
    let cur = e.meta.get(p.slot);
    let num = cur.and_then(number).unwrap_or(p.default);
    Some(match p.enc {
        Enc::Bool => Val::Long(i64::from(num != 0)),
        Enc::Int(..) | Enc::Byte(..) | Enc::Dir => Val::Long(num),
        Enc::Bit(bit) => Val::Long(i64::from(num as i8 & bit != 0)),
        Enc::Names(names) | Enc::ByteNames(names) => {
            Val::Text(full(names.get(num.max(0) as usize).unwrap_or(&names[0])))
        }
        Enc::Holder(reg, _) => {
            let r = magnetite_data::network::registry(reg)?;
            let i = cur.and_then(holder_id).unwrap_or(0);
            Val::Text(r.entries.get(i.max(0) as usize)?.id.clone())
        }
        Enc::Pos => pos_text(match cur {
            Some(MetaValue::OptionalBlockPos(Some(b))) => Some([b.x, b.y, b.z]),
            _ => None,
        }),
        Enc::EntityId => Val::Long(match cur {
            Some(MetaValue::OptionalUnsignedInt(Some(i))) => i64::from(*i),
            _ => -1,
        }),
        Enc::Uuid => Val::Text(match cur {
            Some(MetaValue::OptionalLivingEntity(Some(u))) => u.to_string(),
            _ => String::new(),
        }),
    })
}

fn write_prop(e: &mut GameEntity, p: &Prop, v: &Val) -> Option<()> {
    let value = match p.enc {
        Enc::Bool => MetaValue::Boolean(v.flag()?),
        Enc::Int(lo, hi) => {
            let i = v.int()?;
            if !(lo..=hi).contains(&i) {
                return None;
            }
            MetaValue::Int(i)
        }
        Enc::Byte(lo, hi) => {
            let i = v.int()?;
            if !(lo..=hi).contains(&i) {
                return None;
            }
            MetaValue::Byte(i as i8)
        }
        Enc::Bit(bit) => {
            let cur = e.meta.get(p.slot).and_then(number).unwrap_or(p.default) as i8;
            MetaValue::Byte(if v.flag()? { cur | bit } else { cur & !bit })
        }
        Enc::Dir => MetaValue::Direction(v.int().filter(|d| (0..6).contains(d))?),
        Enc::Names(names) => MetaValue::Int(name_index(names, v)?),
        Enc::ByteNames(names) => MetaValue::Byte(name_index(names, v)? as i8),
        Enc::Holder(reg, make) => {
            let r = magnetite_data::network::registry(reg)?;
            make(r.id_of(&full(v.text()?))? as i32)
        }
        Enc::Pos => MetaValue::OptionalBlockPos(pos_of(v)?.map(|[x, y, z]| BlockPos { x, y, z })),
        Enc::EntityId => {
            let id = v.int()?;
            MetaValue::OptionalUnsignedInt((id >= 0).then_some(id))
        }
        Enc::Uuid => {
            let s = v.text()?;
            MetaValue::OptionalLivingEntity(if s.is_empty() {
                None
            } else {
                Some(uuid::Uuid::parse_str(s).ok()?)
            })
        }
    };
    e.meta.set(p.slot, value);
    Some(())
}

fn name_index(names: &[&str], v: &Val) -> Option<i32> {
    let s = v.text()?;
    let s = s.strip_prefix("minecraft:").unwrap_or(s);
    names.iter().position(|n| *n == s).map(|i| i as i32)
}

/// A saved field, none when the entity data does not have it.
pub(super) fn tag<'a>(e: &'a GameEntity, name: &str) -> Option<&'a Tag> {
    e.nbt_rest.as_ref()?.get(name)
}

/// Keeps a field with the entity data, or drops it for none.
pub(super) fn put_tag(e: &mut GameEntity, name: &str, t: Option<Tag>) {
    match t {
        Some(t) => {
            e.nbt_rest
                .get_or_insert_with(Default::default)
                .insert(name.into(), t);
        }
        None => {
            if let Some(r) = e.nbt_rest.as_mut() {
                r.shift_remove(name);
            }
        }
    }
}

/// A uuid saved as four ints, like vanilla UUIDUtil.
pub(super) fn uuid_tag(u: uuid::Uuid) -> Tag {
    let (hi, lo) = u.as_u64_pair();
    Tag::IntArray(vec![
        (hi >> 32) as i32,
        hi as i32,
        (lo >> 32) as i32,
        lo as i32,
    ])
}

/// The uuid of four saved ints.
pub(super) fn tag_uuid(t: &Tag) -> Option<uuid::Uuid> {
    match t {
        Tag::IntArray(a) if a.len() == 4 => {
            let hi = (u64::from(a[0] as u32) << 32) | u64::from(a[1] as u32);
            let lo = (u64::from(a[2] as u32) << 32) | u64::from(a[3] as u32);
            Some(uuid::Uuid::from_u64_pair(hi, lo))
        }
        _ => None,
    }
}

fn read_saved(e: &GameEntity, s: &Saved) -> Val {
    let t = tag(e, s.tag);
    match s.tg {
        Tg::Pos => pos_text(match t {
            Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
            _ => None,
        }),
        Tg::Bool | Tg::Int | Tg::Byte => Val::Long(t.and_then(Tag::as_i64).unwrap_or(s.default)),
        Tg::Uuid => Val::Text(
            t.and_then(tag_uuid)
                .map_or_else(String::new, |u| u.to_string()),
        ),
        Tg::Items => Val::Text(match t {
            Some(Tag::List(l)) => l
                .iter()
                .filter_map(Tag::as_str)
                .collect::<Vec<_>>()
                .join(","),
            _ => String::new(),
        }),
    }
}

// Item keys of a comma separated text, none when one is not an item.
fn item_keys(v: &Val) -> Option<Vec<Tag>> {
    let mut out = Vec::new();
    for k in v
        .text()?
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        let short = k.strip_prefix("minecraft:").unwrap_or(k);
        magnetite_data::registries::ITEM.id(short)?;
        let key = full(short);
        if !out.contains(&Tag::from(key.as_str())) {
            out.push(Tag::from(key.as_str()));
        }
    }
    Some(out)
}

fn write_saved(e: &mut GameEntity, s: &Saved, v: &Val) -> Option<()> {
    let t = match s.tg {
        Tg::Bool => Some(Tag::from(v.flag()?)),
        Tg::Int => Some(Tag::Int(v.int()?)),
        Tg::Byte => Some(Tag::Byte(v.int()?.clamp(0, 127) as i8)),
        Tg::Pos => pos_of(v)?.map(|p| Tag::IntArray(p.to_vec())),
        Tg::Uuid => match v.text()? {
            "" => None,
            u => Some(uuid_tag(uuid::Uuid::parse_str(u).ok()?)),
        },
        Tg::Items => Some(Tag::List(item_keys(v)?)),
    };
    put_tag(e, s.tag, t);
    Some(())
}

/// Reads a table property, none when the entity has no such property.
pub(super) fn read(e: &GameEntity, key: &str) -> Option<Val> {
    if let Some(p) = prop(e, key) {
        return read_prop(e, p);
    }
    saved(e, key).map(|s| read_saved(e, s))
}

/// Writes a table property, none when the entity has no such property or the value does not fit.
pub(super) fn write(e: &mut GameEntity, key: &str, v: &Val) -> Option<()> {
    if let Some(p) = prop(e, key) {
        return write_prop(e, p, v);
    }
    write_saved(e, saved(e, key)?, v)
}
