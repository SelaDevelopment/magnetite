// Item facts and item changes plugins ask for. All of it answers from any thread.

use crate::host::GameHost;
use crate::plugin_events::{item, parse_item};
use magnetite_block::items::blockentity;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_inventory::enchant;
use magnetite_inventory::stack;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedComponent};
use magnetite_world::BlockEntity;
use serde_json::{Map, Number, Value};

/// Sub operations of the item host call.
pub(crate) mod sub {
    pub const FACTS: i32 = 0;
    pub const DAMAGE: i32 = 1;
    pub const ENCHANT: i32 = 2;
    pub const TO_JSON: i32 = 3;
    pub const FROM_JSON: i32 = 4;
    pub const MODIFY: i32 = 5;
    pub const CRAFT: i32 = 6;
    pub const FROM_SAVED: i32 = 7;
    pub const POTION: i32 = 8;
    pub const COMPONENT_TYPES: i32 = 9;
    pub const COMPONENTS: i32 = 10;
    pub const PATCH: i32 = 11;
    pub const PROTOTYPE: i32 = 12;
    pub const STACKS_TO_NBT: i32 = 13;
    pub const NBT_TO_STACKS: i32 = 14;
    pub const TO_SAVED: i32 = 15;
    pub const USE_TICKS: i32 = 16;
    pub const SNBT_TO_JSON: i32 = 18;
    pub const ENCHANT_OFFERS: i32 = 17;
    pub const TILE_OF_ITEM: i32 = 19;
    pub const ITEM_OF_TILE: i32 = 20;
    pub const PARSE_SNBT: i32 = 21;
}

/// Kinds of one change in a component patch call.
pub(crate) mod change {
    pub const SET: i32 = 0;
    pub const UNSET: i32 = 1;
    pub const RESET: i32 = 2;
}

// Component types with no saved form.
const TRANSIENT: &[&str] = &[
    "creative_slot_lock",
    "additional_trade_cost",
    "map_post_processing",
];

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn network(tag: &Tag) -> Vec<u8> {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(tag));
    bytes
}

fn read_tag(r: &mut WireReader<'_>) -> Result<Tag, i32> {
    let mut bytes = r.bytes().ok_or(-1)?;
    magnetite_nbt::read_network(&mut bytes)
        .ok()
        .flatten()
        .ok_or(-1)
}

/// One component value from its saved form.
pub(crate) fn value_from_nbt(name: &str, tag: &Tag) -> Option<ComponentValue> {
    let name = short(name);
    if TRANSIENT.contains(&name) {
        return match tag {
            Tag::Compound(_) => Some(ComponentValue::Unit),
            t => t.as_i64().map(|v| ComponentValue::VarInt(v as i32)),
        };
    }
    magnetite_entity::component_from_nbt(name, tag)
}

/// True for a component that is never saved.
pub(crate) fn is_transient(kind: i32) -> bool {
    u32::try_from(kind)
        .ok()
        .and_then(|k| DATA_COMPONENT_TYPE.name(k))
        .is_some_and(|name| TRANSIENT.contains(&short(name)))
}

/// The saved form of one component value.
pub(crate) fn value_to_nbt(kind: i32, value: &ComponentValue) -> Option<Tag> {
    let name = DATA_COMPONENT_TYPE.name(u32::try_from(kind).ok()?)?;
    if TRANSIENT.contains(&short(name)) {
        return Some(match value {
            ComponentValue::VarInt(v) | ComponentValue::Int(v) => Tag::Int(*v),
            _ => Tag::Compound(Compound::new()),
        });
    }
    magnetite_entity::component_to_nbt(name, value)
}

// The default value of a component on an item.
fn prototype_value(item: i32, kind: i32) -> Option<&'static ComponentValue> {
    let mut defaults = magnetite_entity::default_components(item).iter();
    defaults.find(|(k, _)| *k == kind).map(|(_, v)| v)
}

// True when an item has the component anyway.
fn is_default(item: i32, name: &str, saved: &Tag) -> bool {
    DATA_COMPONENT_TYPE.id(name).is_some_and(|kind| {
        let usual = prototype_value(item, kind as i32);
        usual.is_some() && usual == magnetite_entity::component_from_nbt(name, saved).as_ref()
    })
}

