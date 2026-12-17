// What clients are told about teleports and riders.

use crate::game::test_server::TestServer;
use magnetite_entity::{Vec3, VehicleOp};
use magnetite_protocol::packets::play::{
    EntityPositionSync, MoveEntityPos, MoveEntityPosRot, MoveEntityRot, PlayerPosition,
    ProjectilePower, SetEntityMotion, TeleportEntity, relative,
};
use magnetite_protocol::{Decode, Packet, read_varint};

const EVERY_AXIS: i32 = relative::X | relative::Y | relative::Z;
const EVERY_SPEED: i32 = relative::DELTA_X | relative::DELTA_Y | relative::DELTA_Z;
const BOTH_TURNS: i32 = relative::YAW | relative::PITCH;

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
fn commands_tell_players_what_they_move_along() {
    let mut s = server("teleport-axes", 1);
    let id = id_of(&s, "p0");
    let [x, y, z] = place(&s, id);
    s.game
        .run_console_capture("execute as @a at @s run tp @s ~ ~3 ~5 ~90 ~");
    let told = sent::<PlayerPosition>(&mut s, 0).pop().expect("a teleport");
    assert_eq!(told.relative, EVERY_AXIS | EVERY_SPEED | BOTH_TURNS);
    let p = told.pos;
    assert_eq!([p.x, p.y, p.z], [0.0, 3.0, 5.0]);
    assert_eq!([p.yaw, p.pitch], [90.0, 0.0]);
    assert_eq!(place(&s, id), [x, y + 3.0, z + 5.0]);
    assert_eq!(s.game.ent(id).expect("a player").yaw, 90.0);

    s.game
        .run_console_capture("execute as @a at @s run tp @s 4 ~ 6 10 20");
    let told = sent::<PlayerPosition>(&mut s, 0).pop().expect("a teleport");
    assert_eq!(told.relative, relative::Y | relative::DELTA_Y);
    let p = told.pos;
    assert_eq!([p.x, p.y, p.z], [4.5, 0.0, 6.5]);
    assert_eq!([p.yaw, p.pitch], [10.0, 20.0]);

    // Without a rotation the view stays as it is.
    s.game.run_console_capture("tp @a 1.5 90 2.5");
    let told = sent::<PlayerPosition>(&mut s, 0).pop().expect("a teleport");
    assert_eq!(told.relative, BOTH_TURNS);
    assert_eq!([told.pos.yaw, told.pos.pitch], [0.0, 0.0]);
    let e = s.game.ent(id).expect("a player");
    assert_eq!([e.yaw, e.pitch], [10.0, 20.0]);
}

#[test]
fn drivers_hear_where_their_boat_went() {
    let mut s = server("teleport-boat", 2);
    let (driver, guest) = (id_of(&s, "p0"), id_of(&s, "p1"));
    let [x, y, z] = place(&s, driver);
    let boat = s
        .game
        .summon("minecraft:oak_boat", [x, y, z])
        .expect("a boat");
    mount(&mut s, driver, boat);
    mount(&mut s, guest, boat);
    s.drain();
    s.game
        .run_console_capture("execute as @e[type=oak_boat] at @s run tp @s ~ ~2 ~");
    let mut hears = |i| {
        let mut all = sent::<TeleportEntity>(&mut s, i);
        all.retain(|t| t.id == boat);
        assert_eq!(all.len(), 1);
        let t = all.remove(0);
        (t.relatives, t.pos.y)
    };
    assert_eq!(
        hears(0),
        (EVERY_AXIS | EVERY_SPEED | BOTH_TURNS, 2.0),
        "the driver moves the boat itself"
    );
    assert_eq!(hears(1), (0, y + 2.0));
    assert!(place(&s, driver)[1] > y + 1.0);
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

// Ids of the packets about one entity in order.
fn about(s: &mut TestServer, entity: i32) -> Vec<i32> {
    let read = |p: &std::sync::Arc<Vec<u8>>| {
        let mut r = p.as_slice();
        let kind = read_varint(&mut r).ok()?;
        (read_varint(&mut r).ok()? == entity).then_some(kind)
    };
    s.packets(0).iter().filter_map(read).collect()
}

// Something high above the player that already has trackers.
fn aloft(s: &mut TestServer, kind: &str, vel: Vec3) -> i32 {
    let [x, y, z] = place(s, id_of(s, "p0"));
    let id = s
        .game
        .summon(kind, [x + 3.0, y + 40.0, z])
        .expect("an entity");
    s.game.entities.get_mut(id).expect("an entity").vel = vel;
    s.tick();
    s.drain();
    id
}

#[test]
fn things_clients_simulate_jump_to_where_they_were_put() {
    let mut s = server("teleport-things", 1);
    let item = aloft(&mut s, "minecraft:tnt", Vec3::ZERO);
    let pig = aloft(&mut s, "minecraft:pig", Vec3::ZERO);
    for (id, name, wanted, other) in [
        (item, "tnt", TeleportEntity::ID, EntityPositionSync::ID),
        (pig, "pig", EntityPositionSync::ID, TeleportEntity::ID),
    ] {
        s.game.run_console_capture(&format!(
            "execute as @e[type={name}] at @s run tp @s ~2 ~ ~"
        ));
        s.drain();
        s.tick();
        let told = about(&mut s, id);
        assert!(told.contains(&wanted), "{name}: {told:?}");
        assert!(!told.contains(&other), "{name}: {told:?}");
    }
}

#[test]
fn arrows_always_show_where_they_point() {
    let mut s = server("teleport-arrow", 1);
    let arrow = aloft(&mut s, "minecraft:arrow", Vec3::new(0.2, 0.3, 0.0));
    let mut told = Vec::new();
    for _ in 0..40 {
        s.tick();
        told.extend(about(&mut s, arrow));
    }
    assert!(told.contains(&MoveEntityPosRot::ID), "{told:?}");
    for lone in [MoveEntityPos::ID, MoveEntityRot::ID] {
        assert!(!told.contains(&lone), "{told:?}");
    }
}

#[test]
fn fireballs_tell_their_power_with_their_speed() {
    let mut s = server("teleport-fireball", 1);
    let ball = aloft(&mut s, "minecraft:fireball", Vec3::new(0.1, 0.0, 0.0));
    let mut told = Vec::new();
    for _ in 0..30 {
        s.tick();
        told.extend(about(&mut s, ball));
    }
    let of = |id: i32| told.iter().filter(|&&t| t == id).count();
    assert!(of(SetEntityMotion::ID) > 0, "{told:?}");
    assert_eq!(of(SetEntityMotion::ID), of(ProjectilePower::ID));
}
