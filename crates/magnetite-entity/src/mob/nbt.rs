// Saved data a mob adds on top of the common entity fields.

use super::{Mob, Species};
use crate::entity::Entity;
use crate::item_nbt::{item_from_nbt, item_to_nbt, uuid_from_tag, uuid_tag};
use crate::potion::EffectSpec;
use magnetite_data::entities::EntityTypeInfo;
use magnetite_data::entity_data::{
    abstract_cube_mob, ageable_mob, creeper, mob, pufferfish, sheep, tamable_animal,
};
use magnetite_data::registries::{VILLAGER_PROFESSION, VILLAGER_TYPE};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{
    BlockPos, ComponentPatch, ItemCost, ItemStack, MerchantOffer, MetaValue, VillagerData,
};

fn int(tag: &Compound, key: &str) -> Option<i32> {
    tag.get(key)?.as_i64().map(|v| v as i32)
}

fn flag(tag: &Compound, key: &str) -> Option<bool> {
    tag.get(key)?.as_i64().map(|v| v != 0)
}

fn float(tag: &Compound, key: &str) -> Option<f32> {
    match tag.get(key)? {
        Tag::Float(f) => Some(*f),
        Tag::Double(d) => Some(*d as f32),
        other => other.as_i64().map(|v| v as f32),
    }
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn full(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// True for vanilla AgeableMob types that can be babies and save an age.
pub fn saves_age(name: &str) -> bool {
    matches!(
        short(name),
        "armadillo"
            | "axolotl"
            | "bee"
            | "camel"
            | "camel_husk"
            | "cat"
            | "chicken"
            | "cow"
            | "dolphin"
            | "donkey"
            | "fox"
            | "frog"
            | "glow_squid"
            | "goat"
            | "happy_ghast"
            | "hoglin"
            | "horse"
            | "llama"
            | "magma_cube"
            | "mooshroom"
            | "mule"
            | "nautilus"
            | "ocelot"
            | "panda"
            | "parrot"
            | "pig"
            | "polar_bear"
            | "rabbit"
            | "sheep"
            | "skeleton_horse"
            | "slime"
            | "sniffer"
            | "squid"
            | "strider"
            | "sulfur_cube"
            | "trader_llama"
            | "turtle"
            | "villager"
            | "wandering_trader"
            | "wolf"
            | "zombie_horse"
            | "zombie_nautilus"
    )
}

/// True for vanilla Animal types that fall in love.
pub fn is_animal(name: &str) -> bool {
    matches!(
        short(name),
        "armadillo"
            | "axolotl"
            | "bee"
            | "camel"
            | "camel_husk"
            | "cat"
            | "chicken"
            | "cow"
            | "donkey"
            | "fox"
            | "frog"
            | "goat"
            | "happy_ghast"
            | "hoglin"
            | "horse"
            | "llama"
            | "mooshroom"
            | "mule"
            | "nautilus"
            | "ocelot"
            | "panda"
            | "parrot"
            | "pig"
            | "polar_bear"
            | "rabbit"
            | "sheep"
            | "skeleton_horse"
            | "sniffer"
            | "strider"
            | "trader_llama"
            | "turtle"
            | "wolf"
            | "zombie_horse"
            | "zombie_nautilus"
    )
}

/// True for vanilla TamableAnimal types.
pub fn is_tamable(name: &str) -> bool {
    matches!(
        short(name),
        "cat" | "nautilus" | "parrot" | "wolf" | "zombie_nautilus"
    )
}

// How one synched data slot is written to a save.
#[derive(Clone, Copy)]
enum Field {
    // A registry entry saved by name.
    Holder(&'static str, fn(i32) -> MetaValue),
    Int,
    Byte,
    Bool,
    Long,
    // One bit of a byte slot saved as a boolean.
    Bit(i8),
    // An int slot saved by its name.
    Names(&'static [&'static str]),
    // A byte slot saved by its name.
    ByteNames(&'static [&'static str]),
    // A dye color int slot saved as a byte.
    Dye,
    // A direction slot saved as a byte.
    Face,
    // Armadillo state saved by name.
    Armadillo,
    // Copper weathering saved by name.
    Copper,
    // An optional block state saved as a state compound.
    State,
    // An optional block position saved as three ints.
    Pos,
}

struct Slot {
    kinds: &'static [&'static str],
    key: &'static str,
    index: u8,
    field: Field,
}

const fn slot(kinds: &'static [&'static str], key: &'static str, index: u8, field: Field) -> Slot {
    Slot {
        kinds,
        key,
        index,
        field,
    }
}

