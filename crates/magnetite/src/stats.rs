// Player statistics, counters at gameplay hooks, AwardStats and stats/<uuid>.json files.

use crate::game::GameEntity;
use magnetite_data::registries as reg;
use magnetite_protocol::packets::play::{AwardStats, StatEntry};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Stat types in registry order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Mined = 0,
    Crafted = 1,
    Used = 2,
    Broken = 3,
    PickedUp = 4,
    Dropped = 5,
    Killed = 6,
    KilledBy = 7,
    Custom = 8,
}

impl Kind {
    fn registry(self) -> &'static magnetite_data::registry::Registry {
        match self {
            Kind::Mined => &reg::BLOCK,
            Kind::Killed | Kind::KilledBy => &reg::ENTITY_TYPE,
            Kind::Custom => &reg::CUSTOM_STAT,
            _ => &reg::ITEM,
        }
    }
}

/// Counters of one player.
#[derive(Debug, Default)]
pub(crate) struct PlayerStats {
    values: HashMap<(i32, i32), i32>,
    dirty: HashSet<(i32, i32)>,
    veh_last: Option<[f64; 2]>,
    /// Animals this player fed recently, for breeding credit.
    pub fed: Vec<i32>,
    /// Entities this player killed, with where, for raid credit.
    pub kills: Vec<(i32, magnetite_entity::Vec3)>,
}

impl PlayerStats {
    /// Adds to a stat by registry ids.
    pub fn add(&mut self, kind: Kind, value: i32, amount: i32) {
        if amount <= 0 || value < 0 {
            return;
        }
        let key = (kind as i32, value);
        let v = self.values.entry(key).or_insert(0);
        *v = v.saturating_add(amount);
        self.dirty.insert(key);
    }

    /// Current value of a stat.
    pub fn get(&self, kind: Kind, value: i32) -> i32 {
        self.values.get(&(kind as i32, value)).copied().unwrap_or(0)
    }

    /// Sets a stat to a value, like ServerStatsCounter setValue.
    pub fn set(&mut self, kind: Kind, value: i32, amount: i32) {
        if value < 0 {
            return;
        }
        let key = (kind as i32, value);
        self.values.insert(key, amount.max(0));
        self.dirty.insert(key);
    }

    /// Sets a stat to zero.
    pub fn reset(&mut self, kind: Kind, value: i32) {
        let key = (kind as i32, value);
        if self.values.insert(key, 0).is_some() {
            self.dirty.insert(key);
        }
    }

    /// Takes the changed stats as a packet, none when nothing changed.
    pub fn take_packet(&mut self) -> AwardStats {
        let stats = self
            .dirty
            .drain()
            .map(|k| StatEntry {
                stat_type: k.0,
                value: k.1,
                amount: self.values.get(&k).copied().unwrap_or(0),
            })
            .collect();
        AwardStats { stats }
    }

    fn to_json(&self) -> Value {
        let mut types: Map<String, Value> = Map::new();
        for (&(t, v), &amount) in &self.values {
            let Some(kind) = kind_of(t) else { continue };
            let Some(name) = kind.registry().name(v as u32) else {
                continue;
            };
            let Some(tname) = reg::STAT_TYPE.name(t as u32) else {
                continue;
            };
            let m = types
                .entry(tname.to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(m) = m {
                m.insert(name.to_owned(), Value::from(amount));
            }
        }
        let mut root = Map::new();
        root.insert("stats".into(), Value::Object(types));
        root.insert(
            "DataVersion".into(),
            Value::from(magnetite_data::version::DATA_VERSION),
        );
        Value::Object(root)
    }

    fn from_json(v: &Value) -> Self {
        let mut s = Self::default();
        let Some(types) = v.get("stats").and_then(Value::as_object) else {
            return s;
        };
        for (tname, entries) in types {
            let Some(t) = reg::STAT_TYPE.id(tname) else {
                continue;
            };
            let Some(kind) = kind_of(t as i32) else {
                continue;
            };
            let Some(entries) = entries.as_object() else {
                continue;
            };
            for (name, amount) in entries {
                let (Some(id), Some(n)) = (kind.registry().id(name), amount.as_i64()) else {
                    continue;
                };
                s.values.insert((t as i32, id as i32), n as i32);
            }
        }
        // Everything counts as changed so the first request sends it all.
        s.dirty = s.values.keys().copied().collect();
        s
    }
}

fn kind_of(t: i32) -> Option<Kind> {
    Some(match t {
        0 => Kind::Mined,
        1 => Kind::Crafted,
        2 => Kind::Used,
        3 => Kind::Broken,
        4 => Kind::PickedUp,
        5 => Kind::Dropped,
        6 => Kind::Killed,
        7 => Kind::KilledBy,
        8 => Kind::Custom,
        _ => return None,
    })
}

fn path(root: &Path, uuid: uuid::Uuid) -> PathBuf {
    root.join(format!("players/stats/{uuid}.json"))
}

/// Reads the saved stats of a player, empty for a new player.
pub(crate) fn load(root: &Path, uuid: uuid::Uuid) -> PlayerStats {
    crate::textsave::read(&path(root, uuid))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|v| PlayerStats::from_json(&v))
        .unwrap_or_default()
}

