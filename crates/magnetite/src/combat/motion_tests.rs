// What players and listeners hear about the velocity the server gives.

use super::tests::{hit, player, ready, world};
use crate::game::test_server::TestServer;
use crate::player_events::{motion_due, motion_waits};
use crate::plugin_events::fake;
use magnetite_entity::Vec3;
use magnetite_jvm::events::VELOCITY;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::packets::play::SetEntityMotion;
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Decode, Packet, read_varint};
use std::cell::RefCell;
use std::rc::Rc;

type Asked = Rc<RefCell<Vec<[f64; 3]>>>;

// Gives every velocity event one answer and keeps what it asked about.
fn listen(answer: Vec<u8>) -> Asked {
    fake::forget();
    let asked = Asked::default();
    let kept = asked.clone();
    fake::answer(VELOCITY, move |p| {
        let mut r = WireReader::new(p);
        r.int();
        let v = [(); 3].map(|()| f64::from_bits(r.long().expect("a speed") as u64));
        kept.borrow_mut().push(v);
        answer.clone()
    });
    asked
}

// How often a player was told its own velocity.
fn told(s: &mut TestServer, i: usize, id: i32) -> usize {
    let motion = |p: &[u8]| {
        let mut r = p;
        (read_varint(&mut r).ok()? == SetEntityMotion::ID)
            .then(|| SetEntityMotion::decode(&mut r).ok())?
    };
    let packets = s.packets(i);
    let all = packets.iter().filter_map(|p| motion(p));
    all.filter(|m| m.id == id).count()
}

fn hurt(s: &mut TestServer, kind: &str) {
    for _ in 0..25 {
        s.tick();
    }
    s.drain();
    let line = format!("damage p0 1 minecraft:{kind}");
    s.game.run_console_capture(&line);
}

#[test]
fn a_hurt_player_learns_its_velocity_when_the_tick_ends() {
    let (mut s, ids, _) = world("motion-hurt", 1);
    s.game.run_console_capture("gamemode survival p0");
    let asked = listen(vec![0]);
    hurt(&mut s, "cactus");
    assert!(asked.borrow().is_empty());
    s.tick();
    assert_eq!(asked.take(), [[0.0; 3]]);
    assert_eq!(told(&mut s, 0, ids[0]), 1);
    hurt(&mut s, "drown");
    s.tick();
    assert!(asked.borrow().is_empty(), "water does not push");
    // A cancelled event keeps the client as it moves.
    let asked = listen(vec![1]);
    hurt(&mut s, "cactus");
    s.tick();
    assert_eq!(asked.take().len(), 1);
    assert_eq!(told(&mut s, 0, ids[0]), 0);
    // A listener may choose another velocity.
    let mut other = vec![2];
    for v in [0.5f64, 0.25, 0.0] {
        other.extend(v.to_bits().to_le_bytes());
    }
    listen(other);
    hurt(&mut s, "cactus");
    s.tick();
    assert_eq!(told(&mut s, 0, ids[0]), 1);
    assert_eq!(player(&mut s, ids[0]).vel, Vec3::new(0.5, 0.25, 0.0));
    fake::forget();
}

#[test]
fn a_melee_hit_pushes_a_player_at_once_and_only_one_time() {
    let (mut s, ids, y) = world("motion-melee", 2);
    s.game.run_console_capture("gamemode survival @a");
    ready(&mut s, ids[0], Vec3::new(0.5, y, 0.5), ItemStack::empty());
    ready(&mut s, ids[1], Vec3::new(2.0, y, 0.5), ItemStack::empty());
    s.drain();
    let asked = listen(vec![0]);
    let old = Vec3::new(0.125, 0.0, 0.0);
    player(&mut s, ids[1]).vel = old;
    assert!(hit(&mut s, ids[0], ids[1]).0);
    assert_eq!(asked.take(), [old.to_array()]);
    assert_eq!(player(&mut s, ids[1]).vel, old);
    assert_eq!(told(&mut s, 1, ids[1]), 1);
    s.tick();
    assert!(asked.borrow().is_empty());
    fake::forget();
}

#[test]
fn a_blast_moves_the_client_for_one_tick_first() {
    let (mut s, ids, _) = world("motion-blast", 1);
    let asked = listen(vec![0]);
    let p = player(&mut s, ids[0]);
    motion_due(p);
    motion_waits(p);
    s.tick();
    assert!(asked.borrow().is_empty());
    s.tick();
    assert_eq!(asked.take().len(), 1);
    fake::forget();
}

#[test]
fn the_velocity_of_a_player_fades() {
    let (mut s, ids, _) = world("motion-fade", 1);
    player(&mut s, ids[0]).vel = Vec3::new(1.0, 0.003, 0.0);
    s.tick();
    assert_eq!(player(&mut s, ids[0]).vel, Vec3::new(0.98, 0.0, 0.0));
    for _ in 0..400 {
        s.tick();
    }
    assert_eq!(player(&mut s, ids[0]).vel, Vec3::ZERO);
}
