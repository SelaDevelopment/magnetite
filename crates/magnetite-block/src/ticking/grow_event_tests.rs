// Grow, spread, fertilize and structure grow events of growing blocks.

use crate::level::{Level, Pos};
use crate::plugin::{Grower, kinds};
use crate::state::{self, default_of, int, is_air, with_int};
use crate::ticking::testlevel::TestLevel;
use crate::ticking::{Fertilized, bonemeal, fertilize};
use magnetite_entity::plugin_hooks::{CANCELLED, fake};

fn wheat_field(l: &mut TestLevel) -> Pos {
    let farmland = with_int(default_of("minecraft:farmland"), "moisture", 7);
    l.put_state([0, 0, 0], farmland);
    l.put([0, 1, 0], "minecraft:wheat");
    [0, 1, 0]
}

// Listens on this thread with no answers and nothing recorded yet.
fn start() {
    fake::listen();
    fake::clear_answers();
    fake::fired();
}

// Payloads of one kind fired on this thread.
fn fired(kind: u16) -> Vec<Vec<u8>> {
    fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == kind)
        .map(|(_, p)| p)
        .collect()
}

#[test]
fn crop_growth_waits_for_the_grow_event() {
    start();
    let mut l = TestLevel::new();
    let pos = wheat_field(&mut l);
    fake::answer(kinds::BLOCK_GROW, vec![CANCELLED]);
    for _ in 0..400 {
        l.random_tick(pos);
    }
    assert_eq!(
        int(l.block(pos), "age"),
        0,
        "a cancelled grow keeps the crop"
    );
    let seen = fired(kinds::BLOCK_GROW);
    assert!(!seen.is_empty());
    let mut r = fake::read(&seen[0]);
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    let next = r.int().unwrap() as u32;
    assert!(state::is(next, "minecraft:wheat") && int(next, "age") == 1);

    // A listener that sets another state has it applied.
    let five = with_int(default_of("minecraft:wheat"), "age", 5);
    fake::answer_with(kinds::BLOCK_GROW, 0, |p| {
        p.int(five as i32);
    });
    for _ in 0..400 {
        if int(l.block(pos), "age") != 0 {
            break;
        }
        l.random_tick(pos);
    }
    assert_eq!(l.block(pos), five);
    fake::clear_answers();
}

#[test]
fn sugar_cane_keeps_its_age_when_the_grow_is_cancelled() {
    start();
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:sand");
    l.put([1, 0, 0], "minecraft:water");
    let old = with_int(default_of("minecraft:sugar_cane"), "age", 15);
    l.put_state([0, 1, 0], old);
    fake::answer(kinds::BLOCK_GROW, vec![CANCELLED]);
    l.random_tick([0, 1, 0]);
    assert!(is_air(l.block([0, 2, 0])));
    assert_eq!(l.block([0, 1, 0]), old);
    let seen = fired(kinds::BLOCK_GROW);
    let mut r = fake::read(&seen[0]);
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(2), Some(0)]);
    fake::clear_answers();
    l.random_tick([0, 1, 0]);
    assert!(state::is(l.block([0, 2, 0]), "minecraft:sugar_cane"));
    assert_eq!(int(l.block([0, 1, 0]), "age"), 0);
}

#[test]
fn mushroom_spread_names_its_source_and_may_be_cancelled() {
    start();
    let mut l = TestLevel::new();
    l.light = 0;
    let at = [0, 1, 0];
    l.put(at, "minecraft:brown_mushroom");
    fake::answer(kinds::BLOCK_SPREAD, vec![CANCELLED]);
    for _ in 0..2000 {
        l.random_tick(at);
    }
    let seen = fired(kinds::BLOCK_SPREAD);
    assert!(!seen.is_empty(), "the mushroom tried to spread");
    let mut r = fake::read(&seen[0]);
    let _target = [r.int(), r.int(), r.int()];
    assert_eq!(r.int().map(|s| s as u32), Some(l.block(at)));
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    let mushrooms = (-5..=5)
        .flat_map(|x| (0..=2).flat_map(move |y| (-5..=5).map(move |z| [x, y, z])))
        .filter(|p| state::is(l.block(*p), "minecraft:brown_mushroom"))
        .count();
    assert_eq!(mushrooms, 1, "a cancelled spread places nothing");
    fake::clear_answers();
}