/// Writes the stats of a player that is not online, like an offline Bukkit setStatistic.
pub(crate) fn save_offline(root: &Path, uuid: uuid::Uuid, stats: &PlayerStats) {
    crate::textsave::write(path(root, uuid), stats.to_json().to_string());
}

/// The stat type of a registry name such as minecraft:mined.
pub(crate) fn kind_named(name: &str) -> Option<Kind> {
    kind_of(reg::STAT_TYPE.id(name)? as i32)
}

/// Registry id of what a stat counts, a block, item, entity type or custom stat.
pub(crate) fn value_id(kind: Kind, name: &str) -> Option<i32> {
    kind.registry().id(name).map(|v| v as i32)
}

/// Writes the stats of a player.
pub(crate) fn save(root: &Path, e: &GameEntity) {
    let Some(p) = e.player() else { return };
    if p.stats.values.is_empty() {
        return;
    }
    // The write runs on a background thread, the tick only builds the text.
    crate::textsave::write(path(root, e.uuid), p.stats.to_json().to_string());
}

fn stats(e: &mut GameEntity) -> Option<&mut PlayerStats> {
    e.player_mut().map(|p| &mut p.stats)
}

// Adds to a stat of a player entity after the increment event.
fn award(e: &mut GameEntity, kind: Kind, value: i32, amount: i32) {
    let id = e.id;
    if let Some(s) = stats(e) {
        add_for(id, s, kind, value, amount);
    }
}

/// Adds to a stat of a player after the Paper increment event, whose cancel keeps the old value.
pub(crate) fn add_for(id: i32, s: &mut PlayerStats, kind: Kind, value: i32, amount: i32) {
    if amount <= 0 || value < 0 {
        return;
    }
    if crate::player_events::statistic_listening()
        && let Some(key) = kind.registry().name(value as u32)
    {
        let old = s.get(kind, value);
        let new = old.saturating_add(amount);
        if crate::player_events::statistic(id, kind as i32, key, old, new) {
            return;
        }
    }
    s.add(kind, value, amount);
}

/// Adds to a custom stat by name.
pub(crate) fn custom(e: &mut GameEntity, name: &str, amount: i32) {
    if let Some(id) = reg::CUSTOM_STAT.id(name) {
        award(e, Kind::Custom, id as i32, amount);
    }
}

/// Adds to a stat of an item by registry id.
pub(crate) fn item(e: &mut GameEntity, kind: Kind, item: i32, amount: i32) {
    award(e, kind, item, amount);
}

/// Counts a mined block by state.
pub(crate) fn mined(e: &mut GameEntity, state: u32) {
    let id = magnetite_block::state::block_id(state) as i32;
    award(e, Kind::Mined, id, 1);
}

/// Adds to a killed or killed_by stat by entity type name.
pub(crate) fn entity(e: &mut GameEntity, kind: Kind, type_name: &str) {
    if let Some(id) = reg::ENTITY_TYPE.id(type_name) {
        award(e, kind, id as i32, 1);
    }
}

/// Entity type name of a combat attacker from its death message name.
pub(crate) fn attacker_type(c: &magnetite_text::Component) -> Option<String> {
    match &c.content {
        magnetite_text::Content::Translate { key, .. } => {
            let rest = key.strip_prefix("entity.")?;
            let (ns, name) = rest.split_once('.')?;
            Some(format!("{ns}:{name}"))
        }
        magnetite_text::Content::Text(_) => Some("minecraft:player".into()),
        _ => None,
    }
}

