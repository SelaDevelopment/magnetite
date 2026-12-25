#![doc = "Loot tables rolled like vanilla, the random drawn in the same order for pools, entries, conditions and functions."]

use crate::item_info::max_stack;
use crate::math::Rng;
use crate::reading::Reading;
use magnetite_data::files;
use magnetite_data::registries::ITEM;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// Facts of a roll beside its random that loot conditions may test.
#[derive(Default, Clone, Copy)]
pub struct LootContext<'a> {
    /// A player dealt the killing blow recently.
    pub killed_by_player: bool,
    /// The looted entity.
    pub this: Option<&'a LootEntity>,
    /// Where the roll happens.
    pub origin: Option<[f64; 3]>,
    /// The world around the origin.
    pub world: Option<&'a dyn LootWorld>,
    /// The item behind the roll such as a fishing rod.
    pub tool: Option<&'a ItemStack>,
    /// Live slots of the entities of the roll.
    pub slots: Option<&'a dyn LootSlots>,
}

/// Numbered slots a slots entry may read.
pub trait LootSlots {
    /// Stack in a numbered slot in saved form.
    fn slot(
        &self,
        owner: crate::slot_source::SlotOwner,
        slot: i32,
    ) -> Option<magnetite_nbt::Compound>;
}

/// What a location check may ask of the world.
pub trait LootWorld {
    /// Biome name with its namespace at a block.
    fn biome(&self, pos: [i32; 3]) -> Option<String>;
    /// Tests an environment attribute check at a point.
    fn attribute_check(&self, _check: &Value, _at: Option<[f64; 3]>) -> Option<bool> {
        None
    }
    /// Tests a condition of an enchantment. None when this world does not know it.
    fn condition(
        &self,
        _kind: &str,
        _condition: &Value,
        _ctx: &crate::enchant_fx::EnchantContext<'_>,
        _level: i32,
    ) -> Option<bool> {
        None
    }
    /// A text with its parts filled in for an entity.
    fn fill_text(&self, _who: i32, _text: &Component) -> Option<Component> {
        None
    }
}

/// Tests an environment attribute check in the world this thread works in.
pub type AttributeCheck = fn(&Value, Option<[f64; 3]>) -> bool;

static ATTRIBUTE_CHECK: OnceLock<AttributeCheck> = OnceLock::new();

/// Sets the test for rolls that name no world.
pub fn set_attribute_check(test: AttributeCheck) {
    let _ = ATTRIBUTE_CHECK.set(test);
}

/// Tests an environment attribute check in the world of a roll or else the one this thread works in.
pub fn attribute_check(world: Option<&dyn LootWorld>, check: &Value, at: Option<[f64; 3]>) -> bool {
    world
        .and_then(|w| w.attribute_check(check, at))
        .unwrap_or_else(|| ATTRIBUTE_CHECK.get().is_some_and(|f| f(check, at)))
}

/// Facts of a roll that most callers leave at their defaults.
pub struct LootExtra<'a> {
    /// Luck of the player the roll is for.
    pub luck: f32,
    /// Level of an enchantment by name without namespace on the main hand of the attacker.
    pub attacker_enchant: &'a dyn Fn(&str) -> i32,
}

fn no_enchant(_: &str) -> i32 {
    0
}

impl Default for LootExtra<'_> {
    fn default() -> Self {
        Self {
            luck: 0.0,
            attacker_enchant: &no_enchant,
        }
    }
}

/// What a loot roll asks of the place it rolls in.
pub trait LootEnv {
    /// Random int from zero up to a bound of at least one.
    fn next_int(&mut self, bound: i32) -> i32;
    /// Random float from zero up to one.
    fn next_float(&mut self) -> f32;
    /// Luck of the player the roll is for.
    fn luck(&self) -> f32 {
        0.0
    }
    /// Level of an enchantment by name without namespace on the tool.
    fn tool_enchant(&self, _ench: &str) -> Option<i32> {
        None
    }
    /// Level of an enchantment by name without namespace on the attacker.
    fn attacker_enchant(&self, _ench: &str) -> i32 {
        0
    }
    /// Radius of the explosion behind the roll.
    fn explosion_radius(&self) -> Option<f32> {
        None
    }
    /// Level of the enchantment whose effect is tested.
    fn enchantment_level(&self) -> Option<i32> {
        None
    }
    /// Tests a condition on the context such as killed by player.
    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool>;
    /// Runs a function that reads the context.
    fn context_function(&mut self, _kind: &str, _f: &Value, _s: &mut ItemStack) -> bool {
        false
    }
    /// Items of a dynamic entry.
    fn dynamic(&mut self, _name: &str, _out: &mut Vec<ItemStack>) {}
    /// Non empty stacks the slot source of a slots entry reaches.
    fn slots(&mut self, _source: &Value, _out: &mut Vec<ItemStack>) {}
    /// Name of the player the roll is for.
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
}

const MAX_DEPTH: u32 = 24;

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn full(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn pack_tables() -> &'static RwLock<HashMap<String, Value>> {
    static T: OnceLock<RwLock<HashMap<String, Value>>> = OnceLock::new();
    T.get_or_init(Default::default)
}

/// Replaces the loot tables of data packs.
pub fn set_pack_loot_tables(tables: HashMap<String, Value>) {
    SLOTS_USED.store(
        tables.values().any(has_slot_source),
        std::sync::atomic::Ordering::Relaxed,
    );
    *pack_tables().write().unwrap_or_else(|e| e.into_inner()) = tables;
}

// Whether some data pack table has a slots entry.
static SLOTS_USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn has_slot_source(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.contains_key("slot_source") || o.values().any(has_slot_source),
        Value::Array(a) => a.iter().any(has_slot_source),
        _ => false,
    }
}

/// True when some loot table reads slots.
pub fn slots_used() -> bool {
    SLOTS_USED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A loot table of a data pack by id with or without the minecraft namespace.
pub fn pack_loot_table(id: &str) -> Option<Value> {
    pack_tables()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&full(id))
        .cloned()
}

// Vanilla data files by path.
fn cached_file(path: &str) -> Option<Arc<Value>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<Value>>>>> = OnceLock::new();
    let mut map = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.entry(path.to_owned())
        .or_insert_with(|| files::data_json(path).map(Arc::new))
        .clone()
}

/// A loot table by id.
pub fn loot_table(id: &str) -> Option<Arc<Value>> {
    if let Some(t) = pack_loot_table(id) {
        return Some(Arc::new(t));
    }
    cached_file(&format!("loot_table/{}.json", short(id)))
}

fn predicate(id: &str) -> Option<Arc<Value>> {
    cached_file(&format!("predicate/{}.json", short(id)))
}

fn item_modifier(id: &str) -> Option<Arc<Value>> {
    cached_file(&format!("item_modifier/{}.json", short(id)))
}

// Java Math.round of a float.
pub(crate) fn java_round(x: f32) -> i32 {
    if x.is_nan() {
        return 0;
    }
    let f = x.floor();
    (if x - f >= 0.5 { f + 1.0 } else { f }) as i32
}

// A float to an int like the int providers.
fn float_to_int(x: f32) -> Option<i32> {
    if !x.is_finite() {
        return None;
    }
    i32::try_from(x as i64).ok()
}

fn arg<'v>(o: &'v serde_json::Map<String, Value>, key: &str) -> &'v Value {
    o.get(key).unwrap_or(&Value::Null)
}

fn inputs(o: &serde_json::Map<String, Value>) -> Vec<&Value> {
    match o.get("inputs") {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) => vec![v],
        None => Vec::new(),
    }
}

// Picks from a weighted distribution.
fn weighted<'v>(env: &mut dyn LootEnv, o: &'v serde_json::Map<String, Value>) -> Option<&'v Value> {
    let list = o.get("distribution")?.as_array()?;
    let weight = |e: &Value| e.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32;
    let total: i32 = list.iter().map(weight).sum();
    if total <= 0 {
        return None;
    }
    let mut pick = env.next_int(total);
    for e in list {
        pick -= weight(e);
        if pick < 0 {
            return e.get("data");
        }
    }
    None
}

// The value a conditional or dispatcher provider selects.
fn selected<'v>(
    env: &mut dyn LootEnv,
    kind: &str,
    o: &'v serde_json::Map<String, Value>,
    depth: u32,
) -> Option<&'v Value> {
    if kind == "conditional" {
        return if test(env, arg(o, "condition"), depth + 1) {
            o.get("on_true")
        } else {
            o.get("on_false")
        };
    }
    for case in o
        .get("cases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if test(
            env,
            case.get("condition").unwrap_or(&Value::Null),
            depth + 1,
        ) {
            return case.get("value");
        }
    }
    o.get("default")
}

// An int provider.
fn int_of(env: &mut dyn LootEnv, v: &Value, depth: u32) -> Option<i32> {
    if depth > MAX_DEPTH {
        return Some(0);
    }
    let o = match v {
        Value::Number(n) => {
            return Some(
                n.as_i64()
                    .map_or_else(|| n.as_f64().unwrap_or(0.0) as i32, |i| i as i32),
            );
        }
        Value::String(id) => {
            let _open = Reading::of("context_int_provider", id)?;
            let named = cached_file(&format!("context_int_provider/{}.json", short(id)))?;
            return int_of(env, &named, depth + 1);
        }
        Value::Object(o) => o,
        _ => return Some(0),
    };
    let kind = o
        .get("type")
        .and_then(Value::as_str)
        .map_or("uniform", short);
    let d = depth + 1;
    Some(match kind {
        "constant" => return int_of(env, arg(o, "value"), d),
        "uniform" => {
            let min = int_of(env, arg(o, "min"), d)?;
            let max = int_of(env, arg(o, "max"), d)?;
            let span = max.wrapping_sub(min).wrapping_add(1);
            if min >= max || span <= 0 {
                min
            } else {
                env.next_int(span) + min
            }
        }
        "binomial" => {
            let n = int_of(env, arg(o, "n"), d)?;
            let p = float_of(env, arg(o, "p"), d).filter(|p| p.is_finite())?;
            (0..n).filter(|_| env.next_float() < p).count() as i32
        }
        "from_float" => float_to_int(float_of(env, arg(o, "input"), d)?)?,
        "add" | "mul" => {
            let mut acc: i64 = if kind == "add" { 0 } else { 1 };
            for x in inputs(o) {
                let x = i64::from(int_of(env, x, d)?);
                acc = if kind == "add" {
                    acc.wrapping_add(x)
                } else {
                    acc.wrapping_mul(x)
                };
            }
            i32::try_from(acc).ok()?
        }
        "min" | "max" => {
            let mut acc = if kind == "min" { i32::MAX } else { i32::MIN };
            for x in inputs(o) {
                let x = int_of(env, x, d)?;
                acc = if kind == "min" {
                    acc.min(x)
                } else {
                    acc.max(x)
                };
            }
            acc
        }
        "avg" => {
            let list = inputs(o);
            let mut sum: i64 = 0;
            for x in &list {
                sum += i64::from(int_of(env, x, d)?);
            }
            if list.is_empty() {
                return None;
            }
            i32::try_from(sum / list.len() as i64).ok()?
        }
        "sub" | "div" | "mod" | "floor_mod" | "floor_div" => {
            let l = int_of(env, arg(o, "left"), d)?;
            let r = int_of(env, arg(o, "right"), d)?;
            match kind {
                "sub" => l.checked_sub(r)?,
                _ if r == 0 => return None,
                "div" => l.wrapping_div(r),
                "mod" => l.wrapping_rem(r),
                "floor_mod" => l.wrapping_rem(r).wrapping_add(r).wrapping_rem(r),
                _ => {
                    let q = l.checked_div(r)?;
                    if (l % r != 0) && ((l < 0) != (r < 0)) {
                        q - 1
                    } else {
                        q
                    }
                }
            }
        }
        "abs" => int_of(env, arg(o, "input"), d)?.checked_abs()?,
        "negate" => int_of(env, arg(o, "input"), d)?.checked_neg()?,
        "pow" => {
            let base = int_of(env, arg(o, "base"), d)?;
            let exp = int_of(env, arg(o, "exponent"), d)?;
            if (base == 0 && exp == 0) || exp < 0 {
                return None;
            }
            base.checked_pow(exp as u32)?
        }
        "weighted_list" => {
            let pick = weighted(env, o)?;
            return int_of(env, pick, d);
        }
        "conditional" | "number_dispatcher" => {
            return match selected(env, kind, o, d) {
                Some(v) => int_of(env, v, d),
                None => Some(0),
            };
        }
        _ => 0,
    })
}

