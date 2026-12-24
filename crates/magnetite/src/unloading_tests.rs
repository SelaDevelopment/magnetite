// Chunks stay loaded for a while after players left them.

use super::*;
use crate::cmd_host::bounds_tests::load_square;
use crate::game::test_server::TestServer;
use magnetite_data::dims::NETHER;
use magnetite_entity::plugin_hooks::{fake, ids};

fn at(x: i32) -> ChunkPos {
    ChunkPos::new(x, 0)
}

fn around(centers: &[ChunkPos]) -> Near {
    Near::new(centers.iter().copied(), 2)
}

#[test]
fn a_left_chunk_waits_and_a_returning_player_resets_the_wait() {
    let mut left = Left::default();
    let home = [at(0)];
    assert!(left.due(vec![], around(&home), 0).is_empty());
    assert!(left.holds(at(1)));
    // A plugin loaded the far chunk and nobody was near it.
    assert_eq!(left.due(vec![at(1), at(50)], around(&[]), 40), vec![at(50)]);
    assert!(left.holds(at(1)) && !left.holds(at(50)));
    assert!(left.due(vec![at(1)], around(&[]), 200).is_empty());
    // Back for a moment.
    assert!(left.due(vec![], around(&home), 220).is_empty());
    assert!(left.due(vec![at(1)], around(&[]), 240).is_empty());
    assert!(left.due(vec![at(1)], around(&[]), 439).is_empty());
    assert_eq!(left.due(vec![at(1)], around(&[]), 440), vec![at(1)]);
    assert!(!left.holds(at(1)));
}

#[test]
fn an_empty_world_unloads_and_keeps_what_changed() {
    let mut s = TestServer::new("unload-world");
    let gold = magnetite_data::blocks::by_name("minecraft:gold_block")
        .unwrap()
        .default_state;
    let g = &mut s.game;
    for round in 1..4 {
        g.with_dim(NETHER, |g| {
            load_square(g, 1);
            for y in 1..round {
                assert_eq!(g.bs([1, 100 + y, 1]), gold, "round {round}");
            }
            g.run_command(
                None,
                &format!("setblock 1 {} 1 minecraft:gold_block", 100 + round),
            );
        });
        assert!(g.loaded_dims().contains(&NETHER));
        g.unload_idle_dims();
        assert!(!g.loaded_dims().contains(&NETHER));
    }
    // The world on disk is whole once a flush returns.
    g.store.flush();
    let folder = g.store.root.join(crate::worlds::folder(NETHER));
    let disk = magnetite_anvil::ChunkStorage::open(&folder, magnetite_anvil::Compression::Zlib);
    assert!(disk.exists(ChunkPos::new(0, 0)));
}

#[test]
fn chunks_outlive_the_last_player_and_then_all_go() {
    let mut s = TestServer::new("unload-delay");
    s.join(0, 1, false);
    s.ingest();
    let id = *s.game.views.keys().next().expect("player");
    for _ in 0..400 {
        s.tick();
        if s.game.views[&id].sent_chunks().count() > 40 && s.game.tick.is_multiple_of(40) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    s.tick();
    let sent = s.game.views[&id].sent_chunks().count();
    assert!(sent > 40);
    fake::listen();
    fake::fired();
    s.game.quit(id);
    let told = fake::fired();
    let lost = told.iter().filter(|(k, _)| *k == ids::PLAYER_CHUNK);
    assert_eq!(lost.count(), sent, "the leaving client loses every chunk");
    let had = s.game.chunks.len();
    for _ in 0..150 {
        s.tick();
    }
    assert!(s.game.chunks.len() >= had, "still loaded");
    for _ in 0..120 {
        s.tick();
    }
    assert_eq!(s.game.chunks.len(), 0, "no chunk stays near the spawn");
}

#[test]
fn a_beacon_goes_out_with_its_chunk() {
    let mut s = TestServer::new("unload-beacon");
    load_square(&mut s.game, 1);
    let pos = [20, 100, 3];
    let beacon = magnetite_data::blocks::default_state("minecraft:beacon").expect("beacon");
    s.game
        .with_level(|l| magnetite_block::set_block(l, pos, beacon, 3));
    fake::listen();
    fake::fired();
    s.game.unload_chunk(at(0));
    s.game.unload_chunk(at(1));
    let told = fake::fired();
    let out = told.iter().filter(|(k, _)| *k == ids::BEACON_STATE);
    assert_eq!(out.count(), 1, "only the chunk with the beacon tells of it");
}

#[test]
fn a_chunk_a_plugin_loaded_stays_until_its_time_is_up() {
    let mut left = Left::default();
    left.ask(at(50), 0);
    left.ask(at(60), 0);
    let far = vec![at(50), at(60)];
    assert!(left.due(far.clone(), around(&[]), 599).is_empty());
    left.let_go(at(60));
    assert!(!left.holds(at(60)));
    assert_eq!(left.due(far, around(&[]), 599), vec![at(60)]);
    assert_eq!(left.due(vec![at(50)], around(&[]), 600), vec![at(50)]);
    // One players just left keeps its own wait.
    left.due(vec![], around(&[at(1)]), 600);
    left.ask(at(1), 600);
    assert!(left.due(vec![at(1)], around(&[]), 640).is_empty());
    assert!(left.due(vec![at(1)], around(&[]), 1199).is_empty());
    assert_eq!(left.due(vec![at(1)], around(&[]), 1200), vec![at(1)]);
}
