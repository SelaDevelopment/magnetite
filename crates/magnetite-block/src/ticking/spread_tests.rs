// Tests of the spreading and decaying blocks.

use super::*;
use crate::state::{name, prop, with};
use crate::ticking::testlevel::TestLevel;
use magnetite_protocol::types::ItemStack;

fn is(l: &TestLevel, pos: Pos, n: &str) -> bool {
    name(l.block(pos)) == format!("minecraft:{n}")
}

#[test]
fn grass_spreads_to_dirt_with_light() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:grass_block");
    l.put([1, 1, 0], "minecraft:dirt");
    for _ in 0..600 {
        l.random_tick([0, 1, 0]);
    }
    assert!(is(&l, [1, 1, 0], "grass_block"));
}

#[test]
fn grass_does_not_spread_in_the_dark() {
    let mut l = TestLevel::new();
    l.light = 5;
    l.put([0, 1, 0], "minecraft:grass_block");
    l.put([1, 1, 0], "minecraft:dirt");
    for _ in 0..600 {
        l.random_tick([0, 1, 0]);
    }
    assert!(is(&l, [1, 1, 0], "dirt"));
}

#[test]
fn grass_dies_under_a_solid_block() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:grass_block");
    l.put([0, 2, 0], "minecraft:stone");
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "dirt"));
}

#[test]
fn mycelium_survives_under_one_snow_layer() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:mycelium");
    l.put([0, 2, 0], "minecraft:snow");
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "mycelium"));
}

#[test]
fn grass_gets_snowy_from_above() {
    let mut l = TestLevel::new();
    let grass = default_of("minecraft:grass_block");
    let snow = default_of("minecraft:snow_block");
    let b = crate::behaviour(grass);
    let s = b.update_shape(&mut l, grass, [0, 1, 0], Dir::Up, [0, 2, 0], snow);
    assert!(flag(s, "snowy"));
    let s = b.update_shape(&mut l, s, [0, 1, 0], Dir::Up, [0, 2, 0], 0);
    assert!(!flag(s, "snowy"));
}

#[test]
fn leaves_far_from_logs_decay() {
    let mut l = TestLevel::new();
    l.put([0, 5, 0], "minecraft:oak_leaves");
    let s = l.block([0, 5, 0]);
    assert!(crate::behaviour(s).is_randomly_ticking(s));
    l.random_tick([0, 5, 0]);
    assert!(is_air(l.block([0, 5, 0])));
}

#[test]
fn leaves_near_logs_get_a_distance() {
    let mut l = TestLevel::new();
    l.put([0, 5, 0], "minecraft:oak_leaves");
    l.put([0, 5, 1], "minecraft:oak_log");
    let log = l.block([0, 5, 1]);
    crate::update::update_neighbour_shapes(&mut l, [0, 5, 1], log, flags::ALL, 512);
    l.run(3);
    let s = l.block([0, 5, 0]);
    assert_eq!(int(s, "distance"), 1);
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
}

#[test]
fn persistent_leaves_never_tick() {
    let s = with_flag(default_of("minecraft:oak_leaves"), "persistent", true);
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
}

#[test]
fn farmland_dries_without_water() {
    let mut l = TestLevel::new();
    l.put_state(
        [0, 1, 0],
        with_int(default_of("minecraft:farmland"), "moisture", 7),
    );
    for _ in 0..7 {
        l.random_tick([0, 1, 0]);
    }
    assert_eq!(int(l.block([0, 1, 0]), "moisture"), 0);
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "dirt"));
}

#[test]
fn farmland_hydrates_next_to_water() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:farmland");
    l.put([3, 1, 0], "minecraft:water");
    l.random_tick([0, 1, 0]);
    assert_eq!(int(l.block([0, 1, 0]), "moisture"), 7);
}

#[test]
fn farmland_under_a_block_turns_to_dirt() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:farmland");
    l.put([0, 2, 0], "minecraft:stone");
    let s = l.block([0, 1, 0]);
    let n = l.block([0, 2, 0]);
    crate::behaviour(s).update_shape(&mut l, s, [0, 1, 0], Dir::Up, [0, 2, 0], n);
    l.run(2);
    assert!(is(&l, [0, 1, 0], "dirt"));
}

