// Bells that resonate and the raiders around them.

use crate::game::test_server::TestServer;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::plugin_hooks::{fake, ids};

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
    for _ in 0..50 {
        s.tick();
    }
}

#[test]
fn raiders_near_a_ringing_bell_glow_unless_a_plugin_hides_them() {
    let mut s = TestServer::new("bell-raiders");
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
