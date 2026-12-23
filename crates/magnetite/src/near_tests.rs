// In process checks of the entities around a place.

use super::*;
use crate::game::test_server::TestServer;
use crate::host_mobs::write;
use crate::host_ops::op;
use magnetite_entity::birth::SpawnReason;
use magnetite_jvm::Host as _;

type Found = (Vec<(i32, bool)>, Vec<(i32, bool)>);

fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&GameHost) -> R) -> R {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    world_access::plugin_code(&s.game, || f(&host))
}

fn pig(s: &mut TestServer, at: [f64; 3]) -> i32 {
    s.game
        .spawn_plain("minecraft:pig", at, SpawnReason::Custom)
        .expect("a pig")
}

// The players and the other entities of an answer.
fn find(h: &GameHost, min: [f64; 3], max: [f64; 3]) -> Found {
    let mut w = WireWriter::new();
    for c in min.iter().chain(&max) {
        w.double(*c);
    }
    let out = h.call(op::MOB_LIST, 0, &w.finish()).expect("a list");
    let mut r = WireReader::new(&out);
    let int = |r: &mut WireReader<'_>| r.int().expect("an int");
    let players = (0..int(&mut r))
        .map(|_| (int(&mut r), int(&mut r) == 1))
        .collect();
    let mobs = (0..int(&mut r))
        .map(|_| {
            let id = int(&mut r);
            r.str().expect("a kind");
            (r.long(), r.long(), r.int()).2.expect("a world");
            for _ in 0..10 {
                r.double().expect("a number");
            }
            for _ in 0..4 {
                int(&mut r);
            }
            r.str().expect("a name");
            for _ in 0..int(&mut r) {
                r.bytes().expect("an item");
            }
            (id, int(&mut r) == 1)
        })
        .collect();
    (players, mobs)
}

fn around(at: [f64; 3], reach: f64) -> ([f64; 3], [f64; 3]) {
    (at.map(|c| c - reach), at.map(|c| c + reach))
}

#[test]
fn a_box_finds_what_touches_it() {
    let (mut s, player, y) = crate::mob_world::tests::world("near-box");
    let y = f64::from(y);
    let near = pig(&mut s, [40.5, y, 40.5]);
    let edge = pig(&mut s, [47.9, y, 40.5]);
    let far = pig(&mut s, [90.5, y, 40.5]);
    let check = |h: &GameHost| {
        let (min, max) = around([40.5, y, 40.5], 2.0);
        assert_eq!(find(h, min, max), (vec![], vec![(near, true)]));
        // Its box reaches over the chunk border.
        let (min, max) = ([48.0, y, 40.0], [49.0, y + 1.0, 41.0]);
        assert_eq!(find(h, min, max).1, vec![(edge, true)]);
        let (min, max) = around([0.0, y, 0.0], 1.0e6);
        let all = vec![(near, true), (edge, true), (far, true)];
        assert_eq!(find(h, min, max), (vec![(player, true)], all));
        let above = ([30.0, y + 5.0, 30.0], [50.0, y + 9.0, 50.0]);
        assert_eq!(find(h, above.0, above.1), (vec![], vec![]));
    };
    plugin(&mut s, check);
    // Other threads read what the last tick left.
    s.game.publish_mobs();
    let host = s.game.host.clone();
    let (min, max) = around([40.5, y, 40.5], 4.0);
    assert_eq!(find(&host, min, max).1, vec![(near, true)]);
}

#[test]
fn a_box_knows_changes_that_still_wait() {
    let (mut s, player, y) = crate::mob_world::tests::world("near-wait");
    let y = f64::from(y);
    let comes = pig(&mut s, [90.5, y, 40.5]);
    let leaves = pig(&mut s, [40.5, y, 40.5]);
    let dies = pig(&mut s, [41.5, y, 40.5]);
    plugin(&mut s, |h| {
        let change = |id: i32, kind: i32, to: Option<[f64; 3]>| {
            let mut w = WireWriter::new();
            w.int(id).int(kind);
            for c in to.into_iter().flatten() {
                w.double(c);
            }
            w.double(0.0).double(0.0).int(0);
            h.call(op::MOB_WRITE, 0, &w.finish()).expect("a write");
        };
        change(comes, write::TELEPORT, Some([40.5, y, 41.5]));
        change(leaves, write::TELEPORT, Some([90.5, y, 41.5]));
        change(dies, write::REMOVE, None);
        let (min, max) = around([40.5, y, 40.5], 4.0);
        assert_eq!(find(h, min, max), (vec![], vec![(comes, true)]));
        h.overlay.lock().insert(player, [40.5, y, 40.5, 0.0, 0.0]);
        assert_eq!(find(h, min, max).0, vec![(player, true)]);
        h.overlay.lock().clear();
    });
}

#[test]
fn a_moved_record_is_found_in_its_new_chunk() {
    let (mut s, _, y) = crate::mob_world::tests::world("near-mirror");
    let y = f64::from(y);
    let id = pig(&mut s, [40.5, y, 40.5]);
    let h = s.game.host.clone();
    plugin(&mut s, |h| find(h, [0.0; 3], [1.0; 3]));
    s.game.publish_mobs();
    let (min, max) = around([40.5, y, 40.5], 4.0);
    assert_eq!(find(&h, min, max).1, vec![(id, true)]);
    let to = MobWrite::Teleport(0, [140.5, y, 40.5], [0.0; 2], 0);
    to.show(h.ops.lock().mobs.get_mut(id).expect("a record"));
    assert_eq!(find(&h, min, max).1, vec![]);
    let (min, max) = around([140.5, y, 40.5], 4.0);
    assert_eq!(find(&h, min, max).1, vec![(id, true)]);
}

#[test]
fn one_call_tells_the_worlds_of_all_players() {
    let (mut s, player, _) = crate::mob_world::tests::world("near-worlds");
    let out = plugin(&mut s, |h| {
        let mut w = WireWriter::new();
        w.int(-1);
        h.call(op::PLAYER_WORLD, 0, &w.finish()).expect("worlds")
    });
    let mut r = WireReader::new(&out);
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(1), Some(player), Some(0))
    );
}
