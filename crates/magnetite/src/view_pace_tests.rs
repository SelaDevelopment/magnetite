// Clients whose packet plugins are slow.

use super::Held;
use crate::game::test_server::TestServer;
use magnetite_net::{
    ChunkPace, EMIT_HANDLED, Link, Out, PipeEvent, Pipelines, emit_frames, pipe_frames,
};
use magnetite_protocol::packets::play::{
    AddEntity, ChunkBatchFinished, EntityPositionSync, KeepAlivePlay, MoveEntityPos,
    MoveEntityPosRot, SetEntityData,
};
use magnetite_protocol::types::{GameProfile, MetaValue};
use magnetite_protocol::{Decode, Packet, read_varint};
use parking_lot::Mutex;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

// Handlers that keep every packet and never report a batch as done.
#[derive(Default)]
struct Slow(Mutex<Vec<Vec<u8>>>);

impl Pipelines for Slow {
    fn open(&self, _: u64, _: SocketAddr, _: SocketAddr) -> bool {
        false
    }

    fn inbound(&self, _: u64, _: &[u8]) {}

    fn outbound(&self, _: u64, batch: &[u8]) {
        self.0.lock().extend(pipe_frames(batch).map(<[u8]>::to_vec));
    }

    fn event(&self, _: u64, _: PipeEvent) {}
}

struct Scene {
    s: TestServer,
    link: Arc<Link>,
    slow: Arc<Slow>,
    pipe: u64,
    cow: i32,
}

impl Scene {
    fn new() -> Self {
        let mut s = TestServer::new("view-pace");
        s.join(0, 1, false);
        s.ingest();
        let [x, y, z] = s.game.spawn;
        let cow = s.game.summon("minecraft:cow", [x + 2.0, y, z]).unwrap();
        let profile = GameProfile {
            id: magnetite_net::offline_uuid("p0"),
            name: "p0".into(),
            properties: Vec::new(),
        };
        let (link, _) = Link::detached_hookable(profile, "127.0.0.1:1".parse().unwrap());
        let slow = Arc::new(Slow::default());
        let pipes: Arc<dyn Pipelines> = slow.clone();
        let pipe = link.hook(&pipes).unwrap();
        for v in s.game.views.values_mut() {
            v.link = link.clone();
        }
        let mut scene = Self {
            s,
            link,
            slow,
            pipe,
            cow,
        };
        for _ in 0..40 {
            scene.step(0.0);
            scene.done();
        }
        assert!(scene.s.game.views.values().all(|v| v.tracks(cow)));
        scene
    }

