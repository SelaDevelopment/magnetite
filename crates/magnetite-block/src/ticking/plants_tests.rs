// Unit tests of the plant behaviours.

use super::*;
use crate::state::{default_of, int, with_int};
use crate::ticking::testlevel::TestLevel;

fn moist_farmland(l: &mut TestLevel, pos: Pos) {
    let f = with_int(default_of("minecraft:farmland"), "moisture", 7);
    l.put_state(pos, f);
}

fn tick_n(l: &mut TestLevel, pos: Pos, n: i32) {
    for _ in 0..n {
        l.random_tick(pos);
    }
}

#[test]
fn wheat_grows_to_max_age() {
    let mut l = TestLevel::new();
    moist_farmland(&mut l, [0, 0, 0]);
    l.put([0, 1, 0], "minecraft:wheat");
    tick_n(&mut l, [0, 1, 0], 400);
    let s = l.block([0, 1, 0]);
    assert_eq!(int(s, "age"), 7);
    assert!(!behaviour(s).is_randomly_ticking(s));
}

#[test]
fn crop_needs_farmland_and_light() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:wheat");
    let s = l.block([0, 1, 0]);
    assert!(!behaviour(s).can_survive(&l, s, [0, 1, 0]));
    moist_farmland(&mut l, [0, 0, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    l.light = 3;
    assert!(!behaviour(s).can_survive(&l, s, [0, 1, 0]));
}

#[test]
fn bonemeal_wheat() {
    let mut l = TestLevel::new();
    moist_farmland(&mut l, [0, 0, 0]);
    l.put([0, 1, 0], "minecraft:wheat");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert!(int(l.block([0, 1, 0]), "age") >= 2);
    l.put_state([0, 1, 0], with_int(s, "age", 7));
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(false));
    let ground = l.block([0, 0, 0]);
    assert_eq!(bonemeal(&mut l, [0, 0, 0], ground), None);
}

#[test]
fn sugar_cane_grows_next_to_water() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:sand");
    l.put([1, 0, 0], "minecraft:water");
    l.put([0, 1, 0], "minecraft:sugar_cane");
    let s = l.block([0, 1, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    tick_n(&mut l, [0, 1, 0], 40);
    assert!(state::is(l.block([0, 2, 0]), "sugar_cane"));
    tick_n(&mut l, [0, 2, 0], 40);
    assert!(state::is(l.block([0, 3, 0]), "sugar_cane"));
    tick_n(&mut l, [0, 3, 0], 40);
    assert!(is_air(l.block([0, 4, 0])));
}

#[test]
fn sugar_cane_without_water_breaks() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:sand");
    l.put([0, 1, 0], "minecraft:sugar_cane");
    let s = l.block([0, 1, 0]);
    assert!(!behaviour(s).can_survive(&l, s, [0, 1, 0]));
    let below = l.block([0, 0, 0]);
    let n = behaviour(s).update_shape(&mut l, s, [0, 1, 0], Dir::Down, [0, 0, 0], below);
    assert_eq!(n, s);
    l.run(2);
    assert!(is_air(l.block([0, 1, 0])));
}

#[test]
fn cactus_grows_and_breaks_next_to_solid() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:sand");
    l.put([0, 1, 0], "minecraft:cactus");
    tick_n(&mut l, [0, 1, 0], 40);
    assert!(state::is(l.block([0, 2, 0]), "cactus"));
    let s = l.block([0, 1, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    l.put([1, 1, 0], "minecraft:stone");
    assert!(!behaviour(s).can_survive(&l, s, [0, 1, 0]));
}

#[test]
fn sapling_requests_feature() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:dirt");
    l.put([0, 1, 0], "minecraft:oak_sapling");
    tick_n(&mut l, [0, 1, 0], 200);
    assert_eq!(int(l.block([0, 1, 0]), "stage"), 1);
    tick_n(&mut l, [0, 1, 0], 200);
    assert!(
        l.features
            .iter()
            .any(|f| f.0 == "minecraft:oak" || f.0 == "minecraft:fancy_oak")
    );
}

#[test]
fn dark_oak_needs_two_by_two() {
    let mut l = TestLevel::new();
    for x in 0..2 {
        for z in 0..2 {
            l.put([x, 0, z], "minecraft:dirt");
            let s = with_int(default_of("minecraft:dark_oak_sapling"), "stage", 1);
            l.put_state([x, 1, z], s);
        }
    }
    let s = l.block([1, 1, 1]);
    for _ in 0..40 {
        bonemeal(&mut l, [1, 1, 1], s);
    }
    assert!(!l.features.is_empty());
    assert!(
        l.features
            .iter()
            .all(|f| f.0 == "minecraft:dark_oak" && f.1 == [0, 1, 0])
    );
}

