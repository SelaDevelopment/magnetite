// Trial spawners and vaults of trial chambers.

use super::attached::default_entity;
use crate::behaviour::{Behaviour, UseContext, UseResult};
use crate::level::{EntityRef, Gear, Level, PlayerFacts, Pos, TrackedEntity, center};
use crate::state;
use magnetite_entity::loot::roll_equipment;
use magnetite_entity::{LootContext, Rng, roll_loot, roll_loot_seeded};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Ticks between the item spawners of an ominous spawner.
const ITEM_SPAWNER_TICKS: i64 = 160;

/// Farthest a tracked mob may stray, a block distance like MAX_MOB_TRACKING_DISTANCE.
const MOB_TRACK_RANGE: i64 = 47;

/// Game time of the last tick, a spawner that missed ticks looks its mobs up by uuid again.
const TICKED: &str = "mm_ticked";

/// Ids the tracked mobs had when last seen, in the order of current_mobs.
const MOB_IDS: &str = "mm_mob_ids";

/// Equipment slots by vanilla name, in the order of their indices.
const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

// A number of any width.
fn num(t: Option<&Tag>) -> Option<f64> {
    match t? {
        Tag::Float(f) => Some(f64::from(*f)),
        Tag::Double(d) => Some(*d),
        t => t.as_i64().map(|v| v as f64),
    }
}

// Data and weight of each entry of a weighted list.
fn weighted(t: Option<&Tag>) -> Vec<(&Tag, i32)> {
    let Some(Tag::List(list)) = t else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|e| {
            let e = e.as_compound()?;
            Some((e.get("data")?, num(e.get("weight")).unwrap_or(1.0) as i32))
        })
        .collect()
}

// Settings of one spawner mode.
struct Config {
    spawn_range: i32,
    total: f32,
    simultaneous: f32,
    total_per_player: f32,
    simultaneous_per_player: f32,
    between: i64,
    potentials: Vec<(Compound, i32)>,
    loot: Vec<(String, i32)>,
    items_when_ominous: String,
}

impl Config {
    // A config written inline or read from the registry, both in their saved form.
    fn of(c: &Compound) -> Config {
        let f = |k: &str, d: f32| num(c.get(k)).map_or(d, |x| x as f32);
        let potentials = weighted(c.get("spawn_potentials"))
            .into_iter()
            .filter_map(|(d, w)| Some((d.as_compound()?.clone(), w)))
            .collect();
        let loot = match c.get("loot_tables_to_eject") {
            Some(t) => weighted(Some(t))
                .into_iter()
                .filter_map(|(d, w)| Some((d.as_str()?.to_owned(), w)))
                .collect(),
            None => vec![
                ("minecraft:spawners/trial_chamber/consumables".into(), 1),
                ("minecraft:spawners/trial_chamber/key".into(), 1),
            ],
        };
        Config {
            spawn_range: num(c.get("spawn_range")).map_or(4, |v| v as i32),
            total: f("total_mobs", 6.0),
            simultaneous: f("simultaneous_mobs", 2.0),
            total_per_player: f("total_mobs_added_per_player", 2.0),
            simultaneous_per_player: f("simultaneous_mobs_added_per_player", 1.0),
            between: num(c.get("ticks_between_spawn")).map_or(40, |v| v as i64),
            potentials,
            loot,
            items_when_ominous: c
                .get("items_to_drop_when_ominous")
                .and_then(Tag::as_str)
                .unwrap_or("minecraft:spawners/trial_chamber/items_to_drop_when_ominous")
                .to_owned(),
        }
    }

    // A registry config by id, read once.
    fn named(id: &str) -> Arc<Config> {
        static CACHE: OnceLock<Mutex<HashMap<String, Arc<Config>>>> = OnceLock::new();
        let mut map = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.entry(id.to_owned())
            .or_insert_with(|| Arc::new(Config::of(&trial_config(id))))
            .clone()
    }

    fn target_total(&self, extra: i32) -> i64 {
        (self.total + self.total_per_player * extra as f32).floor() as i64
    }

    fn target_simultaneous(&self, extra: i32) -> usize {
        (self.simultaneous + self.simultaneous_per_player * extra as f32).floor() as usize
    }

    // This config written inline with one entry to spawn, leaving out defaults.
    fn with_spawning(&self, entry: &Compound) -> Compound {
        let mut c = Compound::new();
        if self.spawn_range != 4 {
            c.insert("spawn_range".into(), Tag::Int(self.spawn_range));
        }
        let floats = [
            ("total_mobs", self.total, 6.0),
            ("simultaneous_mobs", self.simultaneous, 2.0),
            ("total_mobs_added_per_player", self.total_per_player, 2.0),
            (
                "simultaneous_mobs_added_per_player",
                self.simultaneous_per_player,
                1.0,
            ),
        ];
        for (k, v, default) in floats {
            if v != default {
                c.insert(k.into(), Tag::Float(v));
            }
        }
        if self.between != 40 {
            c.insert("ticks_between_spawn".into(), Tag::Int(self.between as i32));
        }
        let weighted = |data: Tag, weight: i32| {
            let mut e = Compound::new();
            e.insert("data".into(), data);
            e.insert("weight".into(), Tag::Int(weight));
            Tag::Compound(e)
        };
        c.insert(
            "spawn_potentials".into(),
            Tag::List(vec![weighted(Tag::Compound(entry.clone()), 1)]),
        );
        let default_loot = [
            "minecraft:spawners/trial_chamber/consumables",
            "minecraft:spawners/trial_chamber/key",
        ];
        let loot_default = self.loot.len() == 2
            && self
                .loot
                .iter()
                .zip(default_loot)
                .all(|((t, w), d)| t == d && *w == 1);
        if !loot_default {
            let list = self
                .loot
                .iter()
                .map(|(t, w)| weighted(Tag::String(t.clone()), *w))
                .collect();
            c.insert("loot_tables_to_eject".into(), Tag::List(list));
        }
        if self.items_when_ominous != "minecraft:spawners/trial_chamber/items_to_drop_when_ominous"
        {
            c.insert(
                "items_to_drop_when_ominous".into(),
                Tag::String(self.items_when_ominous.clone()),
            );
        }
        c
    }
}

