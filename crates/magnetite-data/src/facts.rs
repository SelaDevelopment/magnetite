#![doc = "Registry facts of the vanilla classes that no data file holds."]
use serde_json::Value;
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/api_facts.json"));

// Bit of a state that hides the faces of its neighbours.
const OCCLUDES: u32 = 18;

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

/// Support and occlusion bits of a block state.
pub fn state_bits(state: u32) -> u32 {
    facts().states.get(state as usize).copied().unwrap_or(0)
}

/// True when the face with a vanilla direction id can hold something up.
pub fn supports(state: u32, face: usize, part: Support) -> bool {
    state_bits(state) >> (face * 3 + part as usize) & 1 != 0
}

/// True when a block state can hide the faces of its neighbours.
pub fn can_occlude(state: u32) -> bool {
    state_bits(state) >> OCCLUDES & 1 != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> u32 {
        crate::blocks::by_name(name).expect(name).default_state
    }

    #[test]
    fn faces_support_what_vanilla_lets_them() {
        let (stone, fence, leaves) = (
            state("minecraft:stone"),
            state("minecraft:oak_fence"),
            state("minecraft:oak_leaves"),
        );
        assert!((0..6).all(|f| supports(stone, f, Support::Full)));
        assert!(supports(fence, 1, Support::Center) && !supports(fence, 1, Support::Rigid));
        assert!((0..6).all(|f| !supports(leaves, f, Support::Center)));
        assert!(supports(state("minecraft:hopper"), 1, Support::Rigid));
        assert!(can_occlude(stone) && !can_occlude(state("minecraft:glass")));
    }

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
