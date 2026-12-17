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
