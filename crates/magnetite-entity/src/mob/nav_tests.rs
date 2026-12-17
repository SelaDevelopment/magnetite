// Unit tests of the ways mobs find and follow.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;

fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap()
}

fn with(name: &str, props: &[(&str, &str)]) -> u32 {
    let block = blocks::by_name(&format!("minecraft:{name}")).unwrap();
    block.state_with(props).unwrap()
}

fn mob(name: &str, at: [i32; 3]) -> Entity<()> {
    let id = magnetite_data::registries::ENTITY_TYPE
        .id(&format!("minecraft:{name}"))
        .unwrap();
    let kind = magnetite_data::entities::by_id(id).unwrap();
    let mut e = spawned(new_mob(1, kind, center(at), Rng::new(1)).unwrap());
    e.on_ground = true;
    e
}

// The way of a mob from the origin to a block and whether it gets there.
fn way(w: &TestWorld, name: &str, to: [i32; 3]) -> (Vec<[i32; 3]>, bool) {
    way_from(w, name, [0, 0, 0], to)
}

fn way_from(w: &TestWorld, name: &str, at: [i32; 3], to: [i32; 3]) -> (Vec<[i32; 3]>, bool) {
    let mut e = mob(name, at);
    e.in_water = blocks::fluid(w.block(at[0], at[1], at[2])) == Fluid::Water;
    let path = plan(&mut e, w, to, 0).unwrap();
    (path.nodes, path.reached)
}

// A row of a block across the way at x 2.
fn row(w: &mut TestWorld, state: u32, reach: i32, height: i32) {
    for z in -reach..=reach {
        for y in 0..height {
            w.blocks.insert([2, y, z], state);
        }
    }
}

#[test]
fn walkers_go_around_a_wall() {
    let mut w = TestWorld::default();
    row(&mut w, state("stone"), 2, 2);
    let (path, there) = way(&w, "cow", [4, 0, 0]);
    assert!(there, "{path:?}");
    assert_eq!(path[0], [0, 0, 0]);
    assert!(path.iter().all(|p| p[0] != 2 || p[2].abs() > 2), "{path:?}");
}

#[test]
fn walkers_never_step_on_fences() {
    for name in ["oak_fence", "cobblestone_wall", "oak_fence_gate"] {
        let mut w = TestWorld::default();
        row(&mut w, state(name), 1, 1);
        let (path, there) = way(&w, "pig", [4, 0, 0]);
        assert!(there && path.iter().all(|p| p[1] == 0), "{name} {path:?}");
        let mut w = TestWorld::default();
        row(&mut w, state(name), 30, 1);
        let (path, there) = way(&w, "pig", [4, 0, 0]);
        assert!(!there && path.iter().all(|p| p[0] < 2), "{name} {path:?}");
    }
    let mut w = TestWorld::default();
    row(&mut w, state("oak_fence"), 30, 1);
    w.blocks
        .insert([2, 0, 0], with("oak_fence_gate", &[("open", "true")]));
    assert!(way(&w, "pig", [4, 0, 0]).0.contains(&[2, 0, 0]));
}

#[test]
fn camels_step_over_fences() {
    let mut w = TestWorld::default();
    row(&mut w, state("oak_fence"), 40, 1);
    let (path, there) = way(&w, "camel", [6, 0, 0]);
    assert!(there && path.iter().any(|p| p[1] == 1), "{path:?}");
}

#[test]
fn walkers_climb_one_block_and_fall_three() {
    let mut w = TestWorld::default();
    for (x, z) in (2..6).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
        w.blocks.insert([x, 0, z], state("stone"));
    }
    let (path, there) = way(&w, "cow", [4, 1, 0]);
    assert!(there && path.iter().any(|p| p[1] == 1), "{path:?}");
    for (deep, dares) in [(3, true), (4, false)] {
        let mut w = TestWorld {
            floor: -deep,
            ..TestWorld::default()
        };
        for (x, z) in (-40..2).flat_map(|x| (-40..=40).map(move |z| (x, z))) {
            w.blocks.insert([x, -1, z], state("stone"));
        }
        let (path, there) = way(&w, "cow", [5, -deep, 0]);
        assert_eq!(there, dares, "{deep} {path:?}");
    }
}

#[test]
fn corners_of_walls_are_not_cut() {
    let mut w = TestWorld::default();
    for y in 0..2 {
        w.blocks.insert([1, y, 0], state("stone"));
    }
    let (path, there) = way(&w, "cow", [1, 0, 1]);
    assert!(there);
    assert_eq!(path, [[0, 0, 0], [0, 0, 1], [1, 0, 1]]);
}

#[test]
fn doors_let_some_mobs_through() {
    let walled = |door: u32| {
        let mut w = TestWorld::default();
        row(&mut w, state("stone"), 40, 3);
        let upper = crate::mob::grief::with_prop(door, "half", "upper");
        w.blocks.insert([2, 0, 0], door);
        w.blocks.insert([2, 1, 0], upper);
        w
    };
    let through = |w: &TestWorld, name: &str| way(w, name, [4, 0, 0]).1;
    let wood = walled(state("oak_door"));
    assert!(through(&wood, "villager") && !through(&wood, "wandering_trader"));
    let iron = walled(state("iron_door"));
    assert!(!through(&iron, "villager"));
    let open = walled(with("oak_door", &[("open", "true")]));
    assert!(through(&open, "wandering_trader"));
    let mut e = mob("wandering_trader", [0, 0, 0]);
    e.m().nav.passes_doors = false;
    assert!(!plan(&mut e, &open, [4, 0, 0], 0).unwrap().reached);
}

