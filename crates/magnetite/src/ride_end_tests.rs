// In process checks of rides that end when somebody leaves the world.

use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_entity::vehicle_events::sub;
use magnetite_entity::{Effect, Gone, VehicleOp};
use magnetite_world::ChunkPos;

fn seated(name: &str, told: bool) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    let at = [2.5, 100.0, 2.5];
    let vehicle = s.game.summon("minecraft:spider", at).expect("spider");
    let passenger = s.game.summon("minecraft:skeleton", at).expect("skeleton");
    fake::listen();
    fake::fired();
    let op = if told {
        VehicleOp::Mount {
            passenger,
            vehicle,
            force: true,
        }
    } else {
        VehicleOp::Seat { passenger, vehicle }
    };
    s.game.apply_effects(vec![Effect::Vehicle(op)]);
    let rider = s.game.entities.get(passenger).expect("skeleton");
    assert_eq!(rider.vehicle, Some(vehicle));
    (s, vehicle, passenger)
}

// What plugins heard about rides since the last look.
fn rides() -> Vec<i32> {
    let fired = fake::fired().into_iter();
    fired
        .filter(|(k, _)| *k == ids::VEHICLE)
        .filter_map(|(_, p)| fake::read(&p).int())
        .collect()
}

#[test]
fn a_mob_that_spawns_in_its_seat_asks_nobody() {
    let (_s, _, _) = seated("ride-seat", false);
    assert!(rides().is_empty());
    let (_s, _, _) = seated("ride-mount", true);
    assert_eq!(rides(), [sub::ENTER]);
}

#[test]
fn a_rider_or_mount_that_dies_ends_the_ride_with_an_exit() {
    let (mut s, vehicle, rider) = seated("ride-rider-gone", false);
    s.game.remove_entity(rider, Gone::Death);
    assert_eq!(rides(), [sub::EXIT]);
    let left = s.game.entities.get(vehicle).expect("spider");
    assert!(left.passengers.is_empty());
    let (mut s, vehicle, rider) = seated("ride-mount-gone", false);
    s.game.remove_entity(vehicle, Gone::Death);
    assert_eq!(rides(), [sub::EXIT]);
    assert_eq!(s.game.entities.get(rider).map(|r| r.vehicle), Some(None));
}

#[test]
fn a_mount_that_unloads_keeps_its_riders() {
    let (mut s, vehicle, _) = seated("ride-unload", false);
    s.game.remove_entity(vehicle, Gone::Unload);
    assert!(rides().is_empty());
}