const FISH: &[&str] = &["cod", "salmon", "pufferfish", "tropical_fish", "tadpole"];

/// True for zombies of every kind.
pub fn is_zombie(name: &str) -> bool {
    ZOMBIES.contains(&short(name))
}

/// True for fish and tadpoles.
pub(super) fn is_fish(name: &str) -> bool {
    FISH.contains(&short(name))
}

pub(crate) const ZOMBIES: &[&str] = &[
    "zombie",
    "husk",
    "drowned",
    "frostbite",
    "zombie_villager",
    "zombified_piglin",
];
const CHESTED: &[&str] = &["donkey", "mule", "llama", "trader_llama"];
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
const GENES: &[&str] = &[
    "normal",
    "lazy",
    "worried",
    "playful",
    "brown",
    "weak",
    "aggressive",
];

// Variants, colors and flags that live in synched data.
const SLOTS: &[Slot] = &[
    slot(&["wolf"], "CollarColor", 21, Field::Dye),
    slot(
        &["wolf"],
        "variant",
        23,
        Field::Holder("minecraft:wolf_variant", MetaValue::WolfVariant),
    ),
    slot(
        &["wolf"],
        "sound_variant",
        24,
        Field::Holder("minecraft:wolf_sound_variant", MetaValue::WolfSoundVariant),
    ),
    slot(
        &["cat"],
        "variant",
        20,
        Field::Holder("minecraft:cat_variant", MetaValue::CatVariant),
    ),
    slot(&["cat"], "CollarColor", 23, Field::Dye),
    slot(
        &["cat"],
        "sound_variant",
        24,
        Field::Holder("minecraft:cat_sound_variant", MetaValue::CatSoundVariant),
    ),
    slot(
        &["frog"],
        "variant",
        18,
        Field::Holder("minecraft:frog_variant", MetaValue::FrogVariant),
    ),
    slot(
        &["pig"],
        "variant",
        19,
        Field::Holder("minecraft:pig_variant", MetaValue::PigVariant),
    ),
    slot(
        &["pig"],
        "sound_variant",
        20,
        Field::Holder("minecraft:pig_sound_variant", MetaValue::PigSoundVariant),
    ),
    slot(
        &["cow"],
        "variant",
        18,
        Field::Holder("minecraft:cow_variant", MetaValue::CowVariant),
    ),
    slot(
        &["cow"],
        "sound_variant",
        19,
        Field::Holder("minecraft:cow_sound_variant", MetaValue::CowSoundVariant),
    ),
    slot(
        &["chicken"],
        "variant",
        18,
        Field::Holder("minecraft:chicken_variant", MetaValue::ChickenVariant),
    ),
    slot(
        &["chicken"],
        "sound_variant",
        19,
        Field::Holder(
            "minecraft:chicken_sound_variant",
            MetaValue::ChickenSoundVariant,
        ),
    ),
    slot(
        &["zombie_nautilus"],
        "variant",
        21,
        Field::Holder(
            "minecraft:zombie_nautilus_variant",
            MetaValue::ZombieNautilusVariant,
        ),
    ),
    slot(&["mooshroom"], "Type", 18, Field::Names(&["red", "brown"])),
    slot(&["axolotl"], "Variant", 18, Field::Int),
    slot(&["axolotl"], "FromBucket", 20, Field::Bool),
    slot(FISH, "FromBucket", 16, Field::Bool),
    slot(&["pufferfish"], "PuffState", 17, Field::Int),
    slot(
        &["salmon"],
        "type",
        17,
        Field::Names(&["small", "medium", "large"]),
    ),
    slot(&["tropical_fish"], "Variant", 17, Field::Int),
    slot(&["fox"], "Type", 18, Field::Names(&["red", "snow"])),
    slot(&["fox"], "Sitting", 19, Field::Bit(1)),
    slot(&["fox"], "Crouching", 19, Field::Bit(4)),
    slot(&["fox"], "Sleeping", 19, Field::Bit(32)),
    slot(&["panda"], "MainGene", 21, Field::ByteNames(GENES)),
    slot(&["panda"], "HiddenGene", 22, Field::ByteNames(GENES)),
    slot(&["parrot"], "Variant", 20, Field::Int),
    slot(&["horse"], "Variant", 19, Field::Int),
    slot(HORSES, "Tame", 18, Field::Bit(2)),
    slot(HORSES, "Bred", 18, Field::Bit(8)),
    slot(HORSES, "EatingHaystack", 18, Field::Bit(16)),
    slot(CHESTED, "ChestedHorse", 19, Field::Bool),
    slot(&["llama", "trader_llama"], "Strength", 20, Field::Int),
    slot(&["llama", "trader_llama"], "Variant", 21, Field::Int),
    slot(&["camel", "camel_husk"], "LastPoseTick", 20, Field::Long),
    slot(&["rabbit"], "RabbitType", 18, Field::Int),
    slot(&["bee"], "HasStung", 18, Field::Bit(4)),
    slot(&["bee"], "HasNectar", 18, Field::Bit(8)),
    slot(&["ocelot"], "Trusting", 18, Field::Bool),
    slot(&["goat"], "IsScreamingGoat", 18, Field::Bool),
    slot(&["goat"], "HasLeftHorn", 19, Field::Bool),
    slot(&["goat"], "HasRightHorn", 20, Field::Bool),
    slot(&["dolphin"], "GotFish", 18, Field::Bool),
    slot(&["dolphin"], "Moistness", 19, Field::Int),
    slot(&["glow_squid"], "DarkTicksRemaining", 18, Field::Int),
    slot(&["turtle"], "has_egg", 18, Field::Bool),
    slot(&["armadillo"], "state", 18, Field::Armadillo),
    slot(&["hoglin"], "IsImmuneToZombification", 18, Field::Bool),
    slot(
        &["piglin", "piglin_brute"],
        "IsImmuneToZombification",
        16,
        Field::Bool,
    ),
    slot(&["piglin"], "IsBaby", 17, Field::Bool),
    slot(&["zoglin"], "IsBaby", 16, Field::Bool),
    slot(ZOMBIES, "IsBaby", 16, Field::Bool),
    slot(&["bogged"], "sheared", 16, Field::Bool),
    slot(&["phantom"], "size", 16, Field::Int),
    slot(&["shulker"], "AttachFace", 16, Field::Face),
    slot(&["shulker"], "Peek", 17, Field::Byte),
    slot(&["shulker"], "Color", 18, Field::Byte),
    slot(&["iron_golem"], "PlayerCreated", 16, Field::Bit(1)),
    slot(&["snow_golem"], "Pumpkin", 16, Field::Bit(16)),
    slot(&["bat"], "BatFlags", 16, Field::Byte),
    slot(&["copper_golem"], "weather_state", 16, Field::Copper),
    slot(&["enderman"], "carriedBlockState", 16, Field::State),
    slot(&["creaking"], "home_pos", 19, Field::Pos),
    slot(&["sulfur_cube"], "from_bucket", 20, Field::Bool),
    slot(&["wither"], "Invul", 19, Field::Int),
];

