// Tests of block loot, tools and item uses on blocks.

use super::{stack, use_on};
use crate::behaviour::{UseContext, UseResult};
use crate::level::{Dir, Level};
use crate::loot::{LootParams, drops_with};
use crate::state::{block_id_of, default_of, name, prop};
use crate::ticking::testlevel::TestLevel;
use magnetite_protocol::types::{ComponentValue, EnchantmentLevel, ItemStack};

fn enchanted(item: &str, enchantment: &str, level: i32) -> ItemStack {
    let mut s = stack::stack_of(item, 1);
    let id = magnetite_data::network::registry("minecraft:enchantment")
        .unwrap()
        .id_of(enchantment)
        .unwrap();
    stack::set_component(
        &mut s,
        "minecraft:enchantments",
        ComponentValue::Enchantments(vec![EnchantmentLevel {
            enchantment: id as i32,
            level,
        }]),
    );
    s
}

fn names(items: &[ItemStack]) -> Vec<String> {
    items
        .iter()
        .map(|s| format!("{}x{}", s.count, stack::item_name(s.item)))
        .collect()
}

fn ctx(item: ItemStack, face: Dir) -> UseContext {
    UseContext {
        player: 1,
        hand: 0,
        item,
        creative: false,
        may_build: true,
        sneaking: false,
        face,
        hit: [0.5, 1.0, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 2.6, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

#[test]
fn stone_drops_cobblestone_or_itself_with_silk_touch() {
    let mut l = TestLevel::new();
    let stone = default_of("minecraft:stone");
    let plain = drops_with(&mut l, stone, [0, 1, 0], &LootParams::default());
    assert_eq!(names(&plain), ["1xminecraft:cobblestone"]);
    let silk = enchanted("minecraft:diamond_pickaxe", "minecraft:silk_touch", 1);
    let params = LootParams {
        tool: Some(&silk),
        entity: Some(1),
        ..Default::default()
    };
    let got = drops_with(&mut l, stone, [0, 1, 0], &params);
    assert_eq!(names(&got), ["1xminecraft:stone"]);
}

#[test]
fn diamond_ore_uses_fortune() {
    let mut l = TestLevel::new();
    let ore = default_of("minecraft:diamond_ore");
    let pick = enchanted("minecraft:diamond_pickaxe", "minecraft:fortune", 3);
    let params = LootParams {
        tool: Some(&pick),
        entity: Some(1),
        ..Default::default()
    };
    let mut most = 0;
    for _ in 0..100 {
        let got = drops_with(&mut l, ore, [0, 1, 0], &params);
        assert_eq!(got.len(), 1);
        assert_eq!(stack::item_name(got[0].item), "minecraft:diamond");
        most = most.max(got[0].count);
    }
    assert!(most >= 3, "fortune three gives bonus diamonds");
    let plain = drops_with(&mut l, ore, [0, 1, 0], &LootParams::default());
    assert_eq!(names(&plain), ["1xminecraft:diamond"]);
}

#[test]
fn leaves_with_shears_and_wheat_ages() {
    let mut l = TestLevel::new();
    let leaves = default_of("minecraft:oak_leaves");
    let shears = stack::stack_of("minecraft:shears", 1);
    let params = LootParams {
        tool: Some(&shears),
        entity: Some(1),
        ..Default::default()
    };
    assert_eq!(
        names(&drops_with(&mut l, leaves, [0, 1, 0], &params)),
        ["1xminecraft:oak_leaves"]
    );
    let ripe = crate::state::with(default_of("minecraft:wheat"), "age", "7");
    let got = drops_with(&mut l, ripe, [0, 1, 0], &LootParams::default());
    assert!(names(&got).contains(&"1xminecraft:wheat".to_owned()));
    let young = default_of("minecraft:wheat");
    let got = drops_with(&mut l, young, [0, 1, 0], &LootParams::default());
    assert_eq!(names(&got), ["1xminecraft:wheat_seeds"]);
}

#[test]
fn flower_beds_drop_by_amount_and_beehives_copy_state() {
    let mut l = TestLevel::new();
    let petals = crate::state::with(default_of("minecraft:pink_petals"), "flower_amount", "3");
    let got = drops_with(&mut l, petals, [0, 1, 0], &LootParams::default());
    assert_eq!(names(&got), ["3xminecraft:pink_petals"]);
    let hive = crate::state::with(default_of("minecraft:beehive"), "honey_level", "5");
    let silk = enchanted("minecraft:diamond_pickaxe", "minecraft:silk_touch", 1);
    let params = LootParams {
        tool: Some(&silk),
        entity: Some(1),
        ..Default::default()
    };
    let got = drops_with(&mut l, hive, [0, 1, 0], &params);
    assert_eq!(got.len(), 1);
    assert!(stack::has_component(&got[0], "minecraft:block_state"));
}

#[test]
fn tool_speed_and_drops_follow_the_tool_component() {
    let pick = stack::stack_of("minecraft:iron_pickaxe", 1);
    let tool = stack::tool(&pick).expect("pickaxe tool");
    let stone = block_id_of("minecraft:stone");
    let dirt = block_id_of("minecraft:dirt");
    assert_eq!(tool.speed(stone), 6.0);
    assert_eq!(tool.speed(dirt), 1.0);
    assert!(tool.correct_for_drops(block_id_of("minecraft:iron_ore")));
    assert!(!tool.correct_for_drops(block_id_of("minecraft:obsidian")));
    assert!(stack::tool(&stack::stack_of("minecraft:apple", 1)).is_none());
    assert_eq!(stack::max_damage(&pick), 250);
}

#[test]
fn hoe_tills_dirt_and_loses_durability() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:dirt");
    let s = l.block([0, 1, 0]);
    let mut c = ctx(stack::stack_of("minecraft:wooden_hoe", 1), Dir::Up);
    assert_eq!(use_on(&mut l, s, [0, 1, 0], &mut c), UseResult::Success);
    assert_eq!(name(l.block([0, 1, 0])), "minecraft:farmland");
    assert_eq!(stack::damage(&c.item), 1);
    // The side of a block is not tilled.
    l.put([2, 1, 0], "minecraft:dirt");
    let s = l.block([2, 1, 0]);
    let mut c = ctx(stack::stack_of("minecraft:wooden_hoe", 1), Dir::Down);
    assert_eq!(use_on(&mut l, s, [2, 1, 0], &mut c), UseResult::Pass);
}

#[test]
fn axe_strips_logs_keeping_the_axis() {
    let mut l = TestLevel::new();
    let log = crate::state::with(default_of("minecraft:oak_log"), "axis", "x");
    l.put_state([0, 1, 0], log);
    let mut c = ctx(stack::stack_of("minecraft:iron_axe", 1), Dir::North);
    assert_eq!(use_on(&mut l, log, [0, 1, 0], &mut c), UseResult::Success);
    let now = l.block([0, 1, 0]);
    assert_eq!(name(now), "minecraft:stripped_oak_log");
    assert_eq!(prop(now, "axis"), Some("x"));
}

#[test]
fn any_item_works_blocks_with_the_transformer_it_carries() {
    const PART: &str = "minecraft:block_transformer";
    let mut l = TestLevel::new();
    let log = default_of("minecraft:oak_log");
    l.put_state([0, 1, 0], log);
    let known = magnetite_data::network::registry(PART).unwrap();
    let axe = known.id_of("minecraft:axe").unwrap() as i32;
    let mut stick = stack::stack_of("minecraft:stick", 1);
    let mut c = ctx(stick.clone(), Dir::North);
    assert_eq!(use_on(&mut l, log, [0, 1, 0], &mut c), UseResult::Pass);
    stack::set_component(&mut stick, PART, ComponentValue::VarInt(axe));
    let mut c = ctx(stick, Dir::North);
    assert_eq!(use_on(&mut l, log, [0, 1, 0], &mut c), UseResult::Success);
    assert_eq!(name(l.block([0, 1, 0])), "minecraft:stripped_oak_log");
}

#[test]
fn shovel_makes_paths_and_flint_makes_fire() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:grass_block");
    let s = l.block([0, 1, 0]);
    let mut c = ctx(stack::stack_of("minecraft:iron_shovel", 1), Dir::Up);
    assert_eq!(use_on(&mut l, s, [0, 1, 0], &mut c), UseResult::Success);
    assert_eq!(name(l.block([0, 1, 0])), "minecraft:dirt_path");
    l.put([3, 1, 0], "minecraft:stone");
    let s = l.block([3, 1, 0]);
    let mut c = ctx(stack::stack_of("minecraft:flint_and_steel", 1), Dir::Up);
    assert_eq!(use_on(&mut l, s, [3, 1, 0], &mut c), UseResult::Success);
    assert!(name(l.block([3, 2, 0])).ends_with("fire"));
    assert_eq!(stack::damage(&c.item), 1);
}

#[test]
fn honeycomb_waxes_copper() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:copper_block");
    let s = l.block([0, 1, 0]);
    let mut c = ctx(stack::stack_of("minecraft:honeycomb", 3), Dir::Up);
    assert_eq!(use_on(&mut l, s, [0, 1, 0], &mut c), UseResult::Success);
    assert_eq!(name(l.block([0, 1, 0])), "minecraft:waxed_copper_block");
    assert_eq!(c.item.count, 2);
}

