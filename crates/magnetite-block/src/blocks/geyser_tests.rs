// Unit tests of potent sulfur.

use super::*;
use crate::flags;
use crate::redstone::testlevel::TestLevel;
use magnetite_data::blocks::default_state;

const AT: Pos = [0, 5, 0];

fn state(name: &str) -> u32 {
    default_state(name).expect("block")
}

fn put(l: &mut TestLevel, up: i32, name: &str) {
    let at = [AT[0], AT[1] + up, AT[2]];
    crate::set_block(l, at, state(name), flags::ALL);
}

fn is(l: &TestLevel) -> Option<&'static str> {
    prop(l.block(AT), STATE)
}

fn placed() -> TestLevel {
    let mut l = TestLevel::new();
    put(&mut l, 0, "potent_sulfur");
    l
}

#[test]
fn water_and_heat_decide_what_it_does() {
    let mut l = placed();
    assert_eq!(is(&l), Some("dry"));
    put(&mut l, 1, "water");
    assert_eq!(is(&l), Some("wet"));
    put(&mut l, -1, "magma_block");
    assert_eq!(is(&l), Some("dormant"));
    put(&mut l, -1, "lava");
    assert_eq!(is(&l), Some("continuous"));
    put(&mut l, -1, "stone");
    assert_eq!(is(&l), Some("wet"));
    put(&mut l, 1, "air");
    assert_eq!(is(&l), Some("dry"));
}

#[test]
fn the_mouth_is_on_top_of_the_water() {
    let mut l = placed();
    for up in 1..=4 {
        put(&mut l, up, "water");
        assert_eq!(geyser_mouth(&l, AT), Some([0, 6 + up, 0]), "{up}");
    }
    put(&mut l, 5, "water");
    assert_eq!(geyser_mouth(&l, AT), None);
    put(&mut l, 5, "stone");
    assert_eq!(geyser_mouth(&l, AT), None);
}

#[test]
fn a_roof_stops_the_lift() {
    let mut l = placed();
    put(&mut l, 1, "water");
    assert_eq!(geyser_height(&l, AT, 1), 6);
    put(&mut l, 4, "stone");
    assert_eq!(geyser_height(&l, AT, 1), 3);
}