const ARMADILLO: &[&str] = &["idle", "rolling", "scared", "unrolling"];
const COPPER: &[&str] = &["unaffected", "exposed", "weathered", "oxidized"];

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

fn named(names: &[&str], i: i32) -> Option<Tag> {
    names.get(i as usize).map(|n| Tag::from(*n))
}

fn index_of(names: &[&str], t: &Tag) -> Option<i32> {
    let s = short(t.as_str()?);
    names.iter().position(|n| *n == s).map(|i| i as i32)
}

// The saved form of one slot.
fn slot_to_tag(field: Field, v: &MetaValue) -> Option<Tag> {
    Some(match (field, v) {
        (Field::Holder(reg, _), v) => {
            let r = magnetite_data::network::registry(reg)?;
            Tag::from(r.entries.get(holder_id(v)? as usize)?.id.as_str())
        }
        (Field::Int, MetaValue::Int(i)) => Tag::Int(*i),
        (Field::Byte, MetaValue::Byte(b)) => Tag::Byte(*b),
        (Field::Bool, MetaValue::Boolean(b)) => Tag::from(*b),
        (Field::Long, MetaValue::Long(l)) => Tag::Long(*l),
        (Field::Bit(bit), MetaValue::Byte(b)) => Tag::from(b & bit != 0),
        (Field::Names(names), MetaValue::Int(i)) => named(names, *i)?,
        (Field::ByteNames(names), MetaValue::Byte(b)) => named(names, *b as i32)?,
        (Field::Dye, MetaValue::Int(i)) => Tag::Byte(*i as i8),
        (Field::Face, MetaValue::Direction(d)) => Tag::Byte(*d as i8),
        (Field::Armadillo, MetaValue::ArmadilloState(s)) => named(ARMADILLO, *s)?,
        (Field::Copper, MetaValue::WeatheringCopperState(s)) => named(COPPER, *s)?,
        (Field::State, MetaValue::OptionalBlockState(s)) if *s != 0 => {
            crate::falling::state_tag(*s as u32)
        }
        (Field::Pos, MetaValue::OptionalBlockPos(Some(p))) => Tag::IntArray(vec![p.x, p.y, p.z]),
        _ => return None,
    })
}