/// A trial spawner config of the registry in its saved form, empty when there is none.
pub fn trial_config(id: &str) -> Compound {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    let file = format!("trial_spawner/{path}.json");
    match magnetite_data::files::data_json(&file).map(|v| json_to_nbt(&v)) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    }
}

/// Block entity type of trial spawners.
pub const TRIAL_SPAWNER: &str = "minecraft:trial_spawner";

/// Points a trial spawner at one entry. False if not a spawner.
pub fn override_trial_spawner(level: &mut dyn Level, pos: Pos, entry: &Compound) -> bool {
    let Some(be) = level
        .block_entity(pos)
        .filter(|b| b.kind == TRIAL_SPAWNER)
        .cloned()
    else {
        return false;
    };
    let full = FullConfig::of(&be);
    let mut data = Data::load(&be);
    data.reset();
    let now = level.game_time();
    if let Some(be) = level.block_entity_mut(pos) {
        let normal = full.normal.with_spawning(entry);
        let ominous = full.ominous.with_spawning(entry);
        be.data
            .insert("normal_config".into(), Tag::Compound(normal));
        be.data
            .insert("ominous_config".into(), Tag::Compound(ominous));
        data.save(be, now);
    }
    set_state(level, pos, "inactive");
    true
}

// Both modes of a spawner with its cooldown and range.
struct FullConfig {
    normal: Arc<Config>,
    ominous: Arc<Config>,
    cooldown: i64,
    range: i32,
}

impl FullConfig {
    fn of(be: &BlockEntity) -> FullConfig {
        // A config is a registry id or written inline.
        let config = |key: &str| match be.data.get(key) {
            Some(Tag::String(id)) => Config::named(id),
            Some(Tag::Compound(c)) => Arc::new(Config::of(c)),
            _ => Arc::new(Config::of(&Compound::new())),
        };
        FullConfig {
            normal: config("normal_config"),
            ominous: config("ominous_config"),
            cooldown: be
                .data
                .get("target_cooldown_length")
                .and_then(Tag::as_i64)
                .unwrap_or(36000),
            range: be
                .data
                .get("required_player_range")
                .and_then(Tag::as_i64)
                .unwrap_or(14) as i32,
        }
    }

    fn active(&self, ominous: bool) -> &Config {
        if ominous { &self.ominous } else { &self.normal }
    }
}

fn pick<'a, T>(list: &'a [(T, i32)], level: &mut dyn Level) -> Option<&'a T> {
    let total: i32 = list.iter().map(|e| e.1).sum();
    if total <= 0 {
        return None;
    }
    let mut r = level.next_int(total);
    list.iter()
        .find(|e| {
            r -= e.1;
            r < 0
        })
        .map(|e| &e.0)
}

fn uuid_tag(u: u128) -> Tag {
    Tag::IntArray(vec![
        (u >> 96) as i32,
        (u >> 64) as i32,
        (u >> 32) as i32,
        u as i32,
    ])
}