#[test]
fn trampling_farmland() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:farmland");
    assert!(!fall_on_farmland(&mut l, [0, 1, 0], 0.4, 0.0, None));
    assert!(fall_on_farmland(&mut l, [0, 1, 0], 3.0, 0.5, None));
    assert!(is(&l, [0, 1, 0], "dirt"));
}

#[test]
fn ice_melts_next_to_light() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:ice");
    l.light = 10;
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "ice"));
    l.light = 14;
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "water"));
}

#[test]
fn frosted_ice_ages_and_melts() {
    let mut l = TestLevel::new();
    let s = default_of("minecraft:frosted_ice");
    set_block(&mut l, [0, 1, 0], s, flags::ALL);
    assert!(!l.block_ticks.is_empty());
    l.run(600);
    assert!(is(&l, [0, 1, 0], "water"));
}

#[test]
fn snow_layer_survival_and_melting() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:snow");
    let s = l.block([0, 1, 0]);
    l.light = 11;
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "snow"));
    assert!(crate::behaviour(s).can_survive(&l, s, [0, 1, 0]));
    l.light = 12;
    l.random_tick([0, 1, 0]);
    assert!(is_air(l.block([0, 1, 0])));
    l.put([5, 1, 0], "minecraft:snow");
    l.put([5, 0, 0], "minecraft:ice");
    let ice = l.block([5, 0, 0]);
    let n = crate::behaviour(s).update_shape(&mut l, s, [5, 1, 0], Dir::Down, [5, 0, 0], ice);
    assert_eq!(n, 0);
}

#[test]
fn copper_oxidises_through_its_chain() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:copper_block");
    for stage in ["exposed_copper", "weathered_copper", "oxidized_copper"] {
        for _ in 0..20000 {
            l.random_tick([0, 1, 0]);
            if is(&l, [0, 1, 0], stage) {
                break;
            }
        }
        assert!(is(&l, [0, 1, 0], stage), "{stage}");
    }
    let s = l.block([0, 1, 0]);
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
}

#[test]
fn waxed_copper_never_ticks() {
    let s = default_of("minecraft:waxed_copper_block");
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
    let s = default_of("minecraft:cut_copper_slab");
    assert!(crate::behaviour(s).is_randomly_ticking(s));
}

#[test]
fn oxidising_copper_keeps_its_properties() {
    let mut l = TestLevel::new();
    let slab = with(default_of("minecraft:cut_copper_slab"), "type", "top");
    l.put_state([0, 1, 0], slab);
    for _ in 0..20000 {
        l.random_tick([0, 1, 0]);
        if is(&l, [0, 1, 0], "exposed_cut_copper_slab") {
            break;
        }
    }
    assert_eq!(state::prop(l.block([0, 1, 0]), "type"), Some("top"));
}

#[test]
fn older_neighbours_speed_oxidation_and_younger_block_it() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:exposed_copper");
    l.put([1, 1, 0], "minecraft:copper_block");
    for _ in 0..3000 {
        l.random_tick([0, 1, 0]);
    }
    assert!(is(&l, [0, 1, 0], "exposed_copper"));
}

#[test]
fn nylium_rules() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:crimson_nylium");
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "crimson_nylium"));
    l.put([0, 2, 0], "minecraft:stone");
    l.random_tick([0, 1, 0]);
    assert!(is(&l, [0, 1, 0], "netherrack"));
}

#[test]
fn nylium_bone_meal_places_a_feature() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:warped_nylium");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert_eq!(l.features.len(), 1);
    l.put([0, 2, 0], "minecraft:stone");
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(false));
}

#[test]
fn netherrack_bone_meal_becomes_nylium() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:netherrack");
    l.put([1, 1, 0], "minecraft:warped_nylium");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert!(is(&l, [0, 1, 0], "warped_nylium"));
}

#[test]
fn grass_bone_meal_grows_grass() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:grass_block");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    let n = l
        .blocks
        .values()
        .filter(|&&b| name(b) == "minecraft:short_grass")
        .count();
    assert!(n > 0);
    assert_eq!(
        bonemeal(&mut l, [0, 1, 0], default_of("minecraft:stone")),
        None
    );
}

#[test]
fn moss_bone_meal_places_a_feature() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:moss_block");
    let s = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], s), Some(true));
    assert_eq!(l.features[0].0, "minecraft:moss_patch_bonemeal");
}