// The synched value of one saved slot.
fn tag_to_slot(field: Field, t: &Tag, cur: Option<&MetaValue>) -> Option<MetaValue> {
    let num = || t.as_i64();
    Some(match field {
        Field::Holder(reg, make) => {
            let r = magnetite_data::network::registry(reg)?;
            make(r.id_of(&full(t.as_str()?))? as i32)
        }
        Field::Int => MetaValue::Int(num()? as i32),
        Field::Byte => MetaValue::Byte(num()? as i8),
        Field::Bool => MetaValue::Boolean(num()? != 0),
        Field::Long => MetaValue::Long(num()?),
        Field::Bit(bit) => {
            let b = match cur {
                Some(MetaValue::Byte(b)) => *b,
                _ => 0,
            };
            MetaValue::Byte(if num()? != 0 { b | bit } else { b & !bit })
        }
        Field::Names(names) => MetaValue::Int(index_of(names, t)?),
        Field::ByteNames(names) => MetaValue::Byte(index_of(names, t)? as i8),
        Field::Dye => MetaValue::Int(num()? as i32 & 15),
        Field::Face => MetaValue::Direction((num()? as i32).clamp(0, 5)),
        Field::Armadillo => MetaValue::ArmadilloState(index_of(ARMADILLO, t)?),
        Field::Copper => MetaValue::WeatheringCopperState(index_of(COPPER, t)?),
        Field::State => MetaValue::OptionalBlockState(crate::falling::state_from_tag(t)? as i32),
        Field::Pos => match t {
            Tag::IntArray(a) if a.len() == 3 => MetaValue::OptionalBlockPos(Some(BlockPos {
                x: a[0],
                y: a[1],
                z: a[2],
            })),
            _ => return None,
        },
    })
}

fn slots_of(name: &str) -> impl Iterator<Item = &'static Slot> + '_ {
    let s = short(name);
    SLOTS.iter().filter(move |sl| sl.kinds.contains(&s))
}

/// A running effect from its saved form.
pub fn saved_effect(t: &Tag) -> Option<EffectSpec> {
    let e = crate::item_nbt::effect_from_nbt(t)?;
    Some(EffectSpec::of_details(e.effect, &e.details))
}

fn cost_tag(c: &ItemCost) -> Tag {
    let s = ItemStack {
        count: c.count,
        item: c.item,
        components: ComponentPatch {
            added: c.components.clone(),
            removed: Vec::new(),
        },
    };
    Tag::Compound(item_to_nbt(&s))
}

fn cost_of(t: &Tag) -> Option<ItemCost> {
    let s = item_from_nbt(t.as_compound()?)?;
    Some(ItemCost {
        item: s.item,
        count: s.count,
        components: s.components.added,
    })
}

pub(super) fn offer_tag(o: &MerchantOffer) -> Tag {
    let mut t = Compound::new();
    t.insert("buy".into(), cost_tag(&o.cost_a));
    if let Some(b) = &o.cost_b {
        t.insert("buyB".into(), cost_tag(b));
    }
    t.insert("sell".into(), Tag::Compound(item_to_nbt(&o.result)));
    // Fields at their default value are left out.
    let ints = [
        ("uses", o.uses, 0),
        ("maxUses", o.max_uses, 4),
        ("specialPrice", o.special_price_diff, 0),
        ("demand", o.demand, 0),
        ("xp", o.xp, 1),
    ];
    for (k, v, default) in ints {
        if v != default {
            t.insert(k.into(), Tag::Int(v));
        }
    }
    if o.price_multiplier != 0.0 {
        t.insert("priceMultiplier".into(), Tag::Float(o.price_multiplier));
    }
    if o.no_orb {
        t.insert("rewardExp".into(), Tag::Byte(0));
    }
    Tag::Compound(t)
}

pub(super) fn offer_of(t: &Tag) -> Option<MerchantOffer> {
    let c = t.as_compound()?;
    let result = item_from_nbt(c.get("sell")?.as_compound()?)?;
    let uses = int(c, "uses").unwrap_or(0);
    let max_uses = int(c, "maxUses").unwrap_or(4);
    Some(MerchantOffer {
        cost_a: cost_of(c.get("buy")?)?,
        result,
        cost_b: c.get("buyB").and_then(cost_of),
        out_of_stock: uses >= max_uses,
        uses,
        max_uses,
        xp: int(c, "xp").unwrap_or(1),
        special_price_diff: int(c, "specialPrice").unwrap_or(0),
        price_multiplier: float(c, "priceMultiplier").unwrap_or(0.0),
        demand: int(c, "demand").unwrap_or(0),
        no_orb: int(c, "rewardExp") == Some(0),
    })
}

