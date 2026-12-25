#![doc = "Registry facts of the vanilla classes that no data file holds."]
use serde_json::Value;
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/api_facts.json"));

/// The part of a block face that has to hold something up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// The whole face.
    Full,
    /// The middle of the face.
    Center,
    /// The rim of the face.
    Rigid,
}

struct Facts {
    registries: Value,
    states: Vec<u32>,
}

fn facts() -> &'static Facts {
    static F: OnceLock<Facts> = OnceLock::new();
    F.get_or_init(|| {
        let mut registries: Value = serde_json::from_str(RAW).expect("embedded registry facts");
        let states = registries["states"].take();
        Facts {
            states: states
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| s.as_u64().unwrap_or(0) as u32)
                .collect(),
            registries,
        }
    })
}

/// Facts of a registry entry.
pub fn entry(registry: &str, key: &str) -> Option<&'static Value> {
    facts().registries.get(registry)?.get(key)
}

/// Every entry of a registry with its facts.
pub fn entries(registry: &str) -> impl Iterator<Item = (&'static String, &'static Value)> {
    facts()
        .registries
        .get(registry)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
}

/// The current name of a block or an item that a data version saved.
pub fn renamed<'a>(registry: &str, name: &'a str, version: i32) -> &'a str {
    entry("renames", registry)
        .and_then(|names| names.get(name)?.as_array())
        .into_iter()
        .flatten()
        .find(|step| {
            step[0]
                .as_i64()
                .is_some_and(|until| i64::from(version) < until)
        })
        .and_then(|step| step[1].as_str())
        .unwrap_or(name)
}

/// Support and occlusion bits of a block state.
pub fn state_bits(state: u32) -> u32 {
    facts().states.get(state as usize).copied().unwrap_or(0)
}

/// True when the face with a vanilla direction id can hold something up.
pub fn supports(state: u32, face: usize, part: Support) -> bool {
    state_bits(state) >> (face * 3 + part as usize) & 1 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_facts_are_known_for_every_entry() {
        for (registry, names) in [
            ("block", &crate::registries::BLOCK),
            ("item", &crate::registries::ITEM),
            ("mob_effect", &crate::registries::MOB_EFFECT),
            ("attribute", &crate::registries::ATTRIBUTE),
            ("game_event", &crate::registries::GAME_EVENT),
        ] {
            for key in names.names.iter() {
                assert!(entry(registry, key).is_some(), "{registry} {key}");
            }
        }
        assert_eq!(
            entry("item", "minecraft:lava_bucket").map(|i| &i["remainder"]),
            Some(&Value::from("minecraft:bucket"))
        );
    }
}