fn water_column(l: &mut TestLevel) {
    for y in 1..8 {
        l.put([0, y, 0], "minecraft:water");
    }
}

#[test]
fn kelp_grows_up_in_water() {
    let mut l = TestLevel::new();
    water_column(&mut l);
    l.put([0, 1, 0], "minecraft:kelp");
    tick_n(&mut l, [0, 1, 0], 100);
    assert!(state::is(l.block([0, 1, 0]), "kelp_plant"));
    let above = l.block([0, 2, 0]);
    assert!(state::is(above, "kelp") || state::is(above, "kelp_plant"));
}

#[test]
fn kelp_bonemeal_grows_head() {
    let mut l = TestLevel::new();
    water_column(&mut l);
    l.put([0, 1, 0], "minecraft:kelp");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert!(state::is(l.block([0, 2, 0]), "kelp"));
}

#[test]
fn vines_survive_and_break() {
    let mut l = TestLevel::new();
    l.put([1, 1, 0], "minecraft:stone");
    let v = with_flag(default_of("minecraft:vine"), "east", true);
    l.put_state([0, 1, 0], v);
    assert!(behaviour(v).can_survive(&l, v, [0, 1, 0]));
    l.put([1, 1, 0], "minecraft:air");
    assert!(!behaviour(v).can_survive(&l, v, [0, 1, 0]));
    let n = behaviour(v).update_shape(&mut l, v, [0, 1, 0], Dir::East, [1, 1, 0], 0);
    assert_eq!(n, 0);
}

#[test]
fn vine_spreads_down_only_with_the_rule() {
    let mut l = TestLevel::new();
    l.ground = -5;
    for y in -3..5 {
        l.put([1, y, 0], "minecraft:stone");
    }
    let v = with_flag(default_of("minecraft:vine"), "east", true);
    l.put_state([0, 3, 0], v);
    l.rules.insert("spread_vines".into(), 0);
    tick_n(&mut l, [0, 3, 0], 400);
    assert!(is_air(l.block([0, 2, 0])));
    l.rules.insert("spread_vines".into(), 1);
    tick_n(&mut l, [0, 3, 0], 400);
    assert!(state::is(l.block([0, 2, 0]), "vine"));
}

#[test]
fn coral_dies_without_water() {
    let mut l = TestLevel::new();
    let c = with_flag(default_of("minecraft:tube_coral"), "waterlogged", false);
    crate::update::set_block(&mut l, [0, 1, 0], c, 3);
    l.run(120);
    assert!(state::is(l.block([0, 1, 0]), "dead_tube_coral"));
}

#[test]
fn pumpkin_stem_grows_fruit() {
    let mut l = TestLevel::new();
    moist_farmland(&mut l, [0, 0, 0]);
    for (x, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        l.put([x, 0, z], "minecraft:dirt");
    }
    let s = with_int(default_of("minecraft:pumpkin_stem"), "age", 7);
    l.put_state([0, 1, 0], s);
    tick_n(&mut l, [0, 1, 0], 600);
    assert!(state::is(l.block([0, 1, 0]), "attached_pumpkin_stem"));
    let n = Dir::PLANE
        .iter()
        .filter(|&&d| state::is(l.block(offset([0, 1, 0], d)), "pumpkin"))
        .count();
    assert_eq!(n, 1);
}

#[test]
fn mushroom_survives_in_light_but_spreads_only_in_the_dark() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:brown_mushroom");
    let s = l.block([0, 1, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    assert!(!behaviour(s).can_survive(&l, s, [0, 3, 0]));
    let count = |l: &TestLevel| {
        (-5..=5)
            .flat_map(|x| (-5..=5).flat_map(move |z| (0..=2).map(move |y| [x, y, z])))
            .filter(|p| state::is(l.block(*p), "minecraft:brown_mushroom"))
            .count()
    };
    tick_n(&mut l, [0, 1, 0], 2000);
    assert_eq!(count(&l), 1, "bright light stops spreading");
    l.light = 5;
    tick_n(&mut l, [0, 1, 0], 2000);
    assert!(count(&l) > 1, "the dark lets it spread");
}

#[test]
fn bamboo_sapling_grows() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:dirt");
    l.put([0, 1, 0], "minecraft:bamboo_sapling");
    tick_n(&mut l, [0, 1, 0], 100);
    assert!(state::is(l.block([0, 2, 0]), "bamboo"));
    tick_n(&mut l, [0, 2, 0], 300);
    assert!(state::is(l.block([0, 3, 0]), "bamboo"));
}

