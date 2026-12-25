// Unit tests of goats that ram and leap.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, events, herd_ops, near, until};

const SHEEP: i32 = 30;

fn rams(fx: &[Effect]) -> Vec<HerdOp> {
    let mut ops = herd_ops(fx);
    ops.retain(|op| matches!(op, HerdOp::Ram { .. }));
    ops
}

#[test]
fn a_plugin_sends_a_goat_at_once() {
    let w = Meadow::default().with(vec![near(SHEEP, "sheep", Vec3::new(5.5, 0.0, 0.5))]);
    let mut e = animal("goat", HOME, 3);
    assert!(e.mob_mut().expect("a mob").ram(SHEEP));
    let mut fx = Vec::new();
    let hit = until(&mut e, &w, 60, &mut fx, |_, fx| !rams(fx).is_empty());
    assert!(hit.is_some_and(|t| t < 40), "{hit:?}");
    assert_eq!(events(&fx, 58), 0, "no run up");
}
