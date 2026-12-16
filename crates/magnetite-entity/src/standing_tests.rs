// Unit tests of the places beside beds and respawn anchors.

use super::*;
use crate::physics::tests::TestWorld;
use magnetite_data::entities;

const HEAD: [i32; 3] = [0, 1, 0];

fn world() -> TestWorld {
    TestWorld {
        floor: 1,
        ..Default::default()
    }
}

fn state(name: &str, props: &[(&str, &str)]) -> u32 {
    blocks::by_name(name).unwrap().state_with(props).unwrap()
}

fn put(w: &mut TestWorld, at: [i32; 3], state: u32) {
    w.blocks.insert(at, state);
}

// A bed with its head at a block and its foot south of it.
fn bed(w: &mut TestWorld, head: [i32; 3]) {
    let half = |part| state("red_bed", &[("facing", "north"), ("part", part)]);
    put(w, head, half("head"));
    put(w, [head[0], head[1], head[2] + 1], half("foot"));
}

fn find(w: &TestWorld, yaw: f32) -> Option<[f64; 3]> {
    let kind = entities::by_name("minecraft:player").unwrap();
    let standing = Standing {
        view: w,
        kind,
        inside: &|_| true,
    };
    standing
        .beside_bed(HEAD, "north", yaw)
        .map(|v| v.to_array())
}

fn anchor(w: &TestWorld) -> Option<[f64; 3]> {
    let kind = entities::by_name("minecraft:player").unwrap();
    let standing = Standing {
        view: w,
        kind,
        inside: &|_| true,
    };
    standing.beside_anchor(HEAD).map(|v| v.to_array())
}

#[test]
fn sleepers_get_up_on_the_side_they_do_not_face() {
    let mut w = world();
    bed(&mut w, HEAD);
    // Yaw 90 looks west and yaw 270 looks east.
    assert_eq!(find(&w, 90.0), Some([1.5, 1.0, 0.5]));
    assert_eq!(find(&w, 270.0), Some([-0.5, 1.0, 0.5]));
}

#[test]
fn dangerous_places_come_last() {
    let mut w = world();
    bed(&mut w, HEAD);
    let magma = state("magma_block", &[]);
    for x in -2..=2 {
        for z in -2..=3 {
            put(&mut w, [x, 0, z], magma);
        }
    }
    put(&mut w, [-1, 0, 2], state("stone", &[]));
    assert_eq!(find(&w, 90.0), Some([-0.5, 1.0, 2.5]));
    put(&mut w, [-1, 0, 2], magma);
    // The bed itself is safe to stand on.
    assert_eq!(find(&w, 90.0), Some([0.5, 1.5625, 0.5]));
    put(&mut w, [0, 3, 0], state("stone", &[]));
    put(&mut w, [0, 3, 1], state("stone", &[]));
    assert_eq!(find(&w, 90.0), Some([1.5, 1.0, 0.5]));
}

#[test]
fn walled_in_beds_have_no_place() {
    let mut w = world();
    bed(&mut w, HEAD);
    let stone = state("stone", &[]);
    for x in -1..=1 {
        for z in -1..=2 {
            for y in 1..=3 {
                if x != 0 || !(0..=1).contains(&z) || y > 1 {
                    put(&mut w, [x, y, z], stone);
                }
            }
        }
    }
    assert_eq!(find(&w, 90.0), None);
}

#[test]
fn bunk_beds_try_the_ground_before_the_mattress() {
    let mut w = TestWorld {
        floor: 0,
        ..Default::default()
    };
    bed(&mut w, HEAD);
    bed(&mut w, [0, 0, 0]);
    assert_eq!(find(&w, 90.0), Some([1.5, 0.0, 0.5]));
}

#[test]
fn anchors_try_every_side_and_their_top() {
    let mut w = world();
    put(&mut w, HEAD, state("respawn_anchor", &[("charges", "1")]));
    assert_eq!(anchor(&w), Some([0.5, 1.0, -0.5]));
    let stone = state("stone", &[]);
    for x in -1..=1 {
        for z in -1..=1 {
            for y in 1..=4 {
                if (x, z) != (0, 0) {
                    put(&mut w, [x, y, z], stone);
                }
            }
        }
    }
    assert_eq!(anchor(&w), Some([0.5, 2.0, 0.5]));
}

#[test]
fn places_outside_the_border_do_not_count() {
    let mut w = world();
    bed(&mut w, HEAD);
    let kind = entities::by_name("minecraft:player").unwrap();
    let standing = Standing {
        view: &w,
        kind,
        inside: &|b| b.max.x < 0.0,
    };
    let at = standing.beside_bed(HEAD, "north", 90.0).unwrap();
    assert!(at.x < 0.0, "{at:?}");
}
