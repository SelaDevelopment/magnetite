// Redstone behaviour tests on an in memory world.

use super::container::{read_items, write_items};
use super::testlevel::TestLevel;
use crate::level::Level;
use magnetite_data::registries::ITEM;
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

fn stone_world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-5..=40, -5..=5);
    l
}

#[test]
fn wire_line_decays_over_fifteen_blocks() {
    let mut l = stone_world();
    for x in 1..=17 {
        l.put([x, 1, 0], "redstone_wire", &[]);
    }
    l.put([0, 1, 0], "redstone_block", &[]);
    l.run(2);
    for x in 1..=15 {
        assert_eq!(l.int([x, 1, 0], "power"), 16 - x, "wire at {x}");
    }
    assert_eq!(l.int([16, 1, 0], "power"), 0);
    assert_eq!(l.int([17, 1, 0], "power"), 0);
}

#[test]
fn repeater_adds_a_delay() {
    let mut l = stone_world();
    l.put([2, 1, 0], "redstone_wire", &[]);
    l.put([1, 1, 0], "repeater", &[("facing", "west")]);
    l.put([0, 1, 0], "redstone_block", &[]);
    l.tick();
    assert_eq!(l.int([2, 1, 0], "power"), 0);
    assert_eq!(l.prop([1, 1, 0], "powered"), Some("false"));
    l.run(2);
    assert_eq!(l.prop([1, 1, 0], "powered"), Some("true"));
    assert_eq!(l.int([2, 1, 0], "power"), 15);
    l.put([0, 1, 0], "air", &[]);
    l.run(3);
    assert_eq!(l.prop([1, 1, 0], "powered"), Some("false"));
    assert_eq!(l.int([2, 1, 0], "power"), 0);
}

