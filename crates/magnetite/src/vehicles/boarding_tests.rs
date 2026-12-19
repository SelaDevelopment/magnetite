// Who gets on what in a running game.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use magnetite_entity::{Column, Effect, Vec3, VehicleOp};
use magnetite_protocol::packets::play::{RemoveMobEffect, UpdateMobEffect};
use magnetite_protocol::{Decode, Packet, read_varint};

fn run(s: &mut TestServer, line: &str) -> String {
    s.game.run_console_capture(line).1
}

// Summons something next to the player and returns its id.
fn near(s: &mut TestServer, kind: &str, y: i32) -> i32 {
    let at = [6.5, f64::from(y), 6.5];
    s.game.summon(kind, at).expect("an entity");
    *of_kind(s, kind).last().expect("its id")
}

fn board(s: &mut TestServer, passenger: i32, vehicle: i32, force: bool) -> bool {
    let op = VehicleOp::Mount {
        passenger,
        vehicle,
        force,
    };
    s.game.apply_effects(vec![Effect::Vehicle(op)]);
    s.game.ent(passenger).and_then(|e| e.vehicle) == Some(vehicle)
}

#[test]
fn a_goat_that_joins_a_player_in_a_boat_counts_for_the_player() {
    let (mut s, id, y) = world("board-goat");
    let boat = near(&mut s, "minecraft:oak_boat", y);
    let goat = near(&mut s, "minecraft:goat", y);
    s.tick();
    assert!(board(&mut s, id, boat, false) && board(&mut s, goat, boat, false));
    let test = "execute if entity @a[advancements={husbandry/ride_a_boat_with_a_goat=true}]";
    (0..3).for_each(|_| s.tick());
    let out = run(&mut s, test);
    assert!(out.contains("passed"), "{out}");
}

#[test]
fn bosses_stay_out_of_boats_and_jockeys_get_in() {
    let (mut s, _, y) = world("board-who");
    let boat = near(&mut s, "minecraft:oak_boat", y);
    let wither = near(&mut s, "minecraft:wither", y);
    assert!(!board(&mut s, wither, boat, false) && board(&mut s, wither, boat, true));
    let boat = near(&mut s, "minecraft:birch_boat", y);
    let [chicken, rider] = ["minecraft:chicken", "minecraft:pig"].map(|k| near(&mut s, k, y));
    assert!(board(&mut s, rider, chicken, false) && board(&mut s, chicken, boat, false));
}

#[test]
fn nobody_boards_a_boat_under_water() {
    let (mut s, _, y) = world("board-wet");
    run(&mut s, &format!("fill 4 {y} 4 9 {} 9 water", y + 3));
    let boat = near(&mut s, "minecraft:oak_boat", y);
    let pig = near(&mut s, "minecraft:pig", y);
    assert!(!board(&mut s, pig, boat, false));
    run(&mut s, &format!("fill 4 {y} 4 9 {} 9 air", y + 3));
    assert!(board(&mut s, pig, boat, false));
}

#[test]
fn a_mob_that_gets_on_drops_its_lead() {
    let (mut s, id, y) = world("board-lead");
    let boat = near(&mut s, "minecraft:oak_boat", y);
    let pig = near(&mut s, "minecraft:pig", y);
    let e = s.game.entities.get_mut(pig).expect("a pig");
    e.leash_to(id, &mut Vec::new());
    assert!(board(&mut s, pig, boat, false));
    assert_eq!(s.game.ent(pig).expect("a pig").leash, None);
}

// The effect packets about one entity.
fn effects(s: &mut TestServer, of: i32) -> (Vec<UpdateMobEffect>, Vec<i32>) {
    let (mut given, mut gone) = (Vec::new(), Vec::new());
    for p in s.packets(0) {
        let mut r = &p[..];
        match read_varint(&mut r) {
            Ok(id) if id == UpdateMobEffect::ID => given.extend(UpdateMobEffect::decode(&mut r)),
            Ok(id) if id == RemoveMobEffect::ID => {
                let p = RemoveMobEffect::decode(&mut r).expect("a packet");
                gone.extend((p.entity_id == of).then_some(p.effect));
            }
            _ => {}
        }
    }
    given.retain(|p| p.entity_id == of);
    (given, gone)
}

