#![doc = "Point of interest types with their block states, tickets and ranges."]

use std::collections::HashMap;
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/poi_types.json"));

/// One point of interest type.
#[derive(Debug, Clone)]
pub struct PoiType {
    /// Namespaced id.
    pub name: String,
    /// Villagers that may claim it.
    pub max_tickets: i32,
    /// Search range in blocks.
    pub valid_range: i32,
    /// Sorted block state ids that make a block this point of interest.
    pub states: Vec<u32>,
}

struct Table {
    types: Vec<PoiType>,
    by_state: HashMap<u32, usize>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(RAW).expect("embedded poi types");
        let mut types = Vec::new();
        let mut by_state = HashMap::new();
        for (name, o) in v.as_object().into_iter().flatten() {
            let states: Vec<u32> = o["states"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_u64())
                        .map(|s| s as u32)
                        .collect()
                })
                .unwrap_or_default();
            for s in &states {
                by_state.insert(*s, types.len());
            }
            types.push(PoiType {
                name: name.clone(),
                max_tickets: o["max_tickets"].as_i64().unwrap_or(0) as i32,
                valid_range: o["valid_range"].as_i64().unwrap_or(1) as i32,
                states,
            });
        }
        Table { types, by_state }
    })
}

/// Every point of interest type in id order.
pub fn all() -> &'static [PoiType] {
    &table().types
}

/// A type by namespaced or plain id.
pub fn by_name(id: &str) -> Option<&'static PoiType> {
    let full = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    all().iter().find(|t| t.name == full)
}

/// The type a block state belongs to.
pub fn of_state(state: u32) -> Option<&'static PoiType> {
    let t = table();
    t.by_state.get(&state).map(|&i| &t.types[i])
}
