// Bells that resonate and the raiders around them.

use crate::game::test_server::TestServer;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_world::ChunkPos;

const BELL: [i32; 3] = [4, 70, 4];

fn glowing(s: &mut TestServer, id: i32) -> bool {
    let glow = MOB_EFFECT.id("minecraft:glowing").expect("effect") as i32;
    let e = s.game.entities.get(id).expect("the raider");
    e.mob_effects.iter().any(|f| f.effect == glow)
}

fn raider(s: &mut TestServer) -> i32 {
    let at = [8.5, 70.0, 4.5];
    let id = s
        .game
        .spawn_kind("minecraft:pillager", at, SpawnReason::Command);
    id.expect("a pillager")
}

fn ring(s: &mut TestServer) {
    s.game.bell_rang(BELL);
    for _ in 0..70 {
        s.tick();
    }
}

// A server with a bell over a floor.
fn belfry(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    // No player keeps the chunk loaded.
    s.game.run_console_capture("forceload add 0 0");
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    s.game.run_console_capture("fill 1 69 1 14 69 14 stone");
    s.game.run_console_capture("setblock 4 70 4 bell");
    s
}

#[test]
fn a_bell_knows_only_who_was_around_when_it_looked() {
    let mut s = belfry("bell-list");
    s.game.bell_rang(BELL);
    let late = raider(&mut s);
    s.tick();
    ring(&mut s);
    assert!(!glowing(&mut s, late), "it came after the first ring");
    ring(&mut s);
    assert!(glowing(&mut s, late));
    s.game.bell_rang(BELL);
    s.game.run_console_capture("setblock 4 70 4 air");
    s.tick();
    assert!(s.game.bells.is_empty(), "the bell is gone");
}

#[test]
fn raiders_near_a_ringing_bell_glow_unless_a_plugin_hides_them() {
    let mut s = belfry("bell-raiders");
    let seen = raider(&mut s);
    s.tick();
    ring(&mut s);
    assert!(glowing(&mut s, seen));
    assert!(s.game.bells.is_empty(), "a bell is done after it resonated");
    fake::listen();
    fake::answer_with(ids::BELL_RESONATE, 0, |p| {
        p.int(0);
    });
    let hidden = raider(&mut s);
    s.tick();
    ring(&mut s);
    fake::clear_answers();
    assert!(!glowing(&mut s, hidden));
}
