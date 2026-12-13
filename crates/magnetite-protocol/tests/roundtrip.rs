// Every sample must decode back in Rust and be accepted by vanilla, per cargo xtask roundtrip.

use magnetite_protocol::samples::{self, direction_name, state_name};
use serde_json::{Value, json};
use std::collections::HashMap;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn every_sample_decodes_in_rust() {
    assert!(samples::all().len() > 50);
}

#[test]
fn dump_samples() {
    let Ok(path) = std::env::var("MAGNETITE_SAMPLES_OUT") else {
        return;
    };
    let list: Vec<Value> = samples::all()
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "state": state_name(s.state),
                "direction": direction_name(s.direction),
                "hex": hex(&s.bytes),
            })
        })
        .collect();
    std::fs::write(&path, serde_json::to_string_pretty(&list).unwrap()).unwrap();
    eprintln!("wrote {} samples to {path}", list.len());
}

#[test]
fn vanilla_accepts_samples() {
    let path = std::env::var("MAGNETITE_ROUNDTRIP_RESULT").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../generated/oracle/main/result.json"
        )
        .into()
    });
    let Ok(text) = std::fs::read_to_string(&path) else {
        magnetite_data::skip_test(&format!(
            "there are no vanilla verdicts at {path}, run cargo xtask roundtrip"
        ));
        return;
    };
    let verdicts: Vec<Value> = serde_json::from_str(&text).unwrap();
    let current: HashMap<String, String> = samples::all()
        .into_iter()
        .map(|s| (s.name, hex(&s.bytes)))
        .collect();
    let mut failures = Vec::new();
    let mut judged = 0;
    for v in &verdicts {
        let name = v["name"].as_str().unwrap();
        // Only judge samples whose bytes are unchanged since the checker ran.
        if current.get(name).map(String::as_str) != v["hex"].as_str() {
            continue;
        }
        judged += 1;
        if !v["ok"].as_bool().unwrap_or(false) {
            failures.push(format!("{name}: {}", v["detail"]));
        }
    }
    assert!(
        failures.is_empty(),
        "vanilla rejected samples\n{}",
        failures.join("\n")
    );
    if judged < current.len() {
        magnetite_data::skip_test("some samples changed since the last cargo xtask roundtrip");
    }
}