/// Counts a death and the entity that caused it.
pub(crate) fn died(e: &mut GameEntity, attacker: Option<&magnetite_text::Component>) {
    custom(e, "minecraft:deaths", 1);
    if let Some(t) = attacker.and_then(attacker_type) {
        entity(e, Kind::KilledBy, &t);
    }
    if let (Some(s), Some(id)) = (stats(e), reg::CUSTOM_STAT.id("minecraft:time_since_death")) {
        s.reset(Kind::Custom, id as i32);
    }
}

/// Counts a kill made by a player.
pub(crate) fn killed(e: &mut GameEntity, type_name: &str) {
    let player = type_name == "minecraft:player";
    custom(
        e,
        if player {
            "minecraft:player_kills"
        } else {
            "minecraft:mob_kills"
        },
        1,
    );
    entity(e, Kind::Killed, type_name);
}

/// Counts damage in tenths of a heart.
pub(crate) fn damage(e: &mut GameEntity, name: &str, amount: f32) {
    custom(e, name, (amount * 10.0).round() as i32);
}

/// Per tick counters, time stats and distance.
pub(crate) fn tick(e: &mut GameEntity) {
    let sneaking = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0
    });
    let (dead, sleeping) = {
        let Some(st) = crate::survival::state(e) else {
            return;
        };
        (st.dead, st.sleeping.is_some())
    };
    custom(e, "minecraft:play_time", 1);
    custom(e, "minecraft:total_world_time", 1);
    if !dead {
        custom(e, "minecraft:time_since_death", 1);
    }
    if sneaking {
        custom(e, "minecraft:sneak_time", 1);
    }
    if !sleeping {
        custom(e, "minecraft:time_since_rest", 1);
    } else if let (Some(s), Some(id)) = (stats(e), reg::CUSTOM_STAT.id("minecraft:time_since_rest"))
    {
        s.reset(Kind::Custom, id as i32);
    }
}

/// Distance stats of one movement step, like Player checkMovementStatistics.
pub(crate) fn moved(e: &mut GameEntity, dx: f64, dy: f64, dz: f64) {
    if e.vehicle.is_some() {
        return;
    }
    let hd = (dx * dx + dz * dz).sqrt();
    let cm = (hd * 100.0).round() as i32;
    let (on_ground, in_water, sprinting) = (
        e.on_ground,
        e.in_water,
        e.player().is_some_and(|p| p.sprinting),
    );
    let sneaking = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0
    });
    let flying = e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::FLYING != 0
    });
    if in_water {
        custom(e, "minecraft:walk_on_water_one_cm", cm);
    } else if on_ground {
        let name = if sprinting {
            "minecraft:sprint_one_cm"
        } else if sneaking {
            "minecraft:crouch_one_cm"
        } else {
            "minecraft:walk_one_cm"
        };
        custom(e, name, cm);
    } else if flying {
        if hd > 0.0 {
            custom(e, "minecraft:fly_one_cm", cm);
        }
    } else if dy < 0.0 {
        custom(e, "minecraft:fall_one_cm", (-dy * 100.0).round() as i32);
    }
}

/// Stat of opening a block menu, by block name without the namespace.
pub(crate) fn opened(e: &mut GameEntity, block: &str) {
    let name = match block {
        "chest" => "open_chest",
        "trapped_chest" => {
            custom(e, "minecraft:trigger_trapped_chest", 1);
            "open_chest"
        }
        "ender_chest" => "open_enderchest",
        "barrel" => "open_barrel",
        "dispenser" => "inspect_dispenser",
        "dropper" => "inspect_dropper",
        "hopper" => "inspect_hopper",
        "furnace" => "interact_with_furnace",
        "blast_furnace" => "interact_with_blast_furnace",
        "smoker" => "interact_with_smoker",
        "crafting_table" => "interact_with_crafting_table",
        "brewing_stand" => "interact_with_brewingstand",
        "beacon" => "interact_with_beacon",
        "anvil" | "chipped_anvil" | "damaged_anvil" => "interact_with_anvil",
        "grindstone" => "interact_with_grindstone",
        "smithing_table" => "interact_with_smithing_table",
        "loom" => "interact_with_loom",
        "stonecutter" => "interact_with_stonecutter",
        "cartography_table" => "interact_with_cartography_table",
        "lectern" => "interact_with_lectern",
        "campfire" | "soul_campfire" => "interact_with_campfire",
        b if b.ends_with("shulker_box") => "open_shulker_box",
        _ => return,
    };
    custom(e, &format!("minecraft:{name}"), 1);
}

