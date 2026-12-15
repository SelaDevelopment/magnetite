// Fire, lava, flint and steel and neighbour update events through the fake plugin hooks.

use crate::behaviour::{UseContext, UseResult};
use crate::level::{Dir, Level, Pos, flags};
use crate::plugin::{cause, kinds};
use crate::state::{default_of, flag, is, name};
use crate::ticking::testlevel::TestLevel;
use magnetite_entity::plugin_hooks::{CANCELLED, fake};

fn fires(lvl: &TestLevel) -> Vec<Pos> {
    lvl.blocks
        .iter()
        .filter(|(_, s)| is(**s, "minecraft:fire"))
        .map(|(p, _)| *p)
        .collect()
}

fn light(lvl: &mut TestLevel, pos: Pos) {
    let f = crate::ticking::fire_state(lvl, pos);
    crate::update::set_block(lvl, pos, f, 3);
}

// Ignite payloads of one cause, each the block, the source flag and source block.
fn ignites(fired: &[(u16, Vec<u8>)], want: i32) -> Vec<(Pos, Option<Pos>)> {
    let mut out = Vec::new();
    for (k, p) in fired {
        if *k != kinds::BLOCK_IGNITE {
            continue;
        }
        let mut r = fake::read(p);
        let at = [r.int().unwrap(), r.int().unwrap(), r.int().unwrap()];
        if r.int() != Some(want) {
            continue;
        }
        let from =
            (r.int() == Some(1)).then(|| [r.int().unwrap(), r.int().unwrap(), r.int().unwrap()]);
        out.push((at, from));
    }
    out
}

// An endless fire on netherrack with hay two blocks away on every side.
fn ring() -> TestLevel {
    let mut lvl = TestLevel::new();
    lvl.put([0, 1, 0], "minecraft:netherrack");
    for i in -1..=1 {
        for p in [[2, 2, i], [-2, 2, i], [i, 2, 2], [i, 2, -2]] {
            lvl.put(p, "minecraft:hay_block");
        }
    }
    light(&mut lvl, [0, 2, 0]);
    lvl
}

#[test]
fn cancelled_ignites_stop_fire_spread() {
    fake::listen();
    fake::answer(kinds::BLOCK_IGNITE, vec![CANCELLED]);
    let mut lvl = ring();
    lvl.run(3000);
    assert!(
        fires(&lvl).iter().all(|p| *p == [0, 2, 0]),
        "{:?}",
        fires(&lvl)
    );
    let spread = ignites(&fake::fired(), cause::SPREAD);
    assert!(!spread.is_empty());
    assert!(spread.iter().all(|(_, from)| *from == Some([0, 2, 0])));
    fake::clear_answers();
}

#[test]
fn allowed_spread_asks_the_spread_event_from_the_fire() {
    fake::listen();
    let mut lvl = ring();
    lvl.run(3000);
    let fired = fake::fired();
    let spreads: Vec<_> = fired
        .iter()
        .filter(|(k, _)| *k == kinds::BLOCK_SPREAD)
        .map(|(_, p)| {
            let mut r = fake::read(p);
            let at = [r.int().unwrap(), r.int().unwrap(), r.int().unwrap()];
            let state = r.int().unwrap() as u32;
            let from = [r.int().unwrap(), r.int().unwrap(), r.int().unwrap()];
            (at, state, from)
        })
        .collect();
    assert!(!spreads.is_empty());
    assert!(
        spreads
            .iter()
            .all(|(at, s, from)| is(*s, "minecraft:fire") && at != from)
    );
}

#[test]
fn a_cancelled_fade_keeps_a_dying_fire() {
    fake::listen();
    fake::answer(kinds::BLOCK_FADE, vec![CANCELLED]);
    let mut lvl = TestLevel::new();
    light(&mut lvl, [0, 1, 0]);
    lvl.run(3000);
    assert!(is(lvl.block([0, 1, 0]), "minecraft:fire"));
    let fades = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == kinds::BLOCK_FADE)
        .count();
    assert!(fades > 0);
    fake::clear_answers();
    lvl.run(3000);
    assert!(crate::state::is_air(lvl.block([0, 1, 0])));
}

#[test]
fn lava_asks_with_the_lava_cause() {
    fake::listen();
    fake::answer(kinds::BLOCK_IGNITE, vec![CANCELLED]);
    let mut lvl = TestLevel::new();
    lvl.put([0, 1, 0], "minecraft:lava");
    lvl.put([1, 1, 0], "minecraft:oak_planks");
    for _ in 0..600 {
        lvl.random_tick([0, 1, 0]);
    }
    assert!(fires(&lvl).is_empty());
    let lava = ignites(&fake::fired(), cause::LAVA);
    assert!(!lava.is_empty());
    assert!(lava.iter().all(|(_, from)| *from == Some([0, 1, 0])));
    fake::clear_answers();
}