/// Default components of an item in their saved form.
pub(crate) type Defaults = std::sync::Arc<Vec<(String, Tag)>>;

/// Every default component of an item in its saved form.
pub(crate) fn prototype(item: i32) -> Defaults {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<i32, Defaults>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&item)
    {
        return hit.clone();
    }
    let out: Vec<(String, Tag)> = magnetite_entity::default_components(item)
        .iter()
        .filter_map(|(kind, value)| {
            let name = DATA_COMPONENT_TYPE.name(*kind as u32)?;
            Some((name.to_owned(), value_to_nbt(*kind, value)?))
        })
        .collect();
    let out = Arc::new(out);
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(item, out.clone());
    out
}

// Writes the components a stack has.
fn write_components(s: &ItemStack, w: &mut WireWriter) {
    let patch = &s.components;
    let mut out: Vec<(String, bool, Tag)> = Vec::new();
    for (name, tag) in prototype(s.item).iter() {
        let kind = DATA_COMPONENT_TYPE.id(name).map_or(-1, |k| k as i32);
        if patch.removed.contains(&kind) || patch.added.iter().any(|c| c.kind == kind) {
            continue;
        }
        out.push((name.clone(), false, tag.clone()));
    }
    for c in &patch.added {
        let Some(name) = DATA_COMPONENT_TYPE.name(c.kind as u32) else {
            continue;
        };
        if let Some(tag) = value_to_nbt(c.kind, &c.value) {
            out.push((name.to_owned(), true, tag));
        }
    }
    w.int(out.len() as i32);
    for (name, patched, tag) in &out {
        w.str(name).int(i32::from(*patched)).bytes(&network(tag));
    }
    let removed: Vec<&str> = patch
        .removed
        .iter()
        .filter_map(|&k| DATA_COMPONENT_TYPE.name(k as u32))
        .collect();
    w.int(removed.len() as i32);
    for name in removed {
        w.str(name);
    }
}

// Drops the patch entry of a component type.
fn reset_component(s: &mut ItemStack, kind: i32) {
    s.components.added.retain(|c| c.kind != kind);
    s.components.removed.retain(|&k| k != kind);
}

// Applies component changes.
fn patch_components(s: &mut ItemStack, r: &mut WireReader<'_>) -> Result<(), i32> {
    let n = r.int().ok_or(-1)?.clamp(0, 4096);
    for _ in 0..n {
        let change = r.int().ok_or(-1)?;
        let full = text(r)?;
        let name = short(&full);
        let kind = DATA_COMPONENT_TYPE.id(name).ok_or(-1)? as i32;
        match change {
            change::SET => {
                let tag = read_tag(r)?;
                let value = value_from_nbt(name, &tag).ok_or(-1)?;
                // A value equal to the item default only clears the patch entry.
                let repeats = prototype_value(s.item, kind) == Some(&value);
                reset_component(s, kind);
                if !repeats {
                    s.components.added.push(TypedComponent { kind, value });
                }
            }
            change::UNSET => {
                s.components.added.retain(|c| c.kind != kind);
                if prototype_value(s.item, kind).is_some() {
                    if !s.components.removed.contains(&kind) {
                        s.components.removed.push(kind);
                    }
                } else {
                    s.components.removed.retain(|&k| k != kind);
                }
            }
            change::RESET => reset_component(s, kind),
            _ => return Err(-1),
        }
    }
    Ok(())
}

/// Saved data as JSON.
pub(crate) fn nbt_to_json(t: &Tag) -> Value {
    match t {
        Tag::Byte(v) => Value::from(*v),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Number::from_f64(f64::from(*v)).map_or(Value::Null, Value::Number),
        Tag::Double(v) => Number::from_f64(*v).map_or(Value::Null, Value::Number),
        Tag::ByteArray(v) => Value::Array(v.iter().map(|b| Value::from(*b)).collect()),
        Tag::String(s) => Value::String(s.clone()),
        Tag::List(l) => Value::Array(l.iter().map(nbt_to_json).collect()),
        Tag::Compound(c) => Value::Object(
            c.iter()
                .map(|(k, v)| (k.clone(), nbt_to_json(v)))
                .collect::<Map<String, Value>>(),
        ),
        Tag::IntArray(v) => Value::Array(v.iter().map(|b| Value::from(*b)).collect()),
        Tag::LongArray(v) => Value::Array(v.iter().map(|b| Value::from(*b)).collect()),
    }
}

