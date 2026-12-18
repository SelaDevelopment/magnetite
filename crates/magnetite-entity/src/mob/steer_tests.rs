// Unit tests of riders that lead their mount.

use super::*;
use crate::entity::{Effect, Entity};
use crate::math::{Rng, Vec3};
use crate::mob::nav;
use crate::mob::new_mob;
use crate::mob::path::Walker;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use std::convert::Infallible;

fn mob(id: i32, name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("type");
    let mut e = new_mob(id, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).expect("mob");
    e.on_ground = true;
    e
}

// A zombie on a zombie horse.
fn pair() -> (Entity<Infallible>, Entity<Infallible>) {
    let (mut rider, mut mount) = (mob(1, "minecraft:zombie"), mob(2, "minecraft:zombie_horse"));
    rider.vehicle = Some(2);
    rider.on_ground = false;
    rider.pos.y = 1.5;
    mount.passengers = vec![1];
    mount.set_led(true);
    (rider, mount)
}

#[test]
fn slimes_and_raiders_on_ravagers_lead_nobody() {
    let kind = |n| magnetite_data::entities::by_name(&format!("minecraft:{n}")).expect("type");
    assert!(leads(kind("zombie"), kind("chicken")));
    assert!(leads(kind("skeleton"), kind("spider")));
    assert!(!leads(kind("slime"), kind("spider")));
    assert!(!leads(kind("pillager"), kind("ravager")));
    assert!(leads(kind("zombie"), kind("ravager")));
}

#[test]
fn a_rider_plans_with_the_body_of_its_mount() {
    let w = TestWorld::default();
    let (mut rider, mut mount) = pair();
    let wide = |e: &Entity<Infallible>| Walker::of(e, &w).size[0];
    let plans = |e: &mut Entity<Infallible>| {
        fake::listen();
        fake::fired();
        assert!(nav::move_to(e, &w, Vec3::new(8.5, 0.0, 0.5), 1.0));
        let heard = fake::fired()
            .into_iter()
            .find(|(id, _)| *id == ids::PATHFIND);
        fake::read(&heard.expect("an event").1).int()
    };
    assert_eq!((wide(&rider), plans(&mut rider)), (1, Some(1)));
    rider.steer(&mut mount);
    rider.mob_mut().expect("a mob").nav.stop();
    assert_eq!((wide(&rider), plans(&mut rider)), (2, Some(2)));
    assert_eq!(Walker::of(&rider, &w).pos, mount.pos);
    rider.vehicle = None;
    assert_eq!(wide(&rider), 1);
}

#[test]
fn a_mount_walks_where_its_rider_wants_to_go() {
    let w = TestWorld::default();
    let (mut rider, mut mount) = pair();
    assert!(nav::move_to(&mut rider, &w, Vec3::new(8.5, 0.0, 0.5), 1.4));
    rider.steer(&mut mount);
    assert!(rider.leads_mount());
    let mut fx: Vec<Effect> = Vec::new();
    for _ in 0..200 {
        mount.tick_mob(&w, &mut fx);
        rider.pos = mount.pos + Vec3::new(0.0, 1.5, 0.0);
        rider.steer(&mut mount);
    }
    assert!(mount.pos.x > 6.0, "it stopped at {:?}", mount.pos);
    assert!(rider.m().nav.is_done(), "the rider knows they arrived");
}

#[test]
fn a_rider_that_stops_stops_the_mount() {
    let w = TestWorld::default();
    let (mut rider, mut mount) = pair();
    nav::move_to(&mut rider, &w, Vec3::new(8.5, 0.0, 0.5), 1.0);
    rider.steer(&mut mount);
    assert!(!mount.m().nav.is_done());
    rider.m().nav.stop();
    rider.steer(&mut mount);
    assert!(mount.m().nav.is_done());
    mount.set_led(false);
    nav::move_to(&mut mount, &w, Vec3::new(8.5, 0.0, 0.5), 1.0);
    assert!(!mount.m().nav.is_done(), "it walks on its own again");
}