// A float provider.
fn float_of(env: &mut dyn LootEnv, v: &Value, depth: u32) -> Option<f32> {
    if depth > MAX_DEPTH {
        return Some(0.0);
    }
    let o = match v {
        Value::Number(n) => return Some(n.as_f64().unwrap_or(0.0) as f32),
        Value::String(id) => {
            let _open = Reading::of("context_float_provider", id)?;
            let named = cached_file(&format!("context_float_provider/{}.json", short(id)))?;
            return float_of(env, &named, depth + 1);
        }
        Value::Object(o) => o,
        _ => return Some(0.0),
    };
    let kind = o
        .get("type")
        .and_then(Value::as_str)
        .map_or("uniform", short);
    let d = depth + 1;
    let one = |env: &mut dyn LootEnv, key: &str| float_of(env, arg(o, key), d);
    Some(match kind {
        "constant" => return one(env, "value"),
        "uniform" => {
            let min = one(env, "min")?;
            let max = one(env, "max")?;
            if min >= max {
                min
            } else {
                env.next_float() * (max - min) + min
            }
        }
        // Old packs use these int providers where floats are read now.
        "binomial" | "from_float" | "score" | "storage" => int_of(env, v, d)? as f32,
        "from_int" => int_of(env, arg(o, "input"), d)? as f32,
        "add" | "mul" | "min" | "max" | "avg" | "length" => {
            let list = inputs(o);
            let mut acc = match kind {
                "mul" => 1.0,
                "min" => f32::MAX,
                "max" => -f32::MAX,
                _ => 0.0,
            };
            for x in &list {
                let x = float_of(env, x, d)?;
                acc = match kind {
                    "mul" => acc * x,
                    "min" => acc.min(x),
                    "max" => acc.max(x),
                    "length" => acc + x * x,
                    _ => acc + x,
                };
            }
            match kind {
                "avg" => acc / list.len() as f32,
                "length" => acc.sqrt(),
                _ => acc,
            }
        }
        "sub" | "div" | "mod" => {
            if kind == "mod" {
                let r = one(env, "right")?;
                if r == 0.0 {
                    return Some(f32::NAN);
                }
                let l = one(env, "left")?;
                l % r
            } else {
                let l = one(env, "left")?;
                let r = one(env, "right")?;
                if kind == "sub" { l - r } else { l / r }
            }
        }
        "pow" => {
            let base = one(env, "base")?;
            let exp = one(env, "exponent")?;
            if base == 0.0 && exp == 0.0 {
                f32::NAN
            } else {
                f64::from(base).powf(f64::from(exp)) as f32
            }
        }
        "enchantment_level" => level_value(arg(o, "amount"), env.enchantment_level().unwrap_or(0)),
        "abs" => one(env, "input")?.abs(),
        "negate" => -one(env, "input")?,
        "sqrt" => one(env, "input")?.sqrt(),
        "sin" => crate::math::mth::sin(f64::from(one(env, "input")?)),
        "cos" => crate::math::mth::cos(f64::from(one(env, "input")?)),
        "floor" => one(env, "input")?.floor(),
        "ceil" => one(env, "input")?.ceil(),
        "round" => java_round(one(env, "input")?) as f32,
        "truncate" => one(env, "input")?.trunc(),
        "weighted_list" => {
            let pick = weighted(env, o)?;
            return float_of(env, pick, d);
        }
        "conditional" | "number_dispatcher" => {
            return match selected(env, kind, o, d) {
                Some(v) => float_of(env, v, d),
                None => Some(0.0),
            };
        }
        _ => 0.0,
    })
}

/// Whole value of an int provider.
pub fn int_value(env: &mut dyn LootEnv, v: &Value) -> i32 {
    int_of(env, v, 0).unwrap_or(0)
}

/// Value of a float provider.
pub fn float_value(env: &mut dyn LootEnv, v: &Value) -> f32 {
    float_of(env, v, 0).filter(|f| f.is_finite()).unwrap_or(0.0)
}

/// A level based value of an enchantment.
pub fn level_value(v: &Value, level: i32) -> f32 {
    let Some(o) = v.as_object() else {
        return v.as_f64().unwrap_or(0.0) as f32;
    };
    let f = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    match o.get("type").and_then(Value::as_str).map_or("", short) {
        "linear" => f("base") + f("per_level_above_first") * (level - 1) as f32,
        "constant" => f("value"),
        "clamped" => level_value(arg(o, "value"), level).clamp(f("min"), f("max").max(f("min"))),
        "fraction" => {
            let den = level_value(arg(o, "denominator"), level);
            if den == 0.0 {
                0.0
            } else {
                level_value(arg(o, "numerator"), level) / den
            }
        }
        "levels_squared" => (level * level) as f32 + f("added"),
        "exponent" => f64::from(level_value(arg(o, "base"), level))
            .powf(f64::from(level_value(arg(o, "power"), level))) as f32,
        "lookup" => {
            let values = o.get("values").and_then(Value::as_array);
            match values.and_then(|a| a.get((level - 1).max(0) as usize)) {
                Some(x) if level >= 1 => x.as_f64().unwrap_or(0.0) as f32,
                _ => level_value(arg(o, "fallback"), level),
            }
        }
        _ => 0.0,
    }
}

// Tests a condition by its id.
fn test_named(env: &mut dyn LootEnv, id: &str, depth: u32) -> bool {
    let Some(_open) = Reading::of("predicate", id) else {
        return false;
    };
    predicate(id).is_some_and(|p| test(env, &p, depth))
}

/// Tests a loot condition.
pub fn test(env: &mut dyn LootEnv, c: &Value, depth: u32) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let o = match c {
        Value::String(id) => return test_named(env, id, depth + 1),
        Value::Array(list) => return list.iter().all(|x| test(env, x, depth + 1)),
        Value::Object(o) => o,
        _ => return false,
    };
    let kind = o
        .get("type")
        .or_else(|| o.get("condition"))
        .and_then(Value::as_str)
        .map_or("", short);
    let d = depth + 1;
    let terms = || {
        o.get("terms")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    match kind {
        "all_of" => terms().all(|t| test(env, t, d)),
        "any_of" => terms().any(|t| test(env, t, d)),
        "inverted" => !test(env, arg(o, "term"), d),
        "reference" => o
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|id| test_named(env, id, d)),
        "random_chance" => {
            let chance = float_value(env, arg(o, "chance"));
            env.next_float() < chance
        }
        "random_chance_with_enchanted_bonus" => {
            let ench = o.get("enchantment").and_then(Value::as_str).unwrap_or("");
            let level = env.attacker_enchant(short(ench));
            let chance = if level > 0 {
                level_value(arg(o, "enchanted_chance"), level)
            } else {
                o.get("unenchanted_chance")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32
            };
            env.next_float() < chance
        }
        "survives_explosion" => match env.explosion_radius() {
            Some(r) => env.next_float() <= 1.0 / r,
            None => true,
        },
        "table_bonus" => {
            let ench = o.get("enchantment").and_then(Value::as_str).unwrap_or("");
            let level = env.tool_enchant(short(ench)).unwrap_or(0).max(0) as usize;
            let chances = o.get("chances").and_then(Value::as_array);
            let Some(chances) = chances.filter(|a| !a.is_empty()) else {
                return false;
            };
            let chance = chances[level.min(chances.len() - 1)]
                .as_f64()
                .unwrap_or(0.0) as f32;
            env.next_float() < chance
        }
        "int_value_check" | "value_check" => {
            let v = int_value(env, arg(o, "value"));
            let range = o
                .get("test")
                .or_else(|| o.get("range"))
                .unwrap_or(&Value::Null);
            in_int_range(env, range, v)
        }
        "float_value_check" => {
            let v = float_value(env, arg(o, "value"));
            match o.get("test").unwrap_or(&Value::Null) {
                Value::Object(r) => {
                    r.get("min").is_none_or(|m| v >= float_value(env, m))
                        && r.get("max").is_none_or(|m| v <= float_value(env, m))
                }
                Value::Null => true,
                p => float_value(env, p) == v,
            }
        }
        _ => env.context_condition(kind, c).unwrap_or(false),
    }
}

fn in_int_range(env: &mut dyn LootEnv, range: &Value, v: i32) -> bool {
    match range {
        Value::Object(r) if r.contains_key("min") || r.contains_key("max") => {
            r.get("min").is_none_or(|m| v >= int_value(env, m))
                && r.get("max").is_none_or(|m| v <= int_value(env, m))
        }
        Value::Null => true,
        Value::Object(r) if r.is_empty() => true,
        p => int_value(env, p) == v,
    }
}

// The condition and the old conditions list of an entry, pool or function all hold.
fn holds(env: &mut dyn LootEnv, holder: &Value) -> bool {
    if let Some(c) = holder.get("condition")
        && !test(env, c, 0)
    {
        return false;
    }
    match holder.get("conditions") {
        Some(Value::Array(list)) => list.iter().all(|c| test(env, c, 0)),
        _ => true,
    }
}

fn modifier(holder: &Value) -> Option<&Value> {
    holder.get("modifier").or_else(|| holder.get("functions"))
}

/// Names of an id, a tag or a list of them in a registry.
pub fn holder_set(kind: &str, v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    crate::item_fn::members_into(kind, v, &mut out);
    out
}

// Items of a tag entry.
fn tag_items(e: &Value) -> Vec<String> {
    match (e.get("items"), e.get("name").and_then(Value::as_str)) {
        (Some(set), _) => holder_set("item", set),
        (None, Some(tag)) => holder_set(
            "item",
            &Value::String(format!("#{}", tag.trim_start_matches('#'))),
        ),
        _ => Vec::new(),
    }
}

fn stack_of(name: &str) -> ItemStack {
    match ITEM.id(&full(name)) {
        Some(id) if id != 0 => ItemStack::new(id as i32, 1),
        _ => ItemStack::empty(),
    }
}

// One pick a pool can make.
struct Choice<'v> {
    entry: &'v Value,
    leaf: Leaf<'v>,
    weight: i32,
    mods: Vec<&'v Value>,
}

