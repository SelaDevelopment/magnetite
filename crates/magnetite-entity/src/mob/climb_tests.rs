// Unit tests of mobs that climb.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live};

// Pushes a mob along the z axis.
fn push(e: &mut Entity<()>, w: &Meadow, ticks: u32) {
    let mut fx = Vec::new();
    e.yaw = 0.0;
    for _ in 0..ticks {
        e.m().speed = 0.3;
        e.travel(w, Vec3::new(0.0, 0.0, 1.0), 1, &mut fx);
        e.feel_wall();
    }
}

fn walled(block: &str, high: i32) -> Meadow {
    let mut w = Meadow::default();
    for y in 0..high {
        w.put([0, y, 1], block);
    }
    w
}

#[test]
fn spiders_climb_walls_and_cows_do_not() {
    let w = walled("stone", 4);
    let mut spider = animal("spider", Vec3::new(0.5, 0.0, -0.5), 3);
    push(&mut spider, &w, 20);
    assert!(
        spider.on_climbable(&w) && spider.pos.y > 1.0,
        "{:?}",
        spider.pos
    );
    push(&mut spider, &w, 60);
    assert!(spider.pos.z > 1.0, "it gets over the wall {:?}", spider.pos);
    assert!(!spider.on_climbable(&w));
    let mut cow = animal("cow", HOME, 3);
    push(&mut cow, &w, 40);
    assert!(cow.pos.y < 0.1, "{:?}", cow.pos);
}

#[test]
fn ladders_hold_mobs_but_not_horses() {
    let mut w = walled("stone", 9);
    for y in 0..9 {
        w.put([0, y, 0], "ladder");
    }
    let mut cow = animal("cow", Vec3::new(0.5, 7.0, 0.3), 3);
    (cow.vel.y, cow.on_ground, cow.fall_distance) = (-1.0, false, 20.0);
    let mut fx = Vec::new();
    cow.travel(&w, Vec3::ZERO, 1, &mut fx);
    assert!((cow.pos.y - 6.85).abs() < 1.0e-6, "{:?}", cow.pos);
    assert!(cow.fall_distance < 1.0);
    let before = cow.pos.y;
    push(&mut cow, &w, 20);
    assert!(cow.pos.y > before + 1.0, "{:?}", cow.pos);
    let horse = animal("horse", HOME, 3);
    assert!(!horse.on_climbable(&w));
}

#[test]
fn only_a_trapdoor_that_goes_on_from_its_ladder_holds() {
    let trapdoor = |facing: &str, open: &str| {
        let b = blocks::by_name("oak_trapdoor").expect("a trapdoor");
        b.state_with(&[("facing", facing), ("open", open)])
            .expect("a state")
    };
    let cow = animal("cow", Vec3::new(0.5, 1.0, 0.5), 3);
    let mut w = Meadow::default();
    w.put([0, 0, 0], "ladder");
    let facing = prop(blocks::default_state("ladder").expect("a ladder"), "facing");
    let facing = facing.expect("a side");
    let other = if facing == "north" { "south" } else { "north" };
    for (side, open, held) in [
        (facing, "true", true),
        (facing, "false", false),
        (other, "true", false),
    ] {
        w.blocks.blocks.insert([0, 1, 0], trapdoor(side, open));
        assert_eq!(cow.on_climbable(&w), held, "{side} {open}");
    }
}

#[test]
fn foxes_climb_out_of_powder_snow_and_cows_sink() {
    let mut w = Meadow::default();
    for x in -1..=1 {
        for y in 0..2 {
            for z in -1..=1 {
                w.put([x, y, z], "powder_snow");
            }
        }
    }
    let mut fox = animal("fox", HOME, 3);
    assert!(fox.may_leave_snow(&w));
    live(&mut fox, &w, 60);
    assert!(fox.pos.y > 1.5, "{:?}", fox.pos);
    let cow = animal("cow", HOME, 3);
    assert!(!cow.may_leave_snow(&w));
}
