// Block entity data carried by items.

use magnetite_entity::loot_refill::sealed;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_world::BlockEntity;

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// Item components that a block entity type keeps in its own fields.
pub fn implicit(kind: &str) -> &'static [&'static str] {
    match short(kind) {
        "banner" => &["banner_patterns", "custom_name"],
        "chest" | "trapped_chest" | "barrel" | "shulker_box" | "dispenser" | "dropper"
        | "hopper" | "crafter" => &["custom_name", "lock", "container", "container_loot"],
        "furnace" | "blast_furnace" | "smoker" | "brewing_stand" => {
            &["custom_name", "lock", "container"]
        }
        "beacon" => &["custom_name", "lock"],
        "beehive" => &["bees"],
        "campfire" | "chiseled_bookshelf" | "shelf" => &["container"],
        "command_block" | "enchanting_table" => &["custom_name"],
        "decorated_pot" => &["pot_decorations", "container"],
        "sign" | "hanging_sign" => &["sign_text_front", "sign_text_back", "waxed"],
        "skull" => &["profile", "note_block_sound", "custom_name"],
        _ => &[],
    }
}

// Saved fields that the components of a block entity type cover.
fn covered(kind: &str) -> Vec<&'static str> {
    let mut out = vec!["id", "x", "y", "z", "components"];
    for name in implicit(kind) {
        out.extend_from_slice(match *name {
            "custom_name" => &["CustomName"],
            "container" if short(kind) == "decorated_pot" => &["item"],
            "container" => &["Items"],
            "container_loot" => &["LootTable", "LootTableSeed"],
            "banner_patterns" => &["patterns"],
            "pot_decorations" => &["sherds"],
            "sign_text_front" => &["front_text"],
            "sign_text_back" => &["back_text"],
            "waxed" => &["is_waxed"],
            "lock" => &["lock"],
            "bees" => &["bees"],
            "profile" => &["profile"],
            "note_block_sound" => &["note_block_sound"],
            _ => &[],
        });
    }
    if short(kind) == "command_block" {
        out.extend_from_slice(&["conditionMet", "powered"]);
    }
    out
}

// The slots of a container component as saved items.
fn slotted(tag: &Tag) -> Vec<Compound> {
    let Tag::List(list) = tag else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let mut item = c.get("item")?.as_compound()?.clone();
            let slot = c.get("slot")?.as_i64()?;
            item.insert("Slot".into(), Tag::Byte(slot as i8));
            Some(item)
        })
        .collect()
}

// Puts one component into the saved fields.
fn put(be: &mut BlockEntity, name: &str, tag: &Tag) {
    let (key, value) = match name {
        "custom_name" => ("CustomName", tag.clone()),
        "lock" => ("lock", tag.clone()),
        "bees" => ("bees", tag.clone()),
        "banner_patterns" => ("patterns", tag.clone()),
        "profile" => ("profile", tag.clone()),
        "note_block_sound" => ("note_block_sound", tag.clone()),
        "sign_text_front" => ("front_text", tag.clone()),
        "sign_text_back" => ("back_text", tag.clone()),
        "waxed" => ("is_waxed", Tag::Byte(1)),
        "pot_decorations" => ("sherds", tag.clone()),
        "container" if short(&be.kind) == "decorated_pot" => {
            let Some(mut item) = slotted(tag).into_iter().next() else {
                return;
            };
            item.shift_remove("Slot");
            ("item", Tag::Compound(item))
        }
        "container" => (
            "Items",
            Tag::List(slotted(tag).into_iter().map(Tag::Compound).collect()),
        ),
        "container_loot" => {
            let Some(c) = tag.as_compound() else {
                return;
            };
            if let Some(seed) = c.get("seed") {
                be.data.insert("LootTableSeed".into(), seed.clone());
            }
            let Some(table) = c.get("loot_table") else {
                return;
            };
            ("LootTable", table.clone())
        }
        _ => return,
    };
    be.data.insert(key.to_owned(), value);
}

/// Puts saved item components into a block entity.
pub fn apply_components(be: &mut BlockEntity, comps: &Compound) {
    let own = implicit(&be.kind);
    let mut rest = Compound::new();
    for (name, tag) in comps {
        let plain = short(name);
        if own.contains(&plain) {
            put(be, plain, tag);
        } else if !plain.starts_with('!') && !matches!(plain, "block_entity_data" | "block_state") {
            rest.insert(format!("minecraft:{plain}"), tag.clone());
        }
    }
    if !rest.is_empty() {
        be.data.insert("components".into(), Tag::Compound(rest));
    }
}