enum Leaf<'v> {
    Entry,
    Item(String),
    Table(TableRef<'v>),
}

enum TableRef<'v> {
    Id(String),
    Inline(&'v Value),
}

fn table_refs(v: &Value) -> Vec<TableRef<'_>> {
    match v {
        Value::String(s) if s.starts_with('#') => Vec::new(),
        Value::String(s) => vec![TableRef::Id(s.clone())],
        Value::Array(a) => a.iter().flat_map(table_refs).collect(),
        Value::Object(_) => vec![TableRef::Inline(v)],
        _ => Vec::new(),
    }
}

fn entry_weight(env: &dyn LootEnv, e: &Value) -> i32 {
    let weight = e.get("weight").and_then(Value::as_i64).unwrap_or(1) as f32;
    let quality = e.get("quality").and_then(Value::as_i64).unwrap_or(0) as f32;
    ((weight + quality * env.luck()).floor() as i32).max(0)
}

// Adds the picks of an entry.
fn expand<'v>(
    env: &mut dyn LootEnv,
    e: &'v Value,
    wraps: &[&'v Value],
    out: &mut Vec<Choice<'v>>,
) -> bool {
    if !holds(env, e) {
        return false;
    }
    let kind = e.get("type").and_then(Value::as_str).map_or("", short);
    let children = || {
        e.get("children")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let mut own: Vec<&'v Value> = Vec::with_capacity(wraps.len() + 1);
    own.extend(modifier(e));
    own.extend_from_slice(wraps);
    let push = |out: &mut Vec<Choice<'v>>, leaf: Leaf<'v>, weight: i32, mods: &[&'v Value]| {
        if weight > 0 {
            out.push(Choice {
                entry: e,
                leaf,
                weight,
                mods: mods.to_vec(),
            });
        }
    };
    match kind {
        "alternatives" => children().any(|c| expand(env, c, &own, out)),
        "sequence" => children().all(|c| expand(env, c, &own, out)),
        "group" => {
            for c in children() {
                expand(env, c, &own, out);
            }
            true
        }
        "tag" | "loot_table" if e.get("expand").and_then(Value::as_bool) == Some(true) => {
            let weight = entry_weight(env, e);
            if kind == "tag" {
                for item in tag_items(e) {
                    push(out, Leaf::Item(item), weight, &own);
                }
            } else {
                for t in table_refs(
                    e.get("value")
                        .or_else(|| e.get("name"))
                        .unwrap_or(&Value::Null),
                ) {
                    push(out, Leaf::Table(t), weight, &own);
                }
            }
            true
        }
        "item" | "tag" | "loot_table" | "dynamic" | "empty" | "slots" => {
            let weight = entry_weight(env, e);
            push(out, Leaf::Entry, weight, &own);
            true
        }
        _ => false,
    }
}

// Makes the stacks of a picked entry and sends each through its modifiers.
fn create(
    env: &mut dyn LootEnv,
    choice: &Choice<'_>,
    chain: &[&Value],
    out: &mut Vec<ItemStack>,
    open: &Open<'_>,
) {
    let mut mods: Vec<&Value> = choice.mods.clone();
    mods.extend_from_slice(chain);
    let e = choice.entry;
    let mut made = Vec::new();
    match &choice.leaf {
        Leaf::Item(name) => made.push(stack_of(name)),
        Leaf::Table(t) => return nested(env, t, &mods, out, open),
        Leaf::Entry => match e.get("type").and_then(Value::as_str).map_or("", short) {
            "item" => made.push(stack_of(
                e.get("name").and_then(Value::as_str).unwrap_or(""),
            )),
            "tag" => made.extend(tag_items(e).iter().map(|n| stack_of(n))),
            "loot_table" => {
                for t in table_refs(
                    e.get("value")
                        .or_else(|| e.get("name"))
                        .unwrap_or(&Value::Null),
                ) {
                    nested(env, &t, &mods, out, open);
                }
                return;
            }
            "dynamic" => env.dynamic(
                e.get("name").and_then(Value::as_str).unwrap_or(""),
                &mut made,
            ),
            "slots" => env.slots(e.get("slot_source").unwrap_or(&Value::Null), &mut made),
            _ => {}
        },
    }
    for s in made {
        emit(env, s, &mods, out);
    }
}

// A table that is being rolled and the ones around it.
struct Open<'a> {
    id: Option<&'a str>,
    table: &'a Value,
    around: Option<&'a Open<'a>>,
    depth: u32,
}

impl Open<'_> {
    // True when a named table is already being rolled.
    fn holds(&self, id: &str, table: &Value) -> bool {
        let same = match self.id {
            Some(own) => short(own) == short(id),
            None => self.table == table,
        };
        same || self.around.is_some_and(|o| o.holds(id, table))
    }
}

fn nested(
    env: &mut dyn LootEnv,
    t: &TableRef<'_>,
    chain: &[&Value],
    out: &mut Vec<ItemStack>,
    open: &Open<'_>,
) {
    let mut roll = |id, table| {
        let depth = open.depth + 1;
        let around = Some(open);
        let next = Open {
            id,
            table,
            around,
            depth,
        };
        table_into(env, chain, out, &next);
    };
    match t {
        TableRef::Id(id) => {
            if let Some(table) = loot_table(id)
                && !open.holds(id, &table)
            {
                roll(Some(id), &table);
            }
        }
        TableRef::Inline(v) => roll(None, v),
    }
}

fn emit(env: &mut dyn LootEnv, mut s: ItemStack, mods: &[&Value], out: &mut Vec<ItemStack>) {
    for m in mods {
        apply(env, m, &mut s, 0);
    }
    out.push(s);
}

// One roll of a pool.
fn roll_once(
    env: &mut dyn LootEnv,
    pool: &Value,
    chain: &[&Value],
    out: &mut Vec<ItemStack>,
    open: &Open<'_>,
) {
    let mut choices = Vec::new();
    for e in pool
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        expand(env, e, &[], &mut choices);
    }
    let total: i32 = choices.iter().map(|c| c.weight).sum();
    if total == 0 || choices.is_empty() {
        return;
    }
    if choices.len() == 1 {
        return create(env, &choices[0], chain, out, open);
    }
    let mut index = env.next_int(total);
    for c in &choices {
        index -= c.weight;
        if index < 0 {
            return create(env, c, chain, out, open);
        }
    }
}

fn table_into(env: &mut dyn LootEnv, chain: &[&Value], out: &mut Vec<ItemStack>, open: &Open<'_>) {
    if open.depth > MAX_DEPTH {
        return;
    }
    let table = open.table;
    let mut mods: Vec<&Value> = Vec::with_capacity(chain.len() + 1);
    mods.extend(modifier(table));
    mods.extend_from_slice(chain);
    for pool in table
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !holds(env, pool) {
            continue;
        }
        let mut pool_mods: Vec<&Value> = Vec::with_capacity(mods.len() + 1);
        pool_mods.extend(modifier(pool));
        pool_mods.extend_from_slice(&mods);
        let rolls = int_value(env, pool.get("rolls").unwrap_or(&Value::from(1)));
        let bonus = float_value(env, pool.get("bonus_rolls").unwrap_or(&Value::from(0.0)));
        let count = rolls.wrapping_add((bonus * env.luck()).floor() as i32);
        for _ in 0..count {
            roll_once(env, pool, &pool_mods, out, open);
        }
    }
}

/// Rolls a table into raw stacks.
pub fn roll_table_raw(env: &mut dyn LootEnv, table: &Value, out: &mut Vec<ItemStack>) {
    let open = Open {
        id: None,
        table,
        around: None,
        depth: 0,
    };
    table_into(env, &[], out, &open);
}

/// Splits stacks above their stack limit.
pub fn split_stacks(items: Vec<ItemStack>) -> Vec<ItemStack> {
    let mut out = Vec::with_capacity(items.len());
    for mut s in items {
        if s.is_empty() || s.item == 0 {
            continue;
        }
        let max = max_stack(&s);
        while s.count > max {
            let mut part = s.clone();
            part.count = max;
            s.count -= max;
            out.push(part);
        }
        out.push(s);
    }
    out
}

// The count.
fn count_of(s: &ItemStack) -> i32 {
    if s.item == 0 || s.count <= 0 {
        0
    } else {
        s.count
    }
}

/// Runs an item modifier or a list of them on a stack.
pub(crate) fn apply_function(env: &mut dyn LootEnv, f: &Value, s: &mut ItemStack) {
    apply(env, f, s, 0);
}

// Runs an item modifier.
fn apply(env: &mut dyn LootEnv, f: &Value, s: &mut ItemStack, depth: u32) {
    if depth > MAX_DEPTH {
        return;
    }
    let o = match f {
        Value::Array(list) => {
            for x in list {
                apply(env, x, s, depth + 1);
            }
            return;
        }
        Value::String(id) => {
            if let Some(_open) = Reading::of("item_modifier", id)
                && let Some(m) = item_modifier(id)
            {
                apply(env, &m, s, depth + 1);
            }
            return;
        }
        Value::Object(o) => o,
        _ => return,
    };
    if !holds(env, f) {
        return;
    }
    let kind = o
        .get("type")
        .or_else(|| o.get("function"))
        .and_then(Value::as_str)
        .map_or("", short);
    let d = depth + 1;
    match kind {
        "set_count" => {
            let base = if o.get("add").and_then(Value::as_bool) == Some(true) {
                count_of(s)
            } else {
                0
            };
            s.count = base.wrapping_add(int_value(env, arg(o, "count")));
        }
        "limit_count" => {
            let (min, max) = match arg(o, "limit") {
                Value::Object(l) => (l.get("min"), l.get("max")),
                v @ Value::Number(_) => (Some(v), Some(v)),
                _ => (None, None),
            };
            let mut n = count_of(s);
            if let Some(min) = min {
                n = n.max(int_value(env, min));
            }
            if let Some(max) = max {
                n = n.min(int_value(env, max));
            }
            s.count = n;
        }
        "apply_bonus" => {
            let ench = o.get("enchantment").and_then(Value::as_str).unwrap_or("");
            let Some(level) = env.tool_enchant(short(ench)) else {
                return;
            };
            let p = arg(o, "parameters");
            let n = count_of(s);
            match o.get("formula").and_then(Value::as_str).map_or("", short) {
                "ore_drops" if level > 0 => {
                    let bonus = (env.next_int(level + 2) - 1).max(0);
                    s.count = n.wrapping_mul(bonus + 1);
                }
                "uniform_bonus_count" => {
                    let mult = p
                        .get("bonusMultiplier")
                        .and_then(Value::as_i64)
                        .unwrap_or(1) as i32;
                    s.count = n + env.next_int((mult * level + 1).max(1));
                }
                "binomial_with_bonus_count" => {
                    let extra = p.get("extra").and_then(Value::as_i64).unwrap_or(0) as i32;
                    let prob = p.get("probability").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    let mut n = n;
                    for _ in 0..(level + extra) {
                        if env.next_float() < prob {
                            n += 1;
                        }
                    }
                    s.count = n;
                }
                _ => {}
            }
        }
        "explosion_decay" => {
            if let Some(r) = env.explosion_radius() {
                let keep = 1.0 / r;
                let mut n = 0;
                for _ in 0..count_of(s) {
                    if env.next_float() <= keep {
                        n += 1;
                    }
                }
                s.count = n;
            }
        }
        "enchanted_count_increase" => {
            let ench = o.get("enchantment").and_then(Value::as_str).unwrap_or("");
            let level = env.attacker_enchant(short(ench));
            if level == 0 {
                return;
            }
            let add = level as f32 * float_value(env, arg(o, "count"));
            s.count = count_of(s).wrapping_add(java_round(add));
            let limit = o.get("limit").and_then(Value::as_i64).unwrap_or(0) as i32;
            if limit > 0 && count_of(s) > limit {
                s.count = limit;
            }
        }
        "discard" => *s = ItemStack::empty(),
        "sequence" => {
            if let Some(list) = o.get("functions") {
                apply(env, list, s, d);
            }
        }
        "reference" => {
            if let Some(name) = o.get("name") {
                apply(env, name, s, d);
            }
        }
        "filtered" => {
            let saved = crate::item_nbt::item_to_nbt(s);
            let pass = o
                .get("item_filter")
                .is_none_or(|p| item_predicate(p, Some(&saved)));
            if let Some(next) = o.get(if pass { "on_pass" } else { "on_fail" }) {
                apply(env, next, s, d);
            }
        }
        _ => {
            if !env.context_function(kind, f, s) {
                via_nbt(env, kind, f, s);
            }
        }
    }
}

