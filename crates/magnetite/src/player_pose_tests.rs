// In process checks of the poses other clients see and the room a pose leaves.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_entity::Vec3;
use magnetite_protocol::packets::play::SetEntityData;
use magnetite_protocol::{Decode, Packet};

// Two players next to each other on the flat world, the first one is tested.
fn world(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(&format!("pose-{name}"));
    s.join(0, 2, false);
    for _ in 0..3 {
        s.tick();
    }
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    for &id in &ids {
        let e = s.game.entities.get_mut(id).expect("player");
        e.player_mut().expect("player").awaiting_teleport = None;
    }
    s.game.run_console_capture("gamemode survival @a");
    s.tick();
    s.drain();
    let uuid = magnetite_net::offline_uuid("p0");
    let first = ids
        .into_iter()
        .find(|&id| s.game.entities.get(id).is_some_and(|e| e.uuid == uuid));
    (s, first.expect("the first player"))
}

fn hold(s: &mut TestServer, id: i32, bit: i64, on: bool) {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player().expect("player").host.set_flag(bit, on);
}

// The last flags and pose a client got for an entity.
fn seen(s: &mut TestServer, index: usize, id: i32) -> (Option<i8>, Option<i32>) {
    let mut out = (None, None);
    for p in s.packets(index) {
        let mut r = p.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() != Some(SetEntityData::ID) {
            continue;
        }
        let Ok(p) = SetEntityData::decode(&mut r) else {
            continue;
        };
        for v in p.values.iter().filter(|_| p.id == id) {
            match v.value {
                MetaValue::Byte(b) if v.index == 0 => out.0 = Some(b),
                MetaValue::Pose(x) => out.1 = Some(x),
                _ => {}
            }
        }
    }
    out
}

fn now(s: &mut TestServer, id: i32) -> (i32, f32) {
    let e = s.game.entities.get(id).expect("player");
    (e.pose(), e.size().height)
}

// A tunnel of stone over the player with some blocks of room.
fn roof(s: &mut TestServer, id: i32, room: f64) {
    let e = s.game.entities.get(id).expect("player");
    let p = e.pos;
    let [x, y, z] = [p.x.floor(), p.y.floor() + room, p.z.floor()];
    s.game.run_console_capture(&format!(
        "fill {} {y} {} {} {y} {} minecraft:stone",
        x - 1.0,
        z - 1.0,
        x + 1.0,
        z + 1.0
    ));
}

#[test]
fn others_see_a_player_crouch() {
    let (mut s, id) = world("crouch");
    assert_eq!(now(&mut s, id), (pose::STANDING, 1.8));
    hold(&mut s, id, flag::SNEAKING, true);
    s.tick();
    s.tick();
    assert_eq!(seen(&mut s, 1, id), (Some(2), Some(pose::CROUCHING)));
    assert_eq!(now(&mut s, id), (pose::CROUCHING, 1.5));
    hold(&mut s, id, flag::SNEAKING, false);
    s.tick();
    s.tick();
    assert_eq!(seen(&mut s, 1, id), (Some(0), Some(pose::STANDING)));
}

#[test]
fn a_low_roof_keeps_a_player_down() {
    let (mut s, id) = world("roof");
    roof(&mut s, id, 1.0);
    let health = |s: &mut TestServer| {
        let e = s.game.entities.get(id).expect("player");
        e.player().expect("player").survival.health
    };
    let full = health(&mut s);
    s.tick();
    assert_eq!(now(&mut s, id), (pose::SWIMMING, 0.6));
    for _ in 0..30 {
        s.tick();
    }
    assert!(health(&mut s) >= full - 1.0, "a crawling player suffocates");
}

#[test]
fn sprinting_under_water_is_a_swim() {
    let (mut s, id) = world("swim");
    let p = s.game.entities.get(id).expect("player").pos;
    let [x, y, z] = [p.x.floor(), p.y.floor(), p.z.floor()];
    s.game.run_console_capture(&format!(
        "fill {} {y} {} {} {} {} minecraft:water",
        x - 2.0,
        z - 2.0,
        x + 2.0,
        y + 3.0,
        z + 2.0
    ));
    s.tick();
    assert_eq!(now(&mut s, id).0, pose::STANDING, "it only stands in water");
    let sprint = |s: &mut TestServer, on| {
        let e = s.game.entities.get_mut(id).expect("player");
        e.player_mut().expect("player").sprinting = on;
    };
    sprint(&mut s, true);
    s.tick();
    s.tick();
    assert_eq!(now(&mut s, id), (pose::SWIMMING, 0.6));
    let (flags, pose) = seen(&mut s, 1, id);
    assert_eq!((flags, pose), (Some(0b1_1000), Some(pose::SWIMMING)));
    sprint(&mut s, false);
    s.tick();
    assert_eq!(now(&mut s, id).0, pose::STANDING);
}

#[test]
fn a_fixed_pose_stays_and_scale_counts() {
    let (mut s, id) = world("fixed");
    {
        let e = s.game.entities.get_mut(id).expect("player");
        e.plugin_state_mut().fixed_pose = true;
        set_pose(e, pose::SWIMMING);
    }
    s.tick();
    assert_eq!(now(&mut s, id), (pose::SWIMMING, 0.6));
    s.game
        .entities
        .get_mut(id)
        .expect("player")
        .plugin_state_mut()
        .fixed_pose = false;
    s.game
        .run_console_capture("attribute p0 minecraft:scale base set 2");
    s.tick();
    s.tick();
    let e = s.game.entities.get(id).expect("player");
    assert_eq!((e.pose(), e.size().height), (pose::STANDING, 3.6));
    assert_eq!(
        e.bbox().max.y - e.pos.y,
        Vec3::new(0.0, f64::from(3.6f32), 0.0).y
    );
}