#[test]
fn brushing_suspicious_sand_dusts_then_drops_loot() {
    use magnetite_nbt::Tag;
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:suspicious_sand");
    let mut be = magnetite_world::BlockEntity::new("minecraft:brushable_block");
    be.data.insert(
        "LootTable".into(),
        Tag::String("minecraft:archaeology/desert_pyramid".into()),
    );
    l.entities.insert([0, 1, 0], be);
    let brush = stack::stack_of("minecraft:brush", 1);
    let mut last = super::brush::Stroke::default();
    for i in 0..10 {
        assert!(!last.done);
        last = super::brush::brush(&mut l, ([0, 1, 0], Dir::Up), &brush, 1, 100 + i * 10)
            .expect("a stroke");
    }
    assert!(last.done, "tenth stroke finishes");
    assert_eq!(name(l.block([0, 1, 0])), "minecraft:sand");
    let (at, _) = last.found.expect("loot");
    assert_eq!(at, [0.5, 2.625, 0.5], "it comes out of the brushed side");
}

#[test]
fn bone_meal_grows_corals_in_tagged_biomes() {
    assert!(super::grows_corals("minecraft:warm_ocean"));
    assert!(super::grows_corals("warm_ocean"));
    assert!(!super::grows_corals("minecraft:ocean"));
}

