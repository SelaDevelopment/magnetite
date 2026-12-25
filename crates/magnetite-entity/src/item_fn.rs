#![doc = "Loot functions on items in the saved format, shared by item modifiers and loot tables."]

use crate::reading::Reading;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;
use serde_json::Value;

/// What a loot function can ask of its surroundings.
pub trait FnEnv {
    /// Random float from zero up to one.
    fn next_float(&mut self) -> f32;
    /// Random int from zero up to the bound.
    fn next_int(&mut self, bound: i32) -> i32;
    /// Value of a number provider.
    fn number(&mut self, v: &Value) -> f64;
    /// Whole value of a number provider.
    fn int(&mut self, v: &Value) -> i32 {
        self.number(v) as i32
    }
    /// Whether a loot condition holds.
    fn condition(&mut self, c: &Value) -> bool;
    /// An item modifier by id.
    fn named(&self, _id: &str) -> Option<Value> {
        None
    }
    /// Name of the entity the function acts for.
    fn player_name(&self) -> Option<String> {
        None
    }
    /// Enchant functions may add a trade cost to the item.
    fn additional_cost(&self) -> bool {
        false
    }
    /// A text with its parts filled in for an entity of the context.
    fn fill_text(&self, _who: &str, _text: &Component) -> Option<Component> {
        None
    }
    /// Reads a compound from text in the string notation.
    fn parse_snbt(&self, _s: &str) -> Option<Compound> {
        None
    }
}

const MAX_DEPTH: u32 = 12;

fn short(t: &str) -> &str {
    t.strip_prefix("minecraft:").unwrap_or(t)
}

fn full(t: &str) -> String {
    if t.contains(':') {
        t.to_owned()
    } else {
        format!("minecraft:{t}")
    }
}

/// Converts JSON to a tag.
pub fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Byte(0),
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
    }
}

fn comps(item: &mut Compound) -> &mut Compound {
    if !matches!(item.get("components"), Some(Tag::Compound(_))) {
        item.insert("components".into(), Tag::Compound(Compound::new()));
    }
    match item.get_mut("components") {
        Some(Tag::Compound(c)) => c,
        _ => unreachable!("components were just made"),
    }
}

fn comp<'a>(item: &'a Compound, key: &str) -> Option<&'a Tag> {
    match item.get("components") {
        Some(Tag::Compound(c)) => c.get(key).or_else(|| c.get(short(key))),
        _ => None,
    }
}

// Sets a component.
fn set_comp(item: &mut Compound, key: &str, t: Tag) {
    let key = full(key);
    let default = magnetite_data::registries::ITEM
        .id(&id_of(item))
        .and_then(|id| crate::item_info::defaults(id as i32).get(&key))
        .map(json_to_nbt);
    let c = comps(item);
    c.shift_remove(&format!("!{key}"));
    if default.as_ref() == Some(&t) {
        c.shift_remove(&key);
    } else {
        c.insert(key, t);
    }
}

// Takes a component away.
fn remove_comp(item: &mut Compound, key: &str) {
    let key = full(key);
    let default = magnetite_data::registries::ITEM
        .id(&id_of(item))
        .is_some_and(|id| crate::item_info::defaults(id as i32).get(&key).is_some());
    let c = comps(item);
    c.shift_remove(&key);
    if default {
        c.insert(format!("!{key}"), Tag::Compound(Compound::new()));
    }
}

fn count(item: &Compound) -> i32 {
    item.get("count").and_then(Tag::as_i64).unwrap_or(1) as i32
}

fn id_of(item: &Compound) -> String {
    item.get("id")
        .and_then(Tag::as_str)
        .unwrap_or("minecraft:air")
        .to_owned()
}

fn text(v: &Value) -> Tag {
    Component::from_json(v).to_nbt()
}

// A text of a function that may name whose view fills it in.
fn own_text(env: &dyn FnEnv, f: &Value, v: &Value) -> Tag {
    let plain = Component::from_json(v);
    let who = f.get("entity").and_then(Value::as_str);
    let filled = who.and_then(|who| env.fill_text(who, &plain));
    filled.unwrap_or(plain).to_nbt()
}

fn num(env: &mut dyn FnEnv, v: Option<&Value>) -> f64 {
    v.map_or(0.0, |v| env.number(v))
}

fn int(env: &mut dyn FnEnv, v: Option<&Value>) -> i32 {
    v.map_or(0, |v| env.int(v))
}

fn rand_between(env: &mut dyn FnEnv, lo: i32, hi: i32) -> i32 {
    if lo >= hi {
        lo
    } else {
        lo + env.next_int(hi - lo + 1)
    }
}

// Names of a static registry by id.
fn static_name(kind: &str, id: i32) -> Option<String> {
    use magnetite_data::registries as r;
    let reg = match kind {
        "item" => &r::ITEM,
        "block" => &r::BLOCK,
        "entity_type" => &r::ENTITY_TYPE,
        "fluid" => &r::FLUID,
        "game_event" => &r::GAME_EVENT,
        "potion" => &r::POTION,
        "mob_effect" => &r::MOB_EFFECT,
        "point_of_interest_type" => &r::POINT_OF_INTEREST_TYPE,
        _ => return None,
    };
    reg.name(u32::try_from(id).ok()?).map(str::to_owned)
}

// Members of a tag in vanilla order from the synced tags.
fn synced_members(kind: &str, tag: &str) -> Option<Vec<String>> {
    let reg = format!("minecraft:{kind}");
    let ids = magnetite_data::network::tags().get(&reg)?.get(&full(tag))?;
    let synced = magnetite_data::network::registry(&reg);
    ids.iter()
        .map(|&i| match synced {
            Some(r) => r
                .entries
                .get(usize::try_from(i).ok()?)
                .map(|e| e.id.clone()),
            None => static_name(kind, i),
        })
        .collect()
}