#[test]
fn walkers_keep_away_from_fire_and_cactus() {
    for name in ["fire", "cactus", "lava", "sweet_berry_bush"] {
        let mut w = TestWorld::default();
        w.blocks.insert([3, 0, 0], state(name));
        let (path, there) = way(&w, "cow", [6, 0, 0]);
        assert!(there, "{name}");
        let near = |p: &[i32; 3]| (p[0] - 3).abs() <= 1 && p[2].abs() <= 1;
        assert!(!path.iter().any(near), "{name} {path:?}");
    }
    // Blazes do not mind.
    let mut w = TestWorld::default();
    w.blocks.insert([3, 0, 0], state("fire"));
    let e = mob("wither_skeleton", [0, 0, 0]);
    assert!(has_malus(&e, &w, [3, 0, 0]) && has_malus(&e, &w, [2, 0, 0]));
    let e = mob("strider", [0, 0, 0]);
    assert!(!has_malus(&e, &w, [3, 0, 0]) && !has_malus(&e, &w, [2, 0, 0]));
}

#[test]
fn walkers_cross_rails_only_from_rails() {
    let mut w = TestWorld::default();
    row(&mut w, state("rail"), 40, 1);
    assert!(!way(&w, "cow", [4, 0, 0]).1);
    assert!(way_from(&w, "cow", [2, 0, 0], [4, 0, 0]).1);
    assert!(way(&w, "warden", [4, 0, 0]).1);
}

#[test]
fn big_mobs_need_wide_gaps() {
    let mut w = TestWorld::default();
    row(&mut w, state("stone"), 40, 4);
    let open = |w: &mut TestWorld, z: i32| w.blocks.retain(|p, _| p[2] != z);
    open(&mut w, 0);
    assert!(way(&w, "cow", [5, 0, 0]).1);
    assert!(!way(&w, "iron_golem", [5, 0, 0]).1);
    open(&mut w, 1);
    assert!(way(&w, "iron_golem", [5, 0, 0]).1);
}

#[test]
fn ravagers_plan_through_leaves() {
    let mut w = TestWorld::default();
    row(&mut w, state("oak_leaves"), 40, 3);
    assert!(!way(&w, "cow", [5, 0, 0]).1);
    let (path, there) = way(&w, "ravager", [5, 0, 0]);
    assert!(there && path.contains(&[2, 0, 0]), "{path:?}");
}

#[test]
fn flyers_plan_over_a_wall() {
    let mut w = TestWorld::default();
    row(&mut w, state("stone"), 9, 4);
    let (path, there) = way_from(&w, "bee", [0, 1, 0], [5, 2, 0]);
    assert!(there && path.iter().any(|p| p[1] >= 4), "{path:?}");
    assert!(
        path.iter()
            .all(|p| p[0] != 2 || p[1] >= 4 || p[2].abs() > 9)
    );
}

// A pool of water below the ground.
fn pool() -> TestWorld {
    let mut w = TestWorld::default();
    for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        for y in -6..=-1 {
            w.blocks.insert([x, y, z], state("water"));
        }
    }
    w
}

#[test]
fn swimmers_stay_in_water() {
    let w = pool();
    let (path, there) = way_from(&w, "cod", [0, -5, 0], [4, -2, 0]);
    assert!(there, "{path:?}");
    assert!(path.iter().all(|p| p[1] < 0));
    let mut e = mob("cod", [0, -5, 0]);
    e.in_water = true;
    assert!(!plan(&mut e, &w, [10, 0, 0], 0).unwrap().reached);
    // A fish on land plans nothing.
    e.in_water = false;
    assert!(plan(&mut e, &w, [4, -2, 0], 0).is_none());
}

#[test]
fn turtles_dive_and_walkers_float() {
    let w = pool();
    let (path, there) = way_from(&w, "turtle", [0, -1, 0], [3, -5, 3]);
    assert!(there, "{path:?}");
    // A floating cow starts at the surface and gets out.
    let (path, there) = way_from(&w, "cow", [0, -5, 0], [8, 0, 0]);
    assert!(there && path[0] == [0, -1, 0], "{path:?}");
    // Zombies walk on the ground of the pool.
    let (path, _) = way_from(&w, "zombie", [0, -6, 0], [3, -6, 0]);
    assert!(path.iter().all(|p| p[1] == -6), "{path:?}");
}

#[test]
fn striders_walk_on_lava() {
    let mut w = TestWorld::default();
    for (x, z) in (1..=8).flat_map(|x| (-30..=30).map(move |z| (x, z))) {
        w.blocks.insert([x, -1, z], state("lava"));
    }
    assert!(way(&w, "strider", [6, 0, 0]).0.len() > 4);
    assert!(!way(&w, "cow", [6, 0, 0]).1);
}

