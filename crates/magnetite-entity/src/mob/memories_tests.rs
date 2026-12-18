// Unit tests of the memories plugins read and write.

use super::*;
use crate::mob::pickup::tests::mob;
use crate::nbt::{entity_from_tag, entity_to_nbt};

const WHO: Uuid = Uuid::from_u128(77);

// Writes a memory and expects to read it again.
fn holds(kind: &str, name: &str, to: Memory) {
    let mut e = mob(kind);
    assert!(e.set_memory(name, to), "{kind} {name}");
    assert_eq!(e.memory(name), Some(to), "{kind} {name}");
    assert!(e.set_memory(name, Memory::Nothing), "{kind} {name}");
    assert_eq!(e.memory(name), Some(Memory::Nothing), "{kind} {name}");
}

#[test]
fn mobs_hold_the_memories_of_their_brain() {
    let place = Memory::Place(0, [1, 2, 3]);
    holds("allay", "liked_player", Memory::Who(WHO));
    holds("allay", "liked_noteblock_position", place);
    holds("allay", "liked_noteblock_cooldown_ticks", Memory::Number(9));
    holds("allay", "item_pickup_cooldown_ticks", Memory::Number(9));
    holds("goat", "ram_cooldown_ticks", Memory::Number(90));
    holds("goat", "long_jump_cooling_down", Memory::Number(90));
    holds("goat", "temptation_cooldown_ticks", Memory::Number(40));
    holds("frog", "temptation_cooldown_ticks", Memory::Number(40));
    holds("frog", "long_jump_cooling_down", Memory::Number(90));
    holds("frog", "is_pregnant", Memory::On);
    holds("axolotl", "play_dead_ticks", Memory::Number(90));
    holds("axolotl", "has_hunting_cooldown", Memory::On);
    holds("nautilus", "charge_cooldown_ticks", Memory::Number(9));
    holds(
        "zombie_nautilus",
        "attack_target_cooldown",
        Memory::Number(9),
    );
    holds("piglin", "admiring_item", Memory::On);
    holds("piglin", "ate_recently", Memory::On);
    holds("piglin", "angry_at", Memory::Who(WHO));
    holds("piglin", "universal_anger", Memory::On);
    holds("piglin", "hunted_recently", Memory::On);
    holds("hoglin", "pacified", Memory::On);
    holds("piglin_brute", "home", place);
    holds("villager", "hiding_place", place);
    holds("sniffer", "temptation_cooldown_ticks", Memory::Number(40));
    holds(
        "copper_golem",
        "transport_items_cooldown_ticks",
        Memory::Number(40),
    );
}

#[test]
fn mobs_without_a_memory_say_so() {
    let mut e = mob("zombie");
    assert_eq!(e.memory("liked_player"), None);
    assert!(!e.set_memory("liked_player", Memory::Who(WHO)));
    assert!(!mob("allay").set_memory("ram_cooldown_ticks", Memory::Number(3)));
}

#[test]
fn brains_keep_their_timers_after_a_restart() {
    let cases = [
        ("frog", "long_jump_cooling_down"),
        ("axolotl", "play_dead_ticks"),
        ("nautilus", "attack_target_cooldown"),
        ("zombie_nautilus", "charge_cooldown_ticks"),
        ("camel", "temptation_cooldown_ticks"),
    ];
    for (kind, name) in cases {
        let mut e = mob(kind);
        assert!(e.set_memory(name, Memory::Number(80)));
        let tag = entity_to_nbt(&e).expect("a save");
        let back = entity_from_tag(&tag, 4).expect(kind);
        assert_eq!(back.memory(name), Some(Memory::Number(80)), "{kind}");
    }
}

#[test]
fn a_state_that_ends_by_itself_is_saved_with_its_time() {
    let mut e = mob("axolotl");
    e.set_memory("has_hunting_cooldown", Memory::Number(700));
    let tag = entity_to_nbt(&e).expect("a save");
    let back = entity_from_tag(&tag, 4).expect("an axolotl");
    assert_eq!(back.memory("has_hunting_cooldown"), Some(Memory::On));
    assert_eq!(back.mob().map(|m| m.x.hunt_rest), Some(700));
}

#[test]
fn a_frog_keeps_its_spawn_beside_its_timers() {
    let mut e = mob("frog");
    e.set_memory("long_jump_cooling_down", Memory::Number(80));
    e.set_pregnant(true);
    let tag = entity_to_nbt(&e).expect("a save");
    let back = entity_from_tag(&tag, 4).expect("a frog");
    assert!(back.pregnant());
    let left = back.memory("long_jump_cooling_down");
    assert_eq!(left, Some(Memory::Number(80)));
}

#[test]
fn a_goat_keeps_its_timers_after_a_restart() {
    let mut e = mob("goat");
    e.set_memory("ram_cooldown_ticks", Memory::Number(120));
    e.set_memory("temptation_cooldown_ticks", Memory::Number(60));
    let tag = entity_to_nbt(&e).expect("a save");
    let back = entity_from_tag(&tag, 4).expect("a goat");
    assert_eq!(back.memory("ram_cooldown_ticks"), Some(Memory::Number(120)));
    assert_eq!(
        back.memory("temptation_cooldown_ticks"),
        Some(Memory::Number(60))
    );
}