#[test]
fn turtle_egg_hatches_on_sand() {
    let mut l = TestLevel::new();
    l.time = 21100;
    l.put([0, 0, 0], "minecraft:sand");
    l.put_state(
        [0, 1, 0],
        with_int(default_of("minecraft:turtle_egg"), "eggs", 2),
    );
    l.random_tick([0, 1, 0]);
    l.random_tick([0, 1, 0]);
    assert_eq!(int(l.block([0, 1, 0]), "hatch"), 2);
    l.random_tick([0, 1, 0]);
    assert!(is_air(l.block([0, 1, 0])));
    assert_eq!(l.spawned.len(), 2);
}

#[test]
fn sniffer_egg_hatches_after_ticks() {
    let mut l = TestLevel::new();
    set_block(
        &mut l,
        [0, 1, 0],
        default_of("minecraft:sniffer_egg"),
        flags::ALL,
    );
    l.run(30000);
    assert!(is_air(l.block([0, 1, 0])));
    assert_eq!(l.spawned.len(), 1);
}

#[test]
fn frogspawn_needs_water() {
    let mut l = TestLevel::new();
    let s = default_of("minecraft:frogspawn");
    let b = crate::behaviour(s);
    l.put([0, 1, 0], "minecraft:water");
    assert!(b.can_survive(&l, s, [0, 2, 0]));
    assert!(!b.can_survive(&l, s, [5, 2, 0]));
}

#[test]
fn budding_amethyst_grows_buds() {
    let mut l = TestLevel::new();
    l.put([0, 1, 0], "minecraft:budding_amethyst");
    for _ in 0..3000 {
        l.random_tick([0, 1, 0]);
    }
    let found = l
        .blocks
        .values()
        .any(|&b| name(b).ends_with("_amethyst_bud") || name(b) == "minecraft:amethyst_cluster");
    assert!(found);
}

#[test]
fn amethyst_cluster_needs_support() {
    let mut l = TestLevel::new();
    let up = default_of("minecraft:amethyst_cluster");
    let b = crate::behaviour(up);
    assert!(b.can_survive(&l, up, [0, 1, 0]));
    assert!(!b.can_survive(&l, up, [0, 5, 0]));
    l.put([0, 2, 0], "minecraft:stone");
    assert_eq!(
        b.update_shape(&mut l, up, [0, 1, 0], Dir::Down, [0, 0, 0], 0),
        up
    );
    assert_eq!(
        b.update_shape(&mut l, up, [0, 5, 0], Dir::Down, [0, 4, 0], 0),
        0
    );
}

fn place_at(pos: Pos, clicked: Pos, face: Dir, pitch: f32) -> PlaceContext {
    PlaceContext {
        pos,
        clicked,
        face,
        hit: [0.5, 0.5, 0.5],
        yaw: 0.0,
        pitch,
        sneaking: false,
        replacing_clicked: false,
        item: ItemStack::empty(),
        player: Some(7),
        dispensed: None,
    }
}

#[test]
fn ice_crystal_behaves_like_an_amethyst_cluster() {
    let mut l = TestLevel::new();
    let s = default_of("minecraft:ice_crystal");
    let b = crate::behaviour(s);
    assert!(b.can_survive(&l, s, [0, 1, 0]));
    assert!(!b.can_survive(&l, s, [0, 5, 0]));
    assert_eq!(
        b.update_shape(&mut l, s, [0, 5, 0], Dir::Down, [0, 4, 0], 0),
        0
    );
    l.put([0, 1, 0], "minecraft:stone");
    l.put([1, 1, 0], "minecraft:water");
    let ctx = place_at([1, 1, 0], [0, 1, 0], Dir::East, 0.0);
    let placed = b.placement_state(&l, &ctx, s).unwrap();
    assert_eq!(prop(placed, "facing"), Some("east"));
    assert!(flag(placed, "waterlogged"));
    assert!(b.can_survive(&l, placed, [1, 1, 0]));
    // Flowing water leaves the crystal dry.
    l.put_state(
        [1, 1, 0],
        with_int(default_of("minecraft:water"), "level", 2),
    );
    let placed = b.placement_state(&l, &ctx, s).unwrap();
    assert!(!flag(placed, "waterlogged"));
}

