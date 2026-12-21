// Tests of dried ghast hydration and copper golem statue poses and revival.

use super::*;
use crate::state::{default_of, name};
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

#[test]
fn soaked_dried_ghast_hydrates_then_hatches_a_ghastling() {
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    l.put_state(pos, ghast(true, 0));
    for level in 1..=MAX_HYDRATION {
        hydrate_step(&mut l, pos);
        assert_eq!(int(l.block(pos), "hydration"), level);
        assert!(l.spawned.is_empty());
    }
    hydrate_step(&mut l, pos);
    assert_eq!(name(l.block(pos)), "minecraft:water", "the block stays");
    assert_eq!(l.spawned.len(), 1);
    let (kind, at, data) = &l.spawned[0];
    assert_eq!(kind, "minecraft:happy_ghast");
    assert_eq!(*at, [0.5, 1.0, 0.5]);
    assert_eq!(data.get("Age").and_then(Tag::as_i64), Some(-24_000));
    match data.get("Rotation") {
        Some(Tag::List(r)) => assert_eq!(r[0], Tag::Float(270.0)),
        other => panic!("rotation {other:?}"),
    }
}

#[test]
fn dry_dried_ghast_loses_hydration() {
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    l.put_state(pos, ghast(false, 2));
    hydrate_step(&mut l, pos);
    assert_eq!(int(l.block(pos), "hydration"), 1);
    hydrate_step(&mut l, pos);
    assert_eq!(int(l.block(pos), "hydration"), 0);
    // A dry block at zero does not schedule anything.
    l.random_tick(pos);
    assert!(l.block_ticks.is_empty());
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
fn statue_cycles_poses_and_tells_comparators() {
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    let s = default_of("minecraft:oxidized_copper_golem_statue");
    l.put_state(pos, s);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let s = l.block(pos);
        let b = crate::behaviour(s);
        seen.push(b.analog_output(&l, s, pos).unwrap());
        let r = b.use_without_item(&mut l, s, pos, &mut use_ctx(""));
        assert_eq!(r, UseResult::Success);
    }
    assert_eq!(seen, vec![1, 2, 3, 4, 1]);
    assert_eq!(next_pose("star"), "standing");
}

#[test]
fn axe_revives_an_unaffected_statue_only() {
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    let old = with(
        default_of("minecraft:oxidized_copper_golem_statue"),
        "facing",
        "west",
    );
    l.put_state(pos, old);
    let r = crate::behaviour(old).use_item_on(&mut l, old, pos, &mut use_ctx("iron_axe"));
    assert_eq!(
        r,
        UseResult::Pass,
        "oxidized statues are scraped by the axe"
    );
    let honey = crate::behaviour(old).use_item_on(&mut l, old, pos, &mut use_ctx("honeycomb"));
    assert_eq!(honey, UseResult::Pass, "honeycomb waxes the statue");
    let fresh = with(
        default_of("minecraft:copper_golem_statue"),
        "facing",
        "west",
    );
    l.put_state(pos, fresh);
    let mut ctx = use_ctx("iron_axe");
    let r = crate::behaviour(fresh).use_item_on(&mut l, fresh, pos, &mut ctx);
    assert_eq!(r, UseResult::Success);
    assert!(state::is_air(l.block(pos)));
    let (kind, _, data) = &l.spawned[0];
    assert_eq!(kind, "minecraft:copper_golem");
    match data.get("Rotation") {
        Some(Tag::List(r)) => assert_eq!(r[0], Tag::Float(90.0)),
        other => panic!("rotation {other:?}"),
    }
    // A waxed statue changes pose even with honeycomb.
    let waxed = default_of("minecraft:waxed_copper_golem_statue");
    l.put_state(pos, waxed);
    let r = crate::behaviour(waxed).use_item_on(&mut l, waxed, pos, &mut use_ctx("honeycomb"));
    assert_eq!(r, UseResult::Success);
    assert_eq!(
        state::prop(l.block(pos), "copper_golem_pose"),
        Some("sitting")
    );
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
