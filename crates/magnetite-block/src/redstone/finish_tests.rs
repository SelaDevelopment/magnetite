// Tests for dispenser behaviours, composters, pistons moving entities, shelves, tnt and explosions.

use super::container::{read_items, write_items};
use super::testlevel::TestLevel;
use crate::level::{Dir, EntityUse, Level, Pos};
use crate::ticking::testlevel::stack;
use magnetite_data::registries::ITEM;
use magnetite_protocol::types::ItemStack;

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn item_name(s: &ItemStack) -> &'static str {
    ITEM.name(s.item as u32).unwrap_or("")
}

// A dispenser at a position facing a direction holding one stack.
fn dispenser(l: &mut TestLevel, pos: Pos, facing: &str, item: ItemStack) {
    l.put(pos, "dispenser", &[("facing", facing)]);
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = item;
    write_items(l.block_entity_mut(pos).unwrap(), &items);
}

fn contents(l: &TestLevel, pos: Pos, size: usize) -> Vec<ItemStack> {
    read_items(l.block_entity(pos).unwrap(), size)
}

// Fires a dispenser once with a redstone block next to it.
fn fire(l: &mut TestLevel, power: Pos) {
    l.put(power, "redstone_block", &[]);
    l.run(6);
}

fn clicks(l: &TestLevel, id: i32) -> usize {
    l.level_events.iter().filter(|e| e.0 == id).count()
}

#[test]
fn tnt_rule_stops_dispensed_tnt() {
    let mut l = world();
    l.rules.insert("tnt_explodes".into(), 0);
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:tnt", 2));
    fire(&mut l, [0, 1, 1]);
    assert!(l.spawned.is_empty());
    assert_eq!(clicks(&l, 1001), 1);
    assert_eq!(contents(&l, [0, 1, 0], 9)[0].count, 2);
}

#[test]
fn tnt_rule_stops_priming_by_power() {
    let mut l = world();
    l.rules.insert("tnt_explodes".into(), 0);
    l.put([0, 1, 0], "tnt", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(2);
    assert_eq!(l.name([0, 1, 0]), "minecraft:tnt");
    assert!(l.spawned.is_empty());
    l.rules.clear();
    l.put([0, 1, 0], "air", &[]);
    l.put([0, 1, 0], "tnt", &[]);
    assert_eq!(l.name([0, 1, 0]), "minecraft:air");
    assert_eq!(l.spawned[0].0, "minecraft:tnt");
}

#[test]
fn glass_bottle_fills_from_water() {
    let mut l = world();
    l.put([1, 1, 0], "water", &[]);
    dispenser(
        &mut l,
        [0, 1, 0],
        "east",
        stack("minecraft:glass_bottle", 3),
    );
    fire(&mut l, [0, 1, 1]);
    let items = contents(&l, [0, 1, 0], 9);
    assert_eq!(items[0].count, 2);
    assert!(items.iter().any(crate::blocks::is_water_potion));
}

#[test]
fn glass_bottle_takes_honey_from_a_full_hive() {
    let mut l = world();
    l.put([1, 1, 0], "beehive", &[("honey_level", "5")]);
    dispenser(
        &mut l,
        [0, 1, 0],
        "east",
        stack("minecraft:glass_bottle", 1),
    );
    fire(&mut l, [0, 1, 1]);
    assert_eq!(
        item_name(&contents(&l, [0, 1, 0], 9)[0]),
        "minecraft:honey_bottle"
    );
    assert_eq!(l.int([1, 1, 0], "honey_level"), 0);
}

#[test]
fn bucket_picks_up_a_waterlogged_block() {
    let mut l = world();
    l.put([1, 1, 0], "oak_slab", &[("waterlogged", "true")]);
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:bucket", 1));
    fire(&mut l, [0, 1, 1]);
    assert_eq!(
        item_name(&contents(&l, [0, 1, 0], 9)[0]),
        "minecraft:water_bucket"
    );
    assert_eq!(l.prop([1, 1, 0], "waterlogged"), Some("false"));
}

#[test]
fn water_bucket_waterlogs_a_slab() {
    let mut l = world();
    l.put([1, 1, 0], "oak_slab", &[]);
    dispenser(
        &mut l,
        [0, 1, 0],
        "east",
        stack("minecraft:water_bucket", 1),
    );
    fire(&mut l, [0, 1, 1]);
    assert_eq!(
        item_name(&contents(&l, [0, 1, 0], 9)[0]),
        "minecraft:bucket"
    );
    assert_eq!(l.prop([1, 1, 0], "waterlogged"), Some("true"));
}

#[test]
fn shears_take_honeycomb_from_a_full_hive() {
    let mut l = world();
    l.put([1, 1, 0], "bee_nest", &[("honey_level", "5")]);
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:shears", 1));
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.int([1, 1, 0], "honey_level"), 0);
    assert_eq!(
        l.bee_releases,
        vec![([1, 1, 0], crate::level::BeesOut::Dispensed)],
        "the bees leave calm"
    );
    assert!(
        l.drops
            .iter()
            .any(|d| item_name(d) == "minecraft:honeycomb" && d.count == 3)
    );
    assert!(l.uses.is_empty());
}

