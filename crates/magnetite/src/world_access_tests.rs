// Plugin code that runs from a tile stage, with a test closure in place of the bridge.

use crate::game::test_server::TestServer;
use crate::game::{Game, run_tiles};
use crate::world_access::{begin_tick, end_tick, entity, game, game_mut, with_chunk, with_lease};
use magnetite_entity::Vec3;
use magnetite_lattice::TilePos;
use magnetite_world::ChunkPos;
use std::sync::Mutex;
use std::thread;

// Runs a closure from every tile like an event and returns the answers with their tiles.
fn from_tiles<R: Send>(g: &mut Game, f: impl Fn(TilePos) -> R + Sync) -> Vec<R> {
    let tiles = g
        .lattice
        .colorize(g.chunks.keys().map(|&p| TilePos::of_chunk(p)));
    let out = Mutex::new(Vec::new());
    begin_tick(g);
    let lending = &g.lending;
    run_tiles(&g.lattice, Some(lending), &mut g.chunks, &tiles, |lease| {
        let (tile, view) = (lease.tile(), lease.view());
        let answer = lending.lend(|| with_lease(view, || f(tile)));
        out.lock().unwrap().push(answer.expect("the closure ran"));
    });
    end_tick();
    out.into_inner().unwrap()
}

fn server(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    for x in -8..8 {
        for z in -8..8 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s
}

#[test]
fn events_of_every_tile_run_on_the_calling_thread() {
    let mut s = server("stage-thread");
    let here = thread::current().id();
    let ran = from_tiles(&mut s.game, |_| thread::current().id());
    assert!(ran.len() >= 16);
    assert!(ran.iter().all(|t| *t == here));
}

#[test]
fn events_read_entities_and_chunks_of_any_tile() {
    let mut s = server("stage-reads");
    let id = s.game.summon("pig", [8.5, 70.0, 8.5]).expect("a pig");
    s.game.entities.get_mut(id).unwrap().vel = Vec3::new(0.0, 0.5, 0.0);
    let dim = crate::dimension::OVERWORLD;
    let seen = from_tiles(&mut s.game, |_| {
        let up = entity(id, |_, e| e.vel.y);
        let gone = entity(i32::MAX, |_, e| e.id);
        let corners = [[-8, -8], [7, 7]].map(|c| with_chunk(dim, c, |_| ()).is_ok());
        (up, gone, corners, game(|g| g.tick).is_some())
    });
    assert!(seen.len() >= 16);
    for s in seen {
        assert_eq!(s, (Some(Some(0.5)), Some(None), [true, true], true));
    }
}

#[test]
fn events_of_a_tile_stage_never_change_the_game_at_once() {
    let mut s = server("stage-writes");
    let changed = from_tiles(&mut s.game, |_| game_mut(|g| g.tick += 1).is_some());
    assert!(changed.iter().all(|c| !c));
    assert!(game(|g| g.tick).is_none(), "nothing reads after the tick");
}