/// Stats of using an item on a block with a successful result, by block and held item names.
pub(crate) fn used_on(e: &mut GameEntity, block: &str, held: &str) {
    let name = match block {
        "note_block" => "tune_noteblock",
        "cake" => "eat_cake_slice",
        b if b.ends_with("candle_cake") => "eat_cake_slice",
        "bell" => "bell_ring",
        "flower_pot" if !held.contains("air") => "pot_flower",
        "jukebox" if held.starts_with("music_disc") => "play_record",
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => {
            if matches!(held, "water_bucket" | "lava_bucket" | "powder_snow_bucket") {
                "fill_cauldron"
            } else if held == "bucket" || held == "glass_bottle" {
                "use_cauldron"
            } else if held.starts_with("leather_") {
                "clean_armor"
            } else if held.ends_with("_banner") {
                "clean_banner"
            } else if held.ends_with("shulker_box") {
                "clean_shulker_box"
            } else {
                return;
            }
        }
        _ => return,
    };
    custom(e, &format!("minecraft:{name}"), 1);
}

fn ride_stat(kind: &str) -> Option<&'static str> {
    let k = kind.strip_prefix("minecraft:").unwrap_or(kind);
    Some(match k {
        k if k.contains("minecart") => "minecraft:minecart_one_cm",
        k if k.ends_with("boat") || k.ends_with("raft") => "minecraft:boat_one_cm",
        "pig" => "minecraft:pig_one_cm",
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" | "camel"
        | "camel_husk" => "minecraft:horse_one_cm",
        "strider" => "minecraft:strider_one_cm",
        "happy_ghast" => "minecraft:happy_ghast_one_cm",
        k if k.ends_with("nautilus") => "minecraft:nautilus_one_cm",
        _ => return None,
    })
}

/// Distance ridden in vehicles, counted in the serial phase.
pub(crate) fn vehicle_tick(game: &mut crate::game::Game) {
    let ids: Vec<i32> = game.views.keys().copied().collect();
    for id in ids {
        let Some(e) = game.entities.get_mut(id) else {
            continue;
        };
        let (vehicle, x, z) = (e.vehicle, e.pos.x, e.pos.z);
        let Some(p) = e.player_mut() else { continue };
        let last = p.stats.veh_last;
        p.stats.veh_last = vehicle.map(|_| [x, z]);
        let (Some(v), Some(l)) = (vehicle, last) else {
            continue;
        };
        let cm = ((x - l[0]).hypot(z - l[1]) * 100.0).round() as i32;
        if cm <= 0 || cm > 5000 {
            continue;
        }
        let stat = game
            .entities
            .published(v)
            .and_then(|s| magnetite_data::entities::by_id(s.read().kind))
            .and_then(|t| ride_stat(t.name));
        if let (Some(stat), Some(e)) = (stat, game.entities.get_mut(id)) {
            custom(e, stat, cm);
        }
    }
}

/// Sends the changed stats to the client, for the stats screen.
pub(crate) fn send(e: &mut GameEntity) {
    let Some(p) = e.player_mut() else { return };
    let packet = p.stats.take_packet();
    p.link.send(&packet);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let mut s = PlayerStats::default();
        let jump = reg::CUSTOM_STAT.id("minecraft:jump").unwrap() as i32;
        s.add(Kind::Custom, jump, 5);
        let stone = reg::BLOCK.id("minecraft:stone").unwrap() as i32;
        s.add(Kind::Mined, stone, 2);
        let j = s.to_json();
        assert_eq!(j["stats"]["minecraft:custom"]["minecraft:jump"], 5);
        let back = PlayerStats::from_json(&j);
        assert_eq!(back.get(Kind::Mined, stone), 2);
        assert_eq!(back.dirty.len(), 2);
    }
}
