// Item meta records for plugins.

use magnetite_data::registries::DATA_COMPONENT_TYPE;
use magnetite_entity::{item_from_nbt, item_to_nbt, text_from_tag};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedComponent};
use magnetite_text::Component;

// Components with their own fields in the record.
const TYPED: [&str; 7] = [
    "custom_name",
    "item_name",
    "lore",
    "enchantments",
    "unbreakable",
    "damage",
    "repair_cost",
];

// The larger copy a map makes of itself when it is crafted.
const SCALE: &str = "map_post_processing";
const SCALE_ID: &str = "minecraft:map_post_processing";

fn is_scale(t: &TypedComponent) -> bool {
    DATA_COMPONENT_TYPE.name(t.kind as u32) == Some(SCALE_ID)
}

// Saved components with the namespace taken off the keys.
fn components(stack: &ItemStack) -> Compound {
    let saved = item_to_nbt(stack);
    let mut out = Compound::new();
    if let Some(c) = saved.get("components").and_then(Tag::as_compound) {
        for (k, v) in c {
            out.insert(
                k.strip_prefix("minecraft:").unwrap_or(k).to_owned(),
                v.clone(),
            );
        }
    }
    out
}

fn json(t: Option<&Tag>) -> String {
    t.map(|t| text_from_tag(t).to_json().to_string())
        .unwrap_or_default()
}

fn int(c: &Compound, key: &str) -> i32 {
    c.get(key).and_then(Tag::as_i64).map_or(-1, |v| v as i32)
}

/// Writes the meta record of a stack.
pub(crate) fn get(stack: &ItemStack, w: &mut WireWriter) {
    let mut c = components(stack);
    let scales = stack.components.added.iter().find(|t| is_scale(t));
    if let Some(ComponentValue::VarInt(v)) = scales.map(|t| &t.value) {
        c.insert(SCALE.into(), Tag::Int(*v));
    }
    w.str(&json(c.get("custom_name")));
    w.str(&json(c.get("item_name")));
    let lore = match c.get("lore") {
        Some(Tag::List(l)) => l.as_slice(),
        _ => &[],
    };
    w.int(lore.len() as i32);
    for l in lore {
        w.str(&json(Some(l)));
    }
    let ench: Vec<(&String, i64)> = c
        .get("enchantments")
        .and_then(Tag::as_compound)
        .map(|e| {
            e.iter()
                .filter_map(|(k, v)| Some((k, v.as_i64()?)))
                .collect()
        })
        .unwrap_or_default();
    w.int(ench.len() as i32);
    for (k, v) in ench {
        w.str(k).int(v as i32);
    }
    w.int(i32::from(c.contains_key("unbreakable")));
    w.int(int(&c, "damage")).int(int(&c, "repair_cost"));
    let raw: Vec<(&String, &Tag)> = c
        .iter()
        .filter(|(k, _)| !TYPED.contains(&k.as_str()))
        .collect();
    w.int(raw.len() as i32);
    for (k, t) in raw {
        let mut bytes = Vec::new();
        magnetite_nbt::write_network(&mut bytes, Some(t));
        w.str(k).bytes(&bytes);
    }
}

fn text_tag(json: &str) -> Tag {
    Component::from_json_str(json).to_nbt()
}