// What the item functions on saved stacks ask of a loot roll.
struct Bridge<'e> {
    env: &'e mut dyn LootEnv,
}

impl crate::item_fn::FnEnv for Bridge<'_> {
    fn next_float(&mut self) -> f32 {
        self.env.next_float()
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.env.next_int(bound.max(1))
    }

    fn number(&mut self, v: &Value) -> f64 {
        f64::from(float_value(self.env, v))
    }

    fn int(&mut self, v: &Value) -> i32 {
        int_value(self.env, v)
    }

    fn condition(&mut self, c: &Value) -> bool {
        test(self.env, c, 0)
    }

    fn named(&self, id: &str) -> Option<Value> {
        item_modifier(id).map(|m| (*m).clone())
    }

    fn player_name(&self) -> Option<String> {
        self.env.player_name()
    }

    fn additional_cost(&self) -> bool {
        self.env.additional_cost()
    }

    fn fill_text(&self, who: &str, text: &Component) -> Option<Component> {
        self.env.fill_text(who, text)
    }
}

// Runs one of the shared item functions on the saved form of the stack.
fn via_nbt(env: &mut dyn LootEnv, kind: &str, f: &Value, s: &mut ItemStack) {
    if s.item == 0 {
        return;
    }
    let mut saved = crate::item_nbt::item_to_nbt(s);
    crate::item_fn::apply_kind(&mut Bridge { env }, kind, f, &mut saved);
    let count = saved
        .get("count")
        .and_then(magnetite_nbt::Tag::as_i64)
        .map_or(s.count, |c| c as i32);
    // Counts at or below zero still carry their item through later functions.
    saved.insert("count".into(), magnetite_nbt::Tag::Int(1));
    if saved.get("id").and_then(magnetite_nbt::Tag::as_str) == Some("minecraft:air") {
        *s = ItemStack::empty();
        return;
    }
    if let Some(back) = crate::item_nbt::item_from_nbt(&saved) {
        *s = back;
    }
    s.count = count;
}

/// Runs a roll with the random of a named sequence and reports whether it ran.
pub type SequenceHook = dyn Fn(&str, &mut dyn FnMut(&mut Rng)) -> bool + Send + Sync;

fn sequence_hook() -> &'static RwLock<Option<Arc<SequenceHook>>> {
    static H: RwLock<Option<Arc<SequenceHook>>> = RwLock::new(None);
    &H
}

thread_local! {
    static IN_SEQUENCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Installs the random sequences of the server.
pub fn set_sequence_hook(hook: Option<Arc<SequenceHook>>) {
    *sequence_hook().write().unwrap_or_else(|e| e.into_inner()) = hook;
}

/// Runs a roll with the random sequence a table names.
pub fn roll_with_sequence(table: &Value, roll: &mut dyn FnMut(&mut Rng)) -> bool {
    let Some(seq) = table.get("random_sequence").and_then(Value::as_str) else {
        return false;
    };
    let hook = sequence_hook()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    // Nested rolls use the random of the outer roll.
    let (Some(hook), false) = (hook, IN_SEQUENCE.get()) else {
        return false;
    };
    IN_SEQUENCE.set(true);
    let done = hook(seq, roll);
    IN_SEQUENCE.set(false);
    done
}

// A roll for a mob, a chest or a gameplay table.
struct MobEnv<'a, 'b> {
    ctx: &'a LootContext<'b>,
    extra: &'a LootExtra<'b>,
    rng: &'a mut Rng,
    kill: Option<&'a LootAttack>,
}

/// The facts of a mob, chest or gameplay roll as an environment.
pub fn mob_env<'a>(
    ctx: &'a LootContext<'a>,
    extra: &'a LootExtra<'a>,
    kill: Option<&'a LootAttack>,
    rng: &'a mut Rng,
) -> impl LootEnv + 'a {
    MobEnv {
        ctx,
        extra,
        rng,
        kill,
    }
}

impl MobEnv<'_, '_> {
    // An entity of the roll by its name in the context.
    fn party(&self, name: &str) -> Option<&LootEntity> {
        let kill = self.kill;
        match name {
            "this" => self.ctx.this,
            "attacker" => kill.and_then(|k| k.attacker.as_ref()),
            "direct_attacker" => kill.and_then(|k| k.direct_attacker.as_ref()),
            "attacking_player" => kill.and_then(|k| k.player.as_ref()),
            _ => None,
        }
    }
}

impl LootEnv for MobEnv<'_, '_> {
    fn fill_text(&self, who: &str, text: &Component) -> Option<Component> {
        self.ctx.world?.fill_text(self.party(who)?.id, text)
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.rng.next_int(bound)
    }

    fn next_float(&mut self) -> f32 {
        self.rng.next_float()
    }

    fn luck(&self) -> f32 {
        self.extra.luck
    }

    fn tool_enchant(&self, ench: &str) -> Option<i32> {
        self.ctx
            .tool
            .map(|t| crate::item_info::enchantment_level(t, ench))
    }

    fn attacker_enchant(&self, ench: &str) -> i32 {
        match self.kill {
            Some(k) => k.attacker.as_ref().map_or(0, |a| a.enchant_level(ench)),
            None => (self.extra.attacker_enchant)(ench),
        }
    }

    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool> {
        Some(match kind {
            "killed_by_player" => self.ctx.killed_by_player,
            "entity_properties" => {
                let who = c.get("entity").and_then(Value::as_str);
                let who = who.and_then(|who| self.party(who));
                // No predicate holds for anyone.
                c.get("predicate")
                    .is_none_or(|p| who.is_some_and(|e| e.matches(p)))
            }
            "damage_source_properties" => self
                .kill
                .is_some_and(|k| k.damage_matches(c.get("predicate"))),
            "location_check" => location_check(self.ctx, c),
            "environment_attribute_check" => attribute_check(self.ctx.world, c, self.ctx.origin),
            "match_tool" => self.ctx.tool.is_some_and(|t| tool_matches(t, c)),
            _ => return None,
        })
    }

    fn context_function(&mut self, kind: &str, f: &Value, s: &mut ItemStack) -> bool {
        match kind {
            "exploration_map" => crate::explore::draw(f, s, self.ctx.origin),
            "furnace_smelt" => smelt(s, f),
            _ => return false,
        }
        true
    }

    fn slots(&mut self, source: &Value, out: &mut Vec<ItemStack>) {
        let kill = self.kill;
        let mut roles: Vec<(&str, &LootEntity)> = Vec::new();
        if let Some(t) = self.ctx.this {
            roles.push(("this", t));
        }
        if let Some(k) = kill {
            for (name, e) in [
                ("attacker", &k.attacker),
                ("direct_attacker", &k.direct_attacker),
                ("attacking_player", &k.player),
            ] {
                if let Some(e) = e {
                    roles.push((name, e));
                }
            }
        }
        let store = LootStore {
            roles,
            live: self.ctx.slots,
        };
        slot_items(&store, source, out);
    }
}

/// Items a slot source reaches in a store.
pub fn slot_items(
    store: &dyn crate::slot_source::SlotStore,
    source: &Value,
    out: &mut Vec<ItemStack>,
) {
    let Ok(src) = crate::slot_source::SlotSource::holder(source) else {
        return;
    };
    for c in src.provide(store).copies(store) {
        if !crate::slot_source::is_empty(&c)
            && let Some(s) = crate::item_nbt::item_from_nbt(&c)
        {
            out.push(s);
        }
    }
}

// The entities of a roll as slot owners.
struct LootStore<'a> {
    roles: Vec<(&'a str, &'a LootEntity)>,
    live: Option<&'a dyn LootSlots>,
}

impl crate::slot_source::SlotStore for LootStore<'_> {
    fn get(
        &self,
        owner: crate::slot_source::SlotOwner,
        slot: i32,
    ) -> Option<magnetite_nbt::Compound> {
        if let Some(c) = self.live.and_then(|l| l.slot(owner, slot)) {
            return Some(c);
        }
        let crate::slot_source::SlotOwner::Entity(id) = owner else {
            return None;
        };
        let role = self.roles.iter().find(|(_, e)| e.id == id);
        role?.1.gear_slot(slot)
    }

    fn set(
        &mut self,
        _owner: crate::slot_source::SlotOwner,
        _slot: i32,
        _item: &magnetite_nbt::Compound,
    ) -> bool {
        false
    }

    fn owner(&self, source: &str) -> Option<crate::slot_source::SlotOwner> {
        self.roles
            .iter()
            .find(|(n, _)| *n == source)
            .map(|(_, e)| crate::slot_source::SlotOwner::Entity(e.id))
    }

    fn named(&self, id: &str) -> Option<Value> {
        crate::slot_source::pack_source(id)
    }
}

// A location check at the origin with its offsets.
/// Tests a tool condition.
pub fn tool_matches(tool: &ItemStack, c: &Value) -> bool {
    c.get("predicate").is_none_or(|p| {
        let saved = (!tool.is_empty()).then(|| crate::item_nbt::item_to_nbt(tool));
        item_predicate(p, saved.as_ref())
    })
}

pub(crate) fn location_check(ctx: &LootContext<'_>, c: &Value) -> bool {
    let Some(o) = ctx.origin else {
        return false;
    };
    let off = |k: &str| c.get(k).and_then(Value::as_i64).unwrap_or(0) as f64;
    let at = [
        o[0] + off("offsetX"),
        o[1] + off("offsetY"),
        o[2] + off("offsetZ"),
    ];
    c.get("predicate")
        .is_none_or(|p| location_matches(ctx.world, p, at))
}

// A location predicate at a point.
fn location_matches(world: Option<&dyn LootWorld>, p: &Value, at: [f64; 3]) -> bool {
    p.as_object().is_none_or(|p| {
        p.iter()
            .all(|(k, v)| location_part(world, k, v, at) == Some(true))
    })
}

