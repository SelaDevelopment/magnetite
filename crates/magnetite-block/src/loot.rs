// Block drops from loot tables.

use crate::items::stack;
use crate::level::{Level, Pos};
use magnetite_data::files;
use magnetite_entity::Rng;
use magnetite_entity::loot::{
    KillerGear, LootEnv, roll_table_raw, roll_with_sequence, split_stacks,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_world::BlockEntity;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Facts a block loot table may test.
#[derive(Default, Clone, Copy)]
pub struct LootParams<'a> {
    /// Tool used on the block.
    pub tool: Option<&'a ItemStack>,
    /// Entity that broke the block.
    pub entity: Option<i32>,
    /// Entity that clicked the block.
    pub interacting: Option<i32>,
    /// Radius of the explosion that broke the block.
    pub explosion_radius: Option<f32>,
    /// Block entity of the block.
    pub be: Option<&'a BlockEntity>,
}

/// Items a block drops.
pub fn drops(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    be: Option<&BlockEntity>,
    tool: Option<&ItemStack>,
) -> Vec<ItemStack> {
    drops_with(
        level,
        state,
        pos,
        &LootParams {
            tool,
            be,
            ..Default::default()
        },
    )
}

/// Items a block drops with full loot parameters.
pub fn drops_with(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    params: &LootParams<'_>,
) -> Vec<ItemStack> {
    let name = crate::state::name(state);
    let path = format!(
        "loot_table/blocks/{}.json",
        name.strip_prefix("minecraft:").unwrap_or(name)
    );
    roll_path(level, &path, state, pos, params)
}

/// Experience a block drops when it breaks.
pub fn block_xp(level: &mut dyn Level, state: u32, tool: &ItemStack) -> i32 {
    let name = crate::state::name(state);
    if name == "minecraft:spawner" {
        return 15 + level.next_int(15) + level.next_int(15);
    }
    let Some((min, max)) = magnetite_data::item_components::block_xp(name) else {
        return 0;
    };
    if crate::items::stack::enchant_level(tool, "minecraft:silk_touch") > 0 {
        return 0;
    }
    min + level.next_int(max - min + 1)
}

/// Drops experience orbs in the middle of a block.
pub fn pop_xp(level: &mut dyn Level, pos: Pos, mut xp: i32) {
    let at = pos.map(|v| f64::from(v) + 0.5);
    while xp > 0 {
        let v = magnetite_entity::orb_value(xp);
        xp -= v;
        let mut data = Compound::new();
        data.insert("Value".into(), Tag::Short(v as i16));
        level.spawn_entity("minecraft:experience_orb", at, data);
    }
}

/// Rolls any loot table of the data pack by its path.
pub fn roll_path(
    level: &mut dyn Level,
    path: &str,
    state: u32,
    pos: Pos,
    params: &LootParams<'_>,
) -> Vec<ItemStack> {
    let Some(table) = cached(path) else {
        return Vec::new();
    };
    let mut cx = Cx::new(level, state, pos, params, &table);
    let mut out = Vec::new();
    // Tables naming a random sequence roll with it.
    let sequenced = roll_with_sequence(&table, &mut |r| {
        cx.rng = Some(r.clone());
        roll_table_raw(&mut cx, &table, &mut out);
        if let Some(done) = cx.rng.take() {
            *r = done;
        }
    });
    if !sequenced {
        roll_table_raw(&mut cx, &table, &mut out);
    }
    split_stacks(out)
}

/// Rolls a table by its path with a given random only.
pub fn roll_path_with(
    level: &mut dyn Level,
    path: &str,
    state: u32,
    pos: Pos,
    params: &LootParams<'_>,
    rng: &mut Rng,
) -> Vec<ItemStack> {
    let Some(table) = cached(path) else {
        return Vec::new();
    };
    let mut cx = Cx::new(level, state, pos, params, &table);
    cx.rng = Some(rng.clone());
    let mut out = Vec::new();
    roll_table_raw(&mut cx, &table, &mut out);
    if let Some(done) = cx.rng.take() {
        *rng = done;
    }
    split_stacks(out)
}

struct Cx<'a, 'b> {
    level: &'a mut dyn Level,
    state: u32,
    pos: Pos,
    params: &'a LootParams<'b>,
    // The random sequence of the table.
    rng: Option<Rng>,
    // Block tables always have a tool.
    has_tool: bool,
}