fn icicle(dir: &str, thickness: &str) -> u32 {
    let s = with(default_of("minecraft:icicle"), "vertical_direction", dir);
    with(s, "thickness", thickness)
}

fn icicles(l: &TestLevel) -> Vec<(Pos, u32)> {
    let mut v: Vec<(Pos, u32)> = l
        .blocks
        .iter()
        .filter(|(_, b)| name(**b) == "minecraft:icicle")
        .map(|(p, b)| (*p, *b))
        .collect();
    v.sort_by_key(|(p, _)| std::cmp::Reverse(p[1]));
    v
}

#[test]
fn icicles_grow_down_from_packed_ice_in_the_dark() {
    let mut l = TestLevel::new();
    l.light = 0;
    l.put([0, 12, 0], "minecraft:packed_ice");
    l.put_state([0, 11, 0], icicle("down", "tip"));
    for _ in 0..100_000 {
        l.random_tick([0, 11, 0]);
    }
    let all = icicles(&l);
    // The tip search covers three blocks below the start.
    assert_eq!(all.len(), 5);
    assert!(
        all.iter()
            .all(|(_, s)| prop(*s, "vertical_direction") == Some("down"))
    );
    assert_eq!(all[0].0, [0, 11, 0]);
    assert_eq!(all[4], ([0, 7, 0], icicle("down", "tip")));
    assert!(is_air(l.block([0, 1, 0])), "icicles grow no stalagmites");
}

#[test]
fn icicles_do_not_grow_where_they_would_melt() {
    let mut l = TestLevel::new();
    l.put([0, 12, 0], "minecraft:packed_ice");
    l.put_state([0, 11, 0], icicle("down", "tip"));
    for _ in 0..20_000 {
        l.random_tick([0, 11, 0]);
    }
    assert_eq!(icicles(&l).len(), 1, "a bright icicle never grows");
    let mut l = TestLevel::new();
    l.light = 0;
    l.put([0, 1, 0], "minecraft:magma_block");
    l.put([0, 4, 0], "minecraft:packed_ice");
    l.put_state([0, 3, 0], icicle("down", "tip"));
    for _ in 0..20_000 {
        l.random_tick([0, 3, 0]);
    }
    assert_eq!(
        icicles(&l).len(),
        1,
        "magma two blocks down stops the growth"
    );
    assert_eq!(
        l.block([0, 3, 0]),
        icicle("down", "tip"),
        "the start never melts"
    );
}

#[test]
fn icicles_never_merge_tips() {
    let mut l = TestLevel::new();
    l.light = 0;
    l.put([0, 12, 0], "minecraft:packed_ice");
    l.put_state([0, 11, 0], icicle("down", "tip"));
    l.put_state([0, 10, 0], icicle("up", "tip"));
    for _ in 0..20_000 {
        l.random_tick([0, 11, 0]);
    }
    assert_eq!(l.block([0, 11, 0]), icicle("down", "tip"));
    assert_eq!(l.block([0, 10, 0]), icicle("up", "tip"));
}

#[test]
fn melting_icicles_fall_or_break() {
    let mut l = TestLevel::new();
    l.put([0, 12, 0], "minecraft:packed_ice");
    l.put_state([0, 11, 0], icicle("down", "frustum"));
    l.put_state([0, 10, 0], icicle("down", "tip"));
    l.random_tick([0, 10, 0]);
    assert!(is_air(l.block([0, 10, 0])));
    assert_eq!(l.spawned.len(), 1, "a hanging tip falls");
    assert_eq!(l.spawned[0].0, "minecraft:falling_block");
    assert!(is(&l, [0, 11, 0], "icicle"), "the start stays");
    l.put_state([0, 1, 0], icicle("up", "frustum"));
    l.put_state([0, 2, 0], icicle("up", "tip"));
    l.random_tick([0, 2, 0]);
    assert!(is_air(l.block([0, 2, 0])), "a stalagmite top breaks");
    assert_eq!(l.items.len(), 1);
    assert_eq!(l.spawned.len(), 1);
    assert!(is(&l, [0, 1, 0], "icicle"), "the base stays");
}

