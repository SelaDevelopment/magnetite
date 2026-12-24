// Block batches land in one go without loading chunks.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_data::blocks::default_state;
use magnetite_light::BlockChange;

const HIGH: i32 = 100;
const NO_UPDATES: i32 = 0;
const UPDATES_ON: i32 = 1;

fn state(name: &str) -> i32 {
    default_state(name).unwrap_or_else(|| panic!("{name}")) as i32
}

fn server(name: &str, chunks: &[(i32, i32)]) -> TestServer {
    let mut s = TestServer::new(name);
    for &(x, z) in chunks {
        s.game.ensure_chunk(ChunkPos::new(x, z));
    }
    s
}

fn call(s: &TestServer, head: &[i32], more: &[i32]) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    w.int(head[0]);
    if head[0] == sub::SUBMIT {
        w.long(i64::from(head[1]));
        for &v in &head[2..] {
            w.int(v);
        }
    }
    for &v in more {
        w.int(v);
    }
    s.game.host.host_call(BLOCK_BATCH, 0, &w.finish())
}

fn submit(s: &TestServer, id: i32, physics: i32, light: i32, writes: &[i32]) {
    let sent = call(s, &[sub::SUBMIT, id, physics, light], writes);
    assert_eq!(sent, Ok(Vec::new()));
}

// The id, ticks, requested, changed and skipped blocks of finished batches.
fn done(s: &TestServer) -> Vec<[i64; 5]> {
    let bytes = call(s, &[sub::DONE], &[]).expect("batches");
    let mut r = WireReader::new(&bytes);
    let n = r.int().expect("count");
    let mut out = Vec::new();
    for _ in 0..n {
        let id = r.long().expect("id");
        r.long().expect("first tick");
        let ticks = i64::from(r.int().expect("ticks"));
        let [requested, changed, skipped, nanos] = [r.long(), r.long(), r.long(), r.long()];
        assert!(nanos.expect("time") > 0);
        let count = |v: Option<i64>| v.expect("count");
        out.push([id, ticks, count(requested), count(changed), count(skipped)]);
    }
    assert!(r.is_empty());
    out
}

#[test]
fn a_batch_changes_blocks_of_several_chunks() {
    let mut s = server("batches-land", &[(0, 0), (1, 0)]);
    let (stone, glass) = (state("stone"), state("glass"));
    // A box over two chunks and two sections and a block in it.
    let writes = [
        !stone,
        20,
        HIGH,
        3,
        10,
        HIGH + 20,
        3,
        glass,
        12,
        HIGH + 1,
        3,
    ];
    submit(&s, 7, NO_UPDATES, 1, &writes);
    assert!(done(&s).is_empty());
    assert_eq!(s.game.bs([12, HIGH, 3]), 0, "nothing lands before the tick");
    s.game.land_batches(Duration::MAX);
    assert_eq!(s.game.bs([10, HIGH, 3]), stone as u32);
    assert_eq!(s.game.bs([20, HIGH + 20, 3]), stone as u32);
    assert_eq!(s.game.bs([12, HIGH + 1, 3]), glass as u32);
    assert_eq!(s.game.bs([9, HIGH, 3]), 0);
    assert_eq!(done(&s), [[7, 1, 11 * 21 + 1, 11 * 21, 0]]);
    assert!(done(&s).is_empty());
}

#[test]
fn later_writes_win_in_the_order_of_the_batches() {
    let mut s = server("batches-order", &[(0, 0)]);
    let (stone, glass) = (state("stone"), state("glass"));
    submit(
        &s,
        1,
        NO_UPDATES,
        1,
        &[glass, 1, HIGH, 1, !stone, 0, HIGH, 0, 3, HIGH, 3],
    );
    submit(
        &s,
        2,
        NO_UPDATES,
        1,
        &[stone, 2, HIGH, 2, glass, 3, HIGH, 3],
    );
    s.game.land_batches(Duration::MAX);
    assert_eq!(s.game.bs([1, HIGH, 1]), stone as u32);
    assert_eq!(s.game.bs([3, HIGH, 3]), glass as u32);
    assert_eq!(done(&s), [[1, 1, 17, 16, 0], [2, 1, 2, 1, 0]]);
}

#[test]
fn chunks_that_are_not_loaded_are_skipped() {
    let mut s = server("batches-unloaded", &[(0, 0)]);
    let stone = state("stone");
    let far = ChunkPos::new(100, 100);
    submit(
        &s,
        1,
        NO_UPDATES,
        1,
        &[stone, 1600, HIGH, 1600, stone, 0, HIGH, 0],
    );
    // A box over far more chunks than are loaded.
    let reach = 30_000_000;
    submit(
        &s,
        2,
        NO_UPDATES,
        1,
        &[!stone, -reach, HIGH, -reach, reach, HIGH, reach],
    );
    s.game.land_batches(Duration::MAX);
    assert!(!s.game.chunks.contains_key(&far));
    let loaded = s.game.chunks.len() as i64;
    let all = i64::from(2 * reach + 1).pow(2);
    let done = done(&s);
    assert_eq!(done[0], [1, 1, 2, 1, 1]);
    assert_eq!(done[1], [2, 1, all, loaded * 256 - 1, all - loaded * 256]);
    // A batch for a world that is gone changes nothing.
    submit(&s, 3, NO_UPDATES, 1, &[stone, 0, HIGH, 1]);
    s.game.host.batches.queue.lock().waiting[0].dim = 200;
    s.game.land_batches(Duration::MAX);
    assert_eq!(self::done(&s), [[3, 1, 1, 0, 1]]);
}