/// Copies the components of an item stack into the saved data of its block entity.
pub fn apply_item(be: &mut BlockEntity, stack: &ItemStack) {
    if short(&be.kind) == "decorated_pot"
        && let Some(sides) = magnetite_entity::item_info::component(stack, "pot_decorations")
        && let Some(sides) = magnetite_entity::component_to_nbt("minecraft:pot_decorations", sides)
    {
        put(be, "pot_decorations", &sides);
    }
    let saved = magnetite_entity::item_to_nbt(stack);
    if let Some(Tag::Compound(comps)) = saved.get("components") {
        apply_components(be, comps);
    }
}

/// Merges saved data into a block entity without the fields only the server sets.
pub fn apply_data(be: &mut BlockEntity, data: &Compound) {
    for (k, v) in data {
        if !matches!(k.as_str(), "id" | "x" | "y" | "z") && !k.starts_with("mm_") {
            be.data.insert(k.clone(), v.clone());
        }
    }
}

// Types whose saved data only game masters may place.
const GUARDED: [&str; 6] = [
    "command_block",
    "hanging_sign",
    "lectern",
    "mob_spawner",
    "sign",
    "trial_spawner",
];

/// True when the block entity data of an item has a field.
pub fn holds(stack: &ItemStack, field: &str) -> bool {
    matches!(
        super::stack::patched(stack, "minecraft:block_entity_data"),
        Some(ComponentValue::TypedData(d)) if matches!(&d.tag, Tag::Compound(c) if c.contains_key(field))
    )
}

/// Merges the block entity data component of an item into a block entity of its type.
pub fn apply_entity_data(be: &mut BlockEntity, stack: &ItemStack, trusted: bool) {
    let own = magnetite_data::registries::BLOCK_ENTITY_TYPE.id(&be.kind);
    if let Some(ComponentValue::TypedData(d)) =
        super::stack::patched(stack, "minecraft:block_entity_data")
        && own.is_some_and(|id| id as i32 == d.kind)
        && (trusted || !GUARDED.contains(&short(&be.kind)))
        && let Tag::Compound(c) = &d.tag
    {
        apply_data(be, c);
    }
}

// A component kept in the saved fields of a block entity.
fn saved_component(be: &BlockEntity, name: &str) -> Option<Tag> {
    let name = short(name);
    if !implicit(&be.kind).contains(&name) {
        return None;
    }
    match name {
        "custom_name" => be.data.get("CustomName").cloned(),
        "lock" => be.data.get("lock").cloned(),
        "container" if short(&be.kind) == "decorated_pot" => be.data.get("item").map(|item| {
            let mut c = Compound::new();
            c.insert("slot".into(), Tag::Int(0));
            c.insert("item".into(), item.clone());
            Tag::List(vec![Tag::Compound(c)])
        }),
        "container" => be.data.get("Items").map(container_from_items),
        "container_loot" if !sealed(&be.data) => None,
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
        "pot_decorations" => Some(
            be.data
                .get("sherds")
                .map_or_else(|| Tag::Compound(Compound::new()), sherds_component),
        ),
        "profile" => be.data.get("profile").cloned(),
        "note_block_sound" => be.data.get("note_block_sound").cloned(),
        "sign_text_front" => be.data.get("front_text").cloned(),
        "sign_text_back" => be.data.get("back_text").cloned(),
        "waxed" => {
            (be.data.get("is_waxed")?.as_i64()? != 0).then(|| Tag::Compound(Compound::new()))
        }
        _ => None,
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
                let mut item = t.as_compound()?.clone();
                let slot = item
                    .shift_remove("Slot")
                    .or_else(|| item.shift_remove("slot"))?;
                if item.get("count") == Some(&Tag::Int(1)) {
                    item.shift_remove("count");
                }
                let mut e = Compound::new();
                e.insert("slot".into(), Tag::Int(slot.as_i64()? as i32));
                e.insert("item".into(), Tag::Compound(item));
                Some(Tag::Compound(e))
            })
            .collect(),
    )
}

/// Saved sherds list to the back left right front compound.
pub(crate) fn sherds_component(t: &Tag) -> Tag {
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

/// One of the components of a block entity.
pub fn component<'a>(components: &'a Compound, name: &str) -> Option<&'a Tag> {
    components.get(&format!("minecraft:{}", short(name)))
}

/// Every component of a block entity.
pub fn components(be: &BlockEntity) -> Compound {
    let mut out = match be.data.get("components") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    for name in implicit(&be.kind) {
        if let Some(t) = saved_component(be, name) {
            out.insert(format!("minecraft:{name}"), t);
        }
    }
    out
}

/// Saved fields of a block entity that its components do not cover.
pub fn uncovered(be: &BlockEntity) -> Compound {
    let mut c = be.data.clone();
    for key in covered(&be.kind) {
        c.shift_remove(key);
    }
    c
}