#[test]
fn waxing_and_scraping_keep_the_block_entity() {
    use magnetite_nbt::Tag;
    let at = [0, 1, 0];
    for (kind, block) in [
        ("minecraft:chest", "copper_chest"),
        ("minecraft:copper_golem_statue", "copper_golem_statue"),
    ] {
        let mut be = magnetite_world::BlockEntity::new(kind);
        let dirt = [stack::stack_of("minecraft:dirt", 7)];
        crate::redstone::container::write_items(&mut be, &dirt);
        be.data.insert("CustomName".into(), Tag::String("x".into()));
        let mut l = TestLevel::new();
        l.put(at, &format!("minecraft:exposed_{block}"));
        l.entities.insert(at, be.clone());
        for (tool, now) in [
            (
                "minecraft:honeycomb",
                format!("minecraft:waxed_exposed_{block}"),
            ),
            ("minecraft:iron_axe", format!("minecraft:exposed_{block}")),
            ("minecraft:iron_axe", format!("minecraft:{block}")),
        ] {
            let s = l.block(at);
            let mut c = ctx(stack::stack_of(tool, 1), Dir::Up);
            assert_eq!(use_on(&mut l, s, at, &mut c), UseResult::Success);
            assert_eq!(name(l.block(at)), now);
            assert_eq!(l.entities.get(&at), Some(&be), "{now}");
            assert!(l.items.is_empty(), "{now}");
        }
        // Any other block ends it.
        crate::set_block(&mut l, at, default_of("minecraft:chest"), crate::flags::ALL);
        assert_ne!(l.entities.get(&at), Some(&be));
    }
}

#[test]
fn items_cannot_set_the_fields_only_the_server_sets() {
    use super::blockentity::apply_entity_data;
    use magnetite_nbt::{Compound, Tag};
    for kind in ["minecraft:creaking_heart", "minecraft:chest"] {
        let mut data = Compound::new();
        data.insert("id".into(), kind.into());
        data.insert("own".into(), Tag::Int(1));
        for key in ["mm_creaking", "mm_due", "mm_made_up"] {
            data.insert(key.into(), Tag::Int(7));
        }
        let mut parts = Compound::new();
        parts.insert("minecraft:block_entity_data".into(), Tag::Compound(data));
        let mut saved = Compound::new();
        saved.insert("id".into(), "minecraft:creaking_heart".into());
        saved.insert("components".into(), Tag::Compound(parts));
        let item = magnetite_entity::item_from_nbt(&saved).unwrap();
        let mut be = magnetite_world::BlockEntity::new(kind);
        be.data.insert("mm_due".into(), Tag::Int(3));
        apply_entity_data(&mut be, &item, true);
        assert_eq!(be.data.get("mm_due"), Some(&Tag::Int(3)));
        assert_eq!(be.data.get("own"), Some(&Tag::Int(1)));
        assert_eq!(be.data.len(), 2, "{:?}", be.data);
    }
}