fn uuids(be: &BlockEntity, key: &str) -> Vec<u128> {
    match be.data.get(key) {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(|t| match t {
                Tag::IntArray(a) if a.len() == 4 => Some(
                    (a[0] as u32 as u128) << 96
                        | (a[1] as u32 as u128) << 64
                        | (a[2] as u32 as u128) << 32
                        | a[3] as u32 as u128,
                ),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Bool(b) => Tag::Byte(i8::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i32::try_from(i).map_or(Tag::Long(i), Tag::Int),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_to_nbt).collect()),
        Value::Object(o) => {
            Tag::Compound(o.iter().map(|(k, v)| (k.clone(), json_to_nbt(v))).collect())
        }
        Value::Null => Tag::Byte(0),
    }
}

// A light range of custom spawn rules, a number, a pair or min and max, all light without one.
fn light_range(t: Option<&Tag>) -> (i32, i32) {
    let int = |t: &Tag| t.as_i64().map(|v| v as i32);
    let range = match t {
        None => None,
        Some(Tag::Compound(c)) => c
            .get("min_inclusive")
            .and_then(int)
            .zip(c.get("max_inclusive").and_then(int)),
        Some(Tag::List(l)) if l.len() == 2 => int(&l[0]).zip(int(&l[1])),
        Some(Tag::IntArray(a)) if a.len() == 2 => Some((a[0], a[1])),
        Some(t) => int(t).map(|v| (v, v)),
    };
    range.unwrap_or((0, 15))
}

// True when the light at a block fits the custom spawn rules.
fn custom_rules_hold(level: &dyn Level, rules: &Compound, at: Pos) -> bool {
    let (b0, b1) = light_range(rules.get("block_light_limit"));
    let (s0, s1) = light_range(rules.get("sky_light_limit"));
    let block = level.block_light(at);
    let sky = (level.sky_light(at) - level.sky_darken()).max(0);
    (b0..=b1).contains(&block) && (s0..=s1).contains(&sky)
}

// The gear of an equipment table on a spawned mob.
fn equip_from_table(level: &mut dyn Level, id: i32, table: &Compound) {
    let Some(name) = table.get("loot_table").and_then(Tag::as_str) else {
        return;
    };
    let chance = |slot: usize| match table.get("slot_drop_chances") {
        Some(Tag::Compound(m)) => num(m.get(SLOTS[slot])).map(|v| v as f32),
        t => num(t).map(|v| v as f32),
    };
    let mut rng = Rng::new(level.next_int(i32::MAX) as u64);
    let gear: Gear = roll_equipment(name, &LootContext::default(), &mut rng)
        .into_iter()
        .map(|(slot, s)| (slot, s, chance(slot)))
        .collect();
    if !gear.is_empty() {
        level.equip_entity(id, gear);
    }
}

// The state of a spawner.
struct Data {
    players: Vec<u128>,
    mobs: Vec<(u128, i32)>,
    cooldown_end: i64,
    next_spawn: i64,
    total: i64,
    spawn_data: Option<Compound>,
    ejecting: Option<String>,
    // Clients must see the new data.
    updated: bool,
}

impl Data {
    fn load(be: &BlockEntity) -> Data {
        let long = |key: &str, old: &str| {
            be.data
                .get(key)
                .or_else(|| be.data.get(old))
                .and_then(Tag::as_i64)
                .unwrap_or(0)
        };
        let ids = match be.data.get(MOB_IDS) {
            Some(Tag::IntArray(a)) => a.clone(),
            _ => Vec::new(),
        };
        let mobs = uuids(be, "current_mobs")
            .into_iter()
            .enumerate()
            .map(|(i, u)| (u, ids.get(i).copied().unwrap_or(0)))
            .collect();
        Data {
            players: uuids(be, "registered_players"),
            mobs,
            cooldown_end: long("cooldown_ends_at", "mm_cooldown_end"),
            next_spawn: long("next_mob_spawns_at", "mm_next"),
            total: long("total_mobs_spawned", "mm_total"),
            spawn_data: match be.data.get("spawn_data") {
                Some(Tag::Compound(c)) => Some(c.clone()),
                _ => None,
            },
            ejecting: be
                .data
                .get("ejecting_loot_table")
                .and_then(Tag::as_str)
                .map(str::to_owned),
            updated: false,
        }
    }

    fn save(&self, be: &mut BlockEntity, now: i64) {
        for old in [
            "mm_total",
            "mm_next",
            "mm_cooldown_end",
            "mm_eject_next",
            "mm_players",
        ] {
            be.data.shift_remove(old);
        }
        let list = |l: &mut dyn Iterator<Item = u128>| Tag::List(l.map(uuid_tag).collect());
        let d = &mut be.data;
        d.insert(
            "registered_players".into(),
            list(&mut self.players.iter().copied()),
        );
        d.insert(
            "current_mobs".into(),
            list(&mut self.mobs.iter().map(|m| m.0)),
        );
        d.insert("cooldown_ends_at".into(), Tag::Long(self.cooldown_end));
        d.insert("next_mob_spawns_at".into(), Tag::Long(self.next_spawn));
        d.insert("total_mobs_spawned".into(), Tag::Int(self.total as i32));
        match &self.spawn_data {
            Some(c) => d.insert("spawn_data".into(), Tag::Compound(c.clone())),
            None => d.shift_remove("spawn_data"),
        };
        match &self.ejecting {
            Some(t) => d.insert("ejecting_loot_table".into(), Tag::String(t.clone())),
            None => d.shift_remove("ejecting_loot_table"),
        };
        d.insert(
            MOB_IDS.into(),
            Tag::IntArray(self.mobs.iter().map(|m| m.1).collect()),
        );
        d.insert(TICKED.into(), Tag::Long(now));
    }

    fn reset_statistics(&mut self) {
        self.players.clear();
        self.total = 0;
        self.next_spawn = 0;
        self.cooldown_end = 0;
    }

    fn reset(&mut self) {
        self.mobs.clear();
        self.spawn_data = None;
        self.reset_statistics();
    }

    // The mob the spawner shows and spawns next, picked when missing.
    fn next_spawn_data(&mut self, level: &mut dyn Level, cfg: &Config) -> &Compound {
        if self.spawn_data.is_none() {
            let data = pick(&cfg.potentials, level).cloned().unwrap_or_else(|| {
                let mut empty = Compound::new();
                empty.insert("entity".into(), Tag::Compound(Compound::new()));
                empty
            });
            self.spawn_data = Some(data);
            self.updated = true;
        }
        self.spawn_data.get_or_insert_with(Compound::new)
    }

    fn entity_id(data: &Compound) -> Option<&str> {
        match data.get("entity") {
            Some(Tag::Compound(e)) => e.get("id").and_then(Tag::as_str),
            _ => None,
        }
    }

    fn has_mob_to_spawn(&mut self, level: &mut dyn Level, cfg: &Config) -> bool {
        let named = Data::entity_id(self.next_spawn_data(level, cfg)).is_some();
        named || !cfg.potentials.is_empty()
    }

    // Drops mobs that are gone, dead, in another world or too far.
    fn untrack(&mut self, level: &dyn Level, pos: Pos, fresh: bool) -> (bool, Vec<TrackedEntity>) {
        let lookup: Vec<u128> = self
            .mobs
            .iter()
            .filter(|m| fresh || m.1 <= 0)
            .map(|m| m.0)
            .collect();
        let mut found = if lookup.is_empty() {
            Vec::new()
        } else {
            level.find_uuids(&lookup)
        };
        let mut kept = Vec::with_capacity(self.mobs.len());
        let mut seen = Vec::with_capacity(self.mobs.len());
        for &(uuid, id) in &self.mobs {
            let now = if fresh || id <= 0 {
                let i = lookup.iter().position(|u| *u == uuid).unwrap_or(0);
                found.get_mut(i).and_then(Option::take)
            } else {
                level.tracked_entity(id, uuid)
            };
            let Some(e) =
                now.filter(|e| e.alive && block_dist_sqr(e.pos, pos) <= MOB_TRACK_RANGE.pow(2))
            else {
                continue;
            };
            kept.push((uuid, e.id));
            seen.push(e);
        }
        let lost = kept.len() != self.mobs.len();
        self.mobs = kept;
        (lost, seen)
    }
}

// Squared distance of the block an entity stands in to a block.
fn block_dist_sqr(at: [f64; 3], pos: Pos) -> i64 {
    (0..3)
        .map(|i| (at[i].floor() as i64 - pos[i] as i64).pow(2))
        .sum()
}

fn set_state(level: &mut dyn Level, pos: Pos, name: &str) {
    let s = level.block(pos);
    if state::prop(s, "trial_spawner_state") != Some(name) {
        crate::update::set_block(
            level,
            pos,
            state::with(s, "trial_spawner_state", name),
            crate::level::flags::ALL,
        );
    }
}

/// Packed block position, for the detection throttle.
fn as_long(pos: Pos) -> i64 {
    ((pos[0] as i64 & 0x3ff_ffff) << 38)
        | (pos[1] as i64 & 0xfff)
        | ((pos[2] as i64 & 0x3ff_ffff) << 12)
}

// True when the ray from the eyes hits the spawner before any other block.
fn in_sight(level: &dyn Level, spawner: Pos, from: [f64; 3]) -> bool {
    let to = center(spawner);
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let mut cell = [
        from[0].floor() as i32,
        from[1].floor() as i32,
        from[2].floor() as i32,
    ];
    let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
    let mut t_max = [f64::INFINITY; 3];
    let mut t_delta = [f64::INFINITY; 3];
    for i in 0..3 {
        if d[i] != 0.0 {
            let edge = if d[i] > 0.0 {
                cell[i] as f64 + 1.0
            } else {
                cell[i] as f64
            };
            t_max[i] = (edge - from[i]) / d[i];
            t_delta[i] = 1.0 / d[i].abs();
        }
    }
    for _ in 0..256 {
        if cell == spawner {
            return true;
        }
        if ray_hits_block(level.block(cell), cell, from, d) {
            return false;
        }
        let i = if t_max[0] < t_max[1] {
            if t_max[0] < t_max[2] { 0 } else { 2 }
        } else if t_max[1] < t_max[2] {
            1
        } else {
            2
        };
        if t_max[i] > 1.0 {
            return true;
        }
        cell[i] += step[i];
        t_max[i] += t_delta[i];
    }
    true
}

// True when the segment crosses a collision box of the block in a cell.
fn ray_hits_block(state: u32, cell: Pos, from: [f64; 3], d: [f64; 3]) -> bool {
    magnetite_data::blocks::collision_boxes(state)
        .iter()
        .any(|b| {
            let (mut t0, mut t1) = (0.0f64, 1.0f64);
            (0..3).all(|i| {
                let lo = cell[i] as f64 + b[i];
                let hi = cell[i] as f64 + b[i + 3];
                if d[i] == 0.0 {
                    return from[i] >= lo && from[i] <= hi;
                }
                let (a, c) = ((lo - from[i]) / d[i], (hi - from[i]) / d[i]);
                t0 = t0.max(a.min(c));
                t1 = t1.min(a.max(c));
                t0 <= t1
            })
        })
}

// Players a spawner detects.
fn detect(level: &dyn Level, pos: Pos, range: f64, sight: bool) -> Vec<(i32, PlayerFacts)> {
    let c = center(pos);
    let r = range + 1.0;
    level
        .entities_in_box(
            [c[0] - r, c[1] - r, c[2] - r],
            [c[0] + r, c[1] + r, c[2] + r],
        )
        .into_iter()
        .filter(|e| e.kind == "minecraft:player")
        .filter_map(|e| {
            let f = level.player_facts(e.id)?;
            let ok = (block_dist_sqr(e.pos, pos) as f64) < range * range
                && !f.creative
                && !f.spectator
                && (!sight || in_sight(level, pos, f.eye));
            ok.then_some((e.id, f))
        })
        .collect()
}

// The player that makes a spawner ominous, trial omen first.
fn ominous_player(seen: &[(i32, PlayerFacts)]) -> Option<(i32, PlayerFacts)> {
    seen.iter()
        .find(|(_, f)| f.trial_omen)
        .or_else(|| seen.iter().rev().find(|(_, f)| f.bad_omen.is_some()))
        .copied()
}

// One spawner tick, the state it is in and what it holds.
struct Tick<'a> {
    pos: Pos,
    now: i64,
    state: &'a str,
    ominous: bool,
    full: FullConfig,
    data: Data,
    mobs: Vec<TrackedEntity>,
}

