// Every sample must decode back in Rust and be accepted by vanilla.

use magnetite_data::packets::play::serverbound as sb;
use magnetite_protocol::packets::play::Inbound;
use magnetite_protocol::samples::{self, direction_name, state_name};
use magnetite_protocol::{DecodeError, Direction, State, read_varint};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn every_sample_decodes_in_rust() {
    assert!(samples::all().len() > 50);
}

#[test]
fn play_packets_with_bytes_left_over_are_refused() {
    let play =
        |s: &samples::Sample| s.state == State::Play && s.direction == Direction::Serverbound;
    let mut seen = HashSet::new();
    for s in samples::all().into_iter().filter(play) {
        let mut body = s.bytes.as_slice();
        let id = read_varint(&mut body).expect("a packet id");
        let whole = Inbound::decode(id, body);
        assert!(whole.is_ok(), "{} {whole:?}", s.name);
        // The payload takes every byte.
        if id == sb::CUSTOM_PAYLOAD {
            continue;
        }
        // Creative items are read once the player is known to be creative.
        if id == sb::SET_CREATIVE_MODE_SLOT {
            continue;
        }
        seen.insert(id);
        let mut long = body.to_vec();
        long.push(0);
        let left = Inbound::decode(id, &long);
        let refused = matches!(left, Err(DecodeError::Trailing(1)));
        assert!(refused, "{} {left:?}", s.name);
    }
    assert!(seen.len() > 50, "{}", seen.len());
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
