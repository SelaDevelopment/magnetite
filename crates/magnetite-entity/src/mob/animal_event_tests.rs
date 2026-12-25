// Unit tests of bats and puffer fish and striders and other animals with their events.

use super::new_mob;
use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::plugin_hooks::{Answer, CANCELLED, fake, ids};

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap());
    e.on_ground = true;
    e
}

// A reader past the entity of the first event of a kind.
fn first(kind: u16) -> Answer {
    let fired = fake::fired();
    let (_, payload) = fired.iter().find(|(k, _)| *k == kind).expect("no event");
    let mut r = fake::read(payload);
    r.int();
    r.str();
    for _ in 0..3 {
        r.double();
    }
    r
}

fn refuse(kind: u16) {
    fake::answer(kind, vec![CANCELLED]);
}

#[test]
fn plugins_see_and_stop_horse_jumps() {
    fake::listen();
    let mut horse = mob("horse");
    refuse(ids::HORSE_JUMP);
    horse.horse_start_jump(90, &mut Vec::new());
    assert_eq!(first(ids::HORSE_JUMP).double(), Some(1.0));
    assert!(!horse.immobile());
    fake::clear_answers();
    horse.horse_start_jump(0, &mut Vec::new());
    assert!(!horse.immobile());
    horse.horse_start_jump(45, &mut Vec::new());
    assert!(horse.immobile(), "it rears for the jump");
    assert!((first(ids::HORSE_JUMP).double().unwrap() - 0.6).abs() < 1e-6);
}
