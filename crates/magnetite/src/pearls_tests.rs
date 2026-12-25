// Landings of ender pearls.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::server;
use crate::plugin_events::fake;
use magnetite_entity::Vec3;
use magnetite_jvm::events as ev;

fn pearl(s: &mut TestServer, at: Vec3) -> i32 {
    s.game
        .summon("minecraft:ender_pearl", at.to_array())
        .expect("a pearl")
}

fn health(s: &TestServer, id: i32) -> f32 {
    let e = s.game.ent(id).expect("a player");
    e.player().expect("a player").survival.health
}

#[test]
fn a_refused_pearl_does_nothing() {
    let (mut s, id) = server("pearl-refused");
    let from = s.game.ent(id).expect("a player").pos;
    let to = from + Vec3::new(5.0, 1.0, 0.0);
    let p = pearl(&mut s, to);
    let before = health(&s, id);
    fake::answer(ev::TELEPORT, |_| vec![ev::CANCELLED]);
    s.game.pearl_landed(p, id, to);
    fake::forget();
    assert_eq!(s.game.ent(id).expect("a player").pos, from);
    assert_eq!(health(&s, id), before);
}