fn villager_data_tag(d: &VillagerData) -> Option<Tag> {
    let mut t = Compound::new();
    t.insert("type".into(), Tag::from(VILLAGER_TYPE.name(d.kind as u32)?));
    t.insert(
        "profession".into(),
        Tag::from(VILLAGER_PROFESSION.name(d.profession as u32)?),
    );
    t.insert("level".into(), Tag::Int(d.level));
    Some(Tag::Compound(t))
}

fn villager_data_of(t: &Tag) -> VillagerData {
    let c = t.as_compound();
    let get = |k: &str| c.and_then(|c| c.get(k)).and_then(Tag::as_str);
    VillagerData {
        kind: get("type")
            .and_then(|n| VILLAGER_TYPE.id(n))
            .or_else(|| VILLAGER_TYPE.id("minecraft:plains"))
            .unwrap_or(0) as i32,
        profession: get("profession")
            .and_then(|n| VILLAGER_PROFESSION.id(n))
            .or_else(|| VILLAGER_PROFESSION.id("minecraft:none"))
            .unwrap_or(0) as i32,
        level: c.and_then(|c| int(c, "level")).unwrap_or(1).max(1),
    }
}

// Synched data slot of the villager data.
fn villager_data_slot(name: &str) -> Option<u8> {
    match short(name) {
        "villager" => Some(magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index),
        "zombie_villager" => {
            Some(magnetite_data::entity_data::zombie_villager::DATA_VILLAGER_DATA.index)
        }
        _ => None,
    }
}

impl<P> Entity<P> {
    /// Saved form of one synched data field by its saved key.
    pub(crate) fn synched_saved(&self, key: &str) -> Option<Tag> {
        let s = slots_of(self.kind.name).find(|s| s.key == key)?;
        slot_to_tag(s.field, self.meta.get(s.index)?)
    }

