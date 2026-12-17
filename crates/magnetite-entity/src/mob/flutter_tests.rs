// Unit tests of flying parrots.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live};

#[test]
fn a_parrot_flies_to_where_it_wants() {
    let w = Meadow::default();
    let mut e = animal("parrot", HOME, 3);
    let to = Vec3::new(6.5, 5.0, 0.5);
    let mut high = f64::MIN;
    for _ in 0..200 {
        if nav_done(&mut e) {
            assert!(nav::move_to(&mut e, &w, to, 1.0));
        }
        live(&mut e, &w, 1);
        high = high.max(e.pos.y);
        if e.pos.distance_sqr(to) < 2.0 {
            return;
        }
    }
    panic!("it got to {:?} and up to {high}", e.pos);
}

fn nav_done(e: &mut Entity<()>) -> bool {
    e.m().nav.is_done()
}

#[test]
fn a_parrot_glides_down() {
    let w = Meadow::default();
    let falls = |name: &str| {
        let mut e = animal(name, Vec3::new(0.5, 30.0, 0.5), 3);
        e.on_ground = false;
        e.m().x.no_ai = false;
        e.m().goals = Default::default();
        live(&mut e, &w, 20);
        30.0 - e.pos.y
    };
    let (parrot, cow) = (falls("parrot"), falls("cow"));
    assert!(parrot > 0.5 && parrot < cow / 2.0, "{parrot} and {cow}");
}

#[test]
fn parrots_like_trees() {
    let mut w = Meadow::default();
    w.put([2, 1, 1], "oak_log");
    let mut e = animal("parrot", HOME, 3);
    let spot = next_spot(&mut e, &w);
    assert_eq!(spot, Some(Vec3::new(2.5, 2.0, 1.5)));
}

#[test]
fn a_sitting_parrot_stays() {
    let w = Meadow::default();
    let mut e = animal("parrot", HOME, 3);
    e.m().x.sitting = true;
    live(&mut e, &w, 600);
    assert!(e.pos.distance_sqr(HOME) < 0.01);
}