#[test]
fn shears_ask_entities_and_fail_without_one() {
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:shears", 1));
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.uses, vec![([1, 1, 0], EntityUse::Shear)]);
    assert_eq!(clicks(&l, 1001), 1);
    assert_eq!(contents(&l, [0, 1, 0], 9)[0].count, 1);
}

#[test]
fn shears_lose_durability_when_an_entity_was_sheared() {
    let mut l = world();
    l.use_answer = true;
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:shears", 1));
    fire(&mut l, [0, 1, 1]);
    let s = &contents(&l, [0, 1, 0], 9)[0];
    assert_eq!(crate::items::stack::damage(s), 1);
    assert_eq!(clicks(&l, 1000), 1);
}

#[test]
fn armor_goes_on_an_entity_or_drops() {
    let mut l = world();
    l.use_answer = true;
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:iron_helmet", 2));
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.uses, vec![([1, 1, 0], EntityUse::Equip)]);
    assert_eq!(contents(&l, [0, 1, 0], 9)[0].count, 1);
    assert!(l.drops.is_empty() && l.spawned.is_empty());
    let mut l = world();
    dispenser(&mut l, [0, 1, 0], "east", stack("minecraft:saddle", 1));
    fire(&mut l, [0, 1, 1]);
    assert!(l.uses.is_empty());
    assert_eq!(l.spawned[0].0, "minecraft:item");
}

#[test]
fn carved_pumpkin_needs_a_golem_base() {
    let mut l = world();
    dispenser(
        &mut l,
        [0, 3, 0],
        "east",
        stack("minecraft:carved_pumpkin", 2),
    );
    fire(&mut l, [0, 3, 1]);
    assert_eq!(l.name([1, 3, 0]), "minecraft:air");
    assert_eq!(clicks(&l, 1001), 1);
    l.put([0, 3, 1], "air", &[]);
    l.put([1, 1, 0], "snow_block", &[]);
    l.put([1, 2, 0], "snow_block", &[]);
    fire(&mut l, [0, 3, 1]);
    assert_eq!(l.name([1, 3, 0]), "minecraft:carved_pumpkin");
}

#[test]
fn wither_skull_goes_on_a_wither_base() {
    let mut l = world();
    for p in [[1, 2, 0], [1, 3, -1], [1, 3, 0], [1, 3, 1]] {
        l.put(p, "soul_sand", &[]);
    }
    l.put([1, 4, 1], "wither_skeleton_skull", &[]);
    dispenser(
        &mut l,
        [0, 4, 0],
        "east",
        stack("minecraft:wither_skeleton_skull", 1),
    );
    fire(&mut l, [-1, 4, 0]);
    assert_eq!(l.name([1, 4, 0]), "minecraft:wither_skeleton_skull");
    assert_eq!(l.int([1, 4, 0], "rotation"), 12);
}

#[test]
fn water_potion_turns_dirt_into_mud() {
    let mut l = world();
    l.put([1, 1, 0], "dirt", &[]);
    dispenser(
        &mut l,
        [0, 1, 0],
        "east",
        crate::blocks::water_potion_stack(),
    );
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.name([1, 1, 0]), "minecraft:mud");
    assert_eq!(
        item_name(&contents(&l, [0, 1, 0], 9)[0]),
        "minecraft:glass_bottle"
    );
}

#[test]
fn flint_and_steel_lights_a_campfire_and_wears_down() {
    let mut l = world();
    l.put([1, 1, 0], "campfire", &[("lit", "false")]);
    dispenser(
        &mut l,
        [0, 1, 0],
        "east",
        stack("minecraft:flint_and_steel", 1),
    );
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.prop([1, 1, 0], "lit"), Some("true"));
    assert_eq!(
        crate::items::stack::damage(&contents(&l, [0, 1, 0], 9)[0]),
        1
    );
}

#[test]
fn hopper_feeds_a_composter() {
    let mut l = world();
    l.put([0, 1, 0], "composter", &[]);
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    let mut items = vec![ItemStack::empty(); 5];
    items[0] = stack("minecraft:wheat_seeds", 4);
    write_items(l.block_entity_mut([0, 2, 0]).unwrap(), &items);
    l.run(2);
    assert_eq!(
        l.int([0, 1, 0], "level"),
        1,
        "the first item always adds a layer"
    );
    let left: i32 = contents(&l, [0, 2, 0], 5).iter().map(|s| s.count).sum();
    assert_eq!(left, 3);
    assert!(l.level_events.iter().any(|e| e.0 == 1500));
}