#[test]
fn a_wanted_block_in_the_air_means_the_ground_below() {
    let w = TestWorld::default();
    let mut e = mob("cow", [0, 0, 0]);
    let path = plan(&mut e, &w, [4, 5, 0], 0).unwrap();
    assert_eq!((path.target, path.reached), ([4, 0, 0], true));
    let path = plan(&mut e, &w, [4, -3, 0], 0).unwrap();
    assert_eq!(path.target, [4, 0, 0]);
    e.on_ground = false;
    assert!(plan(&mut e, &w, [4, 0, 0], 0).is_none());
}

#[test]
fn the_first_of_several_targets_wins() {
    let w = TestWorld::default();
    let mut e = mob("villager", [0, 0, 0]);
    let (path, hit) = plan_any(&mut e, &w, &[[9, 0, 0], [0, 0, 3]], 0).unwrap();
    assert_eq!((hit, path.target), (Some(1), [0, 0, 3]));
    assert!(reaches_from(&e, &w, Vec3::new(5.5, 0.0, 0.5), [9, 0, 0], 1));
}

#[test]
fn a_changed_block_brings_a_new_plan() {
    let mut w = TestWorld::default();
    let mut e = mob("cow", [0, 0, 0]);
    assert!(move_to(&mut e, &w, Vec3::new(8.5, 0.0, 0.5), 1.0));
    let nav = &e.m().nav;
    assert!(nav.passes_by(Vec3::new(0.5, 0.0, 0.5), [4, 0, 0]));
    assert!(!nav.passes_by(Vec3::new(0.5, 0.0, 0.5), [4, 0, 30]));
    w.blocks.insert([4, 0, 0], state("stone"));
    w.blocks.insert([4, 1, 0], state("stone"));
    assert!(e.m().nav.debug_path().0.contains(&[4, 0, 0]));
    e.m().nav.plan_again();
    e.m().nav.last_plan = 0;
    assert!(!e.m().nav.passes_by(Vec3::ZERO, [4, 0, 0]));
}

#[test]
fn a_stuck_mob_gives_up() {
    let w = TestWorld::default();
    let mut e = mob("cow", [0, 0, 0]);
    assert!(move_to(&mut e, &w, Vec3::new(8.5, 0.0, 0.5), 1.0));
    e.m().speed = 0.25;
    for _ in 0..=STUCK_EVERY + 2 {
        tick(&mut e, &w);
    }
    assert!(e.m().nav.is_done());
}

// Reads numbers off a line.
struct Words<'a>(std::str::SplitWhitespace<'a>);

impl Words<'_> {
    fn int(&mut self) -> Option<i32> {
        self.0.next()?.parse().ok()
    }

    fn flag(&mut self) -> bool {
        self.int() == Some(1)
    }

    fn pos(&mut self) -> Option<[i32; 3]> {
        Some([self.int()?, self.int()?, self.int()?])
    }
}

// The path a mob of the comparison file plans and the path vanilla planned.
fn both(w: &TestWorld, words: &mut Words) -> (Option<Path>, Option<Path>) {
    let name = words.0.next().unwrap();
    let at = words.pos().unwrap();
    let mut e = mob(name.strip_prefix("minecraft:").unwrap(), at);
    if e.m().x.size > 1 {
        e.set_cube_size(1);
    }
    e.rng = Rng::new(7);
    (e.in_water, e.in_lava) = (words.flag(), words.flag());
    let nav = &mut e.m().nav;
    (nav.floats, nav.opens_doors, nav.passes_doors) = (words.flag(), words.flag(), words.flag());
    nav.effort = words.int().unwrap() as f32;
    let (to, reach) = (words.pos().unwrap(), words.int().unwrap());
    let ours = plan(&mut e, w, to, reach);
    let Some(reached) = words.int() else {
        return (ours, None);
    };
    let mut vanilla = Path {
        target: words.pos().unwrap(),
        reached: reached == 1,
        ..Path::default()
    };
    while let Some(p) = words.pos() {
        vanilla.nodes.push(p);
        vanilla.kinds.push(path::numbered(words.int().unwrap()));
    }
    (ours, Some(vanilla))
}

#[test]
fn paths_match_vanilla() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generated/oracle/worldgen/paths.txt"
    );
    let Ok(text) = std::fs::read_to_string(file) else {
        magnetite_data::skip_test("no vanilla paths to compare with");
        return;
    };
    let mut w = TestWorld::default();
    let (mut wrong, mut all) = (Vec::new(), 0);
    for line in text.lines() {
        let mut words = Words(line.split_whitespace());
        if words.0.next() == Some("world") {
            w = TestWorld::default();
            while let Some(p) = words.pos() {
                w.blocks.insert(p, words.int().unwrap() as u32);
            }
            continue;
        }
        let (ours, vanilla) = both(&w, &mut words);
        all += 1;
        if ours != vanilla {
            wrong.push(format!("{line}\n  ours {ours:?}"));
        }
    }
    assert!(all > 1000);
    assert!(
        wrong.is_empty(),
        "{} of {all} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
