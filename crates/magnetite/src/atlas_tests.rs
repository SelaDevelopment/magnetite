// Explorer maps in a generated world.

use super::*;

#[test]
fn known_structures_survive_a_save() {
    let mut known = Known::default();
    let at = ChunkPos::new(3, -4);
    assert!(known.take_save().is_none());
    assert!(known.add(dims::OVERWORLD, at, "minecraft:igloo"));
    assert!(!known.add(dims::OVERWORLD, at, "minecraft:igloo"));
    let saved = known.take_save().expect("a change");
    assert!(known.take_save().is_none());
    let back = Known::read(&saved);
    assert!(back.has(dims::OVERWORLD, at, "minecraft:igloo"));
    assert!(!back.has(dims::NETHER, at, "minecraft:igloo"));
    assert!(!back.has(dims::OVERWORLD, at, "minecraft:mansion"));
}
