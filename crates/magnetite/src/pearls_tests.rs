// Landings of ender pearls.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::server;
use crate::plugin_events::fake;
use magnetite_entity::Vec3;
use magnetite_jvm::events as ev;
use std::cell::RefCell;
use std::rc::Rc;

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
fn a_pearl_moves_and_hurts_its_thrower() {
    let (mut s, id) = server("pearl");
    let from = s.game.ent(id).expect("a player").pos;
    let to = from + Vec3::new(5.0, 1.0, 0.0);
    let p = pearl(&mut s, to);
    let before = health(&s, id);
    let heard = Rc::new(RefCell::new(String::new()));
    let note = heard.clone();
    fake::answer(ev::ENTITY_DAMAGE, move |p| {
        *note.borrow_mut() = String::from_utf8_lossy(p).into_owned();
        Vec::new()
    });
    s.game.pearl_landed(p, id, to);
    fake::forget();
    let e = s.game.ent(id).expect("a player");
    assert!(e.pos.distance_sqr(to) < 1.0e-6);
    assert_eq!(e.fall_distance, 0.0);
    assert_eq!(health(&s, id), before - 5.0);
    assert!(heard.borrow().contains("ender_pearl"));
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

#[test]
fn now_and_then_an_endermite_appears() {
    let (mut s, id) = server("pearl-mite");
    let home = s.game.ent(id).expect("a player").pos;
    let mut mites = Vec::new();
    for _ in 0..400 {
        s.game.pearl_landed(0, id, home);
        let e = s.game.entities.get_mut(id).expect("a player");
        if let Some(st) = crate::survival::state(e) {
            st.health = 20.0;
        }
        mites = crate::mob_world::tests::of_kind(&mut s, "minecraft:endermite");
        if !mites.is_empty() {
            break;
        }
    }
    let mite = s.game.ent(*mites.first().expect("a mite")).expect("a mite");
    let why = magnetite_entity::birth::SpawnReason::EnderPearl;
    assert_eq!(mite.birth.reason, why);
}

#[test]
fn a_sleeping_thrower_stays_in_bed() {
    let (mut s, id) = server("pearl-sleep");
    let e = s.game.entities.get_mut(id).expect("a player");
    let from = e.pos;
    crate::survival::state(e).expect("a state").sleeping = Some([0, 0, 0]);
    s.game.pearl_landed(0, id, from + Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(s.game.ent(id).expect("a player").pos, from);
}
