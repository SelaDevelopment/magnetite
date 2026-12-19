// The entities of a loot roll as loot conditions see them.

use crate::entity::{Body, Entity, Level};
use crate::loot::{LootEntity, MoveFlags};
use crate::mob::equip;
use magnetite_data::entity_data::{entity as base, villager, zombie_villager};
use magnetite_data::registries::VILLAGER_TYPE;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;
use std::sync::OnceLock;

/// What a mob saw of its world on its last tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorldFacts {
    /// Entity type registry id of the vehicle it rode.
    pub vehicle: Option<u32>,
    /// An active raid has its center within ninety six blocks.
    pub near_raid: bool,
    /// The mob drops game rule was off.
    pub no_mob_drops: bool,
}

// How a component value is read from the saved form of its synched data field.
#[derive(Clone, Copy)]
pub(crate) enum Read {
    // The saved string as it is.
    Name,
    // A dye color saved as a byte.
    Dye,
    // An enum saved by its ordinal.
    Ordinal(&'static [&'static str]),
    // A horse variant.
    HorseColor,
    // A rabbit type with its odd ids.
    Rabbit,
}

// Entity components read from synched data.
pub(crate) const SYNCHED: &[(&str, &[&str], &str, Read)] = &[
    ("wolf/variant", &["wolf"], "variant", Read::Name),
    ("wolf/sound_variant", &["wolf"], "sound_variant", Read::Name),
    ("wolf/collar", &["wolf"], "CollarColor", Read::Dye),
    ("cat/variant", &["cat"], "variant", Read::Name),
    ("cat/sound_variant", &["cat"], "sound_variant", Read::Name),
    ("cat/collar", &["cat"], "CollarColor", Read::Dye),
    ("frog/variant", &["frog"], "variant", Read::Name),
    ("pig/variant", &["pig"], "variant", Read::Name),
    ("pig/sound_variant", &["pig"], "sound_variant", Read::Name),
    ("cow/variant", &["cow"], "variant", Read::Name),
    ("cow/sound_variant", &["cow"], "sound_variant", Read::Name),
    ("chicken/variant", &["chicken"], "variant", Read::Name),
    (
        "chicken/sound_variant",
        &["chicken"],
        "sound_variant",
        Read::Name,
    ),
    (
        "zombie_nautilus/variant",
        &["zombie_nautilus"],
        "variant",
        Read::Name,
    ),
    ("mooshroom/variant", &["mooshroom"], "Type", Read::Name),
    ("fox/variant", &["fox"], "Type", Read::Name),
    ("salmon/size", &["salmon"], "type", Read::Name),
    (
        "parrot/variant",
        &["parrot"],
        "Variant",
        Read::Ordinal(&["red_blue", "blue", "green", "yellow_blue", "gray"]),
    ),
    (
        "axolotl/variant",
        &["axolotl"],
        "Variant",
        Read::Ordinal(&["lucy", "wild", "gold", "cyan", "blue"]),
    ),
    (
        "llama/variant",
        &["llama", "trader_llama"],
        "Variant",
        Read::Ordinal(&["creamy", "white", "brown", "gray"]),
    ),
    ("horse/variant", &["horse"], "Variant", Read::HorseColor),
    ("rabbit/variant", &["rabbit"], "RabbitType", Read::Rabbit),
];

pub(crate) const HORSE_COLORS: &[&str] = &[
    "white",
    "creamy",
    "chestnut",
    "brown",
    "black",
    "gray",
    "dark_brown",
];

pub(crate) const RABBITS: &[(i64, &str)] = &[
    (0, "brown"),
    (1, "white"),
    (2, "black"),
    (3, "white_splotched"),
    (4, "gold"),
    (5, "salt"),
    (99, "evil"),
];

const RAIDERS: &[&str] = &[
    "minecraft:pillager",
    "minecraft:vindicator",
    "minecraft:evoker",
    "minecraft:illusioner",
    "minecraft:ravager",
    "minecraft:witch",
];

// Equipment slots by vanilla name and index.
const SLOTS: [(&str, usize); 8] = [
    ("mainhand", equip::MAINHAND),
    ("offhand", equip::OFFHAND),
    ("feet", equip::FEET),
    ("legs", equip::LEGS),
    ("chest", equip::CHEST),
    ("head", equip::HEAD),
    ("body", equip::BODY),
    ("saddle", equip::SADDLE),
];

/// True for a type that joins raids.
pub fn is_raider(kind: u32) -> bool {
    static IDS: OnceLock<Vec<u32>> = OnceLock::new();
    IDS.get_or_init(|| {
        RAIDERS
            .iter()
            .filter_map(|n| magnetite_data::entities::by_name(n).map(|k| k.id))
            .collect()
    })
    .contains(&kind)
}