impl Tick<'_> {
    fn can_spawn(level: &dyn Level) -> bool {
        level.rule("spawner_blocks_work") != 0
            && level.rule("difficulty") != 0
            && level.rule("spawn_mobs") != 0
    }

    // Once a second.
    fn detect_players(&mut self, level: &mut dyn Level) {
        if (as_long(self.pos) + self.now) % 20 != 0 {
            return;
        }
        let cooldown = self.state == "cooldown";
        if cooldown && self.ominous {
            return;
        }
        let range = f64::from(self.full.range);
        let seen = detect(level, self.pos, range, true);
        let mut became = false;
        if !self.ominous
            && let Some((player, facts)) = ominous_player(&seen)
        {
            if !facts.trial_omen {
                level.trial_omen(player);
            }
            level.level_event(3020, facts.eye.map(|v| v.floor() as i32), 0);
            self.apply_ominous(level);
            became = true;
        }
        if cooldown && !became {
            return;
        }
        let found = if self.data.players.is_empty() {
            seen
        } else {
            detect(level, self.pos, range, false)
        };
        let mut added = false;
        for (_, f) in found {
            if !self.data.players.contains(&f.uuid) {
                self.data.players.push(f.uuid);
                added = true;
            }
        }
        if added {
            self.data.next_spawn = self.data.next_spawn.max(self.now + 40);
            if !became {
                let event = if self.ominous { 3019 } else { 3013 };
                level.level_event(event, self.pos, self.data.players.len() as i32);
            }
        }
    }

    // The old wave burns and each mob first drops preserved gear.
    fn apply_ominous(&mut self, level: &mut dyn Level) {
        let lit = state::with(level.block(self.pos), "ominous", "true");
        crate::update::set_block(level, self.pos, lit, crate::level::flags::ALL);
        level.level_event(3020, self.pos, 1);
        self.ominous = true;
        for e in &self.mobs {
            level.level_event(3012, e.pos.map(|v| v.floor() as i32), 0);
            level.drop_preserved_equipment(e.id);
            level.discard_entity(e.id);
        }
        self.data.updated = true;
        if !self.full.ominous.potentials.is_empty() {
            self.data.spawn_data = None;
        }
        self.data.total = 0;
        self.data.mobs.clear();
        self.mobs.clear();
        self.data.next_spawn = self.now + self.full.ominous.between;
        self.data.cooldown_end = self.now + ITEM_SPAWNER_TICKS;
    }

    // Returns the next state.
    fn next(&mut self, level: &mut dyn Level) -> &'static str {
        let ominous = self.ominous;
        match self.state {
            "inactive" => {
                let cfg = self.full.active(ominous);
                if Data::entity_id(self.data.next_spawn_data(level, cfg)).is_some() {
                    "waiting_for_players"
                } else {
                    "inactive"
                }
            }
            "waiting_for_players" => {
                if !Tick::can_spawn(level) {
                    self.data.reset_statistics();
                    "waiting_for_players"
                } else if !self.data.has_mob_to_spawn(level, self.full.active(ominous)) {
                    "inactive"
                } else {
                    self.detect_players(level);
                    if self.data.players.is_empty() {
                        "waiting_for_players"
                    } else {
                        "active"
                    }
                }
            }
            "active" => self.active(level),
            "waiting_for_reward_ejection" => {
                let started = self.data.cooldown_end - self.full.cooldown;
                if self.now as f32 >= started as f32 + 40.0 {
                    level.sound(
                        center(self.pos),
                        "minecraft:block.trial_spawner.open_shutter",
                        1.0,
                        1.0,
                    );
                    "ejecting_reward"
                } else {
                    "waiting_for_reward_ejection"
                }
            }
            "ejecting_reward" => {
                let started = self.data.cooldown_end - self.full.cooldown;
                if (self.now - started) as f32 % 30.0 != 0.0 {
                    "ejecting_reward"
                } else if self.data.players.is_empty() {
                    level.sound(
                        center(self.pos),
                        "minecraft:block.trial_spawner.close_shutter",
                        1.0,
                        1.0,
                    );
                    self.data.ejecting = None;
                    "cooldown"
                } else {
                    if self.data.ejecting.is_none() {
                        let cfg = self.full.active(ominous);
                        self.data.ejecting = pick(&cfg.loot, level).cloned();
                    }
                    if let Some(table) = self.data.ejecting.clone() {
                        eject(level, self.pos, &table);
                    }
                    self.data.players.remove(0);
                    "ejecting_reward"
                }
            }
            _ => {
                // Cooldown, only an omen wakes the spawner before it ends.
                self.detect_players(level);
                if !self.data.players.is_empty() {
                    self.data.total = 0;
                    self.data.next_spawn = 0;
                    "active"
                } else if self.now >= self.data.cooldown_end {
                    let calm = state::with(level.block(self.pos), "ominous", "false");
                    crate::update::set_block(level, self.pos, calm, crate::level::flags::ALL);
                    self.ominous = false;
                    self.data.reset();
                    "waiting_for_players"
                } else {
                    "cooldown"
                }
            }
        }
    }

    // The active state, waves of mobs until the total is spawned and all of them are gone.
    fn active(&mut self, level: &mut dyn Level) -> &'static str {
        // The mode at the start of the tick sets the wave numbers.
        let was_ominous = self.ominous;
        if !Tick::can_spawn(level) {
            self.data.reset_statistics();
            return "waiting_for_players";
        }
        if !self
            .data
            .has_mob_to_spawn(level, self.full.active(was_ominous))
        {
            return "inactive";
        }
        let extra = (self.data.players.len() as i32 - 1).max(0);
        self.detect_players(level);
        if self.ominous {
            self.item_spawner(level);
        }
        let cfg = self.full.active(was_ominous);
        if self.data.total >= cfg.target_total(extra) {
            if self.data.mobs.is_empty() {
                self.data.cooldown_end = self.now + self.full.cooldown;
                self.data.total = 0;
                self.data.next_spawn = 0;
                return "waiting_for_reward_ejection";
            }
        } else if self.now >= self.data.next_spawn
            && self.data.mobs.len() < cfg.target_simultaneous(extra)
            && let Some(mob) = self.spawn_mob(level)
        {
            let cfg = self.full.active(was_ominous);
            self.data.mobs.push(mob);
            self.data.total += 1;
            self.data.next_spawn = self.now + cfg.between;
            if let Some(next) = pick(&cfg.potentials, level) {
                self.data.spawn_data = Some(next.clone());
                self.data.updated = true;
            }
        }
        "active"
    }

    // One try a tick. A spawn a plugin cancels counts for nothing.
    fn spawn_mob(&mut self, level: &mut dyn Level) -> Option<(u128, i32)> {
        let cfg = self.full.active(self.ominous);
        let range = f64::from(cfg.spawn_range);
        let data = self.data.next_spawn_data(level, cfg).clone();
        let Some(Tag::Compound(entity)) = data.get("entity") else {
            return None;
        };
        let kind = Data::entity_id(&data)?.to_owned();
        let p = self.pos;
        let at = match entity.get("Pos") {
            Some(Tag::List(l)) if l.len() == 3 => {
                let f = |i: usize| match &l[i] {
                    Tag::Double(d) => *d,
                    t => t.as_i64().unwrap_or(0) as f64,
                };
                [f(0), f(1), f(2)]
            }
            _ => {
                let x = p[0] as f64 + (level.next_double() - level.next_double()) * range + 0.5;
                let y = (p[1] + level.next_int(3) - 1) as f64;
                let z = p[2] as f64 + (level.next_double() - level.next_double()) * range + 0.5;
                [x, y, z]
            }
        };
        let info = magnetite_data::entities::by_name(&kind)?;
        let half = f64::from(info.width) / 2.0;
        let lo = [at[0] - half, at[1], at[2] - half];
        let hi = [at[0] + half, at[1] + f64::from(info.height), at[2] + half];
        if collides(level, lo, hi) || !in_sight(level, p, at) {
            return None;
        }
        let block = at.map(|v| v.floor() as i32);
        if let Some(Tag::Compound(rules)) = data.get("custom_spawn_rules")
            && !custom_rules_hold(level, rules, block)
        {
            return None;
        }
        let yaw = level.next_float() * 360.0;
        if info.is_living() && wet(level, lo, hi) {
            return None;
        }
        let u = (level.next_int(i32::MAX) as u128) << 96
            | (level.next_int(i32::MAX) as u128) << 64
            | (level.next_int(i32::MAX) as u128) << 32
            | level.next_int(i32::MAX) as u128;
        let u = u & !(0xf000 << 64) | (0x4000 << 64);
        let mut tag = entity.clone();
        tag.shift_remove("id");
        tag.shift_remove("Pos");
        tag.insert("UUID".into(), uuid_tag(u));
        tag.insert(
            "Rotation".into(),
            Tag::List(vec![Tag::Float(yaw), Tag::Float(0.0)]),
        );
        tag.insert("PersistenceRequired".into(), Tag::Byte(1));
        let id = level.spawn_entity_tracked(&kind, at, tag)?;
        if info.is_living()
            && id > 0
            && let Some(Tag::Compound(table)) = data.get("equipment")
        {
            equip_from_table(level, id, table);
        }
        let flame = i32::from(self.ominous);
        level.level_event(3011, p, flame);
        level.level_event(3012, block, flame);
        Some((u, id))
    }

    // An item spawner above a detected player or tracked mob.
    fn item_spawner(&mut self, level: &mut dyn Level) {
        let table = self.full.ominous.items_when_ominous.clone();
        let items = dispensing(level, &table, self.pos);
        let Some(item) = pick(&items, level).cloned() else {
            return;
        };
        if self.now < self.data.cooldown_end {
            return;
        }
        let c = center(self.pos);
        let range = f64::from(self.full.range);
        let near =
            |p: [f64; 3]| (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f64>() <= range * range;
        let players: Vec<EntityRef> = level
            .entities_in_box(
                [c[0] - range, c[1] - range, c[2] - range],
                [c[0] + range, c[1] + range, c[2] + range],
            )
            .into_iter()
            .filter(|e| {
                level.player_facts(e.id).is_some_and(|f| {
                    self.data.players.contains(&f.uuid) && !f.creative && !f.spectator
                }) && near(e.pos)
            })
            .collect();
        if players.is_empty() {
            return;
        }
        let mobs: Vec<([f64; 3], &str)> = self
            .mobs
            .iter()
            .filter(|e| e.alive && near(e.pos))
            .map(|e| (e.pos, e.kind.as_str()))
            .collect();
        let pool: Vec<([f64; 3], &str)> = if level.next_int(2) != 0 {
            mobs
        } else {
            players.iter().map(|e| (e.pos, e.kind.as_str())).collect()
        };
        let target = match pool.len() {
            0 => return,
            1 => pool[0],
            n => pool[level.next_int(n as i32) as usize],
        };
        let height = magnetite_data::entities::by_name(target.1).map_or(1.8, |k| k.height as f64);
        let top = target.0[1] + height + 2.0 + level.next_int(4) as f64;
        let hit = clip_up(level, target.0, top);
        let at = [
            hit[0] as f64 + 0.5,
            hit[1] as f64 - 0.5,
            hit[2] as f64 + 0.5,
        ];
        let below = [hit[0], hit[1] - 1, hit[2]];
        if !magnetite_data::blocks::collision_boxes(level.block(below)).is_empty() {
            return;
        }
        let mut data = Compound::new();
        data.insert(
            "item".into(),
            Tag::Compound(magnetite_entity::item_to_nbt(&item)),
        );
        let after = 60 + level.next_int(61) as i64;
        data.insert("spawn_item_after_ticks".into(), Tag::Long(after));
        level.spawn_entity("minecraft:ominous_item_spawner", at, data);
        let pitch = (level.next_float() - level.next_float()) * 0.2 + 1.0;
        level.sound(
            at,
            "minecraft:block.trial_spawner.spawn_item_begin",
            1.0,
            pitch,
        );
        self.data.cooldown_end = self.now + ITEM_SPAWNER_TICKS;
    }
}

