// How ghasts, blazes, vexes and phantoms fight.

use super::*;
use crate::mob::meadow_tests::animal;

const HIGH: Vec3 = Vec3::new(0.5, 20.0, 0.5);

#[test]
fn phantoms_keep_their_anchor_in_the_save() {
    let mut phantom = animal("phantom", HIGH, 3);
    phantom.set_phantom_anchor([4, 70, -9]);
    let tag = crate::nbt::entity_to_nbt(&phantom).expect("a save");
    let back = crate::nbt::entity_from_tag(&tag, 4).expect("a phantom");
    assert_eq!(back.phantom_anchor(), Some([4, 70, -9]));
}
