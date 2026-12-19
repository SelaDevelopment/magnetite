// Mud from water bottles and block states under a debug stick.

use super::debug_stick::select;
use super::use_on;
use crate::behaviour::{Clicker, UseAction, UseContext, UseResult};
use crate::blocks::water_potion_stack;
use crate::level::{Dir, Level};
use crate::redstone::testlevel::TestLevel;
use crate::state::{default_of, prop, with};
use magnetite_entity::gameevent::GameEvent;
use magnetite_protocol::types::ItemStack;

const AT: [i32; 3] = [0, 1, 0];

fn using(item: ItemStack, face: Dir, debugs: bool) -> UseContext {
    UseContext {
        player: 1,
        hand: 0,
        item,
        creative: false,
        may_build: true,
        sneaking: false,
        face,
        hit: [0.5, 2.0, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 2.6, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Clicker {
            debugs,
            ..Default::default()
        },
    }
}

fn stick() -> ItemStack {
    super::stack::stack_of("minecraft:debug_stick", 1)
}

#[test]
fn water_bottles_turn_dirt_into_mud_from_any_side_but_below() {
    for (block, face, wet) in [
        ("dirt", Dir::Up, true),
        ("rooted_dirt", Dir::North, true),
        ("dirt", Dir::Down, false),
        ("stone", Dir::Up, false),
    ] {
        let mut l = TestLevel::new();
        l.put(AT, block, &[]);
        let mut ctx = using(water_potion_stack(), face, false);
        let state = default_of(&format!("minecraft:{block}"));
        let used = use_on(&mut l, state, AT, &mut ctx);
        assert_eq!(used == UseResult::Success, wet, "{block} {face:?}");
        assert_eq!(l.name(AT) == "minecraft:mud", wet, "{block} {face:?}");
        assert_eq!(ctx.item.count, i32::from(!wet));
        let heard = l.sounds.iter().map(|s| s.trim_start_matches("minecraft:"));
        let heard: Vec<&str> = heard.collect();
        let both = ["entity.generic.splash", "item.bottle.empty"];
        assert_eq!(heard, if wet { &both[..] } else { &[] });
        assert_eq!(
            l.vibes.iter().any(|v| v.event == GameEvent::FluidPlace),
            wet
        );
    }
    let mut l = TestLevel::new();
    let dirt = l.put(AT, "dirt", &[]);
    let dry = super::stack::stack_of("minecraft:potion", 1);
    let used = use_on(&mut l, dirt, AT, &mut using(dry, Dir::Up, false));
    assert_eq!(used, UseResult::Pass);
}

#[test]
fn a_debug_stick_goes_round_the_properties_and_their_values() {
    let mut l = TestLevel::new();
    let block = l.put(AT, "oak_stairs", &[]);
    let mut held = stick();
    let mut picked = Vec::new();
    for back in [false, false, false, false, false, true] {
        let (key, texts) = select(block, back, &mut held).expect("a note");
        assert_eq!(key, "item.minecraft.debug_stick.select");
        assert_eq!(Some(texts[1].as_str()), prop(block, &texts[0]));
        picked.push(texts[0].clone());
    }
    let order = [
        "facing",
        "half",
        "shape",
        "waterlogged",
        "facing",
        "waterlogged",
    ];
    assert_eq!(picked, order);

    let mut ctx = using(held, Dir::Up, true);
    assert_eq!(use_on(&mut l, block, AT, &mut ctx), UseResult::Success);
    let wet = with(block, "waterlogged", "true");
    assert_eq!(l.block(AT), wet);
    let texts = vec!["waterlogged".to_owned(), "true".to_owned()];
    let note = UseAction::Overlay("item.minecraft.debug_stick.update", texts);
    assert_eq!(ctx.actions, [note]);
    ctx.sneaking = true;
    assert_eq!(use_on(&mut l, wet, AT, &mut ctx), UseResult::Success);
    assert_eq!(l.block(AT), block);
}

#[test]
fn a_debug_stick_needs_a_game_master_and_a_block_with_properties() {
    let mut l = TestLevel::new();
    let stairs = l.put(AT, "oak_stairs", &[]);
    let mut ctx = using(stick(), Dir::Up, false);
    assert_eq!(use_on(&mut l, stairs, AT, &mut ctx), UseResult::Fail);
    assert!(ctx.actions.is_empty());
    let stone = l.put(AT, "stone", &[]);
    let mut ctx = using(stick(), Dir::Up, true);
    assert_eq!(use_on(&mut l, stone, AT, &mut ctx), UseResult::Fail);
    let texts = vec!["minecraft:stone".to_owned()];
    let empty = "item.minecraft.debug_stick.empty";
    assert_eq!(ctx.actions, [UseAction::Overlay(empty, texts)]);
}