impl<'a, 'b> Cx<'a, 'b> {
    fn new(
        level: &'a mut dyn Level,
        state: u32,
        pos: Pos,
        params: &'a LootParams<'b>,
        table: &Value,
    ) -> Self {
        let block_table = table.get("type").and_then(Value::as_str) == Some("minecraft:block");
        Self {
            level,
            state,
            pos,
            params,
            rng: None,
            has_tool: params.tool.is_some() || block_table,
        }
    }

    // The entities of the roll by their loot context names.
    fn roles(&self) -> Vec<(&'static str, KillerGear)> {
        [
            ("this", self.params.entity),
            ("interacting_entity", self.params.interacting),
        ]
        .into_iter()
        .filter_map(|(name, id)| {
            let id = id?;
            let party = self.level.loot_party(id);
            Some((name, party.unwrap_or_else(|| KillerGear::unknown(id))))
        })
        .collect()
    }
}

// The broken block entity and the entities of the roll as the owners of slots.
struct BlockSlots<'a> {
    pos: Pos,
    be: Option<&'a BlockEntity>,
    roles: Vec<(&'static str, KillerGear)>,
}

impl magnetite_entity::slot_source::SlotStore for BlockSlots<'_> {
    fn get(&self, owner: magnetite_entity::slot_source::SlotOwner, slot: i32) -> Option<Compound> {
        if let magnetite_entity::slot_source::SlotOwner::Entity(id) = owner {
            let role = self.roles.iter().find(|(_, g)| g.entity.id == id);
            return role?.1.slot(owner, slot);
        }
        if owner != magnetite_entity::slot_source::SlotOwner::Block(self.pos) {
            return None;
        }
        let s = crate::blocks::container_slot(self.be?, usize::try_from(slot).ok()?)?;
        Some(if s.is_empty() {
            Compound::new()
        } else {
            magnetite_entity::item_to_nbt(&s)
        })
    }

    fn set(
        &mut self,
        _owner: magnetite_entity::slot_source::SlotOwner,
        _slot: i32,
        _item: &Compound,
    ) -> bool {
        false
    }

    fn owner(&self, source: &str) -> Option<magnetite_entity::slot_source::SlotOwner> {
        if source == "block_entity" {
            let here = magnetite_entity::slot_source::SlotOwner::Block(self.pos);
            return self.be.is_some().then_some(here);
        }
        let role = self.roles.iter().find(|(name, _)| *name == source);
        Some(magnetite_entity::slot_source::SlotOwner::Entity(
            role?.1.entity.id,
        ))
    }

    fn named(&self, id: &str) -> Option<Value> {
        magnetite_entity::slot_source::pack_source(id)
    }
}

impl LootEnv for Cx<'_, '_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        match &mut self.rng {
            Some(r) => r.next_int(bound),
            None => self.level.next_int(bound),
        }
    }

    fn next_float(&mut self) -> f32 {
        match &mut self.rng {
            Some(r) => r.next_float(),
            None => self.level.next_float(),
        }
    }

    fn tool_enchant(&self, ench: &str) -> Option<i32> {
        self.has_tool.then(|| {
            self.params
                .tool
                .map_or(0, |t| stack::enchant_level(t, ench))
        })
    }

    fn explosion_radius(&self) -> Option<f32> {
        self.params.explosion_radius
    }

    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool> {
        Some(match kind {
            "match_tool" => match_tool(self.params.tool, &c["predicate"]),
            "match_block" => block_matches(self.state, c.get("blocks"), c.get("state")),
            "block_state_property" => {
                block_matches(self.state, c.get("block"), c.get("properties"))
            }
            "location_check" => {
                let at = [
                    self.pos[0] + c["offsetX"].as_i64().unwrap_or(0) as i32,
                    self.pos[1] + c["offsetY"].as_i64().unwrap_or(0) as i32,
                    self.pos[2] + c["offsetZ"].as_i64().unwrap_or(0) as i32,
                ];
                let state = self.level.block(at);
                let pred = &c["predicate"]["block"];
                pred.is_null() || block_matches(state, pred.get("blocks"), pred.get("state"))
            }
            "entity_properties" => {
                let roles = self.roles();
                let who = roles.iter().find(|(name, _)| c["entity"] == *name);
                // No predicate holds for anyone.
                c.get("predicate")
                    .is_none_or(|p| who.is_some_and(|(_, g)| g.entity.matches(p)))
            }
            "weather_check" => {
                let raining = self.level.is_raining_at(self.pos);
                c["raining"].as_bool().is_none_or(|r| r == raining)
            }
            "time_check" => true,
            "environment_attribute_check" => {
                let at = self.pos.map(|v| f64::from(v) + 0.5);
                let here = self.level.attribute_check(c, at);
                here.unwrap_or_else(|| magnetite_entity::loot::attribute_check(None, c, Some(at)))
            }
            _ => return None,
        })
    }

    fn slots(&mut self, source: &Value, out: &mut Vec<ItemStack>) {
        let store = BlockSlots {
            pos: self.pos,
            be: self.params.be,
            roles: self.roles(),
        };
        magnetite_entity::loot::slot_items(&store, source, out);
    }

    fn context_function(&mut self, kind: &str, f: &Value, s: &mut ItemStack) -> bool {
        match kind {
            "copy_state" | "copy_block_state" => copy_state(self.state, f, s),
            "copy_components" => copy_components(self, f, s),
            "set_components" => {
                if let Some(obj) = f["components"].as_object() {
                    let mut comps = Compound::new();
                    for (k, v) in obj {
                        comps.insert(k.clone(), json_to_nbt(v));
                    }
                    apply_components(s, comps);
                }
            }
            _ => return false,
        }
        true
    }

    fn dynamic(&mut self, name: &str, out: &mut Vec<ItemStack>) {
        if let Some(be) = self.params.be {
            dynamic_items(be, name, out);
        }
    }
}