// Members of an id, a tag or a list of them.
fn members(kind: &str, v: &Value, out: &mut Vec<String>, depth: u32) {
    if depth > 8 {
        return;
    }
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => {
                if let Some(list) = synced_members(kind, tag) {
                    out.extend(list);
                    return;
                }
                let path = short(tag);
                if let Some(t) =
                    magnetite_data::files::data_json(&format!("tags/{kind}/{path}.json"))
                    && let Some(values) = t.get("values").and_then(Value::as_array)
                {
                    for e in values {
                        let e = match e {
                            Value::Object(o) => o.get("id").cloned().unwrap_or(Value::Null),
                            other => other.clone(),
                        };
                        members(kind, &e, out, depth + 1);
                    }
                }
            }
            None => out.push(full(s)),
        },
        Value::Array(a) => {
            for e in a {
                members(kind, e, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// Adds the names of an id, a tag or a list of them in vanilla order.
pub fn members_into(kind: &str, v: &Value, out: &mut Vec<String>) {
    let mut all = Vec::new();
    members(kind, v, &mut all, 0);
    for n in all {
        if !out.contains(&n) {
            out.push(n);
        }
    }
}

fn member_list(kind: &str, v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    members_into(kind, v, &mut out);
    out
}

/// Applies a list operation to the current values.
pub fn list_op(cur: Vec<Tag>, f: &Value, new: Vec<Tag>) -> Vec<Tag> {
    let mode = f
        .get("mode")
        .and_then(|m| m.as_str().or_else(|| m.get("type").and_then(Value::as_str)))
        .map_or("replace_all", short);
    let offset = f.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut cur = cur;
    match mode {
        "append" => {
            cur.extend(new);
            cur
        }
        "insert" => {
            let at = offset.min(cur.len());
            cur.splice(at..at, new);
            cur
        }
        "replace_section" => {
            let at = offset.min(cur.len());
            let size = f
                .get("size")
                .and_then(Value::as_u64)
                .map_or(new.len(), |s| s as usize);
            let end = at.saturating_add(size).min(cur.len());
            cur.splice(at..end, new);
            cur
        }
        _ => new,
    }
}

fn tag_list(t: Option<&Tag>) -> Vec<Tag> {
    match t {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    }
}

// Names and weights of every enchantment in the data.
struct Ench {
    id: String,
    weight: i32,
    max_level: i32,
    min_cost: (i32, i32),
    max_cost: (i32, i32),
    supported: Vec<String>,
    primary: Option<Vec<String>>,
    exclusive: Vec<String>,
}

fn cost(v: Option<&Value>) -> (i32, i32) {
    let g = |k: &str| {
        v.and_then(|c| c.get(k))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32
    };
    (g("base"), g("per_level_above_first"))
}

// Every enchantment in registry order.
fn enchantments() -> std::sync::Arc<Vec<Ench>> {
    use std::sync::{Arc, Mutex, OnceLock};
    type Cached = (u64, Option<Arc<Vec<Ench>>>);
    static CACHE: OnceLock<Mutex<Cached>> = OnceLock::new();
    let generation = magnetite_data::network::tags_generation();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new((0, None)))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if cache.0 == generation
        && let Some(all) = &cache.1
    {
        return all.clone();
    }
    let mut out = Vec::new();
    for path in magnetite_data::files::list("enchantment/") {
        let Some(name) = path
            .strip_prefix("enchantment/")
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let Some(v) = magnetite_data::files::data_json(&path) else {
            continue;
        };
        out.push(Ench {
            id: format!("minecraft:{name}"),
            weight: v.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32,
            max_level: v.get("max_level").and_then(Value::as_i64).unwrap_or(1) as i32,
            min_cost: cost(v.get("min_cost")),
            max_cost: cost(v.get("max_cost")),
            supported: member_list("item", v.get("supported_items").unwrap_or(&Value::Null)),
            primary: v.get("primary_items").map(|p| member_list("item", p)),
            exclusive: v
                .get("exclusive_set")
                .map(|e| member_list("enchantment", e))
                .unwrap_or_default(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    let all = Arc::new(out);
    *cache = (generation, Some(all.clone()));
    all
}

impl Ench {
    // The item is a supported item.
    fn supports(&self, item: &str) -> bool {
        self.supported.iter().any(|i| i == item)
    }

    // Supported and a primary item when that list exists.
    fn primary_for(&self, item: &str) -> bool {
        self.supports(item)
            && self
                .primary
                .as_ref()
                .is_none_or(|p| p.iter().any(|i| i == item))
    }

    fn compatible(&self, other: &Ench) -> bool {
        self.id != other.id
            && !self.exclusive.contains(&other.id)
            && !other.exclusive.contains(&self.id)
    }
}

fn enchant_key(item: &Compound) -> &'static str {
    if id_of(item) == "minecraft:enchanted_book" {
        "minecraft:stored_enchantments"
    } else {
        "minecraft:enchantments"
    }
}

// Raises an enchantment to a level.
fn add_enchant(item: &mut Compound, id: &str, level: i32) {
    if id_of(item) == "minecraft:book" {
        item.insert("id".into(), Tag::String("minecraft:enchanted_book".into()));
    }
    let key = enchant_key(item);
    let c = comps(item);
    let mut cur = match c.shift_remove(key) {
        Some(Tag::Compound(x)) => x,
        _ => Compound::new(),
    };
    let have = cur.get(id).and_then(Tag::as_i64).unwrap_or(0) as i32;
    if level > have {
        cur.insert(id.to_owned(), Tag::Int(level.min(255)));
    }
    c.insert(key.to_owned(), Tag::Compound(cur));
}

// Candidates from the options or the whole registry in order.
fn candidates<'a>(all: &'a [Ench], f: &Value) -> Vec<&'a Ench> {
    match f.get("options") {
        Some(o) => member_list("enchantment", o)
            .iter()
            .filter_map(|id| all.iter().find(|e| &e.id == id))
            .collect(),
        None => all.iter().collect(),
    }
}

fn weighted_pick(env: &mut dyn FnEnv, list: &[(usize, i32)], pool: &[&Ench]) -> Option<usize> {
    let total: i32 = list.iter().map(|e| pool[e.0].weight).sum();
    if total <= 0 {
        return None;
    }
    let mut pick = env.next_int(total);
    for (i, e) in list.iter().enumerate() {
        pick -= pool[e.0].weight;
        if pick < 0 {
            return Some(i);
        }
    }
    None
}

// Enchants the item.
fn enchant_levels(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let mut power = int(env, f.get("levels"));
    let cost = power;
    let item_id = id_of(item);
    let book = item_id == "minecraft:book";
    let mut chosen: Vec<(usize, i32)> = Vec::new();
    let all = enchantments();
    let pool = candidates(&all, f);
    if let Some(enchantability) = enchantability(item) {
        power += 1 + env.next_int(enchantability / 4 + 1) + env.next_int(enchantability / 4 + 1);
        let span = (env.next_float() + env.next_float() - 1.0) * 0.15;
        power = crate::loot::java_round(power as f32 + power as f32 * span).max(1);
        // Each candidate with the highest level its cost range allows.
        let mut available: Vec<(usize, i32)> = Vec::new();
        for (i, e) in pool.iter().enumerate() {
            if !book && !e.primary_for(&item_id) {
                continue;
            }
            for level in (1..=e.max_level).rev() {
                let lo = e.min_cost.0 + e.min_cost.1 * (level - 1);
                let hi = e.max_cost.0 + e.max_cost.1 * (level - 1);
                if power >= lo && power <= hi {
                    available.push((i, level));
                    break;
                }
            }
        }
        if !available.is_empty() {
            if let Some(k) = weighted_pick(env, &available, &pool) {
                chosen.push(available[k]);
            }
            while env.next_int(50) <= power {
                if let Some(last) = chosen.last() {
                    let last = pool[last.0];
                    available.retain(|(i, _)| pool[*i].compatible(last));
                }
                if available.is_empty() {
                    break;
                }
                if let Some(k) = weighted_pick(env, &available, &pool) {
                    chosen.push(available[k]);
                }
                power /= 2;
            }
        }
    }
    if book {
        item.insert("id".into(), Tag::String("minecraft:enchanted_book".into()));
    }
    for (i, level) in chosen {
        add_enchant(item, &pool[i].id, level);
    }
    if cost > 0 && count(item) > 0 && adds_cost(env, f) {
        set_comp(item, "minecraft:additional_trade_cost", Tag::Int(cost));
    }
}

// Whether an enchant function adds a trade cost here.
fn adds_cost(env: &dyn FnEnv, f: &Value) -> bool {
    f.get("include_additional_cost_component")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && env.additional_cost()
}

// The enchantable value of an item from its components or its defaults.
fn enchantability(item: &Compound) -> Option<i32> {
    let read = |t: &Tag| match t {
        Tag::Compound(c) => c.get("value").and_then(Tag::as_i64).map(|v| v as i32),
        o => o.as_i64().map(|v| v as i32),
    };
    if let Some(Tag::Compound(c)) = item.get("components") {
        if c.contains_key("!minecraft:enchantable") {
            return None;
        }
        if let Some(t) = c.get("minecraft:enchantable") {
            return read(t);
        }
    }
    let id = magnetite_data::registries::ITEM.id(&id_of(item))?;
    let v = crate::item_info::defaults(id as i32).get("minecraft:enchantable")?;
    v.get("value").unwrap_or(v).as_i64().map(|v| v as i32)
}

// Enchants with one random enchantment.
fn enchant_randomly(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let item_id = id_of(item);
    let check = item_id != "minecraft:book"
        && f.get("only_compatible")
            .and_then(Value::as_bool)
            .unwrap_or(true);
    let all = enchantments();
    let pool: Vec<&Ench> = candidates(&all, f)
        .into_iter()
        .filter(|e| !check || e.supports(&item_id))
        .collect();
    if pool.is_empty() {
        return;
    }
    let e = pool[env.next_int(pool.len() as i32) as usize];
    let level = rand_between(env, 1, e.max_level);
    add_enchant(item, &e.id, level);
    if adds_cost(env, f) {
        let cost = 2 + env.next_int(5 + level * 10) + 3 * level;
        set_comp(item, "minecraft:additional_trade_cost", Tag::Int(cost));
    }
}

// Runs a function over each item stored in a container like component.
fn modify_contents(env: &mut dyn FnEnv, f: &Value, item: &mut Compound, depth: u32) {
    let key = full(f.get("component").and_then(Value::as_str).unwrap_or(""));
    let Some(modifier) = f.get("modifier") else {
        return;
    };
    let Some(Tag::List(list)) = comps(item).get_mut(&key).cloned() else {
        return;
    };
    let mut out = Vec::new();
    for entry in list {
        match (key.as_str(), entry) {
            ("minecraft:container", Tag::Compound(mut e)) => {
                if let Some(Tag::Compound(inner)) = e.get_mut("item") {
                    apply_inner(env, modifier, inner, depth + 1);
                    if count(inner) <= 0 {
                        continue;
                    }
                }
                out.push(Tag::Compound(e));
            }
            (_, Tag::Compound(mut inner)) => {
                apply_inner(env, modifier, &mut inner, depth + 1);
                if count(&inner) > 0 {
                    out.push(Tag::Compound(inner));
                }
            }
            (_, other) => out.push(other),
        }
    }
    comps(item).insert(key, Tag::List(out));
}

fn apply_inner(env: &mut dyn FnEnv, f: &Value, item: &mut Compound, depth: u32) {
    run(env, f, item, depth);
}

// Items from loot entries.
fn entries(env: &mut dyn FnEnv, list: &Value, depth: u32) -> Vec<Compound> {
    let mut out = Vec::new();
    for e in list.as_array().into_iter().flatten() {
        if !e.get("conditions").is_none_or(|c| {
            c.as_array()
                .is_none_or(|c| c.iter().all(|x| env.condition(x)))
        }) {
            continue;
        }
        if short(e.get("type").and_then(Value::as_str).unwrap_or("")) != "item" {
            continue;
        }
        let Some(name) = e.get("name").and_then(Value::as_str) else {
            continue;
        };
        let mut item = Compound::new();
        item.insert("id".into(), Tag::String(full(name)));
        item.insert("count".into(), Tag::Int(1));
        if let Some(fs) = e.get("functions") {
            run(env, fs, &mut item, depth + 1);
        }
        if count(&item) > 0 {
            out.push(item);
        }
    }
    out
}

fn set_contents(env: &mut dyn FnEnv, f: &Value, item: &mut Compound, depth: u32) {
    let key = full(
        f.get("component_type")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    let items = entries(env, f.get("entries").unwrap_or(&Value::Null), depth);
    let list: Vec<Tag> = match key.as_str() {
        "minecraft:container" => items
            .into_iter()
            .enumerate()
            .map(|(i, it)| {
                let mut c = Compound::new();
                c.insert("slot".into(), Tag::Int(i as i32));
                c.insert("item".into(), Tag::Compound(it));
                Tag::Compound(c)
            })
            .collect(),
        _ => items.into_iter().map(Tag::Compound).collect(),
    };
    set_comp(item, &key, Tag::List(list));
}

fn set_name(env: &dyn FnEnv, f: &Value, item: &mut Compound) {
    let Some(n) = f.get("name") else { return };
    let key = match f.get("target").and_then(Value::as_str).map(short) {
        Some("item_name") => "minecraft:item_name",
        _ => "minecraft:custom_name",
    };
    set_comp(item, key, own_text(env, f, n));
}

fn set_lore(env: &dyn FnEnv, f: &Value, item: &mut Compound) {
    let new: Vec<Tag> = f
        .get("lore")
        .and_then(Value::as_array)
        .map(|l| l.iter().map(|line| own_text(env, f, line)).collect())
        .unwrap_or_default();
    let cur = tag_list(comp(item, "minecraft:lore"));
    set_comp(item, "minecraft:lore", Tag::List(list_op(cur, f, new)));
}

fn set_damage(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let max = max_damage(item);
    if max <= 0 {
        return;
    }
    let fraction = num(env, f.get("damage")) as f32;
    let add = f.get("add").and_then(Value::as_bool).unwrap_or(false);
    let cur = comp(item, "minecraft:damage")
        .and_then(Tag::as_i64)
        .unwrap_or(0) as f32;
    let base = if add { 1.0 - cur / max as f32 } else { 0.0 };
    let value = (base + fraction).clamp(0.0, 1.0);
    let damage = ((1.0 - value) * max as f32).floor() as i32;
    set_comp(item, "minecraft:damage", Tag::Int(damage.clamp(0, max)));
}

fn max_damage(item: &Compound) -> i32 {
    if let Some(n) = comp(item, "minecraft:max_damage").and_then(Tag::as_i64) {
        return n as i32;
    }
    match crate::item_nbt::item_from_nbt(item) {
        Some(s) => crate::item_info::max_damage(&s),
        None => 0,
    }
}

fn set_enchantments(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let Some(Value::Object(es)) = f.get("enchantments") else {
        return;
    };
    let add = f.get("add").and_then(Value::as_bool).unwrap_or(false);
    if id_of(item) == "minecraft:book" {
        item.insert("id".into(), Tag::String("minecraft:enchanted_book".into()));
    }
    let key = enchant_key(item);
    let mut cur = match comps(item).shift_remove(key) {
        Some(Tag::Compound(x)) => x,
        _ => Compound::new(),
    };
    for (k, v) in es {
        let lvl = env.int(v);
        let id = full(k);
        let base = if add {
            cur.get(&id).and_then(Tag::as_i64).unwrap_or(0) as i32
        } else {
            0
        };
        cur.insert(id, Tag::Int((base + lvl).clamp(0, 255)));
    }
    cur.retain(|_, v| v.as_i64().is_some_and(|l| l > 0));
    comps(item).insert(key.to_owned(), Tag::Compound(cur));
}

// The value of a component with the item default under the patch.
fn current(item: &Compound, key: &str) -> Option<Tag> {
    let key = full(key);
    if let Some(Tag::Compound(c)) = item.get("components") {
        if let Some(t) = c.get(&key) {
            return Some(t.clone());
        }
        if c.contains_key(&format!("!{key}")) {
            return None;
        }
    }
    let id = magnetite_data::registries::ITEM.id(&id_of(item))?;
    crate::item_info::defaults(id as i32)
        .get(&key)
        .map(json_to_nbt)
}

// The slot is drawn before the amount and same id modifiers replace.
fn set_attributes(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let replace = f.get("replace").and_then(Value::as_bool).unwrap_or(true);
    let mut list = if replace {
        Vec::new()
    } else {
        tag_list(current(item, "minecraft:attribute_modifiers").as_ref())
    };
    for m in f
        .get("modifiers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let slots: Vec<&str> = match m.get("slot") {
            Some(Value::String(s)) => vec![s.as_str()],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let slot = if slots.is_empty() {
            "any"
        } else {
            slots[env.next_int(slots.len() as i32) as usize]
        };
        let amount = num(env, m.get("amount"));
        let attr = full(m.get("attribute").and_then(Value::as_str).unwrap_or(""));
        let id = full(m.get("id").and_then(Value::as_str).unwrap_or(""));
        list.retain(|t| {
            let field = |k: &str| t.as_compound().and_then(|c| c.get(k)?.as_str().map(full));
            field("type").as_deref() != Some(attr.as_str())
                || field("id").as_deref() != Some(id.as_str())
        });
        let mut e = Compound::new();
        e.insert("type".into(), Tag::String(attr));
        e.insert("id".into(), Tag::String(id));
        e.insert("amount".into(), Tag::Double(amount));
        e.insert(
            "operation".into(),
            Tag::String(
                m.get("operation")
                    .and_then(Value::as_str)
                    .unwrap_or("add_value")
                    .to_owned(),
            ),
        );
        // The codec leaves out the default slot.
        if slot != "any" {
            e.insert("slot".into(), Tag::String(slot.to_owned()));
        }
        list.push(Tag::Compound(e));
    }
    set_comp(item, "minecraft:attribute_modifiers", Tag::List(list));
}

fn set_custom_data(env: &dyn FnEnv, f: &Value, item: &mut Compound) {
    let Some(tag) = f.get("tag") else { return };
    let new = match tag {
        Value::String(s) => env.parse_snbt(s),
        Value::Object(_) => match json_to_nbt(tag) {
            Tag::Compound(c) => Some(c),
            _ => None,
        },
        _ => None,
    };
    let Some(new) = new else { return };
    let mut cur = match comp(item, "minecraft:custom_data") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    merge(&mut cur, &new);
    set_comp(item, "minecraft:custom_data", Tag::Compound(cur));
}

fn merge(into: &mut Compound, other: &Compound) {
    for (k, v) in other {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

fn model_data(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let mut cur = match comp(item, "minecraft:custom_model_data") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    for key in ["floats", "flags", "strings", "colors"] {
        let Some(op) = f.get(key) else { continue };
        let values: Vec<Tag> = op
            .get("values")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|v| match key {
                        "floats" => Tag::Float(env.number(v) as f32),
                        "flags" => Tag::Byte(i8::from(v.as_bool().unwrap_or(false))),
                        "strings" => Tag::String(v.as_str().unwrap_or("").to_owned()),
                        _ => json_to_nbt(v),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let old = tag_list(cur.get(key));
        cur.insert(key.to_owned(), Tag::List(list_op(old, op, values)));
    }
    set_comp(item, "minecraft:custom_model_data", Tag::Compound(cur));
}

fn firework_explosion(f: &Value, base: &Compound) -> Compound {
    let mut c = base.clone();
    for (src, dst) in [
        ("shape", "shape"),
        ("colors", "colors"),
        ("fade_colors", "fade_colors"),
        ("trail", "has_trail"),
        ("twinkle", "has_twinkle"),
    ] {
        if let Some(v) = f.get(src) {
            c.insert(dst.into(), json_to_nbt(v));
        }
    }
    c
}

fn set_fireworks(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let mut c = match comp(item, "minecraft:fireworks") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    if let Some(ex) = f.get("explosions") {
        let new: Vec<Tag> = ex
            .get("values")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|e| Tag::Compound(firework_explosion(e, &Compound::new())))
                    .collect()
            })
            .unwrap_or_default();
        let old = tag_list(c.get("explosions"));
        c.insert("explosions".into(), Tag::List(list_op(old, ex, new)));
    }
    if let Some(d) = f.get("flight_duration") {
        let v = env.int(d);
        c.insert(
            "flight_duration".into(),
            Tag::Byte(v.clamp(0, 255) as u8 as i8),
        );
    }
    set_comp(item, "minecraft:fireworks", Tag::Compound(c));
}

fn book_pages(f: &Value, item: &mut Compound, written: bool) {
    let new: Vec<Tag> = f
        .get("pages")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|p| {
                    let mut c = Compound::new();
                    c.insert(
                        "raw".into(),
                        if written {
                            text(p)
                        } else {
                            Tag::String(p.as_str().unwrap_or("").to_owned())
                        },
                    );
                    Tag::Compound(c)
                })
                .collect()
        })
        .unwrap_or_default();
    let key = if written {
        "minecraft:written_book_content"
    } else {
        "minecraft:writable_book_content"
    };
    let mut content = match comp(item, key) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    if written && !content.contains_key("title") {
        let mut t = Compound::new();
        t.insert("raw".into(), Tag::String(String::new()));
        content.insert("title".into(), Tag::Compound(t));
    }
    let old = tag_list(content.get("pages"));
    content.insert("pages".into(), Tag::List(list_op(old, f, new)));
    set_comp(item, key, Tag::Compound(content));
}

fn book_cover(f: &Value, item: &mut Compound) {
    let key = "minecraft:written_book_content";
    let mut c = match comp(item, key) {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    if let Some(t) = f.get("title").and_then(Value::as_str) {
        let mut title = Compound::new();
        title.insert("raw".into(), Tag::String(t.to_owned()));
        c.insert("title".into(), Tag::Compound(title));
    } else if !c.contains_key("title") {
        let mut title = Compound::new();
        title.insert("raw".into(), Tag::String(String::new()));
        c.insert("title".into(), Tag::Compound(title));
    }
    if let Some(a) = f.get("author").and_then(Value::as_str) {
        c.insert("author".into(), Tag::String(a.to_owned()));
    }
    if let Some(g) = f.get("generation").and_then(Value::as_i64) {
        c.insert("generation".into(), Tag::Int(g as i32));
    }
    if !c.contains_key("author") {
        c.insert("author".into(), Tag::String(String::new()));
    }
    set_comp(item, key, Tag::Compound(c));
}

const DYE_COLORS: [i32; 16] = [
    0x00F9_FFFE,
    0x00F9_801D,
    0x00C7_4EBD,
    0x003A_B3DA,
    0x00FE_D83D,
    0x0080_C71F,
    0x00F3_8BAA,
    0x0047_4F52,
    0x009D_9D97,
    0x0016_9C9C,
    0x0089_32B8,
    0x003C_44AA,
    0x0083_5432,
    0x005E_7C16,
    0x00B0_2E26,
    0x001D_1D21,
];

// Mixes dyes into a color.
fn mix_dyes(current: Option<i32>, dyes: &[i32]) -> i32 {
    let (mut r, mut g, mut b, mut intensity, mut n) = (0i32, 0i32, 0i32, 0i32, 0i32);
    for c in current.into_iter().chain(dyes.iter().copied()) {
        let (cr, cg, cb) = ((c >> 16) & 255, (c >> 8) & 255, c & 255);
        intensity += cr.max(cg).max(cb);
        r += cr;
        g += cg;
        b += cb;
        n += 1;
    }
    if n == 0 {
        return 0;
    }
    let (r, g, b) = (r / n, g / n, b / n);
    let average = intensity as f32 / n as f32;
    let top = r.max(g).max(b) as f32;
    // A black result divides zero by zero.
    let scale = |v: i32| (v as f32 * average / top) as i32;
    (scale(r) << 16) | (scale(g) << 8) | scale(b)
}

// The result is a copy of one item.
fn random_dyes(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let rolls = int(env, f.get("number_of_dyes"));
    if rolls <= 0 {
        return;
    }
    let dyes: Vec<i32> = (0..rolls)
        .map(|_| DYE_COLORS[env.next_int(16) as usize])
        .collect();
    let now = current(item, "minecraft:dyed_color").and_then(|c| match c {
        Tag::Compound(c) => c.get("rgb").and_then(Tag::as_i64),
        o => o.as_i64(),
    });
    let rgb = mix_dyes(now.map(|v| v as i32), &dyes);
    if count(item) <= 0 {
        // An empty stack copies to the empty stack.
        item.insert("id".into(), Tag::String("minecraft:air".into()));
        item.insert("count".into(), Tag::Int(0));
        return;
    }
    set_comp(item, "minecraft:dyed_color", Tag::Int(rgb));
    item.insert("count".into(), Tag::Int(1));
}

fn registry_names(reg: &magnetite_data::registry::Registry) -> Vec<String> {
    reg.names.iter().map(|n| (*n).to_owned()).collect()
}

fn random_potion(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let mut pool = match f.get("options") {
        Some(o) => member_list("potion", o),
        None => registry_names(&magnetite_data::registries::POTION),
    };
    pool.retain(|p| p != "minecraft:empty");
    if pool.is_empty() {
        return;
    }
    let p = pool.swap_remove(env.next_int(pool.len() as i32) as usize);
    set_potion_id(item, &p);
}

fn set_potion_id(item: &mut Compound, id: &str) {
    let mut c = match comp(item, "minecraft:potion_contents") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    c.insert("potion".into(), Tag::String(full(id)));
    set_comp(item, "minecraft:potion_contents", Tag::Compound(c));
}

fn stew_effect(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let effects: Vec<&Value> = f
        .get("effects")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    if effects.is_empty() {
        return;
    }
    if id_of(item) != "minecraft:suspicious_stew" {
        return;
    }
    let pick = effects[env.next_int(effects.len() as i32) as usize];
    let effect = full(pick.get("type").and_then(Value::as_str).unwrap_or(""));
    let mut e = Compound::new();
    let mut ticks = int(env, pick.get("duration"));
    // Instant effects keep the duration in ticks.
    if !matches!(
        effect.as_str(),
        "minecraft:instant_health" | "minecraft:instant_damage" | "minecraft:saturation"
    ) {
        ticks = ticks.wrapping_mul(20);
    }
    e.insert("id".into(), Tag::String(effect));
    e.insert("duration".into(), Tag::Int(ticks));
    let mut list = tag_list(comp(item, "minecraft:suspicious_stew_effects"));
    list.push(Tag::Compound(e));
    set_comp(item, "minecraft:suspicious_stew_effects", Tag::List(list));
}

fn set_instrument(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    let pool = f
        .get("options")
        .map(|o| member_list("instrument", o))
        .unwrap_or_default();
    if pool.is_empty() {
        return;
    }
    let pick = pool[env.next_int(pool.len() as i32) as usize].clone();
    set_comp(item, "minecraft:instrument", Tag::String(pick));
}

fn toggle_tooltips(f: &Value, item: &mut Compound) {
    let Some(Value::Object(t)) = f.get("toggles") else {
        return;
    };
    let mut c = match comp(item, "minecraft:tooltip_display") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    let mut hidden: Vec<Tag> = tag_list(c.get("hidden_components"));
    for (k, v) in t {
        let id = full(k);
        hidden.retain(|h| h.as_str() != Some(id.as_str()));
        if !v.as_bool().unwrap_or(true) {
            hidden.push(Tag::String(id));
        }
    }
    c.insert("hidden_components".into(), Tag::List(hidden));
    set_comp(item, "minecraft:tooltip_display", Tag::Compound(c));
}

fn banner_patterns(f: &Value, item: &mut Compound) {
    let append = f.get("append").and_then(Value::as_bool).unwrap_or(false);
    let mut list = if append {
        tag_list(comp(item, "minecraft:banner_patterns"))
    } else {
        Vec::new()
    };
    for p in f
        .get("patterns")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        list.push(json_to_nbt(p));
    }
    set_comp(item, "minecraft:banner_patterns", Tag::List(list));
}

fn fill_player_head(env: &mut dyn FnEnv, item: &mut Compound) {
    if id_of(item) != "minecraft:player_head" {
        return;
    }
    if let Some(name) = env.player_name() {
        let mut p = Compound::new();
        p.insert("name".into(), Tag::String(name));
        set_comp(item, "minecraft:profile", Tag::Compound(p));
    }
}

// A small item predicate for the filtered function.
pub(crate) fn item_matches(p: &Value, item: &Compound) -> bool {
    let Some(o) = p.as_object() else { return true };
    o.iter().all(|(k, v)| match k.as_str() {
        "items" => member_list("item", v).contains(&id_of(item)),
        "count" => {
            let n = f64::from(count(item));
            match v {
                Value::Number(x) => x.as_f64() == Some(n),
                Value::Object(r) => {
                    r.get("min").and_then(Value::as_f64).is_none_or(|m| n >= m)
                        && r.get("max").and_then(Value::as_f64).is_none_or(|m| n <= m)
                }
                _ => true,
            }
        }
        "components" => v.as_object().is_none_or(|m| {
            m.iter()
                .all(|(ck, cv)| crate::item_sub::component_is(item, ck, &json_to_nbt(cv)))
        }),
        _ => true,
    })
}

/// Applies a function, a list of functions or a modifier name. A zero count means discarded.
pub fn apply(env: &mut dyn FnEnv, f: &Value, item: &mut Compound) {
    run(env, f, item, 0);
}

/// Runs one function of a kind whose condition already held.
pub fn apply_kind(env: &mut dyn FnEnv, kind: &str, f: &Value, item: &mut Compound) {
    one(env, short(kind), f, item, 0);
}

fn run(env: &mut dyn FnEnv, f: &Value, item: &mut Compound, depth: u32) {
    if depth > MAX_DEPTH {
        return;
    }
    match f {
        Value::Array(list) => {
            for x in list {
                run(env, x, item, depth + 1);
            }
        }
        Value::String(name) => {
            if let Some(_open) = Reading::of("item_modifier", name)
                && let Some(found) = env.named(&full(name))
            {
                run(env, &found, item, depth + 1);
            }
        }
        Value::Object(o) => {
            let ok = o.get("condition").is_none_or(|c| env.condition(c))
                && o.get("conditions").is_none_or(|c| {
                    c.as_array()
                        .is_none_or(|c| c.iter().all(|x| env.condition(x)))
                });
            if ok {
                let kind = o
                    .get("function")
                    .or_else(|| o.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                one(env, short(kind), f, item, depth);
            }
        }
        _ => {}
    }
}

fn one(env: &mut dyn FnEnv, kind: &str, f: &Value, item: &mut Compound, depth: u32) {
    match kind {
        "sequence" => {
            if let Some(l) = f.get("functions") {
                run(env, l, item, depth + 1);
            }
        }
        "reference" => {
            if let Some(n) = f.get("name") {
                run(env, n, item, depth + 1);
            }
        }
        "discard" => {
            item.insert("count".into(), Tag::Int(0));
        }
        "filtered" => {
            let pass = f
                .get("item_filter")
                .is_none_or(|p| crate::loot::item_predicate(p, Some(item)));
            if let Some(next) = f.get(if pass { "on_pass" } else { "on_fail" }) {
                run(env, next, item, depth + 1);
            }
        }
        "set_count" => {
            let n = int(env, f.get("count"));
            let add = f.get("add").and_then(Value::as_bool).unwrap_or(false);
            let cur = if add { count(item) } else { 0 };
            item.insert("count".into(), Tag::Int(cur.saturating_add(n)));
        }
        "limit_count" => {
            if let Some(l) = f.get("limit") {
                let (lo, hi) = match l {
                    Value::Object(o) => (
                        o.get("min").map(|v| env.int(v)),
                        o.get("max").map(|v| env.int(v)),
                    ),
                    v => {
                        let n = env.int(v);
                        (Some(n), Some(n))
                    }
                };
                let mut c = count(item);
                if let Some(lo) = lo {
                    c = c.max(lo);
                }
                if let Some(hi) = hi {
                    c = c.min(hi);
                }
                item.insert("count".into(), Tag::Int(c));
            }
        }
        "set_item" => {
            if let Some(i) = f.get("item").and_then(Value::as_str) {
                item.insert("id".into(), Tag::String(full(i)));
            }
        }
        "set_name" => set_name(env, f, item),
        "set_lore" => set_lore(env, f, item),
        "set_damage" => set_damage(env, f, item),
        "set_components" => {
            if let Some(Value::Object(cs)) = f.get("components") {
                for (k, v) in cs {
                    match k.strip_prefix('!') {
                        Some(id) => remove_comp(item, id),
                        None if matches!(short(k), "custom_data" | "bucket_entity_data") => {
                            set_comp(item, k, crate::item_sub::custom_data(&json_to_nbt(v)));
                        }
                        None => set_comp(item, k, json_to_nbt(v)),
                    }
                }
            }
        }
        "set_enchantments" => set_enchantments(env, f, item),
        "enchant_with_levels" => enchant_levels(env, f, item),
        "enchant_randomly" => enchant_randomly(env, f, item),
        "set_attributes" => set_attributes(env, f, item),
        "set_custom_data" => set_custom_data(env, f, item),
        "set_custom_model_data" => model_data(env, f, item),
        "set_banner_pattern" => banner_patterns(f, item),
        "set_book_cover" => book_cover(f, item),
        "set_firework_explosion" => {
            let base = match comp(item, "minecraft:firework_explosion") {
                Some(Tag::Compound(c)) => c.clone(),
                _ => Compound::new(),
            };
            let mut e = firework_explosion(f, &base);
            if !e.contains_key("shape") {
                e.insert("shape".into(), Tag::String("small_ball".into()));
            }
            set_comp(item, "minecraft:firework_explosion", Tag::Compound(e));
        }
        "set_fireworks" => set_fireworks(env, f, item),
        "set_instrument" => set_instrument(env, f, item),
        "set_loot_table" => {
            let mut c = Compound::new();
            if let Some(n) = f.get("name").and_then(Value::as_str) {
                c.insert("loot_table".into(), Tag::String(full(n)));
            }
            if let Some(s) = f.get("seed").map(|s| i64::from(env.int(s)))
                && s != 0
            {
                c.insert("seed".into(), Tag::Long(s));
            }
            set_comp(item, "minecraft:container_loot", Tag::Compound(c));
        }
        "set_ominous_bottle_amplifier" => {
            let a = int(env, f.get("amplifier"));
            set_comp(
                item,
                "minecraft:ominous_bottle_amplifier",
                Tag::Int(a.clamp(0, 4)),
            );
        }
        "set_potion" => {
            if let Some(i) = f.get("id").and_then(Value::as_str) {
                set_potion_id(item, i);
            }
        }
        "set_random_dyes" => random_dyes(env, f, item),
        "set_random_potion" => random_potion(env, f, item),
        "set_stew_effect" => stew_effect(env, f, item),
        "set_writable_book_pages" => book_pages(f, item, false),
        "set_written_book_pages" => book_pages(f, item, true),
        "toggle_tooltips" => toggle_tooltips(f, item),
        "fill_player_head" => fill_player_head(env, item),
        "modify_contents" => modify_contents(env, f, item, depth),
        "set_contents" => set_contents(env, f, item, depth),
        // These need a block, a killer, a tool or an explosion.
        "apply_bonus"
        | "copy_components"
        | "copy_custom_data"
        | "copy_name"
        | "copy_state"
        | "enchanted_count_increase"
        | "explosion_decay"
        | "exploration_map"
        | "furnace_smelt" => {}
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Env(u64);

    impl FnEnv for Env {
        fn next_float(&mut self) -> f32 {
            (self.next() % 1000) as f32 / 1000.0
        }
        fn next_int(&mut self, bound: i32) -> i32 {
            (self.next() % bound.max(1) as u64) as i32
        }
        fn number(&mut self, v: &Value) -> f64 {
            match v {
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                Value::Object(o) => o.get("value").and_then(Value::as_f64).unwrap_or(0.0),
                _ => 0.0,
            }
        }
        fn condition(&mut self, _c: &Value) -> bool {
            true
        }
    }

    impl Env {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    fn stack(id: &str) -> Compound {
        let mut c = Compound::new();
        c.insert("id".into(), Tag::String(id.into()));
        c.insert("count".into(), Tag::Int(1));
        c
    }

    fn run_all(fs: Value, item: &mut Compound) {
        apply(&mut Env(7), &fs, item);
        // The saved form must read back as a real stack.
        assert!(crate::item_nbt::item_from_nbt(item).is_some(), "{item:?}");
    }

    #[test]
    fn a_section_of_any_size_ends_with_the_list() {
        let list = |n: std::ops::Range<i32>| n.map(Tag::Int).collect::<Vec<_>>();
        let set = |offset: u64, size: u64| {
            let f = json!({"mode": "replace_section", "offset": offset, "size": size});
            list_op(list(0..4), &f, list(9..10))
        };
        assert_eq!(set(1, 2), [0, 9, 3].map(Tag::Int));
        assert_eq!(set(1, u64::MAX), [0, 9].map(Tag::Int));
        assert_eq!(set(u64::MAX, u64::MAX), [0, 1, 2, 3, 9].map(Tag::Int));
    }

    #[test]
    fn simple_functions_change_the_stack() {
        let mut s = stack("minecraft:diamond_sword");
        run_all(
            json!([
                {"function": "minecraft:set_count", "count": 3},
                {"function": "minecraft:set_name", "name": {"text": "Blade"}},
                {"function": "minecraft:set_lore", "lore": [{"text": "a"}, {"text": "b"}]},
                {"function": "minecraft:set_lore", "lore": [{"text": "c"}], "mode": "append"},
                {"function": "minecraft:set_damage", "damage": 0.5},
                {"function": "minecraft:set_enchantments", "enchantments": {"minecraft:sharpness": 3}},
                {"function": "minecraft:set_custom_model_data", "floats": {"values": [1.5]}},
                {"function": "minecraft:toggle_tooltips", "toggles": {"minecraft:enchantments": false}},
                {"function": "minecraft:set_attributes", "modifiers": [
                    {"id": "t", "attribute": "minecraft:attack_damage", "operation": "add_value", "amount": 2, "slot": "mainhand"}
                ]},
            ]),
            &mut s,
        );
        assert_eq!(count(&s), 3);
        let lore = tag_list(comp(&s, "minecraft:lore"));
        assert_eq!(lore.len(), 3);
        assert!(comp(&s, "minecraft:damage").and_then(Tag::as_i64).unwrap() > 0);
    }

    // An environment that allows the trade cost component.
    struct Trade(Env);

    impl FnEnv for Trade {
        fn next_float(&mut self) -> f32 {
            self.0.next_float()
        }
        fn next_int(&mut self, bound: i32) -> i32 {
            self.0.next_int(bound)
        }
        fn number(&mut self, v: &Value) -> f64 {
            self.0.number(v)
        }
        fn condition(&mut self, c: &Value) -> bool {
            self.0.condition(c)
        }
        fn additional_cost(&self) -> bool {
            true
        }
    }

    #[test]
    fn enchanting_adds_a_trade_cost_only_where_allowed() {
        let cost = |env: &mut dyn FnEnv, f: Value| {
            let mut s = stack("minecraft:book");
            apply(env, &f, &mut s);
            comp(&s, "minecraft:additional_trade_cost").and_then(Tag::as_i64)
        };
        let randomly = |include: bool| {
            json!({"function": "minecraft:enchant_randomly",
                "include_additional_cost_component": include})
        };
        assert!(cost(&mut Trade(Env(7)), randomly(true)).is_some_and(|c| c >= 5));
        assert_eq!(cost(&mut Trade(Env(7)), randomly(false)), None);
        assert_eq!(cost(&mut Env(7), randomly(true)), None);
        let levels = json!({"function": "minecraft:enchant_with_levels", "levels": 20,
            "include_additional_cost_component": true});
        assert_eq!(cost(&mut Trade(Env(7)), levels), Some(20));
    }

    #[test]
    fn enchanting_and_misc_functions_read_back() {
        let mut s = stack("minecraft:diamond_pickaxe");
        run_all(
            json!({"function": "minecraft:enchant_with_levels", "levels": 30}),
            &mut s,
        );
        assert!(comp(&s, "minecraft:enchantments").is_some(), "{s:?}");
        let mut b = stack("minecraft:book");
        run_all(json!({"function": "minecraft:enchant_randomly"}), &mut b);
        assert_eq!(id_of(&b), "minecraft:enchanted_book");
        let mut p = stack("minecraft:potion");
        run_all(json!({"function": "minecraft:set_random_potion"}), &mut p);
        let mut st = stack("minecraft:suspicious_stew");
        run_all(
            json!({"function": "minecraft:set_stew_effect", "effects": [{"type": "minecraft:blindness", "duration": 8}]}),
            &mut st,
        );
        let mut leather = stack("minecraft:leather_chestplate");
        run_all(
            json!({"function": "minecraft:set_random_dyes", "number_of_dyes": 2}),
            &mut leather,
        );
        assert!(comp(&leather, "minecraft:dyed_color").is_some());
        let mut f = stack("minecraft:firework_rocket");
        run_all(
            json!([
                {"function": "minecraft:set_fireworks", "flight_duration": 2,
                 "explosions": {"values": [{"shape": "star", "colors": [16711680]}]}},
            ]),
            &mut f,
        );
        let mut book = stack("minecraft:written_book");
        run_all(
            json!([
                {"function": "minecraft:set_book_cover", "title": "T", "author": "A"},
                {"function": "minecraft:set_written_book_pages", "pages": [{"text": "hi"}]},
            ]),
            &mut book,
        );
        let mut w = stack("minecraft:writable_book");
        run_all(
            json!({"function": "minecraft:set_writable_book_pages", "pages": ["one"]}),
            &mut w,
        );
        let mut shield = stack("minecraft:white_banner");
        run_all(
            json!({"function": "minecraft:set_banner_pattern", "patterns": [{"pattern": "minecraft:border", "color": "red"}]}),
            &mut shield,
        );
        let mut horn = stack("minecraft:goat_horn");
        run_all(
            json!({"function": "minecraft:set_instrument", "options": "#minecraft:regular_goat_horns"}),
            &mut horn,
        );
        let mut gone = stack("minecraft:stone");
        apply(
            &mut Env(1),
            &json!({"function": "minecraft:discard"}),
            &mut gone,
        );
        assert_eq!(count(&gone), 0);
    }

    // Logs the random draws and number reads in order.
    struct Log(Vec<String>, i32);

    impl FnEnv for Log {
        fn next_float(&mut self) -> f32 {
            self.0.push("float".into());
            0.5
        }
        fn next_int(&mut self, bound: i32) -> i32 {
            self.0.push(format!("int{bound}"));
            self.1.min(bound - 1)
        }
        fn number(&mut self, v: &Value) -> f64 {
            self.0.push("number".into());
            v.as_f64().unwrap_or(0.0)
        }
        fn condition(&mut self, _c: &Value) -> bool {
            true
        }
    }

    fn modifiers(s: &Compound) -> Vec<(String, String, f64, String)> {
        tag_list(comp(s, "minecraft:attribute_modifiers"))
            .iter()
            .filter_map(Tag::as_compound)
            .map(|c| {
                let f = |k: &str| c.get(k).and_then(Tag::as_str).unwrap_or("any").to_owned();
                let amount = match c.get("amount") {
                    Some(Tag::Double(d)) => *d,
                    _ => f64::NAN,
                };
                (f("type"), f("id"), amount, f("slot"))
            })
            .collect()
    }

    #[test]
    fn set_attributes_draws_the_slot_before_the_amount_and_replaces_by_id() {
        let mut s = stack("minecraft:stick");
        let mut log = Log(Vec::new(), 1);
        apply(
            &mut log,
            &json!({"function": "minecraft:set_attributes", "modifiers": [
                {"id": "a", "attribute": "attack_damage", "operation": "add_value", "amount": 2, "slot": "head"},
                {"id": "b", "attribute": "armor", "operation": "add_value", "amount": 3, "slot": ["feet", "chest", "legs"]},
                {"id": "a", "attribute": "attack_damage", "operation": "add_multiplied_base", "amount": 4, "slot": ["mainhand", "any"]},
            ]}),
            &mut s,
        );
        // A single slot still draws.
        assert_eq!(
            log.0,
            ["int1", "number", "int3", "number", "int2", "number"]
        );
        assert_eq!(
            modifiers(&s),
            [
                (
                    "minecraft:armor".into(),
                    "minecraft:b".into(),
                    3.0,
                    "chest".into()
                ),
                (
                    "minecraft:attack_damage".into(),
                    "minecraft:a".into(),
                    4.0,
                    "any".into()
                ),
            ]
        );
        // The default slot is left out of the saved form.
        let saved = tag_list(comp(&s, "minecraft:attribute_modifiers"));
        assert!(saved[1].as_compound().unwrap().get("slot").is_none());
    }

    #[test]
    fn set_attributes_without_replace_starts_from_the_default_modifiers() {
        let mut s = stack("minecraft:diamond_sword");
        apply(
            &mut Log(Vec::new(), 0),
            &json!({"function": "minecraft:set_attributes", "replace": false, "modifiers": [
                {"id": "minecraft:base_attack_damage", "attribute": "minecraft:attack_damage",
                 "operation": "add_value", "amount": 9, "slot": "mainhand"},
                {"id": "speedy", "attribute": "minecraft:movement_speed",
                 "operation": "add_multiplied_total", "amount": 0.5, "slot": "offhand"},
            ]}),
            &mut s,
        );
        let m = modifiers(&s);
        let names: Vec<&str> = m.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(
            names,
            [
                "minecraft:base_attack_speed",
                "minecraft:base_attack_damage",
                "minecraft:speedy"
            ]
        );
        assert_eq!(m[1].2, 9.0);
        // Replacing drops the defaults.
        let mut r = stack("minecraft:diamond_sword");
        apply(
            &mut Log(Vec::new(), 0),
            &json!({"function": "minecraft:set_attributes", "modifiers": [
                {"id": "x", "attribute": "minecraft:luck", "operation": "add_value", "amount": 1, "slot": "any"},
            ]}),
            &mut r,
        );
        assert_eq!(modifiers(&r).len(), 1);
    }

    #[test]
    fn dyes_mix_like_vanilla() {
        let white = DYE_COLORS[0];
        let red = DYE_COLORS[14];
        let black = DYE_COLORS[15];
        assert_eq!(mix_dyes(None, &[red]), red);
        assert_eq!(mix_dyes(None, &[white, black]), 0x008B_8E90);
        assert_eq!(mix_dyes(Some(0), &[]), 0);
        assert_eq!(mix_dyes(Some(red), &[red]), red);
    }

    #[test]
    fn random_dyes_roll_each_dye_and_copy_one_item() {
        let mut s = stack("minecraft:leather_helmet");
        s.insert("count".into(), Tag::Int(3));
        let mut log = Log(Vec::new(), 14);
        apply(
            &mut log,
            &json!({"function": "minecraft:set_random_dyes", "number_of_dyes": 2}),
            &mut s,
        );
        // The count is read before any dye is drawn.
        assert_eq!(log.0, ["number", "int16", "int16"]);
        assert_eq!(count(&s), 1);
        assert_eq!(
            comp(&s, "minecraft:dyed_color").and_then(Tag::as_i64),
            Some(i64::from(DYE_COLORS[14]))
        );
        // A second roll mixes with the color already there.
        let mut log = Log(Vec::new(), 15);
        apply(
            &mut log,
            &json!({"function": "minecraft:set_random_dyes", "number_of_dyes": 1}),
            &mut s,
        );
        let want = mix_dyes(Some(DYE_COLORS[14]), &[DYE_COLORS[15]]);
        assert_eq!(
            comp(&s, "minecraft:dyed_color").and_then(Tag::as_i64),
            Some(i64::from(want))
        );
        // No dyes leave the stack alone.
        let mut z = stack("minecraft:leather_boots");
        z.insert("count".into(), Tag::Int(2));
        let mut log = Log(Vec::new(), 0);
        apply(
            &mut log,
            &json!({"function": "minecraft:set_random_dyes", "number_of_dyes": 0}),
            &mut z,
        );
        assert_eq!(log.0, ["number"]);
        assert_eq!(count(&z), 2);
        assert!(comp(&z, "minecraft:dyed_color").is_none());
    }
}
