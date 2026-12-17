#![doc = "Exploration maps of loot and trades."]

use magnetite_data::registries::DATA_COMPONENT_TYPE;
use magnetite_nbt::Tag;
use magnetite_protocol::types::{ComponentValue, ItemStack};
use serde_json::Value;
use std::sync::OnceLock;

const KEY: &str = "magnetite_explore";

/// What an exploration map should point at.
#[derive(Debug, Clone, PartialEq)]
pub struct Exploration {
    /// Structures or structure tags joined by commas.
    pub destination: String,
    /// Map decoration type name.
    pub decoration: String,
    /// Zoom level.
    pub zoom: i8,
    /// Search radius in chunks.
    pub radius: i32,
    /// Skips structures that another map led to.
    pub skip_known: bool,
}

impl Exploration {
    /// The settings of an exploration_map loot function or trade modifier.
    pub fn of(f: &Value) -> Self {
        let destination = match &f["destination"] {
            Value::Array(all) => {
                let names: Vec<&str> = all.iter().filter_map(Value::as_str).collect();
                names.join(",")
            }
            one => one.as_str().unwrap_or_default().to_owned(),
        };
        let decoration = f["decoration"].as_str().unwrap_or("minecraft:mansion");
        Self {
            destination,
            decoration: decoration.to_owned(),
            zoom: f["zoom"].as_i64().unwrap_or(2) as i8,
            radius: f["search_radius"].as_i64().unwrap_or(50) as i32,
            skip_known: f["skip_existing_chunks"].as_bool().unwrap_or(true),
        }
    }
}

/// Makes a stack a map that leads from a place to a structure.
pub type Draw = fn(&Exploration, &mut ItemStack, [f64; 3]);

static DRAW: OnceLock<Draw> = OnceLock::new();

/// Sets who draws the maps.
pub fn set_drawer(draw: Draw) {
    let _ = DRAW.set(draw);
}

/// Draws the map of a loot function. Without a structure in reach the stack stays as it is.
pub fn draw(f: &Value, stack: &mut ItemStack, at: Option<[f64; 3]>) {
    if let (Some(draw), Some(at), false) = (DRAW.get(), at, stack.is_empty()) {
        draw(&Exploration::of(f), stack, at);
    }
}

fn kind() -> i32 {
    DATA_COMPONENT_TYPE
        .id("minecraft:custom_data")
        .map_or(-1, |i| i as i32)
}

/// The marker older saves keep on a map nobody drew yet.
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
        skip_known: true,
    })
}

/// Removes the marker.
pub fn clear(stack: &mut ItemStack) {
    let k = kind();
    stack.components.added.retain(|c| c.kind != k);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Draws every map of a place above zero.
    pub(crate) fn draw_above_zero() {
        set_drawer(|_, s, at| {
            if at[1] >= 0.0 {
                let id = DATA_COMPONENT_TYPE.id("minecraft:map_id").unwrap() as i32;
                let value = ComponentValue::VarInt(1);
                crate::put_component(s, id, value);
            }
        });
    }

    #[test]
    fn map_settings_fall_back_to_those_of_the_game() {
        let f = serde_json::json!({"destination": "#minecraft:on_treasure_maps"});
        let map = Exploration {
            destination: "#minecraft:on_treasure_maps".into(),
            decoration: "minecraft:mansion".into(),
            zoom: 2,
            radius: 50,
            skip_known: true,
        };
        assert_eq!(Exploration::of(&f), map);
        let f = serde_json::json!({
            "destination": ["minecraft:igloo", "minecraft:mansion"],
            "decoration": "minecraft:red_x",
            "zoom": 1,
            "search_radius": 9,
            "skip_existing_chunks": false,
        });
        let map = Exploration {
            destination: "minecraft:igloo,minecraft:mansion".into(),
            decoration: "minecraft:red_x".into(),
            zoom: 1,
            radius: 9,
            skip_known: false,
        };
        assert_eq!(Exploration::of(&f), map);
    }
}
