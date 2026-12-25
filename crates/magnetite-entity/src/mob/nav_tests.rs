// Unit tests of the ways mobs find and follow.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;

fn state(name: &str) -> u32 {
    blocks::default_state(name).unwrap()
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