// A block collision box overlaps the box.
fn collides(level: &dyn Level, lo: [f64; 3], hi: [f64; 3]) -> bool {
    let (x0, y0, z0) = (
        lo[0].floor() as i32 - 1,
        lo[1].floor() as i32 - 1,
        lo[2].floor() as i32 - 1,
    );
    let (x1, y1, z1) = (
        hi[0].floor() as i32 + 1,
        hi[1].floor() as i32 + 1,
        hi[2].floor() as i32 + 1,
    );
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let cell = [x as f64, y as f64, z as f64];
                let hit = magnetite_data::blocks::collision_boxes(level.block([x, y, z]))
                    .iter()
                    .any(|b| (0..3).all(|i| cell[i] + b[i] < hi[i] && cell[i] + b[i + 3] > lo[i]));
                if hit {
                    return true;
                }
            }
        }
    }
    false
}

// Any fluid in the box.
fn wet(level: &dyn Level, lo: [f64; 3], hi: [f64; 3]) -> bool {
    for x in lo[0].floor() as i32..hi[0].ceil() as i32 {
        for y in lo[1].floor() as i32..hi[1].ceil() as i32 {
            for z in lo[2].floor() as i32..hi[2].ceil() as i32 {
                if magnetite_data::blocks::fluid(level.block([x, y, z]))
                    != magnetite_data::blocks::Fluid::None
                {
                    return true;
                }
            }
        }
    }
    false
}