// One part of a location predicate.
fn location_part(
    world: Option<&dyn LootWorld>,
    key: &str,
    v: &Value,
    at: [f64; 3],
) -> Option<bool> {
    let block = at.map(|v| v.floor() as i32);
    Some(match key {
        "position" => ["x", "y", "z"]
            .iter()
            .zip(at)
            .all(|(axis, have)| float_bounds(v.get(*axis), have)),
        "biomes" => world
            .and_then(|w| w.biome(block))
            .is_some_and(|b| holder_set("worldgen/biome", v).contains(&full(&b))),
        _ => return None,
    })
}

// A double range of a predicate.
fn float_bounds(r: Option<&Value>, v: f64) -> bool {
    match r {
        None | Some(Value::Null) => true,
        Some(Value::Number(n)) => n.as_f64() == Some(v),
        Some(Value::Object(b)) => {
            b.get("min").and_then(Value::as_f64).is_none_or(|m| v >= m)
                && b.get("max").and_then(Value::as_f64).is_none_or(|m| v <= m)
        }
        Some(_) => false,
    }
}

/// An entity of a loot roll.
#[derive(Debug, Clone, Default)]
pub struct LootEntity {
    /// Network id.
    pub id: i32,
    /// Entity type id with namespace.
    pub kind: String,
    /// Items worn and held by vanilla slot name such as mainhand.
    pub equipment: Vec<(&'static str, ItemStack)>,
    /// A living entity.
    pub living: bool,
    /// The entity is on fire.
    pub on_fire: bool,
    /// The entity is a baby.
    pub baby: bool,
    /// Movement state of the flags predicate.
    pub moving: MoveFlags,
    /// Entity data components by full id with their value name.
    pub components: Vec<(String, String)>,
    /// Sheared state of a sheep.
    pub sheared: Option<bool>,
    /// Size of a slime or magma cube.
    pub cube_size: Option<i32>,
    /// A raider.
    pub raider: Option<(bool, bool)>,
    /// A fishing hook in open water.
    pub open_water: Option<bool>,
    /// The entity it rides.
    pub vehicle: Option<Box<LootEntity>>,
    /// Distance fallen so far.
    pub fall_distance: f64,
    /// Movement of the last tick.
    pub movement: [f64; 3],
    /// Block state that affects its movement.
    pub below: Option<u32>,
    /// Ticks the entity has lived.
    pub age: i32,
    /// Game mode name and food level of a player.
    pub player: Option<(&'static str, i32)>,
}

/// Movement flags of an entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MoveFlags {
    /// Standing on the ground.
    pub on_ground: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub swimming: bool,
    /// A player flying with creative flight.
    pub flying: bool,
    /// Touching water.
    pub in_water: bool,
    /// Gliding with elytra.
    pub fall_flying: bool,
}

/// The kill behind an entity loot roll.
#[derive(Debug, Clone, Default)]
pub struct LootAttack {
    /// Damage type id with its namespace.
    pub damage: String,
    /// Entity that caused the damage.
    pub source: Option<LootEntity>,
    /// Entity that dealt the damage directly.
    pub direct: Option<LootEntity>,
    /// The attacking entity parameter.
    pub attacker: Option<LootEntity>,
    /// The direct attacking entity parameter.
    pub direct_attacker: Option<LootEntity>,
    /// The last player that hurt the entity.
    pub player: Option<LootEntity>,
}

impl LootEntity {
    // Stack in a numbered equipment slot of a living entity in saved form.
    fn gear_slot(&self, slot: i32) -> Option<magnetite_nbt::Compound> {
        let name = match slot {
            98 => "mainhand",
            99 => "offhand",
            100 => "feet",
            101 => "legs",
            102 => "chest",
            103 => "head",
            105 => "body",
            106 => "saddle",
            _ => return None,
        };
        if !self.living {
            return None;
        }
        let worn = self.equipment.iter().find(|(n, _)| *n == name);
        Some(match worn {
            Some((_, s)) if !s.is_empty() => crate::item_nbt::item_to_nbt(s),
            _ => magnetite_nbt::Compound::new(),
        })
    }
}

// Whether a vanilla equipment slot belongs to a slot group.
fn in_slot_group(group: &str, slot: &str) -> bool {
    match short(group) {
        "any" => true,
        "hand" => matches!(slot, "mainhand" | "offhand"),
        "armor" => matches!(slot, "feet" | "legs" | "chest" | "head" | "body"),
        g => g == slot,
    }
}

impl LootEntity {
    fn item(&self, slot: &str) -> Option<&ItemStack> {
        self.equipment
            .iter()
            .find(|(s, i)| *s == slot && !i.is_empty())
            .map(|(_, i)| i)
    }

    /// Best level of an enchantment over the slots it works in.
    pub fn enchant_level(&self, ench: &str) -> i32 {
        let Some(def) = cached_file(&format!("enchantment/{}.json", short(ench))) else {
            return 0;
        };
        let groups: Vec<&str> = match def.get("slots") {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            Some(Value::String(g)) => vec![g.as_str()],
            _ => Vec::new(),
        };
        self.equipment
            .iter()
            .filter(|(slot, s)| !s.is_empty() && groups.iter().any(|g| in_slot_group(g, slot)))
            .map(|(_, s)| crate::item_info::enchantment_level(s, short(ench)))
            .max()
            .unwrap_or(0)
    }

    /// Tests an entity predicate.
    pub fn matches(&self, pred: &Value) -> bool {
        pred.as_object()
            .is_none_or(|p| p.iter().all(|(k, v)| self.part(short(k), v) == Some(true)))
    }

    // One part of an entity predicate.
    fn part(&self, key: &str, v: &Value) -> Option<bool> {
        let want = |k: &str| v.get(k).and_then(Value::as_bool);
        Some(match key {
            "entity_type" => holder_set("entity_type", v).contains(&full(&self.kind)),
            "equipment" => {
                self.living
                    && v.as_object().is_some_and(|m| {
                        m.iter().all(|(slot, p)| {
                            let saved = self.item(slot).map(crate::item_nbt::item_to_nbt);
                            item_predicate(p, saved.as_ref())
                        })
                    })
            }
            "flags" => v.as_object().is_some_and(|f| self.flags_match(f)),
            "components" => v.as_object().is_some_and(|m| {
                m.iter().all(|(id, want)| {
                    let have = self.components.iter().find(|(c, _)| short(c) == short(id));
                    match (have, want.as_str()) {
                        (Some((_, have)), Some(want)) => short(have) == short(want),
                        _ => false,
                    }
                })
            }),
            "predicates" => v.as_object().is_some_and(|m| {
                m.iter().all(|(id, want)| {
                    // The entity answers like an item with its components.
                    let values = self
                        .components
                        .iter()
                        .map(|(c, v)| (full(c), magnetite_nbt::Tag::String(v.clone())))
                        .collect();
                    let mut holder = magnetite_nbt::Compound::new();
                    holder.insert("components".into(), magnetite_nbt::Tag::Compound(values));
                    item_sub_predicate(short(id), want, &holder) == Some(true)
                })
            }),
            "vehicle" => self.vehicle.as_deref().is_some_and(|e| e.matches(v)),
            "type_specific/sheep" => self
                .sheared
                .is_some_and(|s| want("sheared").is_none_or(|w| w == s)),
            "type_specific/cube_mob" => self
                .cube_size
                .is_some_and(|n| level_in(v.get("size"), i64::from(n))),
            "type_specific/raider" => self.raider.is_some_and(|(near, captain)| {
                want("has_raid").unwrap_or(false) == near
                    && want("is_captain").unwrap_or(false) == captain
            }),
            "type_specific/fishing_hook" => {
                want("in_open_water").is_none_or(|w| self.open_water == Some(w))
            }
            "movement" => self.movement_matches(v),
            "movement_affected_by" => v.as_object().is_some_and(|p| {
                p.iter()
                    .all(|(k, v)| k == "block" && self.below.is_some_and(|s| block_matches(v, s)))
            }),
            "periodic_tick" => v
                .as_i64()
                .is_some_and(|n| n > 0 && i64::from(self.age) % n == 0),
            "type_specific/player" => self.player.is_some_and(|(mode, food)| {
                v.as_object().is_some_and(|p| {
                    p.iter().all(|(k, v)| match k.as_str() {
                        "gamemode" => holder_names(v).iter().any(|m| short(m) == mode),
                        "food" => {
                            v.as_object()
                                .is_some_and(|f| f.keys().all(|k| k == "level"))
                                && level_in(v.get("level"), i64::from(food))
                        }
                        _ => false,
                    })
                })
            }),
            _ => return None,
        })
    }

    // The movement predicate on the last movement in blocks per second.
    fn movement_matches(&self, v: &Value) -> bool {
        let [x, y, z] = self.movement.map(|m| m * 20.0);
        let sqr = |r: Option<&Value>, s: f64| match r {
            Some(Value::Object(b)) => {
                b.get("min")
                    .and_then(Value::as_f64)
                    .is_none_or(|m| s >= m * m)
                    && b.get("max")
                        .and_then(Value::as_f64)
                        .is_none_or(|m| s <= m * m)
            }
            Some(Value::Number(n)) => n.as_f64().is_some_and(|m| s == m * m),
            _ => true,
        };
        float_bounds(v.get("x"), x)
            && float_bounds(v.get("y"), y)
            && float_bounds(v.get("z"), z)
            && sqr(v.get("speed"), x * x + y * y + z * z)
            && sqr(v.get("horizontal_speed"), x * x + z * z)
            && float_bounds(v.get("vertical_speed"), y.abs())
            && float_bounds(v.get("fall_distance"), self.fall_distance)
    }

