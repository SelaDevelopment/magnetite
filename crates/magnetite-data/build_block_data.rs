// Generates the block data tables from the extractor output.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

pub fn gen_block_data(blocks: &Value, v: &Value) -> String {
    let per = v["blocks"].as_object().unwrap();
    let mut order: Vec<(&String, u64)> = blocks
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, b)| (k, b["states"][0]["id"].as_u64().unwrap()))
        .collect();
    order.sort_by_key(|(_, id)| *id);
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut sounds: Vec<String> = Vec::new();
    let mut sound_rows: Vec<usize> = Vec::new();
    for (name, _) in &order {
        let b = &per[name.as_str()];
        let next = classes.len();
        classes
            .entry(b["class"].as_str().unwrap().to_string())
            .or_insert(next);
        for s in b["supers"].as_array().unwrap() {
            let next = classes.len();
            classes
                .entry(s.as_str().unwrap().to_string())
                .or_insert(next);
        }
        let key = b["sound"].to_string();
        let idx = match sounds.iter().position(|x| *x == key) {
            Some(i) => i,
            None => {
                sounds.push(key);
                sounds.len() - 1
            }
        };
        sound_rows.push(idx);
    }
    let mut rows = String::new();
    for ((name, _), snd) in order.iter().zip(&sound_rows) {
        let b = &per[name.as_str()];
        let chain: Vec<String> = std::iter::once(b["class"].as_str().unwrap())
            .chain(
                b["supers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap()),
            )
            .map(|c| classes[c].to_string())
            .collect();
        writeln!(
            rows,
            "    BlockData {{ chain: &[{}], destroy_time: {:?}f32, explosion_resistance: {:?}f32, requires_tool: {}, sound: {}, item: {:?}, block_entity: {:?} }},",
            chain.join(","),
            b["destroy_time"].as_f64().unwrap() as f32,
            b["explosion_resistance"].as_f64().unwrap() as f32,
            b["requires_tool"].as_bool().unwrap(),
            snd,
            b["item"].as_str().unwrap_or(""),
            b["block_entity"].as_str().unwrap_or(""),
        )
        .unwrap();
    }
    let mut s = String::new();
    let mut names: Vec<(&String, &usize)> = classes.iter().collect();
    names.sort_by_key(|(_, i)| **i);
    let list: Vec<String> = names.iter().map(|(n, _)| format!("{n:?}")).collect();
    writeln!(
        s,
        "/// Java class simple names.
pub static CLASSES: [&str; {}] = [{}];",
        list.len(),
        list.join(",")
    )
    .unwrap();
    s.push_str("/// Distinct sound types.\npub static SOUNDS: &[SoundData] = &[\n");
    for snd in &sounds {
        let o: Value = serde_json::from_str(snd).unwrap();
        writeln!(
            s,
            "    SoundData {{ volume: {:?}f32, pitch: {:?}f32, break_sound: {:?}, step: {:?}, place: {:?}, hit: {:?}, fall: {:?} }},",
            o["volume"].as_f64().unwrap() as f32,
            o["pitch"].as_f64().unwrap() as f32,
            o["break"].as_str().unwrap(),
            o["step"].as_str().unwrap(),
            o["place"].as_str().unwrap(),
            o["hit"].as_str().unwrap(),
            o["fall"].as_str().unwrap(),
        )
        .unwrap();
    }
    s.push_str(
        "];\n/// Data per block in BLOCKS order.\npub static BLOCK_DATA: &[BlockData] = &[\n",
    );
    s.push_str(&rows);
    s.push_str("];\n");
    let flags: Vec<String> = v["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap().to_string())
        .collect();
    writeln!(
        s,
        "/// Flag bits per state, one for random ticking and two for redstone conductor.
pub static STATE_FLAGS: [u8; {}] = [{}];",
        flags.len(),
        flags.join(",")
    )
    .unwrap();
    s
}