/// One tick of a trial spawner block entity.
pub fn tick_trial_spawner(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    let Some(be) = level.block_entity(pos).cloned() else {
        return;
    };
    let now = level.game_time();
    let ominous = state::prop(s, "ominous") == Some("true");
    let cur = state::prop(s, "trial_spawner_state").unwrap_or("inactive");
    let full = FullConfig::of(&be);
    let mut data = Data::load(&be);
    // A spawner that missed a tick, finds its mobs by uuid again.
    let fresh = be.data.get(TICKED).and_then(Tag::as_i64) != Some(now - 1);
    let (lost, mobs) = data.untrack(level, pos, fresh);
    if lost {
        data.next_spawn = now + full.active(ominous).between;
    }
    let mut t = Tick {
        pos,
        now,
        state: cur,
        ominous,
        full,
        data,
        mobs,
    };
    let next = t.next(level);
    if next != cur {
        set_state(level, pos, next);
    }
    // Clients hear of the data when vanilla marks it updated or the state changes.
    let tell = t.data.updated || next != cur || t.ominous != ominous;
    let be = if tell {
        level.block_entity_mut(pos)
    } else {
        level.block_entity_quiet(pos)
    };
    if let Some(be) = be {
        t.data.save(be, now);
    }
}

// Items an ominous spawner drops, weighted by count, seeded by world seed and a coarse position.
fn dispensing(level: &mut dyn Level, table: &str, pos: Pos) -> Vec<(ItemStack, i32)> {
    let coarse = [
        (pos[0] as f32 / 30.0).floor() as i32,
        (pos[1] as f32 / 20.0).floor() as i32,
        (pos[2] as f32 / 30.0).floor() as i32,
    ];
    let seed = level.world_seed().wrapping_add(as_long(coarse));
    let stacks = if seed == 0 {
        roll(level, table)
    } else {
        roll_loot_seeded(table, &LootContext::default(), &mut Rng::new(seed as u64))
    };
    stacks
        .into_iter()
        .map(|s| {
            let n = s.count.max(1);
            let mut one = s;
            one.count = 1;
            (one, n)
        })
        .collect()
}