    // The flags predicate, baby and fall flying only count for living entities.
    fn flags_match(&self, f: &serde_json::Map<String, Value>) -> bool {
        let m = self.moving;
        f.iter().all(|(flag, want)| {
            let Some(want) = want.as_bool() else {
                return true;
            };
            let have = match flag.as_str() {
                "is_on_ground" => m.on_ground,
                "is_on_fire" => self.on_fire,
                "is_sneaking" => m.sneaking,
                "is_sprinting" => m.sprinting,
                "is_swimming" => m.swimming,
                "is_flying" => self.living && (m.fall_flying || m.flying),
                "is_in_water" => m.in_water,
                "is_baby" if self.living => self.baby,
                "is_fall_flying" if self.living => m.fall_flying,
                _ => return true,
            };
            have == want
        })
    }
}

// Names of a plain id or a list of ids.
fn holder_names(v: &Value) -> Vec<&str> {
    match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// A block predicate on a state.
pub fn block_matches(p: &Value, state: u32) -> bool {
    let Some(info) = magnetite_data::blocks::block_of_state(state) else {
        return false;
    };
    if p.get("nbt").is_some()
        || p.get("blocks")
            .is_some_and(|set| !holder_set("block", set).contains(&full(info.name)))
    {
        return false;
    }
    let mut values = Vec::with_capacity(info.properties.len());
    let mut idx = state - info.first_state;
    for (name, vals) in info.properties.iter().rev() {
        let n = vals.len() as u32;
        values.push((*name, vals[(idx % n) as usize]));
        idx /= n;
    }
    p.get("state")
        .and_then(Value::as_object)
        .is_none_or(|props| {
            props.iter().all(|(k, want)| {
                let Some(&(_, have)) = values.iter().find(|(n, _)| n == k) else {
                    return false;
                };
                match want {
                    Value::String(s) => have == s,
                    Value::Bool(b) => have == b.to_string(),
                    Value::Number(n) => have == n.to_string(),
                    Value::Object(r) => {
                        let v: i64 = have.parse().unwrap_or(0);
                        let bound = |k: &str| {
                            r.get(k).and_then(|b| match b {
                                Value::String(s) => s.parse::<i64>().ok(),
                                b => b.as_i64(),
                            })
                        };
                        bound("min").is_none_or(|m| v >= m) && bound("max").is_none_or(|m| v <= m)
                    }
                    _ => false,
                }
            })
        })
}

/// An item predicate on a saved stack.
pub fn item_predicate(p: &Value, item: Option<&magnetite_nbt::Compound>) -> bool {
    let air = crate::item_nbt::item_to_nbt(&ItemStack::empty());
    let item = item.unwrap_or(&air);
    let Some(o) = p.as_object() else {
        return true;
    };
    let plain: serde_json::Map<String, Value> = o
        .iter()
        .filter(|(k, _)| k.as_str() != "predicates")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    crate::item_fn::item_matches(&Value::Object(plain), item)
        && o.get("predicates")
            .and_then(Value::as_object)
            .is_none_or(|preds| {
                preds
                    .iter()
                    .all(|(k, v)| item_sub_predicate(short(k), v, item) == Some(true))
            })
}

// One item sub predicate on a saved stack.
fn item_sub_predicate(key: &str, v: &Value, item: &magnetite_nbt::Compound) -> Option<bool> {
    match key {
        "enchantments" | "stored_enchantments" => {
            Some(enchantments_match(v, &enchant_list(item, key)))
        }
        _ => Some(crate::item_sub::test(key, v, item)),
    }
}

// Enchantments on a saved stack by full id with their levels.
pub(crate) fn enchant_list(item: &magnetite_nbt::Compound, key: &str) -> Vec<(String, i64)> {
    use magnetite_nbt::Tag;
    let Some(Tag::Compound(c)) = item.get("components") else {
        return Vec::new();
    };
    let c = match c.get(&format!("minecraft:{key}")) {
        Some(Tag::Compound(c)) => match c.get("levels") {
            Some(Tag::Compound(l)) => l,
            _ => c,
        },
        _ => return Vec::new(),
    };
    c.iter()
        .filter_map(|(k, v)| Some((full(k), v.as_i64()?)))
        .collect()
}

fn level_in(r: Option<&Value>, level: i64) -> bool {
    match r {
        None => true,
        Some(Value::Number(n)) => n.as_i64() == Some(level),
        Some(Value::Object(b)) => {
            b.get("min")
                .and_then(Value::as_i64)
                .is_none_or(|m| level >= m)
                && b.get("max")
                    .and_then(Value::as_i64)
                    .is_none_or(|m| level <= m)
        }
        Some(_) => false,
    }
}

// Every enchantment predicate finds a match.
fn enchantments_match(v: &Value, have: &[(String, i64)]) -> bool {
    let Some(list) = v.as_array() else {
        return false;
    };
    list.iter().all(|p| {
        let levels = p.get("levels");
        match p.get("enchantments") {
            Some(set) => holder_set("enchantment", set).iter().any(|e| {
                have.iter()
                    .any(|(id, l)| id == e && *l != 0 && level_in(levels, *l))
            }),
            None if levels.is_some() => have.iter().any(|(_, l)| level_in(levels, *l)),
            None => !have.is_empty(),
        }
    })
}

impl LootAttack {
    // A damage source predicate.
    pub(crate) fn damage_matches(&self, pred: Option<&Value>) -> bool {
        let Some(p) = pred.and_then(Value::as_object) else {
            return true;
        };
        let tags_hold = p
            .get("tags")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .all(|t| {
                let id = t.get("id").cloned().unwrap_or(Value::Null);
                let expected = t.get("expected").and_then(Value::as_bool).unwrap_or(true);
                holder_set("damage_type", &id).contains(&full(&self.damage)) == expected
            });
        let entity = |key: &str, e: Option<&LootEntity>| {
            p.get(key).is_none_or(|w| e.is_some_and(|e| e.matches(w)))
        };
        let direct = self.source.as_ref().map(|e| e.id) == self.direct.as_ref().map(|e| e.id);
        tags_hold
            && entity("direct_entity", self.direct.as_ref())
            && entity("source_entity", self.source.as_ref())
            && p.get("is_direct")
                .and_then(Value::as_bool)
                .is_none_or(|want| want == direct)
    }
}

// Smelting results by input item.
fn smelting() -> &'static HashMap<String, (String, i32)> {
    static S: OnceLock<HashMap<String, (String, i32)>> = OnceLock::new();
    S.get_or_init(|| {
        let mut map = HashMap::new();
        for path in files::list("recipe/") {
            let Some(r) = files::data_json(&path) else {
                continue;
            };
            if r.get("type").and_then(Value::as_str) != Some("minecraft:smelting") {
                continue;
            }
            let Some(result) = r.get("result") else {
                continue;
            };
            let id = result.get("id").and_then(Value::as_str).unwrap_or("");
            let count = result.get("count").and_then(Value::as_i64).unwrap_or(1) as i32;
            for input in holder_set("item", r.get("ingredient").unwrap_or(&Value::Null)) {
                map.entry(input).or_insert_with(|| (id.to_owned(), count));
            }
        }
        map
    })
}

// Smelts the stack.
fn smelt(s: &mut ItemStack, f: &Value) {
    if s.is_empty() {
        return;
    }
    let name = ITEM.name(s.item as u32).unwrap_or("minecraft:air");
    let Some((id, made)) = smelting().get(name) else {
        return;
    };
    let mut out = stack_of(id);
    if out.item == 0 {
        return;
    }
    let use_count = f.get("use_input_count").and_then(Value::as_bool) != Some(false);
    let n = if use_count { count_of(s) } else { 1 } * made;
    out.count = n.min(max_stack(&out));
    *s = out;
}

/// What an attacker or the breaker of a block brings to a loot roll.
#[derive(Debug, Clone, Default)]
pub struct KillerGear {
    /// The attacker with its equipment.
    pub entity: LootEntity,
    /// Luck attribute of the attacker.
    pub luck: f32,
    /// Its numbered slots.
    pub slots: Option<Arc<crate::SlotSnapshot>>,
    /// The account of a player.
    pub player: Option<uuid::Uuid>,
    /// A charged creeper that has not made a skull yet.
    pub makes_skull: bool,
}

impl KillerGear {
    /// An entity nothing but its id is known of.
    pub fn unknown(id: i32) -> Self {
        Self {
            entity: LootEntity {
                id,
                ..LootEntity::default()
            },
            ..Self::default()
        }
    }