fn ctx(item: &str) -> UseContext {
    UseContext {
        player: 9,
        hand: 0,
        item: crate::items::stack::stack_of(item, 1),
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5, 1.0, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 2.6, 0.5],
        actions: Vec::new(),
    }
}

#[test]
fn flint_and_steel_ignites_unless_cancelled() {
    fake::listen();
    fake::answer(kinds::BLOCK_IGNITE, vec![CANCELLED]);
    let mut lvl = TestLevel::new();
    let ground = lvl.block([0, 0, 0]);
    let mut c = ctx("minecraft:flint_and_steel");
    assert_eq!(
        crate::items::use_on(&mut lvl, ground, [0, 0, 0], &mut c),
        UseResult::Pass
    );
    assert!(crate::state::is_air(lvl.block([0, 1, 0])));
    assert_eq!(
        crate::items::stack::damage(&c.item),
        1,
        "a cancel still wears it"
    );
    let fired = fake::fired();
    let flint = fired
        .iter()
        .rfind(|(k, _)| *k == kinds::BLOCK_IGNITE)
        .unwrap();
    let mut r = fake::read(&flint.1);
    assert_eq!((r.int(), r.int(), r.int()), (Some(0), Some(1), Some(0)));
    assert_eq!(r.int(), Some(cause::FLINT_AND_STEEL));
    assert_eq!(r.int(), Some(0));
    assert_eq!(r.int(), Some(9));
    assert_eq!(r.str().as_deref(), Some("minecraft:player"));
    fake::clear_answers();
    let mut c = ctx("minecraft:fire_charge");
    assert_eq!(
        crate::items::use_on(&mut lvl, ground, [0, 0, 0], &mut c),
        UseResult::Success
    );
    assert!(name(lvl.block([0, 1, 0])).ends_with("fire"));
    let fired = fake::fired();
    let charge = fired
        .iter()
        .rfind(|(k, _)| *k == kinds::BLOCK_IGNITE)
        .unwrap();
    let mut r = fake::read(&charge.1);
    r.int();
    r.int();
    r.int();
    assert_eq!(r.int(), Some(cause::FIREBALL));
}

#[test]
fn a_cancelled_physics_event_skips_the_neighbour_update() {
    fake::listen();
    let mut lvl = TestLevel::new();
    lvl.put([0, 1, 0], "minecraft:redstone_lamp");
    fake::answer(kinds::BLOCK_PHYSICS, vec![CANCELLED]);
    let power = default_of("minecraft:redstone_block");
    crate::update::set_block(&mut lvl, [1, 1, 0], power, flags::ALL);
    assert!(!flag(lvl.block([0, 1, 0]), "lit"));
    let fired = fake::fired();
    let lamp = fired.iter().any(|(k, p)| {
        let mut r = fake::read(p);
        *k == kinds::BLOCK_PHYSICS
            && [r.int(), r.int(), r.int()] == [Some(0), Some(1), Some(0)]
            && r.int() == Some(default_of("minecraft:redstone_lamp") as i32)
            && [r.int(), r.int(), r.int()] == [Some(1), Some(1), Some(0)]
    });
    assert!(lamp, "the lamp update names the block that changed");
    fake::clear_answers();
    crate::update::set_block(&mut lvl, [1, 1, 0], 0, flags::ALL);
    crate::update::set_block(&mut lvl, [1, 1, 0], power, flags::ALL);
    assert!(flag(lvl.block([0, 1, 0]), "lit"));
}

#[test]
fn physics_records_queue_when_no_listener_waits() {
    fake::listen();
    fake::set_needs_result(false);
    let mut lvl = TestLevel::new();
    lvl.put([0, 1, 0], "minecraft:redstone_lamp");
    let power = default_of("minecraft:redstone_block");
    crate::update::set_block(&mut lvl, [1, 1, 0], power, flags::ALL);
    assert!(flag(lvl.block([0, 1, 0]), "lit"));
    assert!(
        fake::fired()
            .iter()
            .all(|(k, _)| *k != kinds::BLOCK_PHYSICS)
    );
    assert!(
        fake::queued()
            .iter()
            .any(|(k, _)| *k == kinds::BLOCK_PHYSICS)
    );
    fake::set_needs_result(true);
}

#[test]
fn nothing_is_built_without_a_listener() {
    let mut lvl = TestLevel::new();
    lvl.fill([-2, 1, -2], [2, 1, 2], "minecraft:oak_planks");
    light(&mut lvl, [0, 2, 0]);
    lvl.run(300);
    assert!(fake::fired().is_empty());
    assert!(fake::queued().is_empty());
}