fn roll(level: &mut dyn Level, table: &str) -> Vec<ItemStack> {
    let seed = level.next_int(i32::MAX) as u64;
    roll_loot(table, &LootContext::default(), &mut Rng::new(seed))
}

// The items leave upward from above the spawner.
fn eject(level: &mut dyn Level, pos: Pos, table: &str) {
    let drops = roll(level, table);
    if drops.is_empty() {
        return;
    }
    let at = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 1.2 - 0.125,
        pos[2] as f64 + 0.5,
    ];
    for stack in drops {
        level.spawn_item(at, stack);
    }
    level.level_event(3014, pos, 0);
}

// First block with a collision box from a point straight up.
fn clip_up(level: &dyn Level, from: [f64; 3], to_y: f64) -> Pos {
    let x = from[0].floor() as i32;
    let z = from[2].floor() as i32;
    let (y0, y1) = (from[1].floor() as i32, to_y.floor() as i32);
    for y in y0..=y1 {
        let boxes = magnetite_data::blocks::collision_boxes(level.block([x, y, z]));
        let hit = boxes.iter().any(|b| {
            let (lo, hi) = (y as f64 + b[1], y as f64 + b[4]);
            hi > from[1] && lo <= to_y
        });
        if hit {
            return [x, y, z];
        }
    }
    [x, y1, z]
}

