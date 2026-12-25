// What players and listeners hear about the velocity the server gives.

use super::tests::{hit, player, ready, world};
use crate::game::test_server::TestServer;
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