fn line_of_stone(n: i32) -> TestLevel {
    let mut l = stone_world();
    for x in 1..=n {
        l.put([x, 1, 0], "stone", &[]);
    }
    l.put([0, 1, 0], "piston", &[("facing", "east")]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
    l
}

#[test]
fn piston_pushes_twelve_blocks() {
    let l = line_of_stone(12);
    assert_eq!(l.prop([0, 1, 0], "extended"), Some("true"));
    assert_eq!(l.name([1, 1, 0]), "minecraft:piston_head");
    for x in 2..=13 {
        assert_eq!(l.name([x, 1, 0]), "minecraft:stone", "block at {x}");
    }
}

#[test]
fn piston_retracts_and_sticky_pulls() {
    let mut l = stone_world();
    l.put([1, 1, 0], "stone", &[]);
    l.put([0, 1, 0], "sticky_piston", &[("facing", "east")]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
    assert_eq!(l.name([2, 1, 0]), "minecraft:stone");
    assert_eq!(l.name([1, 1, 0]), "minecraft:piston_head");
    l.put([0, 1, 1], "air", &[]);
    l.run(6);
    assert_eq!(l.prop([0, 1, 0], "extended"), Some("false"));
    assert_eq!(l.name([1, 1, 0]), "minecraft:stone");
    assert_eq!(l.name([2, 1, 0]), "minecraft:air");
}

#[test]
fn comparator_reads_chest_fill() {
    let mut l = stone_world();
    l.put([1, 1, 0], "chest", &[]);
    let mut be = BlockEntity::new("minecraft:chest");
    let cobble = ITEM.id("minecraft:cobblestone").unwrap() as i32;
    let items: Vec<ItemStack> = (0..27)
        .map(|i| {
            if i < 14 {
                ItemStack::new(cobble, 64)
            } else {
                ItemStack::empty()
            }
        })
        .collect();
    write_items(&mut be, &items);
    l.set_block_entity([1, 1, 0], be);
    l.put([-1, 1, 0], "redstone_wire", &[]);
    l.put([0, 1, 0], "comparator", &[("facing", "east")]);
    l.run(4);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("true"));
    assert_eq!(l.int([-1, 1, 0], "power"), 8);
}

#[test]
fn hopper_moves_an_item_into_a_chest() {
    let mut l = stone_world();
    l.put([0, 1, 0], "chest", &[]);
    l.set_block_entity([0, 1, 0], BlockEntity::new("minecraft:chest"));
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    let cobble = ITEM.id("minecraft:cobblestone").unwrap() as i32;
    let mut items = vec![ItemStack::empty(); 5];
    items[0] = ItemStack::new(cobble, 3);
    write_items(l.block_entity_mut([0, 2, 0]).unwrap(), &items);
    l.run(10);
    let chest = read_items(l.block_entity([0, 1, 0]).unwrap(), 27);
    let moved: i32 = chest.iter().map(|s| s.count).sum();
    assert!(moved >= 1, "chest holds {moved}");
    let hopper = read_items(l.block_entity([0, 2, 0]).unwrap(), 5);
    let left: i32 = hopper.iter().map(|s| s.count).sum();
    assert_eq!(left + moved, 3);
}

#[test]
fn dropper_inserts_into_a_container() {
    let mut l = stone_world();
    l.put([0, 1, 0], "chest", &[]);
    l.set_block_entity([0, 1, 0], BlockEntity::new("minecraft:chest"));
    l.put([0, 2, 0], "dropper", &[("facing", "down")]);
    let cobble = ITEM.id("minecraft:cobblestone").unwrap() as i32;
    let mut items = vec![ItemStack::empty(); 9];
    items[4] = ItemStack::new(cobble, 2);
    write_items(l.block_entity_mut([0, 2, 0]).unwrap(), &items);
    l.put([1, 2, 0], "redstone_block", &[]);
    l.run(8);
    let chest = read_items(l.block_entity([0, 1, 0]).unwrap(), 27);
    assert_eq!(chest.iter().map(|s| s.count).sum::<i32>(), 1);
}

#[test]
fn lamp_lights_with_a_lever() {
    let mut l = stone_world();
    l.put([0, 1, 0], "redstone_lamp", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    assert_eq!(l.prop([0, 1, 0], "lit"), Some("true"));
    l.put([1, 1, 0], "air", &[]);
    l.run(5);
    assert_eq!(l.prop([0, 1, 0], "lit"), Some("false"));
}

#[test]
fn button_pulses() {
    let mut l = stone_world();
    l.put([1, 1, 0], "stone", &[]);
    l.put(
        [0, 1, 0],
        "stone_button",
        &[("face", "wall"), ("facing", "west")],
    );
    let s = l.block([0, 1, 0]);
    let mut ctx = crate::UseContext {
        player: 1,
        hand: 0,
        item: ItemStack::empty(),
        creative: false,
        may_build: true,
        sneaking: false,
        face: crate::Dir::West,
        hit: [0.0, 1.5, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.0; 3],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    };
    crate::behaviour(s).use_without_item(&mut l, s, [0, 1, 0], &mut ctx);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("true"));
    l.run(21);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("false"));
}

#[test]
fn tnt_primes_when_powered() {
    let mut l = stone_world();
    l.put([0, 1, 0], "tnt", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    assert_eq!(l.name([0, 1, 0]), "minecraft:air");
    assert_eq!(l.spawned.len(), 1);
    assert_eq!(l.spawned[0].0, "minecraft:tnt");
    let Some(Tag::List(hop)) = l.spawned[0].2.get("Motion") else {
        panic!("lit tnt hops");
    };
    let &[Tag::Double(x), Tag::Double(y), Tag::Double(z)] = &hop[..] else {
        panic!("a speed has three parts");
    };
    assert_eq!(y, f64::from(0.2f32));
    assert!((x.hypot(z) - 0.02).abs() < 1.0e-9);
}

#[test]
fn pulses_that_end_in_the_block_ticks_drop_the_block() {
    for (busy, event) in [(true, 2), (false, 1)] {
        let mut l = stone_world();
        l.put([1, 1, 0], "stone", &[]);
        l.put([0, 1, 0], "sticky_piston", &[("facing", "east")]);
        l.put([0, 1, 1], "redstone_block", &[]);
        let halfway = |l: &TestLevel| {
            let moving = l.block_entity([2, 1, 0]);
            moving.is_some_and(|m| m.data.get("progress") == Some(&Tag::Float(0.5)))
        };
        while !halfway(&l) {
            l.run(1);
        }
        assert_eq!(l.name([2, 1, 0]), "minecraft:moving_piston");
        l.wait();
        l.busy = busy;
        l.put([0, 1, 1], "air", &[]);
        assert_eq!(l.waiting_events().last(), Some(&event));
    }
}