#[test]
fn placed_icicles_are_attached_where_they_start() {
    let mut l = TestLevel::new();
    l.put([0, 6, 0], "minecraft:packed_ice");
    let d = default_of("minecraft:icicle");
    let b = crate::behaviour(d);
    let up = place_at([0, 5, 0], [0, 6, 0], Dir::Down, -90.0);
    let first = b.placement_state(&l, &up, d).unwrap();
    assert_eq!(prop(first, "vertical_direction"), Some("down"));
    assert!(flag(first, "attached"));
    l.put_state([0, 5, 0], first);
    let below = place_at([0, 4, 0], [0, 5, 0], Dir::Down, -90.0);
    let second = b.placement_state(&l, &below, d).unwrap();
    assert_eq!(prop(second, "vertical_direction"), Some("down"));
    assert!(!flag(second, "attached"));
    let floor = place_at([3, 1, 0], [3, 0, 0], Dir::Up, 90.0);
    let stalagmite = b.placement_state(&l, &floor, d).unwrap();
    assert_eq!(prop(stalagmite, "vertical_direction"), Some("up"));
    assert!(flag(stalagmite, "attached"));
}

#[test]
fn stalactites_play_their_landing_sound() {
    let mut l = TestLevel::new();
    for (block, event) in [
        ("minecraft:icicle", 1055),
        ("minecraft:pointed_dripstone", 1045),
        ("minecraft:sulfur_spike", 1052),
    ] {
        l.events.clear();
        crate::ticking::falling_block_broke(&mut l, [0, 1, 0], default_of(block));
        assert_eq!(l.events, [(event, [0, 1, 0], 0)], "{block}");
    }
}

#[test]
fn dripstone_grows_a_stalactite() {
    let mut l = TestLevel::new();
    l.put([0, 6, 0], "minecraft:dripstone_block");
    l.put([0, 7, 0], "minecraft:water");
    let tip = with(
        with(
            default_of("minecraft:pointed_dripstone"),
            "vertical_direction",
            "down",
        ),
        "thickness",
        "tip",
    );
    l.put_state([0, 5, 0], tip);
    assert!(crate::behaviour(tip).can_survive(&l, tip, [0, 5, 0]));
    for _ in 0..20000 {
        l.random_tick([0, 5, 0]);
        if l.blocks
            .values()
            .filter(|&&b| name(b) == "minecraft:pointed_dripstone")
            .count()
            > 1
        {
            break;
        }
    }
    let n = l
        .blocks
        .values()
        .filter(|&&b| name(b) == "minecraft:pointed_dripstone")
        .count();
    assert!(n > 1);
}

#[test]
fn dripstone_falls_when_unsupported() {
    let mut l = TestLevel::new();
    let tip = with(
        with(
            default_of("minecraft:pointed_dripstone"),
            "vertical_direction",
            "down",
        ),
        "thickness",
        "tip",
    );
    l.put_state([0, 5, 0], tip);
    let b = crate::behaviour(tip);
    b.update_shape(&mut l, tip, [0, 5, 0], Dir::Up, [0, 6, 0], 0);
    l.run(3);
    assert_eq!(l.spawned.len(), 1);
}

#[test]
fn dripstone_fills_a_cauldron() {
    let mut l = TestLevel::new();
    l.put([0, 8, 0], "minecraft:water");
    l.put([0, 7, 0], "minecraft:stone");
    let tip = with(
        with(
            default_of("minecraft:pointed_dripstone"),
            "vertical_direction",
            "down",
        ),
        "thickness",
        "tip",
    );
    l.put_state([0, 6, 0], tip);
    l.put([0, 1, 0], "minecraft:cauldron");
    for _ in 0..200 {
        l.random_tick([0, 6, 0]);
    }
    assert!(l.block_ticks.iter().any(|t| t.3 == [0, 1, 0]));
    l.run(60);
    assert!(is(&l, [0, 1, 0], "water_cauldron"));
    assert!(l.events.iter().any(|e| (e.0, e.1) == (1047, [0, 1, 0])));
    // Lava drips too and a cauldron without a tip above stays as it is.
    l.put([0, 8, 0], "minecraft:lava");
    for (above, after) in [(tip, "lava_cauldron"), (0, "cauldron")] {
        l.put_state([0, 6, 0], above);
        l.put([0, 1, 0], "minecraft:cauldron");
        let s = l.block([0, 1, 0]);
        crate::behaviour(s).tick(&mut l, s, [0, 1, 0]);
        assert!(is(&l, [0, 1, 0], after), "{after}");
    }
}

