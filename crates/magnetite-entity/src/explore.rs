#![doc = "Exploration map markers on item stacks, resolved to real maps when a player takes them."]

use magnetite_data::registries::DATA_COMPONENT_TYPE;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedComponent};
use serde_json::Value;

const KEY: &str = "magnetite_explore";

/// What an exploration map should point at.
#[derive(Debug, Clone, PartialEq)]
pub struct Exploration {
    /// Structure or structure tag, such as a hash tag name.
    pub destination: String,
    /// Map decoration type name.
    pub decoration: String,
    /// Zoom level.
    pub zoom: i8,
    /// Search radius in chunks.
    pub radius: i32,
}

fn kind() -> i32 {
    DATA_COMPONENT_TYPE
        .id("minecraft:custom_data")
        .map_or(-1, |i| i as i32)
}

/// Marks a stack with the settings of an exploration_map loot function or trade modifier.
pub fn mark(stack: &mut ItemStack, f: &Value) {
    let k = kind();
    if k < 0 {
        return;
    }
    let mut c = Compound::new();
    let text = |v: &Value, d: &str| v.as_str().unwrap_or(d).to_owned();
    c.insert("dest".into(), Tag::String(text(&f["destination"], "")));
    c.insert(
        "deco".into(),
        Tag::String(text(&f["decoration"], "minecraft:mansion")),
    );
    c.insert(
        "zoom".into(),
        Tag::Byte(f["zoom"].as_i64().unwrap_or(2) as i8),
    );
    c.insert(
        "radius".into(),
        Tag::Int(f["search_radius"].as_i64().unwrap_or(50) as i32),
    );
    let mut root = Compound::new();
    root.insert(KEY.into(), Tag::Compound(c));
    stack.components.removed.retain(|&r| r != k);
    stack.components.added.retain(|c| c.kind != k);
    stack.components.added.push(TypedComponent {
        kind: k,
        value: ComponentValue::Nbt(Tag::Compound(root)),
    });
}

/// The marker of a stack, none for ordinary stacks.
pub fn read(stack: &ItemStack) -> Option<Exploration> {
    let k = kind();
    let v = stack.components.added.iter().find(|c| c.kind == k)?;
    let ComponentValue::Nbt(Tag::Compound(root)) = &v.value else {
        return None;
    };
    let c = root.get(KEY)?.as_compound()?;
    let s = |n: &str| match c.get(n) {
        Some(Tag::String(s)) => s.clone(),
        _ => String::new(),
    };
    Some(Exploration {
        destination: s("dest"),
        decoration: s("deco"),
        zoom: c.get("zoom").and_then(Tag::as_i64).unwrap_or(2) as i8,
        radius: c.get("radius").and_then(Tag::as_i64).unwrap_or(50) as i32,
    })
}

/// Removes the marker.
pub fn clear(stack: &mut ItemStack) {
    let k = kind();
    stack.components.added.retain(|c| c.kind != k);
}
