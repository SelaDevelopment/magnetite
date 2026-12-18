// Chunks tick once the chunks around them are loaded.

use crate::game::test_server::TestServer;
use magnetite_world::ChunkPos;
use std::time::{Duration, Instant};

#[test]
fn a_forced_chunk_waits_for_its_surroundings() {
    let mut s = TestServer::new("ready-chunks");
    let home = ChunkPos::new(40, 40);
    s.game.ensure_chunk(home);
    s.game.run_console_capture("forceload add 640 640");
    s.game.run_console_capture("setblock 648 110 648 sand");
    let pig = s
        .game
        .summon("minecraft:pig", [645.5, 120.0, 645.5])
        .expect("a pig");
    let height = |s: &TestServer| s.game.ent(pig).map(|e| e.pos.y);
    s.tick();
    assert_eq!(height(&s), Some(120.0), "nothing around it yet");
    let around = |s: &TestServer| {
        let all = s.game.chunks.keys();
        all.filter(|c| c.distance(home) <= 2).count()
    };
    let start = Instant::now();
    while around(&s) < 25 {
        assert!(start.elapsed() < Duration::from_secs(60), "never loaded");
        std::thread::sleep(Duration::from_millis(2));
        s.tick();
    }
    for _ in 0..10 {
        s.tick();
    }
    assert!(height(&s) < Some(119.0), "it falls");
    let sand = magnetite_block::state::block_id(s.game.bs([648, 110, 648]));
    assert_eq!(sand, 0, "the sand fell too");
    for _ in 0..80 {
        s.tick();
    }
    assert_eq!(around(&s), 25, "they stay loaded");
}
