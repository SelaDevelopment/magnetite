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
fn neighbor_chain_limit_cuts_like_vanilla() {
    let mut l = stone_world();
    l.neighbor_limit = Some(10);
    for x in 1..=15 {
        l.put([x, 1, 0], "redstone_wire", &[]);
    }
    l.put([0, 1, 0], "redstone_block", &[]);
    l.run(2);
    assert_eq!(l.chain_cuts.len(), 1, "one message per cut chain");
    // The cut chain never reaches the far end of the line.
    assert_eq!(l.int([15, 1, 0], "power"), 0);
    let mut free = stone_world();
    free.neighbor_limit = Some(-1);
    for x in 1..=15 {
        free.put([x, 1, 0], "redstone_wire", &[]);
    }
    free.put([0, 1, 0], "redstone_block", &[]);
    free.run(2);
    assert!(free.chain_cuts.is_empty());
    assert_eq!(free.int([15, 1, 0], "power"), 1);
}

#[test]
fn wire_connects_and_unpowers() {
    let mut l = stone_world();
    l.put([1, 1, 0], "redstone_wire", &[]);
    l.put([2, 1, 0], "redstone_wire", &[]);
    assert_eq!(l.prop([1, 1, 0], "east"), Some("side"));
    l.put([0, 1, 0], "redstone_block", &[]);
    assert_eq!(l.int([2, 1, 0], "power"), 14);
    l.put([0, 1, 0], "air", &[]);
    assert_eq!(l.int([1, 1, 0], "power"), 0);
    assert_eq!(l.int([2, 1, 0], "power"), 0);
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

#[test]
fn torch_inverts() {
    let mut l = stone_world();
    l.put([0, 1, 0], "stone", &[]);
    l.put([0, 2, 0], "redstone_torch", &[]);
    l.put([-1, 1, 0], "lever", &[("face", "wall"), ("facing", "west")]);
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("true"));
    let lever = l.block([-1, 1, 0]);
    super::pull_lever(&mut l, lever, [-1, 1, 0]);
    l.run(3);
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("false"));
    let lever = l.block([-1, 1, 0]);
    super::pull_lever(&mut l, lever, [-1, 1, 0]);
    l.run(3);
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("true"));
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
fn piston_does_not_push_thirteen_blocks() {
    let l = line_of_stone(13);
    assert_eq!(l.prop([0, 1, 0], "extended"), Some("false"));
    for x in 1..=13 {
        assert_eq!(l.name([x, 1, 0]), "minecraft:stone", "block at {x}");
    }
    assert_eq!(l.name([14, 1, 0]), "minecraft:air");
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
fn slime_pulls_neighbours() {
    let mut l = stone_world();
    l.put([2, 10, 0], "slime_block", &[]);
    l.put([2, 11, 0], "stone", &[]);
    l.put([0, 10, 0], "piston", &[("facing", "east")]);
    l.put([1, 10, 0], "stone", &[]);
    l.put([0, 10, 1], "redstone_block", &[]);
    l.run(6);
    assert_eq!(l.name([3, 10, 0]), "minecraft:slime_block");
    assert_eq!(l.name([3, 11, 0]), "minecraft:stone");
}

#[test]
fn observer_clock_pulses() {
    let mut l = stone_world();
    l.put([0, 1, 0], "observer", &[("facing", "east")]);
    l.put([1, 1, 0], "observer", &[("facing", "west")]);
    let mut changes = 0;
    let mut last = l.prop([0, 1, 0], "powered");
    for _ in 0..30 {
        l.tick();
        let now = l.prop([0, 1, 0], "powered");
        if now != last {
            changes += 1;
            last = now;
        }
    }
    assert!(changes >= 6, "observer toggled {changes} times");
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

fn mob(kind: &str, pos: [f64; 3], living: bool) -> crate::EntityRef {
    crate::EntityRef {
        id: 1,
        kind: kind.to_owned(),
        pos,
        living,
        spectator: false,
        ignores_triggers: false,
        on_ground: true,
    }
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
fn a_burning_projectile_primes_tnt_for_its_owner() {
    let shoot = |l: &mut TestLevel, shot: crate::Shot<'_>| {
        let s = l.block([0, 1, 0]);
        crate::behaviour(s).projectile_hit(
            l,
            s,
            [0, 1, 0],
            [0.5, 1.5, 0.0],
            crate::Dir::North,
            &shot,
        );
    };
    let owner = Some((7, 0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10u128));
    let lit = crate::Shot {
        burning: true,
        owner,
        ..crate::Shot::of("minecraft:arrow")
    };
    let mut l = stone_world();
    l.put([0, 1, 0], "tnt", &[]);
    shoot(&mut l, lit);
    assert_eq!(l.name([0, 1, 0]), "minecraft:air");
    assert_eq!(l.spawned.len(), 1);
    let (kind, _, data) = &l.spawned[0];
    assert_eq!(kind, "minecraft:tnt");
    assert_eq!(
        data.get("owner"),
        Some(&Tag::IntArray(vec![
            0x0102_0304,
            0x0506_0708,
            0x090a_0b0c,
            0x0d0e_0f10
        ])),
        "the shooter owns the blast"
    );
    assert!(
        l.vibes.iter().any(|v| v.source.is_some()),
        "the fuse event names the shooter"
    );
    // A cold arrow.
    for shot in [
        crate::Shot::of("minecraft:arrow"),
        crate::Shot {
            may_interact: false,
            ..lit
        },
        crate::Shot {
            adventure: true,
            ..lit
        },
    ] {
        let mut l = stone_world();
        l.put([0, 1, 0], "tnt", &[]);
        shoot(&mut l, shot);
        assert_eq!(l.name([0, 1, 0]), "minecraft:tnt", "{shot:?}");
        assert!(l.spawned.is_empty());
    }
    // An ownerless burning shot still lights it.
    let mut l = stone_world();
    l.put([0, 1, 0], "tnt", &[]);
    shoot(&mut l, crate::Shot { owner: None, ..lit });
    assert_eq!(l.spawned.len(), 1);
    assert!(l.spawned[0].2.get("owner").is_none());
    let mut l = stone_world();
    l.rules.insert("tnt_explodes".into(), 0);
    l.put([0, 1, 0], "tnt", &[]);
    shoot(&mut l, lit);
    assert_eq!(l.name([0, 1, 0]), "minecraft:tnt");
}

#[test]
fn piston_is_quasi_connected() {
    let mut l = stone_world();
    l.put([1, 10, 0], "stone", &[]);
    l.put([0, 10, 0], "piston", &[("facing", "east")]);
    l.put([0, 12, 0], "redstone_block", &[]);
    l.run(3);
    assert_eq!(l.prop([0, 10, 0], "extended"), Some("false"));
    l.put([0, 11, 0], "stone", &[]);
    l.run(6);
    assert_eq!(l.prop([0, 10, 0], "extended"), Some("true"));
    assert_eq!(l.name([2, 10, 0]), "minecraft:stone");
}

#[test]
fn powered_rails_carry_power() {
    let mut l = stone_world();
    for x in 1..=9 {
        l.put([x, 1, 0], "powered_rail", &[("shape", "east_west")]);
    }
    l.put([0, 1, 0], "redstone_block", &[]);
    l.run(2);
    for x in 1..=9 {
        assert_eq!(l.prop([x, 1, 0], "powered"), Some("true"), "rail {x}");
    }
    l.put([20, 1, 0], "powered_rail", &[]);
    l.put([0, 1, 0], "air", &[]);
    l.run(2);
    assert_eq!(l.prop([5, 1, 0], "powered"), Some("false"));
}

#[test]
fn rails_connect_into_curves() {
    let mut l = stone_world();
    l.put([0, 1, 0], "rail", &[]);
    l.put([1, 1, 0], "rail", &[]);
    l.put([1, 1, 1], "rail", &[]);
    let shape = l.prop([1, 1, 0], "shape").unwrap();
    assert!(shape == "south_west" || shape == "south_east", "{shape}");
}

#[test]
fn detector_rail_sees_minecarts() {
    let mut l = stone_world();
    l.put([0, 1, 0], "detector_rail", &[]);
    l.mobs
        .push(mob("minecraft:minecart", [0.5, 1.1, 0.5], false));
    let s = l.block([0, 1, 0]);
    let e = l.mobs[0].clone();
    crate::behaviour(s).entity_inside(&mut l, s, [0, 1, 0], &e);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("true"));
    l.mobs.clear();
    l.run(21);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("false"));
}

