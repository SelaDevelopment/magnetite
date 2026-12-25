// Tests of the spreading and decaying blocks.

use super::*;
use crate::state::name;
use crate::ticking::testlevel::TestLevel;

fn is(l: &TestLevel, pos: Pos, n: &str) -> bool {
    name(l.block(pos)) == format!("minecraft:{n}")
}

#[test]
fn grass_spreads_to_dirt_with_light() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:grass_block");
    l.put([1, 1, 0], "minecraft:dirt");
    for _ in 0..600 {
        l.random_tick([0, 1, 0]);
    }
    assert!(is(&l, [1, 1, 0], "grass_block"));
}

#[test]
fn leaves_far_from_logs_decay() {
    let mut l = TestLevel::new();
    l.put([0, 5, 0], "minecraft:oak_leaves");
    let s = l.block([0, 5, 0]);
    assert!(crate::behaviour(s).is_randomly_ticking(s));
    l.random_tick([0, 5, 0]);
    assert!(is_air(l.block([0, 5, 0])));
}

#[test]
fn copper_oxidises_through_its_chain() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:copper_block");
    for stage in ["exposed_copper", "weathered_copper", "oxidized_copper"] {
        for _ in 0..20000 {
            l.random_tick([0, 1, 0]);
            if is(&l, [0, 1, 0], stage) {
                break;
            }
        }
        assert!(is(&l, [0, 1, 0], stage), "{stage}");
    }
    let s = l.block([0, 1, 0]);
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
}