    /// Stack in a numbered slot in saved form.
    pub fn slot(
        &self,
        owner: crate::slot_source::SlotOwner,
        slot: i32,
    ) -> Option<magnetite_nbt::Compound> {
        let copied = self.slots.as_ref().and_then(|s| s.slot(owner, slot));
        copied.or_else(|| self.entity.gear_slot(slot))
    }
}

thread_local! {
    static KILLERS: std::cell::RefCell<Vec<KillerGear>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs a hit with the gear of the attacker known.
pub fn with_killer_gear<R>(gear: KillerGear, hit: impl FnOnce() -> R) -> R {
    with_killers(vec![gear], hit)
}

/// Runs a hit with everyone behind it known.
pub fn with_killers<R>(gear: Vec<KillerGear>, hit: impl FnOnce() -> R) -> R {
    let _known = know_killers(gear);
    hit()
}

/// Everyone behind the hits of this thread until the value is dropped.
#[must_use = "dropping it forgets them"]
pub struct KnownKillers(Vec<KillerGear>);

impl Drop for KnownKillers {
    fn drop(&mut self) {
        KILLERS.set(std::mem::take(&mut self.0));
    }
}

/// Makes everyone behind the next hits known.
pub fn know_killers(gear: Vec<KillerGear>) -> KnownKillers {
    KnownKillers(KILLERS.replace(gear))
}

/// True while a kill by this creeper makes a skull.
pub(crate) fn makes_skull(killer: i32) -> bool {
    KILLERS.with_borrow(|k| k.iter().any(|g| g.entity.id == killer && g.makes_skull))
}

/// A creeper made its one skull.
pub(crate) fn skull_made(killer: i32) {
    KILLERS.with_borrow_mut(|k| {
        let creeper = k.iter_mut().find(|g| g.entity.id == killer);
        if let Some(g) = creeper {
            g.makes_skull = false;
        }
    });
}

/// The gear of an attacker while its hit runs.
pub fn killer_gear(attacker: i32) -> Option<KillerGear> {
    KILLERS.with_borrow(|k| k.iter().find(|g| g.entity.id == attacker).cloned())
}

/// The kill behind a death.
pub fn kill_attack(src: &crate::entity::DamageSource, gear: Option<&KillerGear>) -> LootAttack {
    let source = gear.map(|g| g.entity.clone());
    // A projectile hits directly with itself.
    let direct = match src.direct.filter(|&d| src.attacker != Some(d)) {
        Some(id) => Some(
            killer_gear(id)
                .unwrap_or_else(|| KillerGear::unknown(id))
                .entity,
        ),
        None if src.is("minecraft:is_projectile") => Some(KillerGear::unknown(-1).entity),
        None => source.clone(),
    };
    LootAttack {
        damage: src.type_name().to_owned(),
        player: source.clone().filter(|e| e.kind == "minecraft:player"),
        direct: direct.clone(),
        direct_attacker: direct,
        attacker: source.clone(),
        source,
    }
}

/// Rolls a loot table such as entities/cow.
pub fn roll_loot(id: &str, ctx: &LootContext<'_>, rng: &mut Rng) -> Vec<ItemStack> {
    roll_loot_with(id, ctx, &LootExtra::default(), rng)
}

/// Rolls a loot table with luck and attacker gear.
pub fn roll_loot_with(
    id: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    rng: &mut Rng,
) -> Vec<ItemStack> {
    roll_entity(id, ctx, extra, None, rng)
}

/// Rolls an entity loot table with the kill behind it.
pub fn roll_kill_loot(
    id: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    attack: &LootAttack,
    rng: &mut Rng,
) -> Vec<ItemStack> {
    roll_entity(id, ctx, extra, Some(attack), rng)
}

fn roll_entity(
    id: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    kill: Option<&LootAttack>,
    rng: &mut Rng,
) -> Vec<ItemStack> {
    let Some(t) = loot_table(id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let sequenced = roll_with_sequence(&t, &mut |r| {
        let env = &mut MobEnv {
            ctx,
            extra,
            rng: r,
            kill,
        };
        roll_table_raw(env, &t, &mut out)
    });
    if !sequenced {
        let env = &mut MobEnv {
            ctx,
            extra,
            rng,
            kill,
        };
        roll_table_raw(env, &t, &mut out);
    }
    split_stacks(out)
}

/// Rolls an equipment table and fits each stack to a vanilla slot index.
pub fn roll_equipment(
    table: &str,
    ctx: &LootContext<'_>,
    rng: &mut Rng,
) -> Vec<(usize, ItemStack)> {
    const SLOTS: [&str; 8] = [
        "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
    ];
    let mut out: Vec<(usize, ItemStack)> = Vec::new();
    for mut s in roll_loot(table, ctx, rng) {
        if s.is_empty() {
            continue;
        }
        // Worn items go to their slot.
        let slot = crate::item_info::equip_slot(&s)
            .map_or(Some(0), |n| SLOTS.iter().position(|x| *x == n));
        let Some(slot) = slot.filter(|i| out.iter().all(|(o, _)| o != i)) else {
            continue;
        };
        // Armor, body and saddle slots take one item.
        if slot >= 2 {
            s.count = s.count.min(1);
        }
        out.push((slot, s));
    }
    out
}

/// Every loot condition object in a table, a predicate or a modifier.
pub fn conditions_in(v: &Value) -> Vec<&Value> {
    fn walk<'v>(v: &'v Value, out: &mut Vec<&'v Value>) {
        match v {
            Value::Object(o) => {
                for (k, x) in o {
                    match (k.as_str(), x) {
                        ("condition" | "term", Value::Object(_)) => out.push(x),
                        ("conditions" | "terms", Value::Array(a)) => {
                            out.extend(a.iter().filter(|c| c.is_object()));
                        }
                        _ => {}
                    }
                    walk(x, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(v, &mut out);
    out
}

/// Condition kinds any roll tests.
pub const GENERIC_CONDITIONS: &[&str] = &[
    "all_of",
    "any_of",
    "inverted",
    "reference",
    "random_chance",
    "random_chance_with_enchanted_bonus",
    "survives_explosion",
    "table_bonus",
    "int_value_check",
    "value_check",
    "float_value_check",
];

/// Rolls a loot table with the given random only.
pub fn roll_loot_seeded(id: &str, ctx: &LootContext<'_>, rng: &mut Rng) -> Vec<ItemStack> {
    let Some(t) = loot_table(id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let extra = LootExtra::default();
    roll_table_raw(
        &mut MobEnv {
            ctx,
            extra: &extra,
            rng,
            kill: None,
        },
        &t,
        &mut out,
    );
    split_stacks(out)
}

/// Fills free container slots.
pub fn fill_loot(
    id: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    seed: i64,
    free: &[usize],
    fallback: &mut dyn FnMut() -> Rng,
) -> Vec<(usize, ItemStack)> {
    let Some(t) = loot_table(id) else {
        return Vec::new();
    };
    let mut placed = Vec::new();
    let mut run = |r: &mut Rng| {
        let mut out = Vec::new();
        let env = &mut MobEnv {
            ctx,
            extra,
            rng: r,
            kill: None,
        };
        roll_table_raw(env, &t, &mut out);
        placed = place_in_slots(split_stacks(out), free.to_vec(), r);
    };
    if seed != 0 {
        run(&mut Rng::new(seed as u64));
    } else if !roll_with_sequence(&t, &mut run) {
        run(&mut fallback());
    }
    placed
}

/// Draws the placement of rolled stacks takes.
pub trait SlotDraws {
    /// Random int from zero up to a bound of at least one.
    fn next_int(&mut self, bound: i32) -> i32;
    /// Fair coin.
    fn next_bool(&mut self) -> bool;
}

impl SlotDraws for Rng {
    fn next_int(&mut self, bound: i32) -> i32 {
        Rng::next_int(self, bound)
    }

    fn next_bool(&mut self) -> bool {
        Rng::next_bool(self)
    }
}

/// Shuffles a list.
pub fn shuffle<T>(list: &mut [T], r: &mut impl SlotDraws) {
    for i in (2..=list.len()).rev() {
        let j = r.next_int(i as i32) as usize;
        list.swap(i - 1, j);
    }
}

/// Spreads rolled stacks over shuffled free slots like the end of vanilla LootTable fill.
pub fn place_in_slots(
    mut items: Vec<ItemStack>,
    mut slots: Vec<usize>,
    r: &mut impl SlotDraws,
) -> Vec<(usize, ItemStack)> {
    shuffle(&mut slots, r);
    // Larger stacks split while free slots remain.
    let mut split: Vec<ItemStack> = Vec::new();
    items.retain(|s| {
        if s.is_empty() {
            return false;
        }
        if s.count > 1 {
            split.push(s.clone());
            return false;
        }
        true
    });
    while slots.len() as i64 - items.len() as i64 - split.len() as i64 > 0 && !split.is_empty() {
        let last = split.len() as i32 - 1;
        let at = if last > 0 { r.next_int(last + 1) } else { 0 };
        let mut stack = split.remove(at as usize);
        let half = stack.count / 2;
        let take = if half > 1 { r.next_int(half) + 1 } else { 1 };
        let mut copy = stack.clone();
        copy.count = take;
        stack.count -= take;
        if stack.count > 1 && r.next_bool() {
            split.push(stack);
        } else {
            items.push(stack);
        }
        if copy.count > 1 && r.next_bool() {
            split.push(copy);
        } else {
            items.push(copy);
        }
    }
    items.append(&mut split);
    shuffle(&mut items, r);
    let mut out = Vec::with_capacity(items.len());
    for s in items {
        let Some(slot) = slots.pop() else {
            break;
        };
        out.push((slot, s));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_player(this: Option<&LootEntity>) -> LootContext<'_> {
        LootContext {
            killed_by_player: true,
            this,
            ..Default::default()
        }
    }

    fn mob(kind: &str) -> LootEntity {
        LootEntity {
            kind: full(kind),
            living: true,
            ..Default::default()
        }
    }

    fn data_file(path: &str, json: serde_json::Value) {
        files::set_entry(path, json.to_string().into_bytes());
    }

    #[test]
    fn a_table_skips_the_tables_that_are_already_open() {
        use serde_json::json;
        let table = |inner: &[&str]| {
            let entry = |t: &&str| json!({"type": "loot_table", "value": t});
            let stick = json!({"type": "item", "name": "stick"});
            let entries = std::iter::once(stick).chain(inner.iter().map(entry));
            let pools: Vec<_> = entries
                .map(|e| json!({"rolls": 1, "entries": [e]}))
                .collect();
            json!({ "pools": pools })
        };
        data_file(
            "loot_table/test/a.json",
            table(&["test/b", "test/b", "test/a"]),
        );
        data_file(
            "loot_table/test/b.json",
            table(&["test/a", "minecraft:test/b"]),
        );
        let count = |id: &str| {
            let ctx = LootContext::default();
            let all = roll_loot_seeded(id, &ctx, &mut Rng::new(1));
            all.iter().map(|s| s.count).sum::<i32>()
        };
        assert_eq!(count("test/a"), 3);
        assert_eq!(count("test/b"), 2);
    }

    #[test]
    fn data_files_that_read_themselves_end() {
        use serde_json::json;
        let own = json!({"condition": "reference", "name": "test/own"});
        data_file(
            "predicate/test/own.json",
            json!({"condition": "all_of", "terms": [
                {"condition": "inverted", "term": own},
                {"condition": "inverted", "term": own},
                {"condition": "random_chance", "chance": {"type": "conditional",
                    "condition": own, "on_true": 0.0, "on_false": 1.0}},
            ]}),
        );
        data_file(
            "item_modifier/test/own.json",
            json!([{"function": "set_count", "count": 1, "add": true}, "test/own", "test/own"]),
        );
        data_file(
            "context_int_provider/test/own.json",
            json!({"type": "add", "inputs": [2, "test/own", "test/own"]}),
        );
        let (ctx, extra) = Default::default();
        let mut rng = Rng::new(1);
        let env = &mut mob_env(&ctx, &extra, None, &mut rng);
        assert!(test(env, &own, 0));
        let mut stack = stack_of("stick");
        apply_function(env, &json!("test/own"), &mut stack);
        assert_eq!(stack.count, 2);
        int_value(env, &json!("test/own"));
    }

    #[test]
    fn cow_drops_beef() {
        let beef = ITEM.id("beef").unwrap() as i32;
        let leather = ITEM.id("leather").unwrap() as i32;
        let cow = mob("cow");
        let mut rng = Rng::new(5);
        for _ in 0..50 {
            let drops = roll_loot("entities/cow", &by_player(Some(&cow)), &mut rng);
            let b = drops
                .iter()
                .find(|s| s.item == beef)
                .expect("beef always drops");
            assert!((1..=3).contains(&b.count));
            assert!(
                drops
                    .iter()
                    .all(|s| s.item == beef || (s.item == leather && (1..=2).contains(&s.count)))
            );
        }
    }

    #[test]
    fn burning_cow_drops_cooked_beef() {
        let cow = LootEntity {
            on_fire: true,
            ..mob("cow")
        };
        let cooked = ITEM.id("cooked_beef").unwrap() as i32;
        let drops = roll_loot("entities/cow", &by_player(Some(&cow)), &mut Rng::new(3));
        assert!(drops.iter().any(|s| s.item == cooked), "{drops:?}");
    }

    #[test]
    fn sheep_drops_wool_of_its_color() {
        let sheep = |sheared| LootEntity {
            components: vec![("minecraft:sheep/color".into(), "red".into())],
            sheared: Some(sheared),
            ..mob("sheep")
        };
        let wool = ITEM.id("red_wool").unwrap() as i32;
        let woolly = sheep(false);
        let drops = roll_loot(
            "entities/sheep",
            &by_player(Some(&woolly)),
            &mut Rng::new(1),
        );
        assert!(
            drops.iter().any(|s| s.item == wool && s.count == 1),
            "{drops:?}"
        );
        let bare = sheep(true);
        let drops = roll_loot("entities/sheep", &by_player(Some(&bare)), &mut Rng::new(1));
        assert!(drops.iter().all(|s| s.item != wool));
    }

    #[test]
    fn java_rounding() {
        assert_eq!(java_round(2.5), 3);
        assert_eq!(java_round(-2.5), -2);
        assert_eq!(java_round(0.499_999_97), 0);
        assert_eq!(java_round(-0.6), -1);
    }
}

#[cfg(test)]
mod reward_tests {
    use super::*;

    #[test]
    fn trial_chamber_reward_tables_roll_items() {
        let ctx = LootContext::default();
        let mut rng = Rng::new(5);
        let mut any = false;
        for _ in 0..20 {
            any |= !roll_loot("chests/trial_chambers/reward", &ctx, &mut rng).is_empty();
        }
        assert!(any, "the reward table rolled nothing");
    }
}

#[cfg(test)]
mod kill_tests {
    use super::*;

    fn ctx(by_player: bool) -> LootContext<'static> {
        LootContext {
            killed_by_player: by_player,
            ..Default::default()
        }
    }

    // A slime small enough to drop slime balls.
    fn small_slime() -> LootEntity {
        LootEntity {
            kind: "minecraft:slime".into(),
            living: true,
            cube_size: Some(1),
            ..Default::default()
        }
    }

    fn stack(id: &str, enchants: &[(&str, i32)]) -> ItemStack {
        let mut tag = magnetite_nbt::Compound::new();
        tag.insert("id".into(), magnetite_nbt::Tag::String(full(id)));
        tag.insert("count".into(), magnetite_nbt::Tag::Int(1));
        if !enchants.is_empty() {
            let levels = enchants
                .iter()
                .map(|(e, l)| (full(e), magnetite_nbt::Tag::Int(*l)))
                .collect();
            let mut comps = magnetite_nbt::Compound::new();
            comps.insert(
                "minecraft:enchantments".into(),
                magnetite_nbt::Tag::Compound(levels),
            );
            tag.insert("components".into(), magnetite_nbt::Tag::Compound(comps));
        }
        crate::item_nbt::item_from_nbt(&tag).expect("a real item")
    }

    fn holder(kind: &str, slot: &'static str, item: ItemStack) -> LootEntity {
        LootEntity {
            id: 7,
            kind: kind.into(),
            equipment: vec![(slot, item)],
            living: true,
            ..Default::default()
        }
    }

    // The loot command kills with magic and the source entity as both attackers.
    fn command_kill(killer: Option<LootEntity>) -> LootAttack {
        LootAttack {
            damage: "minecraft:magic".into(),
            attacker: killer.clone(),
            direct_attacker: killer.clone(),
            player: killer.filter(|k| k.kind == "minecraft:player"),
            ..Default::default()
        }
    }

    fn names(v: &[ItemStack]) -> Vec<String> {
        v.iter()
            .map(|s| format!("{}*{}", ITEM.name(s.item as u32).unwrap_or("?"), s.count))
            .collect()
    }

    #[test]
    fn main_hand_looting_of_the_attacker_counts_like_the_gear_path() {
        let sword = stack("diamond_sword", &[("looting", 3)]);
        let killer = holder("minecraft:player", "mainhand", sword.clone());
        let three = |e: &str| if e == "looting" { 3 } else { 0 };
        let gear = LootExtra {
            luck: 0.0,
            attacker_enchant: &three,
        };
        for seed in 0..40u64 {
            let a = roll_kill_loot(
                "entities/skeleton",
                &ctx(true),
                &LootExtra::default(),
                &command_kill(Some(killer.clone())),
                &mut Rng::xoroshiro(seed as i64),
            );
            let b = roll_loot_with(
                "entities/skeleton",
                &ctx(true),
                &gear,
                &mut Rng::xoroshiro(seed as i64),
            );
            assert_eq!(names(&a), names(&b), "seed {seed}");
        }
        // Looting only works from the main hand.
        let off = holder("minecraft:player", "offhand", sword);
        assert_eq!(off.enchant_level("looting"), 0);
        assert_eq!(killer.enchant_level("minecraft:looting"), 3);
    }

    #[test]
    fn creeper_drops_a_disc_only_for_a_skeleton_attacker() {
        let disc = |drops: &[ItemStack]| {
            drops.iter().any(|s| {
                ITEM.name(s.item as u32)
                    .is_some_and(|n| n.contains("music_disc"))
            })
        };
        let skeleton = holder("minecraft:skeleton", "mainhand", stack("bow", &[]));
        let zombie = holder("minecraft:zombie", "mainhand", ItemStack::empty());
        for seed in 0..5 {
            let drops = roll_kill_loot(
                "entities/creeper",
                &ctx(false),
                &LootExtra::default(),
                &command_kill(Some(skeleton.clone())),
                &mut Rng::xoroshiro(seed),
            );
            assert!(disc(&drops), "{:?}", names(&drops));
            let drops = roll_kill_loot(
                "entities/creeper",
                &ctx(false),
                &LootExtra::default(),
                &command_kill(Some(zombie.clone())),
                &mut Rng::xoroshiro(seed),
            );
            assert!(!disc(&drops), "{:?}", names(&drops));
        }
    }

    #[test]
    fn a_fire_aspect_weapon_cooks_the_drops() {
        let cooked = ITEM.id("cooked_beef").unwrap() as i32;
        let raw = ITEM.id("beef").unwrap() as i32;
        let hot = holder(
            "minecraft:player",
            "mainhand",
            stack("iron_sword", &[("fire_aspect", 1)]),
        );
        let cold = holder("minecraft:player", "mainhand", stack("iron_sword", &[]));
        let drops = roll_kill_loot(
            "entities/cow",
            &ctx(true),
            &LootExtra::default(),
            &command_kill(Some(hot)),
            &mut Rng::new(3),
        );
        assert!(
            drops.iter().any(|s| s.item == cooked),
            "{:?}",
            names(&drops)
        );
        let drops = roll_kill_loot(
            "entities/cow",
            &ctx(true),
            &LootExtra::default(),
            &command_kill(Some(cold)),
            &mut Rng::new(3),
        );
        assert!(drops.iter().any(|s| s.item == raw), "{:?}", names(&drops));
        // The console has no attacker.
        let drops = roll_kill_loot(
            "entities/cow",
            &ctx(false),
            &LootExtra::default(),
            &command_kill(None),
            &mut Rng::new(3),
        );
        assert!(drops.iter().all(|s| s.item != cooked));
    }

    #[test]
    fn damage_source_conditions_see_the_damage_entities() {
        let ball = ITEM.id("slime_ball").unwrap() as i32;
        let frog = LootEntity {
            id: 3,
            kind: "minecraft:frog".into(),
            ..Default::default()
        };
        let eaten = LootAttack {
            damage: "minecraft:mob_attack".into(),
            source: Some(frog.clone()),
            direct: Some(frog.clone()),
            attacker: Some(frog.clone()),
            direct_attacker: Some(frog),
            player: None,
        };
        let slime = small_slime();
        let drops = roll_kill_loot(
            "entities/slime",
            &LootContext {
                this: Some(&slime),
                ..ctx(false)
            },
            &LootExtra::default(),
            &eaten,
            &mut Rng::new(1),
        );
        assert_eq!(names(&drops), ["minecraft:slime_ball*1"]);
        // Magic from a command has no source entity.
        let by_frog =
            serde_json::json!({"source_entity": {"minecraft:entity_type": "minecraft:frog"}});
        assert!(eaten.damage_matches(Some(&by_frog)));
        assert!(!command_kill(None).damage_matches(Some(&by_frog)));
        let skeleton = holder("minecraft:skeleton", "mainhand", ItemStack::empty());
        assert!(!command_kill(Some(skeleton)).damage_matches(Some(&by_frog)));
        assert!(drops.iter().all(|s| s.item == ball));
        let tags = serde_json::json!({"tags": [{"id": "#minecraft:is_lightning", "expected": false}], "is_direct": true});
        assert!(command_kill(None).damage_matches(Some(&tags)));
        let wants_source = serde_json::json!({"source_entity": {}});
        assert!(!command_kill(None).damage_matches(Some(&wants_source)));
        assert!(eaten.damage_matches(Some(&wants_source)));
    }

    #[test]
    fn real_kills_see_their_attacker_like_vanilla() {
        use crate::entity::DamageSource;
        use crate::math::Vec3;
        let gear = |entity: LootEntity| KillerGear {
            entity,
            ..KillerGear::default()
        };
        let roll = |table: &str, by_player: bool, attack: &LootAttack, seed: u64| {
            let ctx = ctx(by_player);
            roll_kill_loot(
                table,
                &ctx,
                &LootExtra::default(),
                attack,
                &mut Rng::new(seed),
            )
        };
        // A skeleton arrow kill drops a disc.
        let skeleton = gear(holder("minecraft:skeleton", "mainhand", stack("bow", &[])));
        let arrow = DamageSource::projectile("arrow", Some(7), false, Vec3::ZERO);
        let attack = kill_attack(&arrow, Some(&skeleton));
        assert_eq!(attack.damage, "minecraft:arrow");
        let drops = roll("entities/creeper", false, &attack, 1);
        let disc = drops.iter().any(|s| {
            ITEM.name(s.item as u32)
                .is_some_and(|n| n.contains("music_disc"))
        });
        assert!(disc, "{:?}", names(&drops));
        assert!(!attack.damage_matches(Some(&serde_json::json!({"is_direct": true}))));
        // A fire aspect sword cooks in melee but not through an arrow.
        let sword = stack("iron_sword", &[("fire_aspect", 1)]);
        let player = gear(holder("minecraft:player", "mainhand", sword));
        let cooked = ITEM.id("cooked_beef").unwrap() as i32;
        let melee = DamageSource::named("player_attack").caused_by(7, Vec3::ZERO, true);
        let drops = roll("entities/cow", true, &kill_attack(&melee, Some(&player)), 3);
        assert!(
            drops.iter().any(|s| s.item == cooked),
            "{:?}",
            names(&drops)
        );
        let shot = DamageSource::projectile("arrow", Some(7), true, Vec3::ZERO);
        let drops = roll("entities/cow", true, &kill_attack(&shot, Some(&player)), 3);
        assert!(
            drops.iter().all(|s| s.item != cooked),
            "{:?}",
            names(&drops)
        );
        // A frog's tongue gives exactly one slime ball.
        let frog = gear(LootEntity {
            id: 7,
            kind: "minecraft:frog".into(),
            ..Default::default()
        });
        let tongue = DamageSource::mob_attack(7, Vec3::ZERO);
        let slime = small_slime();
        let drops = roll_kill_loot(
            "entities/slime",
            &LootContext {
                this: Some(&slime),
                ..ctx(false)
            },
            &LootExtra::default(),
            &kill_attack(&tongue, Some(&frog)),
            &mut Rng::new(1),
        );
        assert_eq!(names(&drops), ["minecraft:slime_ball*1"]);
    }
}

#[cfg(test)]
#[path = "loot_condition_tests.rs"]
mod condition_tests;

#[cfg(test)]
mod slots_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_slots_entry_drops_what_the_entity_wears() {
        let helmet = ItemStack::new(ITEM.id("diamond_helmet").unwrap() as i32, 1);
        let this = LootEntity {
            id: 7,
            kind: "minecraft:zombie".into(),
            living: true,
            equipment: vec![("head", helmet.clone())],
            ..Default::default()
        };
        let ctx = LootContext {
            this: Some(&this),
            ..Default::default()
        };
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:slots",
            "slot_source": {"type": "minecraft:slot_range", "source": "this", "slots": "armor.*"}
        }]}]});
        let mut rng = Rng::new(1);
        let mut out = Vec::new();
        let env = &mut MobEnv {
            ctx: &ctx,
            extra: &LootExtra::default(),
            rng: &mut rng,
            kill: None,
        };
        roll_table_raw(env, &table, &mut out);
        assert_eq!(out, vec![helmet], "empty armor slots drop nothing");
    }

    #[test]
    fn a_dying_mob_gives_its_own_inventory_to_slots_entries() {
        let kind = magnetite_data::entities::by_name("piglin").unwrap();
        let pos = crate::Vec3::new(0.5, 0.0, 0.5);
        let mut piglin: crate::entity::Entity<()> =
            crate::entity::spawned(crate::mob::new_mob(4, kind, pos, Rng::new(1)).unwrap());
        let gold = ItemStack::new(ITEM.id("gold_ingot").unwrap() as i32, 9);
        assert!(piglin.set_slot_item(302, gold.clone(), &mut Vec::new()));
        let this = piglin.loot_entity();
        let own = piglin.slot_snapshot();
        let ctx = LootContext {
            this: Some(&this),
            slots: Some(&own),
            ..Default::default()
        };
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:slots",
            "slot_source": {"type": "minecraft:slot_range", "source": "this", "slots": "mob.inventory.*"}
        }]}]});
        let mut rng = Rng::new(1);
        let mut out = Vec::new();
        let env = &mut MobEnv {
            ctx: &ctx,
            extra: &LootExtra::default(),
            rng: &mut rng,
            kill: None,
        };
        roll_table_raw(env, &table, &mut out);
        assert_eq!(out, vec![gold]);
    }
}