#[test]
fn pressure_plates_react_to_entities() {
    let mut l = stone_world();
    l.put([0, 1, 0], "stone_pressure_plate", &[]);
    l.put([2, 1, 0], "oak_pressure_plate", &[]);
    l.put([4, 1, 0], "heavy_weighted_pressure_plate", &[]);
    let item = mob("minecraft:item", [0.5, 1.0, 0.5], false);
    let s = l.block([0, 1, 0]);
    l.mobs.push(item.clone());
    crate::behaviour(s).entity_inside(&mut l, s, [0, 1, 0], &item);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("false"));
    l.mobs.clear();
    let pig = mob("minecraft:pig", [0.5, 1.0, 0.5], true);
    l.mobs.push(pig.clone());
    crate::behaviour(s).entity_inside(&mut l, s, [0, 1, 0], &pig);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("true"));
    l.mobs.clear();
    l.run(21);
    assert_eq!(l.prop([0, 1, 0], "powered"), Some("false"));
    let w = l.block([4, 1, 0]);
    let c = mob("minecraft:cow", [4.5, 1.0, 0.5], true);
    l.mobs.push(c.clone());
    crate::behaviour(w).entity_inside(&mut l, w, [4, 1, 0], &c);
    assert_eq!(l.int([4, 1, 0], "power"), 1);
}