/// Applies a meta record to a stack and returns the changed stack.
pub(crate) fn set(stack: &ItemStack, r: &mut WireReader<'_>) -> Option<ItemStack> {
    let mut c = Compound::new();
    let name = r.str()?;
    if !name.is_empty() {
        c.insert("custom_name".into(), text_tag(name));
    }
    let item_name = r.str()?;
    if !item_name.is_empty() {
        c.insert("item_name".into(), text_tag(item_name));
    }
    let mut lore = Vec::new();
    for _ in 0..r.int()? {
        lore.push(text_tag(r.str()?));
    }
    if !lore.is_empty() {
        c.insert("lore".into(), Tag::List(lore));
    }
    let mut ench = Compound::new();
    for _ in 0..r.int()? {
        let (k, v) = (r.str()?.to_owned(), r.int()?);
        ench.insert(k, Tag::Int(v));
    }
    if !ench.is_empty() {
        c.insert("enchantments".into(), Tag::Compound(ench));
    }
    if r.int()? != 0 {
        c.insert("unbreakable".into(), Tag::Compound(Compound::new()));
    }
    let (damage, repair) = (r.int()?, r.int()?);
    if damage >= 0 {
        c.insert("damage".into(), Tag::Int(damage));
    }
    if repair >= 0 {
        c.insert("repair_cost".into(), Tag::Int(repair));
    }
    for _ in 0..r.int()? {
        let key = r.str()?.to_owned();
        let mut bytes = r.bytes()?;
        match magnetite_nbt::read_network(&mut bytes) {
            Ok(Some(tag)) => {
                c.insert(key, tag);
            }
            other => {
                tracing::error!("the {key} of an item did not read: {other:?}");
                return None;
            }
        }
    }
    // A set component is no longer a removed one.
    let set: Vec<String> = c.keys().map(|k| format!("!minecraft:{k}")).collect();
    for gone in set {
        c.shift_remove(&gone);
    }
    // These have no saved form.
    let mut kept: Vec<TypedComponent> = stack.components.added.clone();
    kept.retain(|t| crate::plugin_items::is_transient(t.kind) && !is_scale(t));
    if let Some(value) = c.shift_remove(SCALE)
        && let (Some(kind), Some(v)) = (DATA_COMPONENT_TYPE.id(SCALE_ID), value.as_i64())
    {
        kept.push(TypedComponent {
            kind: kind as i32,
            value: ComponentValue::VarInt(v as i32),
        });
    }
    let mut saved = item_to_nbt(stack);
    saved.shift_remove("components");
    if !c.is_empty() {
        let mut full = Compound::new();
        for (k, v) in c {
            let key = if k.contains(':') {
                k
            } else {
                format!("minecraft:{k}")
            };
            full.insert(key, v);
        }
        saved.insert("components".into(), Tag::Compound(full));
    }
    let mut out = item_from_nbt(&saved)?;
    out.components.added.extend(kept);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_round_trips() {
        let id = magnetite_data::registries::ITEM
            .id("minecraft:diamond_sword")
            .unwrap() as i32;
        let stack = ItemStack::new(id, 1);
        let mut w = WireWriter::new();
        w.str("{\"text\":\"Blade\"}").str("");
        w.int(1).str("\"lore\"");
        w.int(1).str("minecraft:sharpness").int(3);
        w.int(1);
        w.int(5).int(-1).int(0);
        let bytes = w.finish();
        let out = set(&stack, &mut WireReader::new(&bytes)).unwrap();
        let mut back = WireWriter::new();
        get(&out, &mut back);
        let b = back.finish();
        let mut r = WireReader::new(&b);
        let first = r.str().unwrap().to_owned();
        assert!(first.contains("Blade"), "{first} {:?}", components(&out));
        r.str();
        assert_eq!(r.int(), Some(1));
        r.str();
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some("minecraft:sharpness"));
        assert_eq!(r.int(), Some(3));
        assert_eq!(r.int(), Some(1));
        assert_eq!((r.int(), r.int()), (Some(5), Some(-1)));
    }

    #[test]
    fn components_without_a_saved_form_stay() {
        let id = |name| magnetite_data::registries::ITEM.id(name).unwrap() as i32;
        let mut map = ItemStack::new(id("minecraft:filled_map"), 1);
        let typed = |name: &str, value| TypedComponent {
            kind: DATA_COMPONENT_TYPE.id(name).unwrap() as i32,
            value,
        };
        map.components.added = vec![
            typed("minecraft:creative_slot_lock", ComponentValue::Unit),
            typed(SCALE_ID, ComponentValue::VarInt(1)),
        ];
        let mut record = WireWriter::new();
        get(&map, &mut record);
        let record = record.finish();
        assert_eq!(set(&map, &mut WireReader::new(&record)), Some(map));
    }

    // Every raw component a plugin sets through item meta comes back unchanged.
    #[test]
    fn raw_components_survive() {
        let tag = |fields: Vec<(&str, Tag)>| {
            Tag::Compound(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let text = |s: &str| Tag::String(s.into());
        let sent = vec![
            (
                "custom_model_data",
                tag(vec![
                    ("floats", Tag::List(vec![Tag::Float(2.5), Tag::Float(4.0)])),
                    ("strings", Tag::List(vec![text("ruby")])),
                ]),
            ),
            (
                "tooltip_display",
                tag(vec![
                    ("hide_tooltip", Tag::Byte(1)),
                    (
                        "hidden_components",
                        Tag::List(HIDDEN.iter().map(|h| text(h)).collect()),
                    ),
                ]),
            ),
            ("item_model", text("demo:crown")),
            ("enchantment_glint_override", Tag::Byte(1)),
            ("glider", tag(vec![])),
            (
                "damage_resistant",
                tag(vec![("types", text("#minecraft:is_fire"))]),
            ),
            ("max_stack_size", Tag::Int(16)),
            ("rarity", text("epic")),
            (
                "food",
                tag(vec![
                    ("nutrition", Tag::Int(4)),
                    ("saturation", Tag::Float(2.0)),
                ]),
            ),
            ("jukebox_playable", text("minecraft:13")),
        ];
        let mut w = WireWriter::new();
        w.str("").str("").int(0).int(0).int(0).int(-1).int(-1);
        w.int(sent.len() as i32);
        for (key, value) in &sent {
            let mut bytes = Vec::new();
            magnetite_nbt::write_network(&mut bytes, Some(value));
            w.str(key).bytes(&bytes);
        }
        let id = magnetite_data::registries::ITEM
            .id("minecraft:paper")
            .unwrap() as i32;
        let bytes = w.finish();
        let out = set(&ItemStack::new(id, 1), &mut WireReader::new(&bytes)).unwrap();
        let saved = components(&out);
        for (key, _) in &sent {
            assert!(saved.contains_key(*key), "{key} is lost, {saved:?}");
        }
        for key in [
            "custom_model_data",
            "item_model",
            "max_stack_size",
            "rarity",
        ] {
            let value = sent.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
            assert_eq!(saved.get(key), value);
        }
        let Some(Tag::List(hidden)) = saved
            .get("tooltip_display")
            .and_then(Tag::as_compound)
            .and_then(|t| t.get("hidden_components"))
        else {
            panic!("no hidden components in {saved:?}");
        };
        assert_eq!(hidden.len(), HIDDEN.len());
    }

    // The components behind the additional tooltip item flag.
    const HIDDEN: &[&str] = &[
        "minecraft:banner_patterns",
        "minecraft:bees",
        "minecraft:block_entity_data",
        "minecraft:block_state",
        "minecraft:bundle_contents",
        "minecraft:charged_projectiles",
        "minecraft:container",
        "minecraft:container_loot",
        "minecraft:firework_explosion",
        "minecraft:fireworks",
        "minecraft:instrument",
        "minecraft:map_id",
        "minecraft:painting/variant",
        "minecraft:pot_decorations",
        "minecraft:potion_contents",
        "minecraft:tropical_fish/pattern",
        "minecraft:written_book_content",
    ];
}