#[test]
fn a_large_batch_goes_on_in_the_next_tick() {
    let near: Vec<(i32, i32)> = (0..3 * STEP as i32).map(|x| (x, 0)).collect();
    let mut s = server("batches-budget", &near);
    let stone = state("stone");
    let last = near.len() as i32 * 16 - 1;
    submit(&s, 1, NO_UPDATES, 1, &[!stone, 0, HIGH, 0, last, HIGH, 15]);
    s.game.land_batches(Duration::ZERO);
    assert_eq!(s.game.bs([0, HIGH, 0]), stone as u32);
    assert_eq!(s.game.bs([last, HIGH, 15]), 0);
    assert!(done(&s).is_empty());
    s.game.land_batches(Duration::ZERO);
    s.game.land_batches(Duration::ZERO);
    assert_eq!(s.game.bs([last, HIGH, 15]), stone as u32);
    let blocks = 256 * near.len() as i64;
    assert_eq!(done(&s), [[1, 3, blocks, blocks, 0]]);
}

#[test]
fn neighbours_hear_of_a_batch_only_with_physics() {
    let mut s = server("batches-physics", &[(0, 0)]);
    let (stone, torch) = (state("stone"), state("torch"));
    let (ground, top) = ([5, HIGH, 5], [5, HIGH + 1, 5]);
    let build = [stone, 5, HIGH, 5, torch, 5, HIGH + 1, 5];
    let clear = [0, 5, HIGH, 5];
    submit(&s, 1, NO_UPDATES, 1, &build);
    submit(&s, 2, NO_UPDATES, 1, &clear);
    s.game.land_batches(Duration::MAX);
    assert_eq!((s.game.bs(ground), s.game.bs(top)), (0, torch as u32));
    submit(&s, 3, UPDATES_ON, 1, &build);
    submit(&s, 4, UPDATES_ON, 1, &clear);
    s.game.land_batches(Duration::MAX);
    assert_eq!((s.game.bs(ground), s.game.bs(top)), (0, 0));
    let changed: Vec<i64> = done(&s).iter().map(|d| d[3]).collect();
    assert_eq!(changed, [2, 1, 1, 1], "follow up changes do not count");
}

#[test]
fn the_light_follows_the_mode() {
    let lamp = state("glowstone");
    let near = [9, HIGH, 8];
    let light = |s: &mut TestServer| {
        s.game
            .with_level(|l| magnetite_block::Level::block_light(l, near))
    };
    for (mode, wanted) in [(0, 14), (1, 14), (2, 0)] {
        let mut s = server(&format!("batches-light-{mode}"), &[(0, 0)]);
        submit(&s, 1, NO_UPDATES, mode, &[lamp, 8, HIGH, 8]);
        s.game.land_batches(Duration::MAX);
        assert_eq!(light(&mut s), wanted, "mode {mode}");
        // Light that spreads later still knows the section.
        let old = s.game.bs(near);
        s.game.light_now(&[BlockChange {
            pos: [8, HIGH, 8],
            old,
            section_was_empty: false,
        }]);
        assert_eq!(light(&mut s), 14, "mode {mode}");
    }
}

#[test]
fn a_batch_lands_in_a_tick() {
    let mut s = server("batches-stop", &[(0, 0)]);
    let stone = state("stone");
    submit(&s, 1, NO_UPDATES, 1, &[stone, 1, HIGH, 1]);
    s.game.paused_tick();
    assert_eq!(s.game.bs([1, HIGH, 1]), stone as u32);
    assert_eq!(done(&s), [[1, 1, 1, 1, 0]]);
}

#[test]
fn broken_batches_are_refused() {
    let s = server("batches-refuse", &[]);
    let stone = state("stone");
    let bad: [(&[i32], &[i32]); 6] = [
        (&[5], &[]),
        (&[sub::SUBMIT, 1, 0, 3], &[]),
        (&[sub::SUBMIT, 1, 0, 1], &[stone, 1, 2]),
        (&[sub::SUBMIT, 1, 0, 1], &[STATE_COUNT as i32, 1, 2, 3]),
        (&[sub::SUBMIT, 1, 0, 1], &[!stone, 1, 2, 3]),
        (&[sub::SUBMIT, 1, 0, 1], &[stone, 1, 40_000, 3]),
    ];
    for (head, more) in bad {
        assert_eq!(call(&s, head, more), Err(-1), "{head:?} {more:?}");
    }
}