    /// Writes the fields of a mob in the vanilla format.
    pub(crate) fn save_mob(&self, tag: &mut Compound) {
        let Some(m) = self.mob() else {
            return;
        };
        let name = self.kind.name;
        tag.insert("Health".into(), Tag::Float(m.health));
        tag.insert("HurtTime".into(), Tag::Short(m.hurt_time as i16));
        tag.insert("DeathTime".into(), Tag::Short(m.death_time as i16));
        tag.insert("Fire".into(), Tag::Short(m.x.fire_ticks as i16));
        if m.invulnerable_time > 0 {
            tag.insert("invulnerable_time".into(), Tag::Int(m.invulnerable_time));
        }
        tag.insert("Invulnerable".into(), Tag::from(m.invulnerable));
        let effects: Vec<Tag> = self
            .mob_effects
            .iter()
            .map(|e| Tag::Compound(e.to_nbt()))
            .collect();
        if !effects.is_empty() {
            tag.insert("active_effects".into(), Tag::List(effects));
        }
        m.save_equipment(tag);
        self.save_mount_items(tag);
        self.save_carried(tag);
        self.save_mob_attrs(tag);
        tag.insert("PersistenceRequired".into(), Tag::from(m.x.persistent));
        if let Some(burns) = m.x.sun_sensitive {
            tag.insert("Paper.ShouldBurnInDay".into(), Tag::from(burns));
        }
        let mob_flags = match self.meta.get(mob::DATA_MOB_FLAGS_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        tag.insert("LeftHanded".into(), Tag::from(mob_flags & 2 != 0));
        if m.x.no_ai {
            tag.insert("NoAI".into(), Tag::from(true));
        }
        if short(name) == "vex"
            && let Some(left) = m.x.caster.as_ref().and_then(|c| c.life)
        {
            tag.insert("life_ticks".into(), Tag::Int(left));
        }
        if short(name) == "chicken" {
            tag.insert("EggLayTime".into(), Tag::Int(m.egg_time));
        }
        if saves_age(name) {
            tag.insert("Age".into(), Tag::Int(m.x.age));
            tag.insert("ForcedAge".into(), Tag::Int(m.x.forced_age));
            if let Some(MetaValue::Boolean(true)) = self.meta.get(ageable_mob::AGE_LOCKED.index) {
                tag.insert("AgeLocked".into(), Tag::from(true));
            }
        }
        if is_animal(name) {
            tag.insert("InLove".into(), Tag::Int(m.x.love));
        }
        if is_tamable(name) {
            if let Some(MetaValue::OptionalLivingEntity(Some(u))) =
                self.meta.get(tamable_animal::DATA_OWNERUUID_ID.index)
            {
                tag.insert("Owner".into(), uuid_tag(u));
            }
            tag.insert("Sitting".into(), Tag::from(m.x.sitting));
        }
        if let Some(b) = &m.x.bee {
            tag.insert("HasNectar".into(), Tag::from(b.nectar()));
            tag.insert("CannotEnterHiveTicks".into(), Tag::Int(b.barred()));
            tag.insert("TicksSincePollination".into(), Tag::Int(b.dry()));
            tag.insert("CropsGrownSincePollination".into(), Tag::Int(b.crops()));
            let (hive, flower) = b.places();
            if let Some(p) = hive {
                tag.insert("hive_pos".into(), Tag::IntArray(p.to_vec()));
            }
            if let Some(p) = flower {
                tag.insert("flower_pos".into(), Tag::IntArray(p.to_vec()));
            }
        }
        match m.species {
            Species::Cube => {
                tag.insert("Size".into(), Tag::Int(m.x.size - 1));
            }
            Species::Sheep => {
                tag.insert("Color".into(), Tag::Byte(m.sheep_color as i8));
                tag.insert("Sheared".into(), Tag::from(m.sheared));
            }
            Species::Creeper => {
                tag.insert("Fuse".into(), Tag::Short(m.x.max_swell as i16));
                tag.insert("ExplosionRadius".into(), Tag::Byte(m.x.blast_radius as i8));
                tag.insert("ignited".into(), Tag::from(m.x.ignited));
                tag.insert("powered".into(), Tag::from(m.x.powered));
            }
            _ => {}
        }
        if let Some(t) = &m.x.trading {
            if !t.offers.is_empty() {
                let mut offers = Compound::new();
                offers.insert(
                    "Recipes".into(),
                    Tag::List(t.offers.iter().map(offer_tag).collect()),
                );
                tag.insert("Offers".into(), Tag::Compound(offers));
            }
            if short(name) == "villager" {
                tag.insert("Xp".into(), Tag::Int(t.xp));
            }
        }
        if let Some(index) = villager_data_slot(name)
            && let Some(MetaValue::VillagerData(d)) = self.meta.get(index)
            && let Some(t) = villager_data_tag(d)
        {
            tag.insert("VillagerData".into(), t);
        }
        for s in slots_of(name) {
            if let Some(v) = self.meta.get(s.index)
                && let Some(t) = slot_to_tag(s.field, v)
            {
                tag.insert(s.key.into(), t);
            }
        }
        self.save_dragon(tag);
        self.save_species_fields(tag);
        self.save_warden(tag);
        self.save_behaviour(tag);
    }

    /// Reads the fields of a mob saved in the vanilla format.
    pub(crate) fn load_mob(&mut self, tag: &Compound) {
        let name = self.kind.name;
        if let Some(base) = max_health_of(tag) {
            self.m().max_health = base.max(1.0);
        }
        self.load_mob_attrs(tag);
        if let Some(t) = int(tag, "Invul").filter(|_| short(name) == "wither") {
            self.set_wither_charge(t.max(0));
        }
        self.load_dragon(tag);
        if let Some(t) = int(tag, "life_ticks").filter(|_| short(name) == "vex") {
            self.caster().life = Some(t);
        }
        if let Some(t) = int(tag, "EggLayTime") {
            self.set_egg_time(t);
        }
        let m = self.m();
        // Without a saved health the mob starts at its full health.
        m.health = match float(tag, "Health") {
            Some(h) => h.clamp(0.0, m.max_health),
            None => m.max_health,
        };
        if let Some(t) = int(tag, "HurtTime") {
            m.hurt_time = t.max(0);
        }
        if let Some(t) = int(tag, "DeathTime") {
            m.death_time = t.max(0);
        }
        if let Some(l) = int(tag, "InLove") {
            m.x.love = l;
        }
        if let Some(f) = int(tag, "Fire") {
            m.x.fire_ticks = f.max(0);
        }
        if let Some(t) = int(tag, "invulnerable_time") {
            m.invulnerable_time = t.max(0);
        }
        if let Some(i) = flag(tag, "Invulnerable") {
            m.invulnerable = i;
        }
        if let Some(p) = flag(tag, "PersistenceRequired") {
            m.x.persistent = p;
        }
        m.x.sun_sensitive = flag(tag, "Paper.ShouldBurnInDay");
        m.load_equipment(tag);
        if short(name) == "bee" {
            let pos = |k: &str| match tag.get(k) {
                Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
                _ => None,
            };
            let count = |k: &str| tag.get(k).and_then(Tag::as_i64).unwrap_or(0) as i32;
            let bee = m.x.bee.get_or_insert_with(Box::default);
            bee.set_nectar(flag(tag, "HasNectar") == Some(true));
            bee.set_hive(pos("hive_pos"));
            bee.set_flower(pos("flower_pos"));
            bee.set_barred(count("CannotEnterHiveTicks"));
            bee.set_dry(count("TicksSincePollination"));
            bee.set_crops(count("CropsGrownSincePollination"));
        }
        if let Some(a) = flag(tag, "NoAI") {
            m.x.no_ai = a;
        }
        if let Some(c) = int(tag, "Color") {
            m.sheep_color = (c & 15) as u8;
        }
        if let Some(s) = flag(tag, "Sheared") {
            m.sheared = s;
        }
        if let Some(i) = flag(tag, "ignited") {
            m.x.ignited = i;
        }
        if let Some(p) = flag(tag, "powered") {
            m.x.powered = p;
        }
        if let Some(f) = int(tag, "Fuse") {
            m.x.max_swell = f;
        }
        if let Some(r) = int(tag, "ExplosionRadius") {
            m.x.blast_radius = r;
        }
        let species = m.species;
        let health = m.health;
        let (color, sheared, powered, ignited) =
            (m.sheep_color, m.sheared, m.x.powered, m.x.ignited);
        self.meta.init(
            magnetite_data::entity_data::living_entity::DATA_HEALTH_ID.index,
            MetaValue::Float(health),
        );
        match species {
            Species::Sheep => self.meta.init(
                sheep::DATA_WOOL_ID.index,
                MetaValue::Byte((color | if sheared { 16 } else { 0 }) as i8),
            ),
            Species::Creeper => {
                if powered {
                    self.meta
                        .init(creeper::DATA_IS_POWERED.index, MetaValue::Boolean(true));
                }
                if ignited {
                    self.meta
                        .init(creeper::DATA_IS_IGNITED.index, MetaValue::Boolean(true));
                }
            }
            Species::Cube => {
                if let Some(size) = int(tag, "Size") {
                    self.set_cube_size((size + 1).clamp(1, 127));
                    let max = self.m().max_health;
                    let h = if tag.contains_key("Health") {
                        health.min(max)
                    } else {
                        max
                    };
                    self.m().health = h;
                    self.meta.init(
                        magnetite_data::entity_data::living_entity::DATA_HEALTH_ID.index,
                        MetaValue::Float(h),
                    );
                    let size = self.m().x.size;
                    self.meta
                        .init(abstract_cube_mob::ID_SIZE.index, MetaValue::Int(size));
                }
            }
            _ => {}
        }
        if let Some(Tag::List(list)) = tag.get("active_effects") {
            for e in list.iter().filter_map(saved_effect) {
                self.add_mob_effect(e);
            }
        }
        let left = flag(tag, "LeftHanded") == Some(true);
        let flags = match self.meta.get(mob::DATA_MOB_FLAGS_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let flags = if left { flags | 2 } else { flags & !2 };
        self.meta
            .init(mob::DATA_MOB_FLAGS_ID.index, MetaValue::Byte(flags));
        if saves_age(name)
            && let Some(age) = int(tag, "Age")
        {
            self.apply_age(age);
            self.m().x.forced_age = int(tag, "ForcedAge").unwrap_or(0);
        }
        if saves_age(name) && flag(tag, "AgeLocked") == Some(true) {
            self.meta
                .init(ageable_mob::AGE_LOCKED.index, MetaValue::Boolean(true));
        }
        if is_tamable(name) {
            let owner = tag.get("Owner").and_then(uuid_from_tag);
            if let Some(u) = owner {
                self.set_owner_uuid(u);
            }
            if flag(tag, "Sitting") == Some(true) {
                self.m().x.sitting = true;
                self.set_tamable_flag(1, true);
            }
        }
        if let Some(index) = villager_data_slot(name)
            && let Some(t) = tag.get("VillagerData")
        {
            let d = villager_data_of(t);
            if let Some(tr) = self.m().x.trading.as_mut() {
                let prof = VILLAGER_PROFESSION.name(d.profession as u32).unwrap_or("");
                tr.profession = short(prof).to_owned();
                tr.level = d.level.clamp(1, 5);
            }
            self.meta.init(index, MetaValue::VillagerData(d));
        }
        if let Some(tr) = self.m().x.trading.as_mut() {
            if let Some(xp) = int(tag, "Xp") {
                tr.xp = xp.max(0);
            }
            if let Some(Tag::List(list)) = tag
                .get("Offers")
                .and_then(Tag::as_compound)
                .and_then(|o| o.get("Recipes"))
            {
                tr.offers = list.iter().filter_map(offer_of).collect();
            }
        }
        for s in slots_of(name) {
            if let Some(t) = tag.get(s.key)
                && let Some(v) = tag_to_slot(s.field, t, self.meta.get(s.index))
            {
                self.meta.init(s.index, v);
            }
        }
        match short(name) {
            // Saved bats without flags fly.
            "bat" if !tag.is_empty() && !tag.contains_key("BatFlags") => self.set_bat_rests(false),
            "pufferfish" => {
                let state = self.puff_state().min(2);
                self.meta
                    .init(pufferfish::PUFF_STATE.index, MetaValue::Int(state));
            }
            _ => {}
        }
        if short(name) == "drowned"
            && crate::item_info::item_name(self.m().x.equip.slots[0].item) == "trident"
            && !self.m().x.trident
        {
            self.m().x.trident = true;
            self.m().goals.add_trident();
        }
        self.load_species_fields(tag);
        self.load_warden(tag);
        self.load_behaviour(tag);
        self.load_mount_items(tag);
        self.load_carried(tag);
    }

    /// Sets the owner a tamed animal remembers across saves.
    pub fn set_owner_uuid(&mut self, owner: uuid::Uuid) {
        self.meta.set(
            tamable_animal::DATA_OWNERUUID_ID.index,
            MetaValue::OptionalLivingEntity(Some(owner)),
        );
        self.set_tamable_flag(4, true);
    }

    /// The saved owner of a tamed animal.
    pub fn owner_uuid(&self) -> Option<uuid::Uuid> {
        if !is_tamable(self.kind.name) {
            return None;
        }
        match self.meta.get(tamable_animal::DATA_OWNERUUID_ID.index)? {
            MetaValue::OptionalLivingEntity(u) => *u,
            _ => None,
        }
    }
}

// Base max health from the saved attribute list.
fn max_health_of(tag: &Compound) -> Option<f32> {
    let Some(Tag::List(list)) = tag.get("attributes") else {
        return None;
    };
    list.iter()
        .filter_map(Tag::as_compound)
        .find(|a| {
            a.get("id").and_then(Tag::as_str).map(full).as_deref() == Some("minecraft:max_health")
        })
        .and_then(|a| float(a, "base"))
}

impl Mob {
    /// Vanilla mob fields filled in when neither the server nor the load set them.
    pub(crate) fn save_defaults(&self, kind: &EntityTypeInfo, tag: &mut Compound) {
        if self.species == Species::Cube {
            // The squish animation flag is not modelled.
            tag.entry("wasOnGround".into()).or_insert(Tag::from(false));
        }
        if matches!(
            short(kind.name),
            "evoker" | "illusioner" | "pillager" | "ravager" | "vindicator" | "witch"
        ) {
            tag.entry("Wave".into()).or_insert(Tag::Int(0));
            tag.entry("CanJoinRaid".into()).or_insert(Tag::from(false));
            tag.entry("PatrolLeader".into()).or_insert(Tag::from(false));
            tag.entry("Patrolling".into()).or_insert(Tag::from(false));
        }
        let default_max = kind.attribute("max_health").unwrap_or(20.0) as f32;
        // With plugin modifiers the field holds the final value.
        let max_base = self
            .attrs
            .as_ref()
            .map_or(f64::from(self.max_health), |a| a.base("max_health"));
        let list = match tag.get_mut("attributes") {
            Some(Tag::List(l)) => l,
            _ => {
                if (self.max_health - default_max).abs() < 1.0e-4 {
                    return;
                }
                tag.insert("attributes".into(), Tag::List(Vec::new()));
                match tag.get_mut("attributes") {
                    Some(Tag::List(l)) => l,
                    _ => return,
                }
            }
        };
        let found = list.iter_mut().filter_map(|t| match t {
            Tag::Compound(c) => Some(c),
            _ => None,
        });
        let mut done = false;
        for a in found {
            if a.get("id").and_then(Tag::as_str).map(full).as_deref()
                == Some("minecraft:max_health")
            {
                a.insert("base".into(), Tag::Double(max_base));
                done = true;
            }
        }
        if !done && (self.max_health - default_max).abs() >= 1.0e-4 {
            let mut a = Compound::new();
            a.insert("id".into(), Tag::from("minecraft:max_health"));
            a.insert("base".into(), Tag::Double(max_base));
            list.push(Tag::Compound(a));
        }
    }
}