#[test]
fn mangrove_leaves_hang_a_propagule_from_bone_meal() {
    let mut l = TestLevel::new();
    let leaves = default_of("minecraft:mangrove_leaves");
    l.put_state([0, 5, 0], leaves);
    assert_eq!(bonemeal(&mut l, [0, 5, 0], leaves), Some(true));
    let hanging = l.block([0, 4, 0]);
    assert!(is(&l, [0, 4, 0], "mangrove_propagule"));
    assert_eq!(prop(hanging, "hanging"), Some("true"));
    assert_eq!(prop(hanging, "age"), Some("0"));
    assert_eq!(bonemeal(&mut l, [0, 5, 0], leaves), Some(false));
}

#[test]
fn pale_moss_carpet_needs_a_floor() {
    let mut l = TestLevel::new();
    let s = default_of("minecraft:pale_moss_carpet");
    let b = crate::behaviour(s);
    assert!(b.can_survive(&l, s, [0, 1, 0]));
    assert!(!b.can_survive(&l, s, [0, 5, 0]));
    l.put([0, 1, 0], "minecraft:pale_moss_carpet");
    let c = l.block([0, 1, 0]);
    assert_eq!(bonemeal(&mut l, [0, 1, 0], c), Some(false));
}

#[test]
fn an_open_copper_chest_keeps_its_age() {
    let mut l = TestLevel::new();
    let at = [0, 1, 0];
    l.put(at, "minecraft:copper_chest");
    let mut ticks = |opened: Vec<Pos>| {
        l.opened = opened;
        (0..20_000).for_each(|_| l.random_tick(at));
        is(&l, at, "copper_chest")
    };
    assert!(ticks(vec![at]));
    assert!(!ticks(Vec::new()));
}

// Fills a double copper chest and gives the positions of its halves.
fn double_chest(l: &mut TestLevel, name: &str) -> [Pos; 2] {
    let halves = [([0, 1, 0], "left"), ([1, 1, 0], "right")];
    for (pos, half) in halves {
        l.put_state(pos, with(default_of(name), "type", half));
        l.entities.insert(pos, chest_entity(half));
    }
    halves.map(|(pos, _)| pos)
}

// A chest with everything a chest can hold.
fn chest_entity(name: &str) -> magnetite_world::BlockEntity {
    use magnetite_nbt::Tag;
    let mut be = magnetite_world::BlockEntity::new("minecraft:chest");
    crate::redstone::container::write_items(
        &mut be,
        &[crate::ticking::testlevel::stack("minecraft:dirt", 9)],
    );
    be.data
        .insert("CustomName".into(), Tag::String(name.into()));
    be.data
        .insert("lock".into(), Tag::Compound(Default::default()));
    let table = Tag::String("minecraft:chests/abandoned_mineshaft".into());
    be.data.insert("LootTable".into(), table);
    be
}

// True when both halves have the block and all of their data.
fn halves_kept(l: &TestLevel, halves: [Pos; 2], block: &str) -> bool {
    l.items.is_empty()
        && halves.iter().zip(["left", "right"]).all(|(pos, half)| {
            is(l, *pos, block) && l.entities.get(pos) == Some(&chest_entity(half))
        })
}

#[test]
fn a_filled_double_copper_chest_oxidises_with_its_contents() {
    let mut l = TestLevel::new();
    let halves = double_chest(&mut l, "minecraft:copper_chest");
    for stage in ["exposed", "weathered", "oxidized"] {
        let next = format!("{stage}_copper_chest");
        for _ in 0..20_000 {
            if is(&l, halves[0], &next) {
                break;
            }
            l.random_tick(halves[0]);
        }
        assert!(halves_kept(&l, halves, &next), "{stage}");
    }
}

#[test]
fn lightning_cleans_a_filled_copper_chest_with_its_contents() {
    let mut l = TestLevel::new();
    let halves = double_chest(&mut l, "minecraft:oxidized_copper_chest");
    let bolt = crate::plugin::Who {
        id: 1,
        kind: "minecraft:lightning_bolt",
        pos: [0.5, 2.0, 0.5],
    };
    lightning_cleans(&mut l, halves[0], bolt);
    assert!(halves_kept(&l, halves, "copper_chest"));
}