#[test]
fn note_block_plays_when_powered() {
    let mut l = stone_world();
    l.put([0, 1, 0], "note_block", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    assert!(
        l.sounds
            .iter()
            .any(|s| s == "minecraft:block.note_block.harp"),
        "{:?}",
        l.sounds
    );
}

#[test]
fn tripwire_hooks_power_up() {
    let mut l = stone_world();
    l.put([0, 1, 0], "stone", &[]);
    l.put([5, 1, 0], "stone", &[]);
    for x in 2..=4 {
        l.put([x, 1, 0], "tripwire", &[]);
    }
    l.put([1, 1, 0], "tripwire_hook", &[("facing", "east")]);
    l.put([5, 1, 0], "tripwire_hook", &[("facing", "west")]);
    assert_eq!(l.prop([1, 1, 0], "attached"), Some("true"));
    let e = mob("minecraft:pig", [3.5, 1.0, 0.5], true);
    crate::redstone::tripwire_entity_changed(&mut l, [3, 1, 0], &e);
    assert_eq!(l.prop([1, 1, 0], "powered"), Some("true"));
    assert_eq!(l.prop([5, 1, 0], "powered"), Some("true"));
}

#[test]
fn target_block_outputs_from_hits() {
    let mut l = stone_world();
    l.put([0, 1, 0], "target", &[]);
    let s = l.block([0, 1, 0]);
    crate::behaviour(s).projectile_hit(
        &mut l,
        s,
        [0, 1, 0],
        [0.5, 1.5, -0.0],
        crate::Dir::North,
        &crate::Shot::of("minecraft:arrow"),
    );
    assert_eq!(l.int([0, 1, 0], "power"), 15);
    l.run(21);
    assert_eq!(l.int([0, 1, 0], "power"), 0);
}

#[test]
fn comparator_subtract_mode() {
    let mut l = stone_world();
    l.put([1, 1, 0], "redstone_block", &[]);
    l.put(
        [0, 1, 0],
        "comparator",
        &[("facing", "east"), ("mode", "subtract")],
    );
    l.put([-1, 1, 0], "redstone_wire", &[]);
    l.run(4);
    assert_eq!(l.int([-1, 1, 0], "power"), 15);
}

#[test]
fn torch_tower_alternates() {
    // A lever powers the base block.
    let mut l = stone_world();
    l.put([0, 1, 0], "stone", &[]);
    l.put([-1, 1, 0], "lever", &[("face", "wall"), ("facing", "west")]);
    l.put([0, 2, 0], "redstone_torch", &[]);
    l.put([0, 3, 0], "stone", &[]);
    l.put([0, 4, 0], "redstone_torch", &[]);
    l.run(4);
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("true"));
    assert_eq!(l.prop([0, 4, 0], "lit"), Some("false"));
    let lever = l.block([-1, 1, 0]);
    super::pull_lever(&mut l, lever, [-1, 1, 0]);
    l.run(2);
    assert_eq!(l.prop([0, 2, 0], "lit"), Some("false"));
    l.run(2);
    assert_eq!(l.prop([0, 4, 0], "lit"), Some("true"));
}

#[test]
fn hopper_chain_moves_one_item_per_cooldown() {
    let mut l = stone_world();
    for x in 0..3 {
        l.put([x, 1, 0], "hopper", &[("facing", "east")]);
    }
    l.put([3, 1, 0], "chest", &[]);
    l.set_block_entity([3, 1, 0], BlockEntity::new("minecraft:chest"));
    let cobble = ITEM.id("minecraft:cobblestone").unwrap() as i32;
    let mut items = vec![ItemStack::empty(); 5];
    items[0] = ItemStack::new(cobble, 4);
    write_items(l.block_entity_mut([0, 1, 0]).unwrap(), &items);
    l.run(60);
    let chest = read_items(l.block_entity([3, 1, 0]).unwrap(), 27);
    assert_eq!(chest.iter().map(|s| s.count).sum::<i32>(), 4);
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

#[test]
fn pistons_break_blocks_with_a_vibration() {
    let mut l = stone_world();
    l.put([1, 1, 0], "torch", &[]);
    l.put([0, 1, 0], "piston", &[("facing", "east")]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(1);
    let gone = crate::GameEvent::BlockDestroy;
    assert!(l.vibes.iter().any(|v| v.event == gone));
}