#[test]
fn side_hopper_does_not_feed_a_composter() {
    let mut l = world();
    l.put([0, 1, 0], "composter", &[]);
    l.put([1, 1, 0], "hopper", &[("facing", "west")]);
    let mut items = vec![ItemStack::empty(); 5];
    items[0] = stack("minecraft:wheat_seeds", 4);
    write_items(l.block_entity_mut([1, 1, 0]).unwrap(), &items);
    l.run(20);
    assert_eq!(l.int([0, 1, 0], "level"), 0);
}

#[test]
fn hopper_takes_bone_meal_from_a_full_composter() {
    let mut l = world();
    l.put([0, 2, 0], "composter", &[("level", "8")]);
    l.put([0, 1, 0], "hopper", &[("facing", "east")]);
    l.run(2);
    let got = contents(&l, [0, 1, 0], 5);
    assert_eq!(item_name(&got[0]), "minecraft:bone_meal");
    assert_eq!(l.int([0, 2, 0], "level"), 0);
}

#[test]
fn dropper_feeds_a_composter_from_above_only() {
    let mut l = world();
    l.put([0, 1, 0], "composter", &[]);
    l.put([0, 2, 0], "dropper", &[("facing", "down")]);
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = stack("minecraft:kelp", 2);
    write_items(l.block_entity_mut([0, 2, 0]).unwrap(), &items);
    fire(&mut l, [1, 2, 0]);
    assert_eq!(l.int([0, 1, 0], "level"), 1);
    assert_eq!(contents(&l, [0, 2, 0], 9)[0].count, 1);
}

#[test]
fn cauldron_is_not_a_container() {
    let mut l = world();
    l.put([1, 1, 0], "cauldron", &[]);
    l.put([0, 1, 0], "dropper", &[("facing", "east")]);
    let mut items = vec![ItemStack::empty(); 9];
    items[0] = stack("minecraft:cobblestone", 1);
    write_items(l.block_entity_mut([0, 1, 0]).unwrap(), &items);
    fire(&mut l, [0, 1, 1]);
    assert_eq!(l.spawned[0].0, "minecraft:item");
}