/// JSON as saved data.
pub(crate) fn json_to_nbt(v: &Value) -> Tag {
    magnetite_text::json_to_nbt(v)
}

// Applies a component argument such as [custom_name="x",!food] onto a stack.
fn modify(stack: &ItemStack, args: &str) -> Result<ItemStack, i32> {
    let key = stack::item_name(stack.item);
    let parsed =
        magnetite_command::item_cmd::parse_item(&format!("{key}{args}"), stack.count.max(1))
            .map_err(|_| -1)?;
    let mut tag = magnetite_entity::item_to_nbt(stack);
    if let Some(Tag::Compound(changes)) = parsed.get("components") {
        let mut comps = match tag.get("components") {
            Some(Tag::Compound(c)) => c.clone(),
            _ => Compound::new(),
        };
        for (k, v) in changes {
            if k.starts_with('!') {
                comps.shift_remove(k.trim_start_matches('!'));
            }
            comps.insert(k.clone(), v.clone());
        }
        tag.insert("components".into(), Tag::Compound(comps));
    }
    magnetite_entity::item_from_nbt(&tag).ok_or(-1)
}

impl GameHost {
    /// Handles the item host call.
    pub(crate) fn plugin_item(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        match op {
            sub::FACTS => {
                // Food, fuel, rarity and compost facts of an item type.
                let id = magnetite_data::registries::ITEM.id(&text(r)?).ok_or(-1)? as i32;
                let food = magnetite_data::item_components::by_id(id, "minecraft:food");
                w.int(food.map_or(-1, |f| f["nutrition"].as_i64().unwrap_or(0) as i32));
                let saturation = food.map_or(0.0, |f| f["saturation"].as_f64().unwrap_or(0.0));
                w.double(saturation);
                w.int(i32::from(food.is_some_and(|f| {
                    f["can_always_eat"].as_bool().unwrap_or(false)
                })));
                let probe = ItemStack {
                    count: 1,
                    item: id,
                    ..Default::default()
                };
                w.int(magnetite_inventory::fuel_ticks(&probe, 0));
                let rarity = magnetite_data::item_components::by_id(id, "minecraft:rarity")
                    .and_then(Value::as_str)
                    .unwrap_or("common");
                w.str(rarity);
                w.int(
                    magnetite_block::blocks::compost_chance(&ItemStack::new(id, 1)).unwrap_or(-1),
                );
            }
            sub::DAMAGE => {
                // Wears a stack.
                let mut s = parse_item(r.bytes().ok_or(-1)?);
                let amount = r.int().ok_or(-1)?;
                if amount > 0 && magnetite_entity::enchant_fx::damageable(&s) {
                    let mut rng = magnetite_entity::entity_rng();
                    if magnetite_entity::enchant_fx::wear(&mut s, amount, &mut rng) {
                        s = ItemStack::empty();
                    }
                }
                item(w, &s);
            }
            sub::ENCHANT => {
                // A book turns into an enchanted book.
                let s = parse_item(r.bytes().ok_or(-1)?);
                let levels = r.int().ok_or(-1)?;
                let treasure = r.int().ok_or(-1)? != 0;
                let seed = r.long().ok_or(-1)?;
                // A plugin set of enchantment names may follow.
                let n = r.int().unwrap_or(0).max(0);
                let mut set = Vec::new();
                for _ in 0..n {
                    let name = text(r)?;
                    if let Some(e) = enchant::all().iter().find(|e| e.name == name) {
                        set.push(e.id);
                    }
                }
                if n == 0 && treasure {
                    set = enchant::all().iter().map(|e| e.id).collect();
                }
                let mut rng = enchant::JRandom::new(seed);
                let chosen = (!set.is_empty()).then_some(set.as_slice());
                let list = enchant::select_from(&mut rng, &s, levels, chosen);
                let mut out = s.clone();
                if stack::is(&s, "minecraft:book") {
                    out = stack::make("minecraft:enchanted_book", 1);
                }
                let stored = stack::is(&out, "minecraft:enchanted_book");
                if !list.is_empty() {
                    let mut have = stack::enchantments(&out, stored);
                    have.extend(list);
                    stack::set_enchantments(&mut out, have, stored);
                } else {
                    out = s;
                }
                item(w, &out);
            }
            sub::TO_JSON => {
                let s = parse_item(r.bytes().ok_or(-1)?);
                if s.is_empty() {
                    return Err(-1);
                }
                let mut tag = magnetite_entity::item_to_nbt(&s);
                tag.insert(
                    "DataVersion".into(),
                    Tag::Int(magnetite_data::version::DATA_VERSION),
                );
                w.str(&nbt_to_json(&Tag::Compound(tag)).to_string());
            }
            sub::FROM_JSON => {
                let v: Value = serde_json::from_str(&text(r)?).map_err(|_| -1)?;
                let Tag::Compound(mut tag) = json_to_nbt(&v) else {
                    return Err(-1);
                };
                tag.shift_remove("DataVersion");
                // Count may be left out for one.
                if !tag.contains_key("count") {
                    tag.insert("count".into(), Tag::Int(1));
                }
                let s = magnetite_entity::item_from_nbt(&tag).ok_or(-1)?;
                item(w, &s);
            }
            sub::MODIFY => {
                let s = parse_item(r.bytes().ok_or(-1)?);
                let args = text(r)?;
                item(w, &modify(&s, &args)?);
            }
            sub::CRAFT => {
                // A crafting grid.
                let n = r.int().ok_or(-1)?.clamp(0, 9) as usize;
                let mut cells = Vec::with_capacity(n);
                for _ in 0..n {
                    cells.push(parse_item(r.bytes().ok_or(-1)?));
                }
                let width = if n == 4 { 2 } else { 3 };
                let grid = magnetite_inventory::recipe::Grid {
                    w: width,
                    h: n.div_ceil(width),
                    cells: &cells,
                };
                match magnetite_inventory::recipes().craft(&grid) {
                    Some(recipe) => {
                        w.int(1).str(&recipe.id);
                        item(w, &recipe.assemble(&grid));
                        let rest = recipe.remaining(&grid);
                        w.int(rest.len() as i32);
                        for s in &rest {
                            item(w, s);
                        }
                    }
                    None => {
                        w.int(0);
                    }
                }
            }
            sub::FROM_SAVED => {
                // The Paper saved form.
                let id = text(r)?;
                let count = r.int().ok_or(-1)?;
                let n = r.int().ok_or(-1)?.clamp(0, 1024);
                let mut comps = Compound::new();
                for _ in 0..n {
                    let key = text(r)?;
                    let snbt = text(r)?;
                    comps.insert(key, magnetite_command::snbt::parse(&snbt).map_err(|_| -1)?);
                }
                let mut tag = Compound::new();
                tag.insert("id".into(), Tag::String(id));
                tag.insert("count".into(), Tag::Int(count));
                if !comps.is_empty() {
                    tag.insert("components".into(), Tag::Compound(comps));
                }
                let s = magnetite_entity::item_from_nbt(&tag).ok_or(-1)?;
                item(w, &s);
            }
            sub::TO_SAVED => {
                // The form read above.
                let s = parse_item(r.bytes().ok_or(-1)?);
                let tag = magnetite_entity::item_to_nbt(&s);
                w.str(tag.get("id").and_then(Tag::as_str).ok_or(-1)?);
                w.int(s.count);
                let none = Compound::new();
                let comps = tag.get("components").and_then(Tag::as_compound);
                let comps = comps.unwrap_or(&none);
                w.int(comps.len() as i32);
                for (key, value) in comps {
                    w.str(key).bytes(&network(value));
                }
            }
            sub::ENCHANT_OFFERS => {
                // The offer rows of an enchanting table.
                let s = parse_item(r.bytes().ok_or(-1)?);
                let seed = r.int().ok_or(-1)?;
                let power = r.int().ok_or(-1)?;
                let rows = r.int().ok_or(-1)?.clamp(0, 64) as usize;
                let (costs, clue, level) = magnetite_inventory::table_offers(&s, seed, power, rows);
                w.int(rows as i32);
                for i in 0..rows {
                    let name = enchant::get(clue[i]).map_or("", |e| e.name.as_str());
                    w.int(costs[i]).str(name).int(level[i]);
                }
            }
            sub::TILE_OF_ITEM => {
                // The saved fields of the block entity that components describe.
                let mut be = BlockEntity::new(&text(r)?);
                let mut comps = Compound::new();
                for _ in 0..r.int().ok_or(-1)? {
                    let name = text(r)?;
                    comps.insert(name, read_tag(r)?);
                }
                if let Some(Tag::Compound(data)) = comps.get("block_entity_data") {
                    blockentity::apply_data(&mut be, data);
                }
                blockentity::apply_components(&mut be, &comps);
                crate::tile_defaults::fill(&mut be);
                w.bytes(&network(&Tag::Compound(be.data)));
            }
            sub::ITEM_OF_TILE => {
                // The components an item needs and the fields they leave out.
                let item = ITEM.id(r.str().ok_or(-1)?).ok_or(-1)? as i32;
                let mut be = BlockEntity::new(&text(r)?);
                let Tag::Compound(data) = read_tag(r)? else {
                    return Err(-1);
                };
                be.data = data;
                crate::tile_defaults::fill(&mut be);
                let mut held = blockentity::components(&be);
                held.retain(|name, saved| !is_default(item, name, saved));
                w.bytes(&network(&Tag::Compound(held)));
                w.bytes(&network(&Tag::Compound(blockentity::uncovered(&be))));
            }
            sub::PARSE_SNBT => {
                let tag = magnetite_command::snbt::parse(r.str().ok_or(-1)?).map_err(|_| -1)?;
                w.bytes(&network(&tag));
            }
            sub::SNBT_TO_JSON => {
                let tag = magnetite_command::snbt::parse(r.str().ok_or(-1)?).map_err(|_| -1)?;
                w.str(&nbt_to_json(&tag).to_string());
            }
            sub::USE_TICKS => {
                // Ticks the item can be used for.
                let s = parse_item(r.bytes().ok_or(-1)?);
                w.int(crate::interact::use_ticks(&s));
            }
            sub::POTION => {
                // The effects of a potion type with whether stronger and longer kinds exist.
                let key = text(r)?;
                let name = key.strip_prefix("minecraft:").unwrap_or(&key);
                let reg = &magnetite_data::registries::POTION;
                reg.id(&key).ok_or(-1)?;
                let effects = crate::survival::consume::potion_effects(name);
                w.int(effects.len() as i32);
                for &(effect, amplifier, duration) in effects {
                    w.str(effect).int(amplifier).int(duration);
                }
                let strong = reg.id(&format!("minecraft:strong_{name}")).is_some();
                let long = reg.id(&format!("minecraft:long_{name}")).is_some();
                w.int(i32::from(strong)).int(i32::from(long));
            }
            sub::COMPONENT_TYPES => {
                // Every data component type with one flag.
                let names = DATA_COMPONENT_TYPE.names;
                w.int(names.len() as i32);
                for name in names {
                    w.str(name)
                        .int(i32::from(!TRANSIENT.contains(&short(name))));
                }
            }
            sub::COMPONENTS => {
                let s = parse_item(r.bytes().ok_or(-1)?);
                if s.is_empty() {
                    w.int(0).int(0);
                } else {
                    write_components(&s, w);
                }
            }
            sub::PATCH => {
                let mut s = parse_item(r.bytes().ok_or(-1)?);
                if s.is_empty() {
                    return Err(-1);
                }
                patch_components(&mut s, r)?;
                item(w, &s);
            }
            sub::PROTOTYPE => {
                let id = magnetite_data::registries::ITEM.id(&text(r)?).ok_or(-1)? as i32;
                let list = prototype(id);
                w.int(list.len() as i32);
                for (name, tag) in list.iter() {
                    w.str(name).bytes(&network(tag));
                }
            }
            sub::STACKS_TO_NBT => {
                // Saved forms of stacks.
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                w.int(n);
                for _ in 0..n {
                    let s = parse_item(r.bytes().ok_or(-1)?);
                    if s.is_empty() {
                        w.bytes(&[]);
                    } else {
                        w.bytes(&network(&Tag::Compound(magnetite_entity::item_to_nbt(&s))));
                    }
                }
            }
            sub::NBT_TO_STACKS => {
                // Stacks from saved forms.
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                w.int(n);
                for _ in 0..n {
                    let s = match read_tag(r) {
                        Ok(Tag::Compound(c)) => magnetite_entity::item_from_nbt(&c),
                        Ok(Tag::String(id)) => {
                            let mut c = Compound::new();
                            c.insert("id".into(), Tag::String(id));
                            magnetite_entity::item_from_nbt(&c)
                        }
                        _ => None,
                    };
                    item(w, &s.unwrap_or_else(ItemStack::empty));
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(op: i32, body: impl FnOnce(&mut WireWriter)) -> Vec<u8> {
        let host = GameHost::new(Default::default(), Default::default());
        let mut req = WireWriter::new();
        req.int(op);
        body(&mut req);
        let bytes = req.finish();
        let mut out = WireWriter::new();
        host.plugin_item(&mut WireReader::new(&bytes), &mut out)
            .expect("item call");
        out.finish()
    }

    fn encoded(s: &ItemStack) -> Vec<u8> {
        let mut w = WireWriter::new();
        item(&mut w, s);
        let b = w.finish();
        WireReader::new(&b).bytes().unwrap_or_default().to_vec()
    }

    #[test]
    fn item_facts_follow_the_vanilla_components() {
        let out = call(sub::FACTS, |w| {
            w.str("minecraft:bread");
        });
        let mut r = WireReader::new(&out);
        assert_eq!(r.int(), Some(5));
        // The component keeps the saturation the food adds.
        assert_eq!(r.long().map(|v| f64::from_bits(v as u64)), Some(6.0));
        assert_eq!(r.int(), Some(0));
        assert_eq!(r.int(), Some(0));
        assert_eq!(r.str(), Some("common"));
        assert_eq!(r.int(), Some(85));
        let out = call(sub::FACTS, |w| {
            w.str("minecraft:coal");
        });
        let mut r = WireReader::new(&out);
        assert_eq!(r.int(), Some(-1));
        r.long();
        r.int();
        assert_eq!(r.int(), Some(1600));
        let out = call(sub::FACTS, |w| {
            w.str("minecraft:nether_star");
        });
        let mut r = WireReader::new(&out);
        r.int();
        r.long();
        r.int();
        r.int();
        assert_eq!(r.str(), Some("rare"));
    }

    #[test]
    fn items_survive_the_json_form() {
        let mut sword = stack::make("minecraft:diamond_sword", 1);
        sword = modify(&sword, "[damage=7,custom_name=\"Edge\"]").expect("components");
        let out = call(sub::TO_JSON, |w| {
            w.bytes(&encoded(&sword));
        });
        let json = WireReader::new(&out).str().expect("json").to_owned();
        let v: Value = serde_json::from_str(&json).expect("valid json");
        assert_eq!(v["id"], "minecraft:diamond_sword");
        assert_eq!(v["components"]["minecraft:damage"], 7);
        let back = call(sub::FROM_JSON, |w| {
            w.str(&json);
        });
        let mut again = parse_item(WireReader::new(&back).bytes().expect("item"));
        // JSON objects keep no order.
        again.components.added.sort_by_key(|c| c.kind);
        sword.components.added.sort_by_key(|c| c.kind);
        assert_eq!(again, sword);
    }

    // The components and the rest of the fields that an item needs for a block entity.
    fn held(item: &str, kind: &str, data: Compound) -> (Compound, Compound) {
        let out = call(sub::ITEM_OF_TILE, |w| {
            w.str(item).str(kind).bytes(&network(&Tag::Compound(data)));
        });
        let mut r = WireReader::new(&out);
        let mut next = || match read_tag(&mut r) {
            Ok(Tag::Compound(c)) => c,
            other => panic!("no compound but {other:?}"),
        };
        (next(), next())
    }

    #[test]
    fn items_hold_every_field_of_a_block_entity() {
        let sign = held("minecraft:oak_sign", "minecraft:sign", Compound::new());
        assert_eq!(sign, (Compound::new(), Compound::new()));
        let (components, rest) = held(
            "minecraft:spawner",
            "minecraft:mob_spawner",
            magnetite_command::snbt::parse_compound("{Delay:33s}").unwrap(),
        );
        assert!(components.is_empty());
        assert_eq!(rest.get("Delay"), Some(&Tag::Short(33)));
        assert_eq!(rest.get("MaxSpawnDelay"), Some(&Tag::Short(800)));
    }

    #[test]
    fn items_survive_the_configuration_form() {
        let kit = modify(
            &stack::make("minecraft:paper", 2),
            "[custom_name={text:\"Ticket\",color:\"gold\",extra:[\" one\",{text:\"!\",bold:true}]},\
             lore=[\"a: 'b' \\\\ \\\"c\\\"\"],enchantments={\"minecraft:unbreaking\":2},\
             custom_data={PublicBukkitValues:{\"a:b\":7,\"c:d\":[L;1L,2L]}},max_stack_size=16]",
        )
        .expect("components");
        let out = call(sub::TO_SAVED, |w| {
            w.bytes(&encoded(&kit));
        });
        let mut r = WireReader::new(&out);
        let id = r.str().expect("id").to_owned();
        let count = r.int().expect("count");
        let n = r.int().expect("components");
        assert_eq!((id.as_str(), count, n), ("minecraft:paper", 2, 5));
        let saved: Vec<(String, String)> = (0..n)
            .map(|_| {
                let name = r.str().unwrap().to_owned();
                let value = magnetite_nbt::read_network(&mut r.bytes().unwrap());
                (name, value.unwrap().unwrap().to_string())
            })
            .collect();
        assert!(
            saved.iter().any(|(_, v)| v.contains("gold")),
            "the colour is kept in {saved:?}"
        );
        let back = call(sub::FROM_SAVED, |w| {
            w.str(&id).int(count).int(n);
            for (k, v) in &saved {
                w.str(k).str(v);
            }
        });
        let again = parse_item(WireReader::new(&back).bytes().expect("item"));
        assert_eq!(again, kit);
    }

    #[test]
    fn a_grid_crafts_planks_and_keeps_the_bucket() {
        let log = stack::make("minecraft:oak_log", 1);
        let out = call(sub::CRAFT, |w| {
            w.int(4);
            w.bytes(&encoded(&log));
            for _ in 0..3 {
                w.bytes(&[]);
            }
        });
        let mut r = WireReader::new(&out);
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some("minecraft:oak_planks"));
        let planks = parse_item(r.bytes().expect("result"));
        assert_eq!(stack::item_name(planks.item), "minecraft:oak_planks");
        assert_eq!(planks.count, 4);
    }

    // Reads a components answer into the shown components and the removed names.
    fn read_components(out: &[u8]) -> (Vec<(String, bool, Tag)>, Vec<String>) {
        let mut r = WireReader::new(out);
        let n = r.int().unwrap();
        let mut shown = Vec::new();
        for _ in 0..n {
            let name = r.str().unwrap().to_owned();
            let patched = r.int().unwrap() != 0;
            let mut b = r.bytes().unwrap();
            let tag = magnetite_nbt::read_network(&mut b).unwrap().unwrap();
            shown.push((name, patched, tag));
        }
        let m = r.int().unwrap();
        let removed = (0..m).map(|_| r.str().unwrap().to_owned()).collect();
        (shown, removed)
    }

    fn patched(s: &ItemStack, changes: &[(i32, &str, Option<Tag>)]) -> ItemStack {
        let out = call(sub::PATCH, |w| {
            w.bytes(&encoded(s)).int(changes.len() as i32);
            for (kind, name, tag) in changes {
                w.int(*kind).str(name);
                if let Some(t) = tag {
                    w.bytes(&network(t));
                }
            }
        });
        parse_item(WireReader::new(&out).bytes().expect("item"))
    }

    #[test]
    fn components_show_the_defaults_and_the_patch() {
        let sword = modify(&stack::make("minecraft:diamond_sword", 1), "[damage=5]").unwrap();
        let out = call(sub::COMPONENTS, |w| {
            w.bytes(&encoded(&sword));
        });
        let (shown, removed) = read_components(&out);
        assert!(removed.is_empty());
        let get = |n: &str| shown.iter().find(|(k, ..)| k == n).cloned();
        let (_, patched, tag) = get("minecraft:damage").expect("damage");
        assert!(patched);
        assert_eq!(tag.as_i64(), Some(5));
        let (_, patched, tag) = get("minecraft:max_damage").expect("max damage");
        assert!(!patched);
        assert_eq!(tag.as_i64(), Some(1561));
        assert!(get("minecraft:tool").is_some());
        assert!(get("minecraft:attribute_modifiers").is_some());
        let out = call(sub::PROTOTYPE, |w| {
            w.str("minecraft:diamond_sword");
        });
        let mut r = WireReader::new(&out);
        assert!(r.int().unwrap() > 5);
    }

    #[test]
    fn patches_set_remove_and_reset_like_vanilla() {
        let apple = stack::make("minecraft:apple", 1);
        let food = |n: i32| {
            let mut c = Compound::new();
            c.insert("nutrition".into(), Tag::Int(n));
            c.insert("saturation".into(), Tag::Float(2.4));
            Tag::Compound(c)
        };
        // A changed default and a new component land in the patch.
        let s = patched(
            &apple,
            &[
                (change::SET, "minecraft:food", Some(food(9))),
                (
                    change::SET,
                    "minecraft:enchantment_glint_override",
                    Some(Tag::Byte(1)),
                ),
            ],
        );
        assert_eq!(s.components.added.len(), 2);
        // Setting the default value again clears the entry.
        let s = patched(&s, &[(change::SET, "minecraft:food", Some(food(4)))]);
        assert_eq!(s.components.added.len(), 1);
        // Removing a default marks it removed.
        let s = patched(
            &s,
            &[
                (change::UNSET, "minecraft:food", None),
                (change::UNSET, "minecraft:enchantment_glint_override", None),
            ],
        );
        assert!(s.components.added.is_empty());
        let food_id = DATA_COMPONENT_TYPE.id("food").unwrap() as i32;
        assert_eq!(s.components.removed, vec![food_id]);
        let (shown, removed) = read_components(&call(sub::COMPONENTS, |w| {
            w.bytes(&encoded(&s));
        }));
        assert_eq!(removed, vec!["minecraft:food".to_owned()]);
        assert!(!shown.iter().any(|(k, ..)| k == "minecraft:food"));
        let s = patched(&s, &[(change::RESET, "minecraft:food", None)]);
        assert_eq!(s, apple);
    }

    #[test]
    fn stacks_cross_as_saved_nbt() {
        let sword = modify(
            &stack::make("minecraft:iron_sword", 1),
            "[custom_name=\"Edge\"]",
        )
        .unwrap();
        let out = call(sub::STACKS_TO_NBT, |w| {
            w.int(2).bytes(&encoded(&sword)).bytes(&[]);
        });
        let mut r = WireReader::new(&out);
        assert_eq!(r.int(), Some(2));
        let first = r.bytes().unwrap().to_vec();
        assert!(r.bytes().unwrap().is_empty());
        let back = call(sub::NBT_TO_STACKS, |w| {
            w.int(2)
                .bytes(&first)
                .bytes(&network(&Tag::String("minecraft:stick".into())));
        });
        let mut r = WireReader::new(&back);
        assert_eq!(r.int(), Some(2));
        assert_eq!(parse_item(r.bytes().unwrap()), sword);
        assert!(stack::is(
            &parse_item(r.bytes().unwrap()),
            "minecraft:stick"
        ));
    }

    #[test]
    fn enchanting_a_book_makes_an_enchanted_book() {
        let book = stack::make("minecraft:book", 1);
        let out = call(sub::ENCHANT, |w| {
            w.bytes(&encoded(&book)).int(30).int(0).long(42);
        });
        let s = parse_item(WireReader::new(&out).bytes().expect("item"));
        assert_eq!(stack::item_name(s.item), "minecraft:enchanted_book");
        assert!(!stack::enchantments(&s, true).is_empty());
    }
}
