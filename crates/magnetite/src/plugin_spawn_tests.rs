// Unit tests of entities that plugins spawn.

use super::*;
use crate::game::GameEntity;
use magnetite_command::Lists;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::AtomicI32;

// Types that no plugin can spawn this way.
const NEVER: [&str; 2] = ["minecraft:player", "minecraft:fishing_bobber"];

fn host(name: &str) -> GameHost {
    let dir = std::env::temp_dir().join(format!("magnetite-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let lists = Arc::new(Mutex::new(Lists::load(&dir, false, 4)));
    GameHost::new(lists, Arc::new(AtomicI32::new(50)))
}

fn spawn(h: &GameHost, kind: &str, random: bool) -> Option<Box<GameEntity>> {
    let mut w = WireWriter::new();
    w.str(kind).double(1.5).double(64.0).double(1.5);
    w.bytes(&[]).str("CUSTOM").int(i32::from(random));
    w.double(90.0).double(10.0);
    let mut out = WireWriter::new();
    h.mob_spawn(0, &mut WireReader::new(&w.finish()), &mut out)
        .ok()?;
    match h.ops.lock().pending.pop()? {
        Pending::Spawn(_, e) => Some(e),
        _ => None,
    }
}

#[test]
fn every_type_spawns_with_its_defaults() {
    let h = host("spawn-all");
    for kind in (0..).map_while(magnetite_data::entities::by_id) {
        if NEVER.contains(&kind.name) {
            continue;
        }
        let e = spawn(&h, kind.name, false);
        assert!(e.is_some(), "{} does not spawn", kind.name);
    }
}

#[test]
fn a_plain_mob_has_no_gear_and_faces_its_way() {
    let h = host("spawn-plain");
    for _ in 0..40 {
        let e = spawn(&h, "minecraft:skeleton", false).expect("skeleton");
        assert!(e.mob().unwrap().x.equip.slots.iter().all(|s| s.is_empty()));
        assert_eq!((e.yaw, e.pitch, e.head_yaw), (90.0, 10.0, 90.0));
        let sheep = spawn(&h, "minecraft:sheep", false).expect("sheep");
        assert_eq!(sheep.mob().unwrap().sheep_color, 0);
    }
}

#[test]
fn a_random_mob_gets_its_gear() {
    let h = host("spawn-random");
    let e = spawn(&h, "minecraft:skeleton", true).expect("skeleton");
    assert!(!e.mob().unwrap().x.equip.slots[0].is_empty());
}

#[test]
fn a_spawned_item_is_a_stone_to_pick_up_soon() {
    let tag = defaults(
        magnetite_data::registries::ENTITY_TYPE
            .id("minecraft:item")
            .expect("type"),
    );
    assert_eq!(tag.get("PickupDelay"), Some(&Tag::Short(PICKUP_DELAY)));
    let h = host("spawn-item");
    assert!(spawn(&h, "minecraft:item", false).is_some());
}

#[test]
fn things_without_a_side_ignore_the_direction_of_their_place() {
    let h = host("spawn-turn");
    let turn = |kind: &str| spawn(&h, kind, true).map(|e| [e.yaw, e.pitch]);
    for kind in [
        "minecraft:chest_minecart",
        "minecraft:arrow",
        "minecraft:marker",
    ] {
        assert_eq!(turn(kind), Some([0.0; 2]), "{kind}");
    }
    for kind in [
        "minecraft:oak_boat",
        "minecraft:text_display",
        "minecraft:cow",
    ] {
        assert_eq!(turn(kind), Some([90.0, 10.0]), "{kind}");
    }
}

#[test]
fn a_waiting_entity_has_no_spawn_reason_yet() {
    let h = host("spawn-blank");
    let mut w = WireWriter::new();
    w.str("minecraft:pig").double(1.5).double(64.0).double(1.5);
    w.bytes(&[]).str("CUSTOM").int(flag::RANDOM | flag::KEPT);
    let mut out = WireWriter::new();
    let bytes = w.finish();
    h.mob_spawn(0, &mut WireReader::new(&bytes), &mut out)
        .expect("a pig");
    let Some(Pending::Spawn(_, e)) = h.ops.lock().pending.pop() else {
        panic!("nothing waits");
    };
    assert_eq!(e.birth.reason, SpawnReason::Default);
}