#[test]
fn piston_asks_to_move_entities_with_slime_bounce() {
    let mut l = world();
    l.put([1, 1, 0], "slime_block", &[]);
    l.put([0, 1, 0], "piston", &[("facing", "east")]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(4);
    let slime = l.pushes.iter().find(|p| p.bounce).expect("slime step");
    assert_eq!(slime.dir, Dir::East);
    assert!(slime.delta > 0.0);
    assert!(!slime.boxes.is_empty());
    assert!(l.pushes.iter().any(|p| !p.bounce), "the head pushes too");
}

#[test]
fn honey_block_carries_entities_sideways() {
    let mut l = world();
    l.put([1, 1, 0], "honey_block", &[]);
    l.put([0, 1, 0], "piston", &[("facing", "east")]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(4);
    let honey = l
        .pushes
        .iter()
        .find(|p| p.sticky.is_some())
        .expect("sticky area");
    let s = honey.sticky.unwrap();
    assert!(
        s[1] > 1.9 && s[4] > 2.4 && s[4] < 2.6,
        "area above the block {s:?}"
    );
}

#[test]
fn powered_shelves_chain_and_swap_the_hotbar() {
    let mut l = world();
    for x in 0..3 {
        l.put([x, 1, 0], "oak_shelf", &[("facing", "south")]);
    }
    l.put([1, 1, -1], "redstone_block", &[]);
    l.put([0, 1, -1], "redstone_block", &[]);
    l.put([2, 1, -1], "redstone_block", &[]);
    l.run(1);
    let parts: Vec<_> = (0..3)
        .map(|x| l.prop([x, 1, 0], "side_chain").unwrap())
        .collect();
    assert_eq!(parts, ["left", "center", "right"]);
    let mut hotbar: Vec<ItemStack> = (0..9).map(|i| stack("minecraft:stick", i + 1)).collect();
    assert!(crate::blocks::shelf_swap_hotbar(
        &mut l,
        [1, 1, 0],
        &mut hotbar
    ));
    assert!(hotbar.iter().all(|s| s.is_empty()));
    let first = read_items(l.block_entity([0, 1, 0]).unwrap(), 3);
    assert_eq!(first[0].count, 1);
    let last = read_items(l.block_entity([2, 1, 0]).unwrap(), 3);
    assert_eq!(last[2].count, 9);
    assert!(
        l.sounds
            .iter()
            .any(|s| s == "minecraft:block.shelf.multi_swap")
    );
    let s = l.block([2, 1, 0]);
    assert_eq!(crate::blocks::shelf_signal(&l, s, [2, 1, 0], Dir::North), 7);
    assert_eq!(crate::blocks::shelf_signal(&l, s, [2, 1, 0], Dir::South), 0);
    l.put([1, 1, -1], "air", &[]);
    l.run(1);
    assert_eq!(l.prop([1, 1, 0], "side_chain"), Some("unconnected"));
}

#[test]
fn nether_portal_spawns_piglins_on_hard() {
    let mut l = world();
    l.rules.insert("difficulty".into(), 3);
    l.put([0, 1, 0], "nether_portal", &[]);
    let s = l.block([0, 1, 0]);
    assert!(crate::behaviour(s).is_randomly_ticking(s));
    for _ in 0..4000 {
        crate::behaviour(s).random_tick(&mut l, s, [0, 1, 0]);
    }
    assert!(!l.spawned.is_empty());
    assert!(
        l.spawned
            .iter()
            .all(|e| e.0 == "minecraft:zombified_piglin")
    );
    assert_eq!(l.spawned[0].1, [0.5, 1.0, 0.5]);
    let mut p = world();
    p.rules.insert("difficulty".into(), 0);
    p.put([0, 1, 0], "nether_portal", &[]);
    for _ in 0..4000 {
        crate::behaviour(s).random_tick(&mut p, s, [0, 1, 0]);
    }
    assert!(p.spawned.is_empty(), "peaceful spawns nothing");
}

#[test]
fn waterlogged_rods_and_sensors_keep_water_flowing() {
    for name in [
        "lightning_rod",
        "sculk_sensor",
        "calibrated_sculk_sensor",
        "sculk_shrieker",
    ] {
        let mut l = world();
        l.put([0, 1, 0], name, &[("waterlogged", "true")]);
        l.fluid_ticks.clear();
        l.put([1, 1, 0], "stone", &[]);
        assert!(l.fluid_ticks.contains(&[0, 1, 0]), "{name} schedules water");
    }
}

fn use_ctx() -> crate::UseContext {
    crate::UseContext {
        may_build: true,
        player: 1,
        hand: 0,
        item: ItemStack::empty(),
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5, 2.0, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 3.0, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

#[test]
fn respawn_anchor_explodes_outside_the_nether() {
    let mut l = world();
    l.put([0, 1, 0], "respawn_anchor", &[("charges", "1")]);
    let s = l.block([0, 1, 0]);
    crate::behaviour(s).use_without_item(&mut l, s, [0, 1, 0], &mut use_ctx());
    assert_eq!(l.name([0, 1, 0]), "minecraft:air");
    assert_eq!(
        l.explosions,
        vec![(
            [0.5, 1.5, 0.5],
            5.0,
            true,
            "minecraft:bad_respawn_point",
            None,
            ([0, 1, 0], s)
        )]
    );
    assert!(l.spawned.is_empty(), "no primed tnt stands in for it");
    let mut w = world();
    w.put([0, 1, 0], "respawn_anchor", &[("charges", "2")]);
    w.put([1, 1, 0], "water", &[]);
    let s = w.block([0, 1, 0]);
    crate::behaviour(s).use_without_item(&mut w, s, [0, 1, 0], &mut use_ctx());
    assert_eq!(
        w.explosions[0].4,
        Some([0, 1, 0]),
        "water next to it shields the blast"
    );
}

#[test]
fn a_used_bed_names_its_head_and_both_halves_explode() {
    let mut l = world();
    l.put(
        [0, 1, 0],
        "red_bed",
        &[("part", "foot"), ("facing", "east")],
    );
    l.put(
        [1, 1, 0],
        "red_bed",
        &[("part", "head"), ("facing", "east")],
    );
    let s = l.block([0, 1, 0]);
    let mut ctx = use_ctx();
    crate::behaviour(s).use_without_item(&mut l, s, [0, 1, 0], &mut ctx);
    assert!(matches!(
        ctx.actions[..],
        [crate::UseAction::Sleep { pos: [1, 1, 0] }]
    ));
    assert!(l.explosions.is_empty(), "the game decides by the dimension");
    let head = l.block([1, 1, 0]);
    crate::blocks::blow_up_bed(&mut l, [1, 1, 0], head);
    assert_eq!(l.name([0, 1, 0]), "minecraft:air");
    assert_eq!(l.name([1, 1, 0]), "minecraft:air");
    assert_eq!(l.explosions.len(), 1);
    assert_eq!(l.explosions[0].0, [1.5, 1.5, 0.5]);
    assert_eq!(l.explosions[0].3, "minecraft:bad_respawn_point");
    let (pos, state) = l.explosions[0].5;
    assert_eq!(pos, [1, 1, 0]);
    assert_eq!(crate::state::prop(state, "part"), Some("head"));
}