    // Moves the cow, publishes a tick and returns what the handlers got.
    fn step(&mut self, by: f64) -> Vec<Vec<u8>> {
        let e = self.s.game.entities.get_mut(self.cow).unwrap();
        e.pos.x += by;
        e.chunk.x = e.pos.x.floor() as i32 >> 4;
        e.needs_sync = true;
        let state = e.pub_state();
        self.s
            .game
            .entities
            .published(self.cow)
            .unwrap()
            .publish(&state);
        self.s.game.tick += 1;
        self.s.game.publish();
        let end = KeepAlivePlay { id: -77 }.to_bytes();
        self.link.send_raw(Arc::new(end.clone()));
        for _ in 0..500 {
            let mut got = self.slow.0.lock();
            if got.last() == Some(&end) {
                return std::mem::take(&mut *got);
            }
            drop(got);
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the packets did not arrive");
    }

    // The handlers are done with everything.
    fn done(&self) {
        emit_frames(self.pipe, EMIT_HANDLED, 1000, &[]);
        while !self.link.behind().is_zero() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

// Bodies of the packets of one type about an entity.
fn of<P: Packet>(got: &[Vec<u8>], entity: i32) -> Vec<Vec<u8>> {
    got.iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = read_varint(&mut r).ok()?;
            let body = r.to_vec();
            (id == P::ID && read_varint(&mut r).ok()? == entity).then_some(body)
        })
        .collect()
}

fn moves(got: &[Vec<u8>], cow: i32) -> usize {
    of::<MoveEntityPos>(got, cow).len()
        + of::<MoveEntityPosRot>(got, cow).len()
        + of::<EntityPositionSync>(got, cow).len()
}

#[test]
fn new_chunks_wait_until_the_client_confirmed_earlier_ones() {
    let mut s = TestServer::new("view-batches");
    s.join(0, 1, false);
    s.ingest();
    let profile = GameProfile {
        id: magnetite_net::offline_uuid("p0"),
        name: "p0".into(),
        properties: Vec::new(),
    };
    let (mut link, mut rx) = Link::detached(profile, "127.0.0.1:1".parse().unwrap());
    Arc::get_mut(&mut link).unwrap().chunks = ChunkPace::default();
    for v in s.game.views.values_mut() {
        v.link = link.clone();
    }
    let mut batches = |s: &mut TestServer| {
        for _ in 0..40 {
            s.tick();
        }
        let mut n = 0;
        while let Ok(m) = rx.try_recv() {
            let Out::Burst(b) = m else {
                continue;
            };
            let is_end = |p: &Arc<Vec<u8>>| {
                read_varint(&mut p.as_slice()).is_ok_and(|id| id == ChunkBatchFinished::ID)
            };
            n += b.to_packets().iter().filter(|p| is_end(p)).count();
        }
        n
    };
    assert_eq!(batches(&mut s), 1);
    link.chunks.confirmed(1.0);
    assert_eq!(batches(&mut s), 10);
    assert_eq!(batches(&mut s), 0);
    link.chunks.confirmed(1.0);
    assert_eq!(batches(&mut s), 1);
}

#[test]
fn missed_moves_come_back_as_one_whole_position() {
    let mut c = Scene::new();
    let cow = c.cow;
    let got = c.step(0.25);
    assert_eq!(moves(&got, cow), 1);
    // The handlers now hold packets for too long.
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(moves(&c.step(0.25), cow), 0);
    // Other changes still go out.
    let e = c.s.game.entities.get_mut(cow).unwrap();
    e.meta.set(3, MetaValue::Boolean(true));
    let got = c.step(0.25);
    assert_eq!(moves(&got, cow), 0);
    assert_eq!(of::<SetEntityData>(&got, cow).len(), 1);
    c.done();
    let got = c.step(0.0);
    let whole = of::<EntityPositionSync>(&got, cow);
    assert_eq!((whole.len(), moves(&got, cow)), (1, 1));
    let at = EntityPositionSync::decode(&mut whole[0].as_slice()).unwrap();
    assert_eq!(at.x, c.s.game.entities.get_mut(cow).unwrap().pos.x);
    c.done();
    // Short moves go on from there.
    let got = c.step(0.25);
    let next = of::<MoveEntityPos>(&got, cow);
    assert_eq!((next.len(), moves(&got, cow)), (1, 1));
    let by = MoveEntityPos::decode(&mut next[0].as_slice()).unwrap();
    assert_eq!(by.delta.dx, 1024);
    c.done();
    assert_eq!(moves(&c.step(0.0), cow), 0);
}

#[test]
fn a_late_tick_sends_movement_less_often() {
    let mut c = Scene::new();
    let cow = c.cow;
    c.s.game.mspt = 60.0;
    while !c.s.game.tick.is_multiple_of(20) {
        c.step(0.0);
        c.done();
    }
    assert_eq!(c.s.game.stretch.every().near, 3);
    let mut wholes = 0;
    for _ in 0..9 {
        let got = c.step(0.25);
        c.done();
        let whole = of::<EntityPositionSync>(&got, cow);
        assert_eq!(whole.len(), moves(&got, cow));
        for p in whole {
            let at = EntityPositionSync::decode(&mut p.as_slice()).unwrap();
            assert_eq!(at.x, c.s.game.entities.get_mut(cow).unwrap().pos.x);
            wholes += 1;
        }
    }
    assert_eq!(wholes, 3);
}

#[test]
fn far_movement_comes_later_and_at_once_when_the_player_comes_near() {
    let mut c = Scene::new();
    let cow = c.cow;
    // Three chunks away.
    c.step(48.0);
    c.done();
    let tracked = |c: &Scene| c.s.game.views.values().all(|v| v.tracks(cow));
    for _ in 0..200 {
        c.s.ingest();
        c.step(0.0);
        c.done();
        if tracked(&c) {
            break;
        }
    }
    assert!(tracked(&c));
    c.s.game.mspt = 60.0;
    while !c.s.game.tick.is_multiple_of(20) {
        c.step(0.0);
        c.done();
    }
    assert_eq!(c.s.game.stretch.every().far, 6);
    let mut turns = 0;
    for _ in 0..12 {
        turns += moves(&c.step(0.05), cow);
        c.done();
    }
    assert_eq!(turns, 2);
    // Other changes do not wait for a turn.
    let mut told = 0;
    for i in 0..6 {
        let e = c.s.game.entities.get_mut(cow).unwrap();
        e.meta.set(3, MetaValue::Boolean(i % 2 == 0));
        told += of::<SetEntityData>(&c.step(0.05), cow).len();
        c.done();
    }
    assert_eq!(told, 6);
    // The cow stops right after a turn of the far chunks and one more step.
    while moves(&c.step(0.05), cow) == 0 {
        c.done();
    }
    c.done();
    assert_eq!(moves(&c.step(0.05), cow), 0);
    c.done();
    let at = c.s.game.entities.get_mut(cow).unwrap().pos.x;
    let player = *c.s.game.views.keys().next().unwrap();
    let p = c.s.game.entities.get_mut(player).unwrap();
    p.pos.x = at - 3.0;
    p.chunk.x = p.pos.x.floor() as i32 >> 4;
    let state = p.pub_state();
    c.s.game.entities.published(player).unwrap().publish(&state);
    let mut got = Vec::new();
    for _ in 0..3 {
        got.extend(c.step(0.0));
        c.done();
    }
    let whole = of::<EntityPositionSync>(&got, cow);
    let last = EntityPositionSync::decode(&mut whole.last().unwrap().as_slice()).unwrap();
    assert_eq!(last.x, at);
}

#[test]
fn a_known_chunk_sends_every_change_once() {
    let mut c = Scene::new();
    let first = c.cow;
    c.step(32.0);
    c.done();
    let at = c.s.game.entities.get_mut(first).unwrap().pos;
    let near = [at.x, at.y, at.z];
    let second = c.s.game.summon("minecraft:cow", near).unwrap();
    for _ in 0..200 {
        c.s.ingest();
        c.step(0.0);
        c.done();
        let seen = |v: &crate::view::View| v.tracks(first) && v.tracks(second);
        if c.s.game.views.values().all(seen) {
            break;
        }
    }
    for i in 0..6 {
        let e = c.s.game.entities.get_mut(second).unwrap();
        e.meta.set(3, MetaValue::Boolean(i % 2 == 0));
        let got = c.step(0.05);
        c.done();
        assert_eq!((moves(&got, first), moves(&got, second)), (1, 0));
        assert_eq!(of::<SetEntityData>(&got, second).len(), 1);
        assert_eq!(of::<SetEntityData>(&got, first).len(), 0);
    }
    // One more comes in while the others go on.
    let third = c.s.game.summon("minecraft:cow", near).unwrap();
    let got = c.step(0.05);
    c.done();
    assert_eq!(of::<AddEntity>(&got, third).len(), 1);
    assert_eq!(of::<AddEntity>(&got, first).len(), 0);
    assert_eq!(moves(&got, first), 1);
    // One goes away.
    c.s.game
        .remove_entity(second, magnetite_entity::Gone::Discard);
    let got = c.step(0.05);
    c.done();
    assert_eq!(moves(&got, first), 1);
    let views = c.s.game.views.values();
    assert!(
        views
            .into_iter()
            .all(|v| v.tracks(first) && v.tracks(third) && !v.tracks(second))
    );
}

#[test]
fn a_warning_comes_only_for_much_held_back_movement() {
    let mut h = Held::default();
    let mut minute = |from: u64, held: u64| {
        let told: Vec<u64> = (from + 1..=from + 1200)
            .filter_map(|t| h.count(t, 100, held))
            .collect();
        told
    };
    assert!(minute(0, 5).is_empty());
    assert_eq!(minute(1200, 40), [40]);
    // Not again so soon.
    assert!(minute(2400, 40).is_empty());
    assert_eq!(minute(13_200, 20), [20]);
}
