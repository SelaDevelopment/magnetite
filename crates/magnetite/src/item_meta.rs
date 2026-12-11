// Item meta records for plugins, holding name, lore, enchantments, model data and damage.

use magnetite_entity::{item_from_nbt, item_to_nbt, text_from_tag};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

// Components Java owns through the generic trailer of the record, each as network NBT.
const RAW: &[&str] = &[
    "custom_data",
    "attribute_modifiers",
    "profile",
    "dyed_color",
    "potion_contents",
    "writable_book_content",
    "written_book_content",
    "banner_patterns",
    "base_color",
    "fireworks",
    "firework_explosion",
    "map_id",
    "map_color",
    "map_decorations",
    "lodestone_tracker",
    "bundle_contents",
    "charged_projectiles",
    "trim",
    "instrument",
    "ominous_bottle_amplifier",
    "suspicious_stew_effects",
    "container",
    "bees",
    "pot_decorations",
];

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
    let c = components(stack);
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
    let model = c
        .get("custom_model_data")
        .and_then(Tag::as_compound)
        .and_then(|m| match m.get("floats") {
            Some(Tag::List(f)) => f.first().cloned(),
            _ => None,
        });
    match model {
        Some(Tag::Float(f)) => w.int(1).double(f64::from(f)),
        Some(Tag::Double(d)) => w.int(1).double(d),
        Some(t) => w.int(1).long(t.as_i64().unwrap_or(0) as f64 as i64),
        None => w.int(0).long(0),
    };
    w.int(i32::from(c.contains_key("unbreakable")));
    let hidden: Vec<&str> = c
        .get("tooltip_display")
        .and_then(Tag::as_compound)
        .and_then(|t| match t.get("hidden_components") {
            Some(Tag::List(l)) => Some(l.iter().filter_map(Tag::as_str).collect()),
            _ => None,
        })
        .unwrap_or_default();
    w.int(hidden.len() as i32);
    for h in hidden {
        w.str(h);
    }
    w.int(int(&c, "damage")).int(int(&c, "repair_cost"));
    let raw: Vec<(&str, &Tag)> = RAW.iter().filter_map(|k| Some((*k, c.get(*k)?))).collect();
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
    let mut c = components(stack);
    for key in [
        "custom_name",
        "item_name",
        "lore",
        "enchantments",
        "custom_model_data",
        "unbreakable",
        "tooltip_display",
        "damage",
        "repair_cost",
    ] {
        c.shift_remove(key);
    }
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
    let (has_model, model) = (r.int()?, f64::from_bits(r.long()? as u64));
    if has_model != 0 {
        let mut m = Compound::new();
        m.insert("floats".into(), Tag::List(vec![Tag::Float(model as f32)]));
        c.insert("custom_model_data".into(), Tag::Compound(m));
    }
    if r.int()? != 0 {
        c.insert("unbreakable".into(), Tag::Compound(Compound::new()));
    }
    let mut hidden = Vec::new();
    for _ in 0..r.int()? {
        hidden.push(Tag::String(r.str()?.to_owned()));
    }
    if !hidden.is_empty() {
        let mut t = Compound::new();
        t.insert("hidden_components".into(), Tag::List(hidden));
        c.insert("tooltip_display".into(), Tag::Compound(t));
    }
    let (damage, repair) = (r.int()?, r.int()?);
    if damage >= 0 {
        c.insert("damage".into(), Tag::Int(damage));
    }
    if repair >= 0 {
        c.insert("repair_cost".into(), Tag::Int(repair));
    }
    // Older records end here, newer ones carry the raw components Java manages.
    if !r.is_empty() {
        for key in RAW {
            c.shift_remove(*key);
        }
        for _ in 0..r.int()? {
            let key = r.str()?.to_owned();
            let mut bytes = r.bytes()?;
            if let Ok(Some(tag)) = magnetite_nbt::read_network(&mut bytes) {
                c.insert(key, tag);
            }
        }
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
    item_from_nbt(&saved)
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
        w.int(1).double(7f64);
        w.int(1);
        w.int(1).str("minecraft:enchantments");
        w.int(5).int(-1);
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
        assert_eq!(f64::from_bits(r.long().unwrap() as u64), 7.0);
        assert_eq!(r.int(), Some(1));
    }
}
