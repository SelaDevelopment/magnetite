// Pushes, leads and dyes through the fake hooks.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;
use crate::plugin_hooks::{CANCELLED, fake};
use magnetite_data::entities;

fn zombie() -> Entity<()> {
    let kind = entities::by_name("minecraft:zombie").unwrap();
    spawned(new_mob(4, kind, Vec3::ZERO, Rng::new(1)).unwrap())
}

#[test]
fn plugins_change_and_refuse_a_push() {
    let z = zombie();
    let add = Vec3::new(0.4, 0.1, 0.0);
    let why = Push::damage(Some(9));
    assert_eq!(push(&z, why, 0.4, add), Some(add));
    fake::listen();
    // An empty answer changes nothing.
    assert_eq!(push(&z, why, 0.4, add), Some(add));
    let (_, payload) = fake::fired().pop().unwrap();
    let mut r = fake::read(&payload);
    assert_eq!(r.int(), Some(4));
    fake::answer_with(ids::KNOCKBACK, 0, |p| {
        p.vec([1.0, 2.0, 3.0]);
    });
    assert_eq!(push(&z, why, 0.4, add), Some(Vec3::new(1.0, 2.0, 3.0)));
    fake::answer(ids::KNOCKBACK, vec![CANCELLED]);
    assert_eq!(push(&z, why, 0.4, add), None);
    fake::clear_answers();
}

#[test]
fn plugins_decide_about_leads_and_colors() {
    let mut z = zombie();
    let post = zombie();
    fake::listen();
    assert!(may_leash(&z, &post, (7, 0)));
    // Nothing asks about an entity without a lead.
    fake::fired();
    assert_eq!(unleash(&z, "DISTANCE", None, true), Some(true));
    assert!(fake::fired().is_empty());
    z.leash_to(post.id, &mut Vec::new());
    fake::answer_with(ids::UNLEASH, 0, |p| {
        p.int(0);
    });
    assert_eq!(unleash(&z, "DISTANCE", None, true), Some(false));
    fake::answer(ids::UNLEASH, vec![CANCELLED]);
    assert_eq!(unleash(&z, "DISTANCE", None, true), None);
    fake::answer(ids::LEASH, vec![CANCELLED]);
    assert!(!may_leash(&z, &post, (7, 0)));
    assert_eq!(dye(&z, 7, 3), Some(3));
    fake::answer_with(ids::DYE, 0, |p| {
        p.int(14);
    });
    assert_eq!(dye(&z, 7, 3), Some(14));
    fake::answer(ids::DYE, vec![CANCELLED]);
    assert_eq!(dye(&z, 7, 3), None);
    fake::clear_answers();
}

#[test]
fn plugins_size_and_stop_the_burst_of_a_wind_charge() {
    let (at, way) = (Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
    let e: Entity<()> = spawned(crate::new_wind_charge(
        1,
        at,
        way,
        None,
        true,
        false,
        Rng::new(1),
    ));
    assert_eq!(e.burst_size(false), Some((1.2, false)));
    fake::listen();
    assert_eq!(e.burst_size(true), Some((3.0, false)));
    fake::answer(ids::EXPLOSION_PRIME, vec![CANCELLED]);
    assert_eq!(e.burst_size(false), None);
    fake::clear_answers();
}
