// What clients are told about teleports and riders.

use crate::game::test_server::TestServer;
use magnetite_entity::VehicleOp;
use magnetite_protocol::packets::play::{EntityPositionSync, MoveEntityPos, MoveEntityPosRot};
use magnetite_protocol::{Decode, Packet, read_varint};

fn sent<P: Packet + Decode>(s: &mut TestServer, i: usize) -> Vec<P> {
    let read = |p: std::sync::Arc<Vec<u8>>| {
        let mut r = p.as_slice();
        (read_varint(&mut r).ok()? == P::ID).then(|| P::decode(&mut r).expect("a packet"))
    };
    s.packets(i).into_iter().filter_map(read).collect()
}

// A calm world with players on the ground.
fn server(name: &str, players: usize) -> TestServer {
    let mut s = TestServer::new(name);
    s.game.run_console_capture("gamerule spawn_mobs false");
    s.join(0, players, false);
    for _ in 0..4 {
        s.tick();
    }
    s.game.run_console_capture("kill @e[type=!player]");
    s.tick();
    s.drain();
    s
}

fn id_of(s: &TestServer, name: &str) -> i32 {
    let mut views = s.game.views.iter();
    *views
        .find(|(_, v)| v.link.profile.name == name)
        .expect("a player")
        .0
}

fn mount(s: &mut TestServer, passenger: i32, vehicle: i32) {
    let op = VehicleOp::Mount {
        passenger,
        vehicle,
        force: true,
    };
    crate::vehicles::apply(&mut s.game, op);
    assert_eq!(
        s.game.ent(passenger).expect("a rider").vehicle,
        Some(vehicle)
    );
}

fn place(s: &TestServer, id: i32) -> [f64; 3] {
    s.game.ent(id).expect("an entity").pos.to_array()
}

#[test]
fn riders_follow_a_teleported_player_at_once() {
    let mut s = server("teleport-riders", 1);
    let id = id_of(&s, "p0");
    let [x, y, z] = place(&s, id);
    let pig = s.game.summon("minecraft:pig", [x, y, z]).expect("a pig");
    let hen = s
        .game
        .summon("minecraft:chicken", [x, y, z])
        .expect("a chicken");
    mount(&mut s, pig, id);
    mount(&mut s, hen, pig);
    s.tick();
    let gap = |s: &TestServer, e: i32| {
        let (a, b) = (place(s, e), place(s, id));
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    };
    let before = [gap(&s, pig), gap(&s, hen)];
    s.game
        .run_console_capture(&format!("tp @a {x} {} {}", y + 6.0, z + 12.0));
    for (e, was) in [(pig, before[0]), (hen, before[1])] {
        let now = gap(&s, e);
        let off = (0..3).map(|i| (now[i] - was[i]).abs()).fold(0.0, f64::max);
        assert!(off < 1.0e-6, "{was:?} {now:?}");
    }
}

#[test]
fn clients_place_riders_by_their_vehicle() {
    let mut s = server("teleport-track", 1);
    let id = id_of(&s, "p0");
    let [x, y, z] = place(&s, id);
    let pig = s
        .game
        .summon("minecraft:pig", [x + 2.0, y, z])
        .expect("a pig");
    let hen = s
        .game
        .summon("minecraft:chicken", [x + 2.0, y, z])
        .expect("a chicken");
    for _ in 0..3 {
        s.tick();
    }
    mount(&mut s, hen, pig);
    s.drain();
    for step in 1..=8 {
        let to = x + 2.0 + f64::from(step) * 0.5;
        s.game
            .run_console_capture(&format!("tp @e[type=pig] {to} {y} {z}"));
        s.tick();
    }
    let packets = s.packets(0);
    let of = |wanted: i32| {
        packets
            .iter()
            .filter(|p| {
                let mut r = p.as_slice();
                let kind = read_varint(&mut r).expect("an id");
                let moves = [
                    MoveEntityPos::ID,
                    MoveEntityPosRot::ID,
                    EntityPositionSync::ID,
                ];
                moves.contains(&kind) && read_varint(&mut r).ok() == Some(wanted)
            })
            .count()
    };
    assert!(of(pig) >= 8);
    assert_eq!(of(hen), 0);

    // Off the vehicle the client gets the whole position first.
    assert!(crate::vehicles::unseat(&mut s.game, hen));
    s.drain();
    for _ in 0..4 {
        s.tick();
    }
    let packets = s.packets(0);
    let first = packets.iter().find_map(|p| {
        let mut r = p.as_slice();
        let kind = read_varint(&mut r).ok()?;
        let moves = [
            MoveEntityPos::ID,
            MoveEntityPosRot::ID,
            EntityPositionSync::ID,
        ];
        (moves.contains(&kind) && read_varint(&mut r).ok()? == hen).then_some(kind)
    });
    assert_eq!(first, Some(EntityPositionSync::ID));
}

#[test]
fn players_are_shown_in_the_chunk_they_are_in() {
    let mut s = server("teleport-chunk", 2);
    let walker = id_of(&s, "p1");
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    let from = place(&s, walker);
    // Across a chunk border in one go.
    let to = [from[0] + 16.0, from[1], from[2]];
    s.game
        .run_console_capture(&format!("tp p1 {} {} {}", to[0], to[1], to[2]));
    s.tick();
    let told = sent::<EntityPositionSync>(&mut s, 0);
    let there = told
        .iter()
        .find(|p| p.id == walker)
        .expect("a whole position");
    assert_eq!([there.x, there.y, there.z], to);
}