// Players a vault remembers at most.
const MAX_REWARDED: usize = 128;

// Key and loot table of a vault, the saved config goes before the usual ones of its kind.
fn vault_config(be: &BlockEntity, ominous: bool) -> (ItemStack, String) {
    let config = be.data.get("config").and_then(Tag::as_compound);
    let (key, table) = if ominous {
        (
            "minecraft:ominous_trial_key",
            "minecraft:chests/trial_chambers/reward_ominous",
        )
    } else {
        (
            "minecraft:trial_key",
            "minecraft:chests/trial_chambers/reward",
        )
    };
    let key = config
        .and_then(|c| c.get("key_item"))
        .and_then(Tag::as_compound)
        .and_then(magnetite_entity::item_from_nbt)
        .unwrap_or_else(|| magnetite_inventory::stack::make(key, 1));
    let table = config
        .and_then(|c| c.get("loot_table"))
        .and_then(Tag::as_str)
        .unwrap_or(table);
    (key, table.to_owned())
}

/// Vaults give loot once per player for a trial key.
pub struct Vault;

impl Behaviour for Vault {
    fn placement_state(
        &self,
        _l: &dyn Level,
        ctx: &crate::behaviour::PlaceContext,
        default: u32,
    ) -> Option<u32> {
        Some(super::util::with_dir(
            default,
            "facing",
            ctx.horizontal_facing().opposite(),
        ))
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let ominous = state::prop(state, "ominous") == Some("true");
        let Some(be) = level.block_entity(pos).cloned() else {
            return UseResult::TryEmptyHand;
        };
        let (key, table) = vault_config(&be, ominous);
        let fits =
            magnetite_inventory::stack::same_stack(&ctx.item, &key) && ctx.item.count >= key.count;
        if key.is_empty() || !fits {
            return UseResult::TryEmptyHand;
        }
        let mut server = be
            .data
            .get("server_data")
            .and_then(Tag::as_compound)
            .cloned()
            .unwrap_or_default();
        let mut rewarded = match server.shift_remove("rewarded_players") {
            Some(Tag::List(l)) => l,
            _ => Vec::new(),
        };
        let uuid = level
            .player_facts(ctx.player)
            .map_or(ctx.player as u128, |f| f.uuid);
        let who = Tag::IntArray(
            [96, 64, 32, 0]
                .map(|shift| (uuid >> shift) as u32 as i32)
                .to_vec(),
        );
        if rewarded.contains(&who) {
            level.sound(
                center(pos),
                "minecraft:block.vault.reject_rewarded_player",
                1.0,
                1.0,
            );
            return UseResult::Success;
        }
        rewarded.push(who);
        if rewarded.len() > MAX_REWARDED {
            rewarded.remove(0);
        }
        server.insert("rewarded_players".into(), Tag::List(rewarded));
        if let Some(be) = level.block_entity_mut(pos) {
            be.data.insert("server_data".into(), Tag::Compound(server));
        }
        if !ctx.creative {
            ctx.item.count -= key.count;
        }
        let c = center(pos);
        for stack in roll(level, &table) {
            level.spawn_item([c[0], c[1] + 0.9, c[2]], stack);
        }
        level.sound(c, "minecraft:block.vault.eject_item", 1.0, 1.0);
        UseResult::Success
    }

    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

#[cfg(test)]
#[path = "trial_tests.rs"]
mod tests;
