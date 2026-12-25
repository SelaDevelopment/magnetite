// Tests of dried ghast hydration and copper golem statue poses and revival.

use super::*;
use crate::state::default_of;
use crate::ticking::testlevel::TestLevel;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::ItemStack;

fn ghast(waterlogged: bool, hydration: i32) -> u32 {
    let s = with(default_of("minecraft:dried_ghast"), "facing", "east");
    let s = state::with_flag(s, "waterlogged", waterlogged);
    with_int(s, "hydration", hydration)
}

// Random ticks the block until its hydration tick runs once.
fn hydrate_step(l: &mut TestLevel, pos: Pos) {
    l.random_tick(pos);
    l.run(HYDRATION_TICK_DELAY);
}

fn use_ctx(item: &str) -> UseContext {
    let item = if item.is_empty() {
        ItemStack::empty()
    } else {
        ItemStack::new(magnetite_data::registries::ITEM.id(item).unwrap() as i32, 1)
    };
    UseContext {
        may_build: true,
        player: 1,
        hand: 0,
        item,
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5; 3],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 1.6, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

#[test]
fn plugins_keep_a_dried_ghast_dry_and_a_statue_still() {
    fake::listen();
    fake::clear_answers();
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    l.put_state(pos, ghast(true, 0));
    fake::answer(ids::BLOCK_GROW, vec![CANCELLED]);
    hydrate_step(&mut l, pos);
    assert_eq!(int(l.block(pos), "hydration"), 0);
    let statue = default_of("minecraft:copper_golem_statue");
    l.put_state(pos, statue);
    let click = |l: &mut TestLevel, item: &str| {
        crate::behaviour(statue).use_item_on(l, statue, pos, &mut use_ctx(item))
    };
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    assert_eq!(click(&mut l, "iron_axe"), UseResult::Pass);
    assert_eq!(l.block(pos), statue);
    assert!(l.spawned.is_empty());
    let hand = &mut use_ctx("");
    let turned = crate::behaviour(statue).use_without_item(&mut l, statue, pos, hand);
    assert_eq!((turned, l.block(pos)), (UseResult::Pass, statue));
    fake::clear_answers();
    click(&mut l, "iron_axe");
    assert_eq!(l.spawned.len(), 1);
}
