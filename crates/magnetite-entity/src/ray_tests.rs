// Unit tests of rays through blocks.

use super::*;
use crate::physics::tests::TestWorld;
use crate::physics::{clip_blocks, clip_blocks_for};
use magnetite_data::blocks;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn put(w: &mut TestWorld, at: [i32; 3], name: &str) {
    let state = blocks::default_state(name).expect("a block");
    w.blocks.insert(at, state);
}

#[test]
fn a_ray_that_only_touches_the_floor_meets_nothing() {
    let w = TestWorld::default();
    for (from, to) in [
        (v(0.3, 1.8, 0.3), v(2.5, 0.0, 2.5)),
        (v(2.5, 0.0, 2.5), v(0.3, 1.8, 0.3)),
        (v(0.3, 0.0, 0.3), v(5.5, 0.0, 2.5)),
        (v(1.0, 0.0, 1.0), v(1.0, 0.0, 4.0)),
    ] {
        assert_eq!(clip_blocks(&w, from, to), None, "{from:?} {to:?}");
    }
    let deeper = clip_blocks(&w, v(0.5, 1.0, 0.5), v(0.5, -1.0, 0.5));
    assert_eq!(deeper, Some(0.5));
}

#[test]
fn a_ray_names_the_side_it_enters() {
    let mut w = TestWorld::default();
    put(&mut w, [2, 1, 0], "stone");
    for (from, normal, plane) in [
        (v(0.5, 1.5, 0.5), v(-1.0, 0.0, 0.0), 2.0),
        (v(4.5, 1.5, 0.5), v(1.0, 0.0, 0.0), 3.0),
        (v(2.5, 3.5, 0.5), v(0.0, 1.0, 0.0), 2.0),
        (v(2.5, 1.5, -2.5), v(0.0, 0.0, -1.0), 0.0),
    ] {
        let hit = first_block(&w, from, v(2.5, 1.5, 0.5), &Shaper::NONE);
        let (hit, cell) = hit.expect("a hit");
        assert_eq!((hit.normal, hit.plane), (normal, Some(plane)));
        assert_eq!(cell, [2, 1, 0]);
    }
}

#[test]
fn a_ray_that_starts_in_a_block_meets_it_at_once() {
    let mut w = TestWorld::default();
    put(&mut w, [0, 1, 0], "stone");
    let hit = first_block(&w, v(0.5, 1.5, 0.5), v(0.5, 1.5, 6.5), &Shaper::NONE);
    let (hit, cell) = hit.expect("a hit");
    assert_eq!((hit.at, hit.plane), (0.001, None));
    assert_eq!((hit.normal, cell), (v(0.0, 0.0, -1.0), [0, 1, 0]));
}

#[test]
fn a_ray_above_the_cell_of_a_fence_passes() {
    let mut w = TestWorld::default();
    put(&mut w, [2, 0, 0], "oak_fence");
    let at = |y: f64| clip_blocks(&w, v(0.5, y, 0.5), v(4.5, y, 0.5));
    assert!(at(0.9).is_some());
    assert_eq!(at(1.2), None);
}

#[test]
fn a_ray_visits_every_cell_on_its_way() {
    let mut seen = Vec::new();
    let none: Option<()> = walk_cells(v(0.5, 0.5, 0.5), v(2.5, 1.2, 0.5), |c| {
        seen.push(c);
        None
    });
    assert_eq!(none, None);
    assert_eq!(seen, [[0, 0, 0], [1, 0, 0], [1, 1, 0], [2, 1, 0]]);
    let still: Option<()> = walk_cells(Vec3::ZERO, Vec3::ZERO, |_| Some(()));
    assert_eq!(still, None);
}

#[test]
fn powder_snow_stops_only_the_rays_of_what_falls_into_it() {
    let mut w = TestWorld::default();
    put(&mut w, [2, 1, 0], "powder_snow");
    let (from, to) = (v(0.5, 1.5, 0.5), v(4.5, 1.5, 0.5));
    let mut who = Shaper {
        entity: true,
        ..Shaper::NONE
    };
    assert_eq!(clip_blocks_for(&w, from, to, &who), None);
    who.fall_distance = 3.0;
    assert_eq!(clip_blocks_for(&w, from, to, &who), Some(0.375));
}