// The block state properties onto the stack.
fn copy_state(state: u32, f: &Value, s: &mut ItemStack) {
    let props: Vec<(String, String)> = f["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|p| Some((p.to_owned(), crate::state::prop(state, p)?.to_owned())))
        .collect();
    if !props.is_empty() && !s.is_empty() {
        stack::set_component(
            s,
            "minecraft:block_state",
            ComponentValue::BlockState(props),
        );
    }
}

pub(crate) fn cached(path: &str) -> Option<Arc<Value>> {
    // Tables of data packs are looked up first so a reload shows at once.
    if let Some(id) = path
        .strip_prefix("loot_table/")
        .and_then(|p| p.strip_suffix(".json"))
        && let Some(t) = magnetite_entity::pack_loot_table(id)
    {
        return Some(Arc::new(t));
    }
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<Value>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(path.to_owned())
        .or_insert_with(|| files::data_json(path).map(Arc::new))
        .clone()
}

/// Items of a dynamic entry.
pub fn dynamic_items(be: &BlockEntity, name: &str, out: &mut Vec<ItemStack>) {
    match name {
        "minecraft:sherds" => {
            let Some(Tag::Compound(sides)) = be.data.get("sherds").map(sherds_component) else {
                return;
            };
            for key in ["left", "back", "front", "right"] {
                match sides.get(key) {
                    Some(Tag::String(id)) => out.push(stack::stack_of(id, 1)),
                    Some(Tag::Compound(c)) => out.extend(magnetite_entity::item_from_nbt(c)),
                    _ => {}
                }
            }
        }
        "minecraft:contents" => {
            if let Some(Tag::List(items)) = be.data.get("Items") {
                for t in items {
                    if let Some(c) = t.as_compound()
                        && let Some(s) = magnetite_entity::item_from_nbt(c)
                    {
                        out.push(s);
                    }
                }
            }
        }
        _ => {}
    }
}

// Block entity data to item components.
fn copy_components(cx: &mut Cx<'_, '_>, f: &Value, s: &mut ItemStack) {
    let Some(be) = cx.params.be else {
        return;
    };
    let include: Vec<&str> = f["include"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let exclude: Vec<&str> = f["exclude"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut comps = Compound::new();
    for name in include {
        if exclude.contains(&name) {
            continue;
        }
        if let Some(t) = saved_component(be, name) {
            comps.insert(name.to_owned(), t);
        }
    }
    apply_components(s, comps);
}

/// A data component kept in the saved data of a block entity.
pub fn saved_component(be: &BlockEntity, name: &str) -> Option<Tag> {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "custom_name" => be.data.get("CustomName").cloned(),
        "lock" => be.data.get("lock").cloned(),
        "container" => be.data.get("Items").map(container_from_items),
        "container_loot" => be.data.get("LootTable").map(|t| {
            let mut c = Compound::new();
            c.insert("loot_table".into(), t.clone());
            if let Some(seed) = be.data.get("LootTableSeed") {
                c.insert("seed".into(), seed.clone());
            }
            Tag::Compound(c)
        }),
        "bees" => be.data.get("bees").cloned(),
        "banner_patterns" => be.data.get("patterns").cloned(),
        "pot_decorations" => be.data.get("sherds").map(sherds_component),
        "profile" => be.data.get("profile").cloned(),
        "note_block_sound" => be.data.get("note_block_sound").cloned(),
        _ => None,
    }
}

/// Puts saved components on a stack.
pub fn apply_components(s: &mut ItemStack, comps: Compound) {
    let mut c = Compound::new();
    c.insert(
        "id".into(),
        Tag::String(stack::item_name(s.item).to_owned()),
    );
    c.insert("count".into(), Tag::Int(s.count.max(1)));
    c.insert("components".into(), Tag::Compound(comps));
    if let Some(parsed) = magnetite_entity::item_from_nbt(&c) {
        for added in parsed.components.added {
            s.components.removed.retain(|&r| r != added.kind);
            match s.components.added.iter_mut().find(|x| x.kind == added.kind) {
                Some(x) => x.value = added.value,
                None => s.components.added.push(added),
            }
        }
        for r in parsed.components.removed {
            if !s.components.removed.contains(&r) {
                s.components.removed.push(r);
            }
        }
    }
}

// Saved container Items with Slot to the component slot and item list.
fn container_from_items(items: &Tag) -> Tag {
    let Tag::List(list) = items else {
        return Tag::List(Vec::new());
    };
    Tag::List(
        list.iter()
            .filter_map(|t| {
                let c = t.as_compound()?;
                let mut item = c.clone();
                let slot = item
                    .shift_remove("Slot")
                    .or_else(|| item.shift_remove("slot"))?;
                let mut e = Compound::new();
                e.insert("slot".into(), Tag::Int(slot.as_i64()? as i32));
                e.insert("item".into(), Tag::Compound(item));
                Some(Tag::Compound(e))
            })
            .collect(),
    )
}

// Saved sherds list to the back left right front compound.
fn sherds_component(t: &Tag) -> Tag {
    match t {
        Tag::List(l) => {
            let mut c = Compound::new();
            for (i, key) in ["back", "left", "right", "front"].iter().enumerate() {
                if let Some(Tag::String(id)) = l.get(i) {
                    let mut item = Compound::new();
                    item.insert("id".into(), Tag::String(id.clone()));
                    item.insert("count".into(), Tag::Int(1));
                    c.insert((*key).into(), Tag::Compound(item));
                }
            }
            Tag::Compound(c)
        }
        other => other.clone(),
    }
}

fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Tag::Int(i as i32),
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

// Block name set plus state property filters.
fn block_matches(state: u32, blocks: Option<&Value>, props: Option<&Value>) -> bool {
    if let Some(b) = blocks
        && !stack::json_matches_block(b, crate::state::block_id(state))
    {
        return false;
    }
    let Some(Value::Object(props)) = props else {
        return true;
    };
    props.iter().all(|(k, want)| {
        let have = crate::state::prop(state, k);
        match want {
            Value::String(s) => have == Some(s.as_str()),
            Value::Bool(b) => have == Some(if *b { "true" } else { "false" }),
            Value::Object(r) => {
                let v = have.and_then(|h| h.parse::<i64>().ok());
                let min = r.get("min").and_then(Value::as_i64);
                let max = r.get("max").and_then(Value::as_i64);
                v.is_some_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m))
            }
            _ => false,
        }
    })
}

