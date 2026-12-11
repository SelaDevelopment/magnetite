#![doc = "Map color palette and the map color of every block state."]
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/map_colors.json"));

struct Table {
    palette: Vec<u32>,
    states: Vec<u8>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(RAW).expect("embedded map colors");
        let ints = |k: &str| -> Vec<u32> {
            v[k].as_array()
                .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u32).collect())
                .unwrap_or_default()
        };
        Table {
            palette: ints("palette"),
            states: ints("states").into_iter().map(|x| x as u8).collect(),
        }
    })
}

/// Map color id of a block state, zero for no color.
pub fn of_state(state: u32) -> u8 {
    table().states.get(state as usize).copied().unwrap_or(0)
}

/// RGB value of a map color id.
pub fn rgb(id: u8) -> u32 {
    table().palette.get(id as usize).copied().unwrap_or(0)
}
