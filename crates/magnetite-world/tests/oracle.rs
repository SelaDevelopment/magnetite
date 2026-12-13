// Compares section encoding with vanilla golden bytes.

use magnetite_data::blocks::default_state;
use magnetite_world::{Section, biome_id};

fn golden(name: &str) -> Option<Vec<u8>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generated/oracle/oracle.json"
    );
    let text = std::fs::read_to_string(path).ok()?;
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap();
    let s = map[name].as_str().unwrap();
    Some(
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect(),
    )
}

fn build(f: impl Fn(usize) -> &'static str) -> Vec<u8> {
    let mut s = Section::empty(biome_id("minecraft:plains"));
    for y in 0..16 {
        for z in 0..16 {
            for x in 0..16 {
                let state = default_state(f(y)).unwrap();
                if state != 0 {
                    s.set(x, y, z, state);
                }
            }
        }
    }
    let mut w = Vec::new();
    s.write(&mut w);
    w
}

#[test]
fn sections_match_vanilla() {
    let Some(air) = golden("section_air") else {
        magnetite_data::skip_test("oracle.json is missing, run cargo xtask oracle");
        return;
    };
    assert_eq!(build(|_| "air"), air, "section_air");
    assert_eq!(
        build(|_| "stone"),
        golden("section_stone").unwrap(),
        "section_stone"
    );
    let flat = build(|y| match y {
        0 => "bedrock",
        1 | 2 => "dirt",
        3 => "grass_block",
        _ => "air",
    });
    assert_eq!(flat, golden("section_flat").unwrap(), "section_flat");
}