#[test]
fn grass_bonemeal_makes_tall_grass() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:dirt");
    l.put([0, 1, 0], "minecraft:short_grass");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    let lo = l.block([0, 1, 0]);
    let hi = l.block([0, 2, 0]);
    assert!(state::is(lo, "tall_grass") && prop(lo, "half") == Some("lower"));
    assert!(state::is(hi, "tall_grass") && prop(hi, "half") == Some("upper"));
    l.put([0, 0, 0], "minecraft:air");
    let n = behaviour(hi).update_shape(&mut l, hi, [0, 2, 0], Dir::Down, [0, 1, 0], lo);
    assert_eq!(n, hi);
    let n = behaviour(lo).update_shape(&mut l, lo, [0, 1, 0], Dir::Down, [0, 0, 0], 0);
    assert_eq!(n, 0);
}

#[test]
fn nether_wart_and_pitcher_grow() {
    let mut l = TestLevel::new();
    l.put([0, 0, 0], "minecraft:soul_sand");
    l.put([0, 1, 0], "minecraft:nether_wart");
    tick_n(&mut l, [0, 1, 0], 200);
    assert_eq!(int(l.block([0, 1, 0]), "age"), 3);
    moist_farmland(&mut l, [5, 0, 0]);
    l.put([5, 1, 0], "minecraft:pitcher_crop");
    tick_n(&mut l, [5, 1, 0], 3000);
    let top = l.block([5, 2, 0]);
    assert!(state::is(top, "pitcher_crop") && prop(top, "half") == Some("upper"));
}