#[test]
fn riders_see_the_effects_of_their_mount() {
    let (mut s, id, y) = world("board-effects");
    let horse = near(&mut s, "minecraft:horse", y);
    run(&mut s, "data merge entity @e[type=horse,limit=1] {Tame:1b}");
    run(&mut s, "effect give @e[type=horse] jump_boost 60 2");
    s.tick();
    assert!(effects(&mut s, horse).0.is_empty(), "nobody rides it");
    assert!(board(&mut s, id, horse, true));
    (0..5).for_each(|_| s.tick());
    let (given, gone) = effects(&mut s, horse);
    let levels: Vec<i32> = given.iter().map(|p| p.amplifier).collect();
    assert_eq!((levels, gone.len()), (vec![2], 0));
    run(&mut s, "effect give @e[type=horse] speed 60 1");
    s.tick();
    assert_eq!(effects(&mut s, horse).0.len(), 1);
    run(&mut s, "effect clear @e[type=horse] speed");
    s.tick();
    assert_eq!(effects(&mut s, horse).1.len(), 1);
    run(&mut s, "ride @a[limit=1] dismount");
    s.tick();
    assert_eq!(effects(&mut s, horse).1.len(), 1);
}

#[test]
fn bubble_columns_lift_mobs_to_a_limit_and_arrows_further() {
    let (mut s, _, y) = world("board-bubbles");
    let up = Column {
        at: [6, y, 6],
        down: false,
        open: true,
    };
    let mut lift = |kind: &str, from: f64| {
        let id = near(&mut s, kind, y);
        let e = s.game.entities.get_mut(id).expect("an entity");
        e.vel = Vec3::new(0.0, from, 0.0);
        let mut fx = Vec::new();
        e.ride_bubbles(up, &mut fx);
        (e.vel.y, fx.len())
    };
    assert_eq!(lift("minecraft:pig", 0.0), (0.1, 4));
    assert_eq!(lift("minecraft:pig", 1.75), (1.8, 4));
    assert_eq!(lift("minecraft:snowball", 1.75), (1.85, 4));
    assert_eq!(lift("minecraft:ender_pearl", 1.75), (1.8, 4));
    // A boat waits before it jumps.
    assert_eq!(lift("minecraft:oak_boat", 0.0).0, 0.0);
}

#[test]
fn riders_that_do_not_drive_hear_where_their_vehicle_is() {
    use magnetite_protocol::packets::play::{EntityPosRot, EntityVec3, MoveVehicle, MoveVehicleIn};
    let (mut s, id, y) = world("board-passenger");
    let cart = near(&mut s, "minecraft:minecart", y);
    assert!(board(&mut s, id, cart, true));
    let e = s.game.entities.get_mut(id).expect("a player");
    e.player_mut().expect("a player").awaiting_teleport = None;
    (0..21).for_each(|_| s.tick());
    let at = s.game.ent(cart).expect("a cart").pos;
    let go = |s: &mut TestServer, x: f64| {
        s.drain();
        crate::menu_asks::tests::run(s, id, &|| (), &|ctx| {
            let pos = EntityVec3 {
                x,
                y: at.y,
                z: at.z,
            };
            let to = EntityPosRot {
                pos,
                yaw: 0.0,
                pitch: 0.0,
            };
            let packet = MoveVehicleIn {
                to,
                on_ground: true,
            };
            crate::menu_asks::tests::send(ctx, &packet);
        });
        crate::menu_asks::tests::got::<MoveVehicle>(s).len()
    };
    let heard = [go(&mut s, at.x), go(&mut s, at.x), go(&mut s, at.x + 3.0)];
    assert_eq!(heard, [1, 0, 1]);
    assert_eq!(s.game.ent(cart).expect("a cart").pos, at);
}