// Item predicate with items, count and enchantment checks.
fn match_tool(tool: Option<&ItemStack>, pred: &Value) -> bool {
    let Some(tool) = tool.filter(|t| !t.is_empty()) else {
        return pred.as_object().is_some_and(|o| o.is_empty());
    };
    if let Some(items) = pred.get("items")
        && !stack::json_matches_item(items, tool.item)
    {
        return false;
    }
    if let Some(count) = pred.get("count") {
        let min = count["min"].as_i64().or_else(|| count.as_i64());
        let max = count["max"].as_i64().or_else(|| count.as_i64());
        let c = tool.count as i64;
        if min.is_some_and(|m| c < m) || max.is_some_and(|m| c > m) {
            return false;
        }
    }
    let Some(preds) = pred["predicates"].as_object() else {
        return true;
    };
    for (key, want) in preds {
        match key.as_str() {
            "minecraft:enchantments" => {
                for e in want.as_array().into_iter().flatten() {
                    let level = enchant_in(tool, &e["enchantments"]);
                    let min = e["levels"]["min"].as_i64().unwrap_or(1) as i32;
                    let max = e["levels"]["max"].as_i64().map_or(i32::MAX, |m| m as i32);
                    if level < min || level > max {
                        return false;
                    }
                }
            }
            "minecraft:damage" => {
                let d = stack::damage(tool) as i64;
                let min = want["damage"]["min"].as_i64();
                let max = want["damage"]["max"].as_i64();
                if min.is_some_and(|m| d < m) || max.is_some_and(|m| d > m) {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

fn enchant_in(tool: &ItemStack, set: &Value) -> i32 {
    match set {
        Value::String(s) if !s.starts_with('#') => stack::enchant_level(tool, s),
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .map(|s| stack::enchant_level(tool, s))
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}

#[cfg(test)]
mod oracle_tests {
    use super::*;
    use crate::state::{default_of, with};
    use crate::ticking::testlevel::TestLevel;
    use magnetite_protocol::types::EnchantmentLevel;

    fn tool(spec: &str) -> Option<ItemStack> {
        let item = match spec {
            "hand" => return None,
            "shears" => "minecraft:shears",
            "hoe_fortune2" => "minecraft:diamond_hoe",
            _ => "minecraft:diamond_pickaxe",
        };
        let mut s = stack::stack_of(item, 1);
        let ench = match spec {
            "pick_fortune1" => Some(("minecraft:fortune", 1)),
            "pick_fortune3" => Some(("minecraft:fortune", 3)),
            "hoe_fortune2" => Some(("minecraft:fortune", 2)),
            "pick_silk" => Some(("minecraft:silk_touch", 1)),
            _ => None,
        };
        if let Some((name, level)) = ench {
            let id = magnetite_data::network::registry("minecraft:enchantment")
                .and_then(|r| r.id_of(name))
                .unwrap();
            stack::set_component(
                &mut s,
                "minecraft:enchantments",
                ComponentValue::Enchantments(vec![EnchantmentLevel {
                    enchantment: id as i32,
                    level,
                }]),
            );
        }
        Some(s)
    }

    fn state_of(spec: &str) -> u32 {
        let (id, props) = spec.split_once('[').unwrap_or((spec, ""));
        let mut state = default_of(id);
        for kv in props
            .trim_end_matches(']')
            .split(',')
            .filter(|s| !s.is_empty())
        {
            let (k, v) = kv.split_once('=').unwrap();
            state = with(state, k, v);
        }
        state
    }

    // Block drops against the items vanilla rolled with the same randoms.
    #[test]
    fn block_drops_match_vanilla() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../generated/oracle/worldgen/loot.txt"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            magnetite_data::skip_test("loot.txt is missing, run cargo xtask fixtures");
            return;
        };
        let mut level = TestLevel::new();
        let (mut checked, mut failed) = (0, Vec::new());
        for line in text.lines().filter(|l| l.starts_with("block ")) {
            let t: Vec<&str> = line.splitn(8, ' ').collect();
            let held = tool(t[3]);
            let params = LootParams {
                tool: held.as_ref(),
                explosion_radius: (t[4] != "0").then(|| t[4].parse().unwrap()),
                ..Default::default()
            };
            let seed: i64 = t[6].parse().unwrap();
            let mut rng = if t[5] == "legacy" {
                Rng::new(seed as u64)
            } else {
                Rng::xoroshiro(seed)
            };
            let table = format!("loot_table/{}.json", t[2]);
            let got: Vec<String> = roll_path_with(
                &mut level,
                &table,
                state_of(t[1]),
                [0, 0, 0],
                &params,
                &mut rng,
            )
            .iter()
            .map(|s| format!("{}*{}", stack::item_name(s.item), s.count))
            .collect();
            let want: Vec<String> = t[7]
                .split('|')
                .filter(|s| *s != "-" && !s.ends_with("*0"))
                .map(str::to_owned)
                .collect();
            checked += 1;
            if got != want {
                failed.push(format!("{line}\n  got {}", got.join("|")));
            }
        }
        assert!(checked > 100, "checked {checked} lines");
        assert!(
            failed.is_empty(),
            "{} of {checked} differ\n{}",
            failed.len(),
            failed
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

#[cfg(test)]
#[path = "loot_entity_tests.rs"]
mod entity_tests;

#[cfg(test)]
#[path = "loot_coverage_tests.rs"]
mod coverage_tests;
