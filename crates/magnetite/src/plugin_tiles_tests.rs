// What the tile and threading services read of a running game.

use super::*;
use crate::game::run_tiles;
use crate::game::test_server::TestServer;
use crate::world_access::{begin_tick, close, end_tick, open, with_lease};
use std::collections::HashSet;

fn ask(host: &GameHost, what: i32, args: &[i32]) -> Result<Vec<i32>, i32> {
    let mut w = WireWriter::new();
    w.int(what);
    for &a in args {
        w.int(a);
    }
    let bytes = host.host_call(TILES, 0, &w.finish())?;
    let mut r = WireReader::new(&bytes);
    Ok(std::iter::from_fn(|| r.int()).collect())
}

fn east(tile: TilePos) -> TilePos {
    TilePos {
        x: tile.x + 1,
        z: tile.z,
    }
}

// A server with one player in a tile that is loaded like the tile next to it.
fn server(name: &str) -> (TestServer, TilePos) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("a player");
    let tile = TilePos::of_chunk(s.game.entities.get(id).expect("the player").chunk);
    let whole = |s: &TestServer, t| s.game.tile_held(0, t).chunks == 16;
    for _ in 0..500 {
        if whole(&s, tile) && whole(&s, east(tile)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.tick();
    }
    (s, tile)
}

#[test]
fn a_thread_learns_what_it_may_touch() {
    let (mut s, _) = server("tiles-here");
    let host = s.game.host.clone();
    host.desk.rest();
    assert_eq!(ask(&host, sub::HERE, &[]), Ok(vec![-1, 0]));
    host.desk.begin(6);
    open(&s.game.chunks);
    assert_eq!(ask(&host, sub::HERE, &[]), Ok(vec![6, 0, 0]));
    close();
    // Code of a tile borrows that tile alone.
    let g = &mut s.game;
    let tiles: HashSet<TilePos> = g.chunks.keys().map(|&p| TilePos::of_chunk(p)).collect();
    let count = tiles.len();
    let tiles = g.lattice.colorize(tiles);
    let lending = &g.lending;
    let seen = Mutex::new(0);
    host.desk.begin(4);
    run_tiles(&g.lattice, Some(lending), &mut g.chunks, &tiles, |lease| {
        let (tile, view) = (lease.tile(), lease.view());
        let here = lending.lend(|| with_lease(view, || ask(&host, sub::HERE, &[])));
        assert_eq!(here, Some(Ok(vec![4, 0, 0, tile.x, tile.z])));
        *seen.lock() += 1;
    });
    close();
    assert_eq!(seen.into_inner(), count);
    let network = std::thread::Builder::new().name(crate::NET_THREAD.into());
    let here = network.spawn(move || ask(&host, sub::HERE, &[]));
    let here = here.expect("a thread").join().expect("an answer");
    assert_eq!(here, Ok(vec![4, 1]));
}

#[test]
fn a_tile_counts_what_it_owns() {
    let (mut s, tile) = server("tiles-held");
    let host = s.game.host.clone();
    let corner = tile.chunks().next().expect("a chunk");
    let spot = |x: i32, z: i32| [f64::from(x * 16) + 8.5, 70.0, f64::from(z * 16) + 8.5];
    s.game.summon("pig", spot(corner.x, corner.z));
    let next = east(tile);
    s.game.summon("pig", spot(corner.x + 4, corner.z));
    let far = [tile.x + 1000, tile.z];
    // Without the game or a copy nobody can tell.
    let at = [tile.x, tile.z];
    assert_eq!(ask(&host, sub::HELD, &at), Err(NOT_NOW));
    assert_eq!(ask(&host, sub::COPY, &[]), Err(NOT_NOW));
    begin_tick(&s.game);
    let live = [at, [next.x, next.z], far].map(|t| ask(&host, sub::HELD, &t));
    let active = ask(&host, sub::ACTIVE, &[]).expect("tiles");
    assert_eq!(ask(&host, sub::COPY, &[]), Ok(vec![]));
    end_tick();
    assert_eq!(live[0], Ok(vec![1, 16, 1, 1]));
    assert_eq!(live[1], Ok(vec![1, 16, 1, 0]));
    assert_eq!(live[2], Ok(vec![0; 4]));
    // The copy says the same on any thread.
    let copied = std::thread::scope(|scope| {
        let there = scope.spawn(|| {
            let held = [at, [next.x, next.z], far].map(|t| ask(&host, sub::HELD, &t));
            (held, ask(&host, sub::ACTIVE, &[]).expect("tiles"))
        });
        there.join().expect("answers")
    });
    assert_eq!(copied.0, live);
    let sorted = |list: &[i32]| {
        assert_eq!(list[0] as usize, list[1..].len() / 2);
        let mut tiles: Vec<[i32; 2]> = list[1..].chunks(2).map(|t| [t[0], t[1]]).collect();
        tiles.sort_unstable();
        tiles
    };
    assert_eq!(sorted(&copied.1), sorted(&active));
    assert!(sorted(&active).contains(&at));
    // An old copy is no answer.
    s.tick();
    s.tick();
    assert_eq!(ask(&host, sub::HELD, &at), Err(NOT_NOW));
}

#[test]
fn a_tile_that_stops_ticking_is_not_active() {
    let (mut s, tile) = server("tiles-active");
    assert!(s.game.tile_held(0, tile).active);
    s.game.paused_ticks += 1;
    assert!(s.game.tile_held(0, tile).active, "the last tick counts");
    s.game.paused_ticks += 1;
    let held = s.game.tile_held(0, tile);
    assert!(!held.active && held.chunks == 16);
}

#[test]
fn a_wish_for_tile_tasks_is_taken_once() {
    let (s, _) = server("tiles-run");
    let host = &s.game.host;
    assert!(!host.desk.take_tasks());
    assert_eq!(ask(host, sub::RUN, &[]), Ok(vec![]));
    assert_eq!(ask(host, sub::RUN, &[]), Ok(vec![]));
    assert!(host.desk.take_tasks());
    assert!(!host.desk.take_tasks());
}

#[test]
fn a_tile_tells_its_mean_time_after_the_first_question() {
    let (mut s, tile) = server("tiles-time");
    let host = s.game.host.clone();
    assert_eq!(host.meter.tile_mean(0, tile), 0.0);
    for _ in 0..6 {
        s.tick();
    }
    let mean = host.meter.tile_mean(0, tile);
    assert!(mean > 0.0);
    let far = TilePos { x: 1000, z: 0 };
    assert_eq!(host.meter.tile_mean(0, far), 0.0);
    // The answer goes to Java as one double.
    let bytes = ask(&host, sub::TIME, &[tile.x, tile.z]).expect("a time");
    let bits = u64::from(bytes[0] as u32) | u64::from(bytes[1] as u32) << 32;
    assert_eq!(f64::from_bits(bits), mean);
}