#[test]
fn cancelled_fertilize_changes_nothing() {
    start();
    let mut l = TestLevel::new();
    let pos = wheat_field(&mut l);
    let before = l.block(pos);
    fake::answer(kinds::BLOCK_FERTILIZE, vec![CANCELLED]);
    let got = fertilize(&mut l, pos, 7, |l| bonemeal(l, pos));
    assert_eq!(got, Fertilized::Cancelled);
    assert_eq!(l.block(pos), before);
    let all = fake::fired();
    // The crop grows inside the bone meal.
    assert_eq!(all[0].0, kinds::BLOCK_GROW);
    let (kind, payload) = all.last().unwrap();
    assert_eq!(*kind, kinds::BLOCK_FERTILIZE);
    let mut r = fake::read(payload);
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    assert_eq!(r.int(), Some(7), "the player");
    assert_eq!(r.int(), Some(1), "one changed block");
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    assert!(int(r.int().unwrap() as u32, "age") >= 2);
    fake::clear_answers();
}

#[test]
fn fertilize_applies_only_the_blocks_listeners_keep() {
    start();
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:grass_block");
    l.put([0, 1, 0], "minecraft:short_grass");
    let poppy = default_of("minecraft:poppy");
    // The listener keeps the lower half only.
    fake::answer_with(kinds::BLOCK_FERTILIZE, 0, |p| {
        p.int(1).pos([0, 1, 0]).int(poppy as i32);
    });
    let got = fertilize(&mut l, [0, 1, 0], -1, |l| bonemeal(l, [0, 1, 0]));
    assert_eq!(got, Fertilized::Grew);
    let seen = fired(kinds::BLOCK_FERTILIZE);
    let mut r = fake::read(&seen[0]);
    r.int();
    r.int();
    r.int();
    assert_eq!(r.int(), Some(-1), "a dispenser has no player");
    assert_eq!(r.int(), Some(2), "both halves of the tall grass");
    assert_eq!(l.block([0, 1, 0]), poppy);
    assert!(is_air(l.block([0, 2, 0])));
    fake::clear_answers();
}

#[test]
fn bone_meal_without_listeners_grows_as_before() {
    // A new thread never listens.
    std::thread::spawn(unheard).join().unwrap();
}

fn unheard() {
    let mut l = TestLevel::new();
    let pos = wheat_field(&mut l);
    assert_eq!(
        fertilize(&mut l, pos, 3, |l| bonemeal(l, pos)),
        Fertilized::Grew
    );
    assert!(int(l.block(pos), "age") >= 2);
    let mut m = TestLevel::new();
    m.put([0, 0, 0], "minecraft:sand");
    m.put([1, 0, 0], "minecraft:water");
    m.put_state(
        [0, 1, 0],
        with_int(default_of("minecraft:sugar_cane"), "age", 15),
    );
    m.random_tick([0, 1, 0]);
    assert!(state::is(m.block([0, 2, 0]), "minecraft:sugar_cane"));
    assert!(fake::fired().is_empty());
}

#[test]
fn grown_trees_ask_the_structure_then_the_fertilize_event() {
    start();
    let log = default_of("minecraft:oak_log");
    let changes = vec![([0, 1, 0], log), ([0, 2, 0], log)];
    let by = Grower {
        bonemeal: true,
        player: 4,
    };
    fake::answer_with(kinds::WORLD_CHANGE, 0, |p| {
        p.int(1).pos([0, 2, 0]).int(log as i32);
    });
    let kept = crate::plugin::grown("minecraft:oak", [0, 1, 0], by, changes.clone());
    assert_eq!(kept, Some(vec![([0, 2, 0], log)]));
    let all = fake::fired();
    assert_eq!(all.len(), 2);
    let mut r = fake::read(&all[0].1);
    assert_eq!(all[0].0, kinds::WORLD_CHANGE);
    assert_eq!(r.int(), Some(0), "the structure grow sub kind");
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    assert_eq!(r.str().as_deref(), Some("TREE"));
    assert_eq!((r.int(), r.int(), r.int()), (Some(1), Some(4), Some(2)));
    let mut f = fake::read(&all[1].1);
    assert_eq!(all[1].0, kinds::BLOCK_FERTILIZE);
    f.int();
    f.int();
    f.int();
    assert_eq!((f.int(), f.int()), (Some(4), Some(1)), "the trimmed list");

    // A cancelled structure stops the tree.
    fake::answer(kinds::WORLD_CHANGE, vec![CANCELLED]);
    assert_eq!(
        crate::plugin::grown("minecraft:oak", [0, 1, 0], Grower::NATURAL, changes),
        None
    );
    assert_eq!(fake::fired().len(), 1);
    assert_eq!(
        crate::plugin::tree_type("minecraft:pale_oak_bonemeal"),
        Some("PALE_OAK")
    );
    assert_eq!(crate::plugin::tree_type("minecraft:flower_plain"), None);
    fake::clear_answers();
}

