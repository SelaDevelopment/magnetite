// Unit tests of the plant behaviours.

use super::*;
use crate::state::{default_of, int, with_int};
use crate::ticking::testlevel::TestLevel;

fn moist_farmland(l: &mut TestLevel, pos: Pos) {
    let f = with_int(default_of("minecraft:farmland"), "moisture", 7);
    l.put_state(pos, f);
}

fn tick_n(l: &mut TestLevel, pos: Pos, n: i32) {
    for _ in 0..n {
        l.random_tick(pos);
    }
}

#[test]
fn wheat_grows_to_max_age() {
    let mut l = TestLevel::new();
    moist_farmland(&mut l, [0, 0, 0]);
    l.put([0, 1, 0], "minecraft:wheat");
    tick_n(&mut l, [0, 1, 0], 400);
    let s = l.block([0, 1, 0]);
    assert_eq!(int(s, "age"), 7);
    assert!(!behaviour(s).is_randomly_ticking(s));
}

#[test]
fn sapling_requests_feature() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:dirt");
    l.put([0, 1, 0], "minecraft:oak_sapling");
    tick_n(&mut l, [0, 1, 0], 200);
    assert_eq!(int(l.block([0, 1, 0]), "stage"), 1);
    tick_n(&mut l, [0, 1, 0], 200);
    assert!(
        l.features
            .iter()
            .any(|f| f.0 == "minecraft:oak" || f.0 == "minecraft:fancy_oak")
    );
}

#[test]
fn random_ticking_matches_data() {
    let mut bad = Vec::new();
    for b in magnetite_data::blocks::BLOCKS {
        let n = b.name.strip_prefix("minecraft:").unwrap_or(b.name);
        let Some(beh) = lookup(n) else { continue };
        for s in b.first_state..b.first_state + b.state_count {
            if beh.is_randomly_ticking(s) != magnetite_data::block_data::is_randomly_ticking(s) {
                bad.push(b.name);
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