fn component(read: Read, t: &Tag) -> Option<String> {
    let ordinal =
        |names: &[&str], i: i64| names.get(usize::try_from(i).ok()?).map(|s| s.to_string());
    match read {
        Read::Name => t.as_str().map(str::to_owned),
        Read::Dye => ordinal(&crate::item_info::DYES, t.as_i64()?),
        Read::Ordinal(names) => ordinal(names, t.as_i64()?),
        Read::HorseColor => ordinal(HORSE_COLORS, t.as_i64()? & 255),
        Read::Rabbit => {
            let id = t.as_i64()?;
            RABBITS
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, s)| s.to_string())
        }
    }
}

impl<P> Entity<P> {
    /// Notes the vehicle.
    pub(crate) fn note_loot_world(&mut self, level: &impl Level) {
        let vehicle = self.vehicle.and_then(|v| level.kind_of(v));
        let near_raid = is_raider(self.kind.id) && {
            let p = self.pos;
            let at = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
            level.raid_at(at).is_some_and(|r| r.active)
        };
        let last_player = self.killer().and_then(|p| level.loot_party(p));
        if let Some(m) = self.mob_mut() {
            m.last_player = last_player.map(Box::new);
            m.world_facts = WorldFacts {
                vehicle,
                near_raid,
                no_mob_drops: !level.mob_drops(),
            };
        }
    }

    /// A bit of the shared flags byte.
    pub fn shared_flag(&self, bit: u8) -> bool {
        matches!(
            self.meta.get(base::DATA_SHARED_FLAGS_ID.index),
            Some(MetaValue::Byte(b)) if b & (1 << bit) != 0
        )
    }

    /// The entity as loot conditions see it. Players come without equipment.
    pub fn loot_entity(&self) -> LootEntity {
        let name = self.kind.name;
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let mob = self.mob();
        let living = matches!(self.body, Body::Mob(_) | Body::Player(_));
        let mut e = LootEntity {
            id: self.id,
            kind: name.to_owned(),
            living,
            on_fire: mob.map_or(self.shared_flag(0), |m| m.x.fire_ticks > 0),
            baby: mob.is_some_and(|m| m.x.age < 0)
                || self.synched_saved("IsBaby").and_then(|t| t.as_i64()) == Some(1),
            moving: MoveFlags {
                on_ground: self.on_ground,
                sneaking: self.shared_flag(1),
                sprinting: self.shared_flag(3),
                swimming: self.shared_flag(4),
                flying: false,
                in_water: self.in_water,
                fall_flying: self.shared_flag(7),
            },
            fall_distance: self.fall_distance,
            movement: self.vel.to_array(),
            age: self.age as i32,
            open_water: self.bobber_data().map(|b| b.open_water),
            ..LootEntity::default()
        };
        let Some(m) = mob else {
            return e;
        };
        e.equipment = SLOTS.iter().map(|&(n, i)| (n, self.equipment(i))).collect();
        if short == "sheep" {
            let color = crate::item_info::DYES[m.sheep_color as usize & 15];
            e.components
                .push(("minecraft:sheep/color".into(), color.into()));
            e.sheared = Some(m.sheared);
        }
        for &(id, kinds, key, read) in SYNCHED {
            if kinds.contains(&short)
                && let Some(v) = self.synched_saved(key).and_then(|t| component(read, &t))
            {
                e.components.push((format!("minecraft:{id}"), v));
            }
        }
        let data = match short {
            "villager" => self.meta.get(villager::DATA_VILLAGER_DATA.index),
            "zombie_villager" => self.meta.get(zombie_villager::DATA_VILLAGER_DATA.index),
            _ => None,
        };
        if let Some(MetaValue::VillagerData(d)) = data
            && let Some(kind) = VILLAGER_TYPE.name(d.kind as u32)
        {
            e.components
                .push(("minecraft:villager/variant".into(), kind.to_owned()));
        }
        if matches!(short, "slime" | "magma_cube") {
            e.cube_size = Some(m.x.size);
        }
        if is_raider(self.kind.id) {
            // A captain wears the ominous banner and leads a patrol or a wave.
            let banner = equip::is_ominous_banner(&self.equipment(equip::HEAD));
            let leader = self
                .nbt_rest
                .as_ref()
                .and_then(|r| r.get("PatrolLeader"))
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0);
            e.raider = Some((m.world_facts.near_raid, banner && leader));
        }
        if let Some(kind) = m.world_facts.vehicle.filter(|_| self.vehicle.is_some()) {
            let info = magnetite_data::entities::by_id(kind);
            e.vehicle = Some(Box::new(LootEntity {
                kind: info.map_or("", |k| k.name).to_owned(),
                living: info.is_some_and(|k| k.is_living()),
                ..LootEntity::default()
            }));
        }
        e
    }
}