#[test]
fn features_carry_their_grower() {
    let by = Grower {
        bonemeal: true,
        player: 9,
    };
    assert_eq!(crate::plugin::grower(), Grower::NATURAL);
    let inner = crate::plugin::with_grower(by, crate::plugin::grower);
    assert_eq!(inner, by);
    assert_eq!(crate::plugin::grower(), Grower::NATURAL);
}

// The state a block event names after the position.
fn named(payload: &[u8]) -> u32 {
    let mut r = fake::read(payload);
    (0..3).for_each(|_| assert!(r.int().is_some()));
    r.int().expect("a state") as u32
}

#[test]
fn fading_blocks_stay_when_plugins_say_no() {
    start();
    let dry = with_int(default_of("minecraft:farmland"), "moisture", 0);
    let dark = default_of("minecraft:redstone_ore");
    let lit = state::with_flag(dark, "lit", true);
    for (old, new) in [(dry, default_of("minecraft:dirt")), (lit, dark)] {
        let mut l = TestLevel::new();
        let pos = [0, 1, 0];
        l.put_state(pos, old);
        fake::fired();
        fake::answer(kinds::BLOCK_FADE, vec![CANCELLED]);
        l.random_tick(pos);
        assert_eq!(l.block(pos), old);
        assert_eq!(named(&fired(kinds::BLOCK_FADE)[0]), new);
        fake::clear_answers();
        l.random_tick(pos);
        assert_eq!(l.block(pos), new);
    }
}

#[test]
fn copper_weathers_when_plugins_let_it() {
    start();
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    l.put(pos, "minecraft:copper_block");
    fake::answer(kinds::BLOCK_FORM, vec![CANCELLED]);
    (0..5000).for_each(|_| l.random_tick(pos));
    assert!(state::is(l.block(pos), "minecraft:copper_block"));
    let exposed = default_of("minecraft:exposed_copper");
    assert_eq!(named(&fired(kinds::BLOCK_FORM)[0]), exposed);
    fake::clear_answers();
    (0..5000).for_each(|_| l.random_tick(pos));
    assert!(!state::is(l.block(pos), "minecraft:copper_block"));
}

#[test]
fn amethyst_buds_spread_first_and_grow_later() {
    start();
    let mut l = TestLevel::new();
    let pos = [0, 1, 0];
    l.put(pos, "minecraft:budding_amethyst");
    fake::answer(kinds::BLOCK_SPREAD, vec![CANCELLED]);
    (0..500).for_each(|_| l.random_tick(pos));
    assert_eq!(l.blocks.len(), 1);
    let all = fake::fired();
    assert!(all.iter().any(|f| f.0 == kinds::BLOCK_SPREAD));
    assert!(all.iter().all(|f| f.0 != kinds::BLOCK_GROW));
    fake::clear_answers();
    fake::answer(kinds::BLOCK_GROW, vec![CANCELLED]);
    (0..2000).for_each(|_| l.random_tick(pos));
    let small = |s: &u32| state::is(*s, "minecraft:small_amethyst_bud");
    assert!(l.blocks.values().filter(|s| small(s)).count() > 3);
    fake::clear_answers();
    (0..2000).for_each(|_| l.random_tick(pos));
    assert!(!l.blocks.values().any(small));
}
