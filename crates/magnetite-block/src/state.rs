use magnetite_data::blocks::{self, BlockInfo};
use magnetite_data::registries::BLOCK;

/// Static info of the block owning a state.
pub fn info(state: u32) -> &'static BlockInfo {
    blocks::block_of_state(state).unwrap_or(&blocks::BLOCKS[0])
}

/// Block name with its namespace.
pub fn name(state: u32) -> &'static str {
    info(state).name
}

/// Block registry id of a state.
pub fn block_id(state: u32) -> u32 {
    BLOCK.id(name(state)).unwrap_or(0)
}

/// Block registry id by name.
pub fn block_id_of(name: &str) -> u32 {
    BLOCK.id(name).unwrap_or(0)
}

/// True when the state belongs to the named block.
pub fn is(state: u32, block: &str) -> bool {
    let n = name(state);
    n == block || n.strip_prefix("minecraft:") == Some(block)
}

/// Default state of a block by name, air when unknown.
pub fn default_of(name: &str) -> u32 {
    blocks::default_state(name).unwrap_or(0)
}

/// Default state of the block owning a state.
pub fn default_state(state: u32) -> u32 {
    info(state).default_state
}

/// Property value of a state.
pub fn prop(state: u32, key: &str) -> Option<&'static str> {
    let b = info(state);
    let mut idx = state - b.first_state;
    for (pname, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *pname == key {
            return Some(vals[(idx % n) as usize]);
        }
        idx /= n;
    }
    None
}

/// True when the state has the property.
pub fn has(state: u32, key: &str) -> bool {
    info(state).properties.iter().any(|(k, _)| *k == key)
}

/// Boolean property, false when missing.
pub fn flag(state: u32, key: &str) -> bool {
    prop(state, key) == Some("true")
}

/// Integer property, zero when missing.
pub fn int(state: u32, key: &str) -> i32 {
    prop(state, key).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// The state with one property changed, unchanged when the property or value is unknown.
pub fn with(state: u32, key: &str, value: &str) -> u32 {
    let b = info(state);
    let mut stride = 1;
    let idx = state - b.first_state;
    for (pname, vals) in b.properties.iter().rev() {
        let n = vals.len() as u32;
        if *pname == key {
            let Some(new) = vals.iter().position(|v| *v == value) else {
                return state;
            };
            let cur = (idx / stride) % n;
            return b.first_state + idx - cur * stride + new as u32 * stride;
        }
        stride *= n;
    }
    state
}

/// The state with a boolean property set.
pub fn with_flag(state: u32, key: &str, value: bool) -> u32 {
    with(state, key, if value { "true" } else { "false" })
}

/// The state with an integer property set.
pub fn with_int(state: u32, key: &str, value: i32) -> u32 {
    with(state, key, &value.to_string())
}

/// Copies every property both states share from one state onto another block's state.
pub fn copy_props(from: u32, to: u32) -> u32 {
    let mut out = to;
    for (k, _) in info(from).properties {
        if let Some(v) = prop(from, k) {
            out = with(out, k, v);
        }
    }
    out
}

/// True for any air block.
pub fn is_air(state: u32) -> bool {
    blocks::is_air_state(state)
}

/// True when the state can be replaced by placing a block into it.
pub fn is_replaceable(state: u32) -> bool {
    blocks::is_replaceable(state)
}