#[test]
fn seagrass_and_bonemeal() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:seagrass");
    l.put([0, 2, 0], "minecraft:water");
    let s = l.block([0, 1, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    let before = l.fluid_ticks.len();
    let above = l.block([0, 2, 0]);
    let n = behaviour(s).update_shape(&mut l, s, [0, 1, 0], Dir::Up, [0, 2, 0], above);
    assert_eq!(n, s);
    assert!(l.fluid_ticks.len() > before);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert!(state::is(l.block([0, 2, 0]), "tall_seagrass"));
}

#[test]
fn random_ticking_matches_data() {
    let mut bad = Vec::new();
    for b in magnetite_data::blocks::BLOCKS {
        let n = b.name.strip_prefix("minecraft:").unwrap_or(b.name);
        let Some(beh) = lookup(n) else { continue };
        for s in b.first_state..b.first_state + b.state_count {
            if beh.is_randomly_ticking(s) != magnetite_data::block_data::is_randomly_ticking(s) {
                bad.push(b.name);
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

// One random tick of a block.
fn grow(l: &mut TestLevel, at: Pos) {
    let state = l.block(at);
    crate::behaviour(state).random_tick(l, state, at);
}

#[test]
fn eyeblossoms_open_at_night_and_tell_their_neighbours() {
    let mut l = TestLevel::new();
    for x in 0..3 {
        l.put([x, 0, 0], "minecraft:pale_moss_block");
        l.put([x, 1, 0], "minecraft:closed_eyeblossom");
    }
    let at = [0, 1, 0];
    grow(&mut l, at);
    assert_eq!(state::name(l.block(at)), "minecraft:closed_eyeblossom");
    l.time = 18000;
    grow(&mut l, at);
    assert_eq!(state::name(l.block(at)), "minecraft:open_eyeblossom");
    assert_eq!(l.sounds, ["minecraft:block.eyeblossom.open_long"]);
    assert_eq!(l.block_ticks.len(), 2, "both neighbours follow");
    l.run(60);
    assert_eq!(state::name(l.block([2, 1, 0])), "minecraft:open_eyeblossom");
    let short = "minecraft:block.eyeblossom.open";
    assert_eq!(l.sounds.iter().filter(|s| *s == short).count(), 2);
    l.time = 24000 + 6000;
    grow(&mut l, at);
    assert_eq!(state::name(l.block(at)), "minecraft:closed_eyeblossom");
    assert_eq!(
        l.sounds.last().map(String::as_str),
        Some("minecraft:block.eyeblossom.close_long")
    );
}

#[test]
fn crops_grow_at_night_under_the_sky() {
    let mut l = TestLevel::new();
    (l.light, l.sky) = (4, 15);
    moist_farmland(&mut l, [0, 0, 0]);
    l.put([0, 1, 0], "minecraft:wheat");
    let s = l.block([0, 1, 0]);
    assert!(behaviour(s).can_survive(&l, s, [0, 1, 0]));
    tick_n(&mut l, [0, 1, 0], 400);
    assert_eq!(int(l.block([0, 1, 0]), "age"), 7);
}

#[test]
fn mushrooms_do_not_spread_under_the_night_sky() {
    let count = |l: &TestLevel| {
        let all = l.blocks.values();
        all.filter(|&&s| state::is(s, "red_mushroom")).count()
    };
    for (sky, spreads) in [(15, false), (0, true)] {
        let mut l = TestLevel::new();
        (l.light, l.sky) = (4, sky);
        l.put([0, 1, 0], "minecraft:red_mushroom");
        tick_n(&mut l, [0, 1, 0], 800);
        assert_eq!(count(&l) > 1, spreads, "sky light {sky}");
    }
}

#[test]
fn bone_meal_grows_seagrass_tall() {
    let mut l = TestLevel::new();
    l.fill([-9, 1, -9], [9, 9, 9], "minecraft:water");
    for _ in 0..30 {
        assert!(crate::items::grow_water_plant(&mut l, [0, 1, 0], Dir::Up));
        if !state::is(l.block([0, 1, 0]), "water") {
            l.put([0, 1, 0], "minecraft:water");
        }
    }
    let tall = |s: &&u32| state::is(**s, "tall_seagrass");
    assert!(l.blocks.values().any(|s| tall(&s)));
}

#[test]
fn coral_blocks_dry_out_when_players_place_them() {
    let mut l = TestLevel::new();
    let coral = default_of("minecraft:tube_coral_block");
    set_block(&mut l, [0, 1, 0], coral, flags::ALL);
    assert!(l.block_ticks.is_empty());
    behaviour(coral).placed_by(&mut l, coral, [0, 1, 0], Some(1));
    assert_eq!(l.block_ticks.len(), 1);
}

#[test]
fn the_lower_half_of_a_tall_plant_vanishes_in_creative() {
    let (low, high) = ([0, 1, 0], [0, 2, 0]);
    for name in [
        "minecraft:sunflower",
        "minecraft:tall_grass",
        "minecraft:small_dripleaf",
        "minecraft:pitcher_crop",
    ] {
        let lower = with(default_of(name), "half", "lower");
        let upper = with(lower, "half", "upper");
        for creative in [false, true] {
            let mut l = TestLevel::new();
            l.put_state(low, lower);
            l.put_state(high, upper);
            behaviour(upper).player_will_destroy(&mut l, upper, high, 7, creative);
            assert_eq!(l.block(low) != lower, creative, "{name}");
            assert!(l.items.is_empty(), "{name}");
        }
    }
}

#[test]
fn potted_eyeblossoms_follow_the_night() {
    let mut l = TestLevel::new();
    let at = [0, 1, 0];
    l.put(at, "minecraft:potted_closed_eyeblossom");
    let s = l.block(at);
    assert!(crate::behaviour(s).is_randomly_ticking(s));
    grow(&mut l, at);
    assert_eq!(l.block(at), s, "it stays closed by day");
    l.time = 18000;
    grow(&mut l, at);
    let name = |l: &TestLevel| state::name(l.block(at));
    assert_eq!(name(&l), "minecraft:potted_open_eyeblossom");
    assert_eq!(l.sounds, ["minecraft:block.eyeblossom.open_long"]);
    l.time = 24000 + 6000;
    grow(&mut l, at);
    assert_eq!(name(&l), "minecraft:potted_closed_eyeblossom");
}

#[test]
fn half_a_small_dripleaf_takes_no_bone_meal() {
    let mut l = TestLevel::new();
    let at = [0, 1, 0];
    l.put([0, 0, 0], "minecraft:clay");
    l.put(at, "minecraft:small_dripleaf");
    assert!(state::is(l.block(at), "small_dripleaf"));
    let lower = l.block(at);
    assert_eq!(bonemeal(&mut l, at, lower), Some(false));
    let upper = crate::state::with(lower, "half", "upper");
    l.put_state([0, 2, 0], upper);
    assert_eq!(bonemeal(&mut l, at, lower), Some(true));
    assert!(state::is(l.block(at), "big_dripleaf_stem") || state::is(l.block(at), "big_dripleaf"));
}
