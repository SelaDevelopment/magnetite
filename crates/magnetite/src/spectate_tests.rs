// Spectators look through entities and plugins have a say.

use crate::game::test_server::TestServer;
use crate::plugin_events::{cause, fake as events};
use magnetite_entity::Vec3;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_jvm::events::TELEPORT;
use magnetite_jvm::wire::WireReader;
use std::cell::RefCell;
use std::rc::Rc;

// A spectator and a pig without a mind some blocks away.
fn watched(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..400 {
        s.tick();
        if s.game
            .views
            .values()
            .any(|v| v.sent_chunks().next().is_some())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let id = *s.game.views.keys().next().expect("a player");
    s.game.run_console_capture("gamemode spectator @a");
    let at = place(&s, id);
    let pig = s
        .game
        .summon("minecraft:pig", (at + Vec3::new(3.0, 0.0, 0.0)).to_array())
        .expect("a pig");
    if let Some(e) = s.game.entities.get_mut(pig) {
        e.no_gravity = true;
        if let Some(m) = e.mob_mut() {
            m.x.no_ai = true;
        }
    }
    (s, id, pig)
}

fn place(s: &TestServer, id: i32) -> Vec3 {
    s.game.ent(id).expect("an entity").pos
}

fn camera(s: &TestServer, id: i32) -> Option<i32> {
    let e = s.game.ent(id).expect("an entity");
    e.player().expect("a player").camera
}

// Notes the cause of every teleport and lets it happen or not.
fn note_teleports(allowed: bool) -> Rc<RefCell<Vec<i32>>> {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let notes = heard.clone();
    events::answer(TELEPORT, move |payload| {
        let mut r = WireReader::new(payload);
        r.int();
        notes.borrow_mut().extend(r.int());
        vec![u8::from(!allowed)]
    });
    heard
}

#[test]
fn a_spectator_asks_before_it_moves_into_its_camera() {
    let (mut s, id, pig) = watched("camera-ask");
    let heard = note_teleports(true);
    assert!(s.game.set_camera(id, Some(pig)));
    assert_eq!((camera(&s, id), place(&s, id)), (Some(pig), place(&s, pig)));
    assert!(s.game.set_camera(id, Some(pig)), "it looks there already");
    assert!(s.game.set_camera(id, None));
    assert_eq!(camera(&s, id), None);
    assert_eq!(*heard.borrow(), [cause::SPECTATE]);
    events::forget();
}

#[test]
fn a_refused_teleport_leaves_the_camera_on_its_target() {
    let (mut s, id, pig) = watched("camera-refuse");
    let before = place(&s, id);
    note_teleports(false);
    assert!(s.game.set_camera(id, Some(pig)));
    events::forget();
    assert_eq!((camera(&s, id), place(&s, id)), (Some(pig), before));
    s.tick();
    assert_eq!(place(&s, id), place(&s, pig), "the next tick follows it");
}

#[test]
fn plugins_may_keep_a_spectator_from_looking() {
    let (mut s, id, pig) = watched("camera-cancel");
    fake::listen();
    fake::answer(ids::SPECTATE, vec![CANCELLED]);
    assert!(!s.game.set_camera(id, Some(pig)));
    fake::clear_answers();
    assert_eq!(camera(&s, id), None);
}

#[test]
fn a_spectator_follows_its_camera_until_it_is_gone() {
    let (mut s, id, pig) = watched("camera-follow");
    s.game.set_camera(id, Some(pig));
    let there = place(&s, pig) + Vec3::new(2.0, 1.0, 0.0);
    s.game
        .move_entity(pig, there.to_array(), Some([90.0, 10.0]));
    s.tick();
    let e = s.game.ent(id).expect("a player");
    assert_eq!((e.pos, e.yaw, e.pitch), (there, 90.0, 10.0));
    s.game.kill(pig);
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(camera(&s, id), None);
}

#[test]
fn a_spectator_teleports_to_any_entity() {
    let (mut s, id, pig) = watched("spectate-any");
    let uuid = s.game.ent(pig).expect("the pig").uuid;
    s.game.spectate_teleport(id, &uuid::Uuid::nil().to_string());
    assert_ne!(place(&s, id), place(&s, pig), "nobody has that id");
    s.game.spectate_teleport(id, &uuid.to_string());
    assert_eq!(place(&s, id), place(&s, pig));
}

#[test]
fn a_teleport_by_command_ends_the_view_through_another() {
    let (mut s, id, pig) = watched("camera-tp");
    s.game.set_camera(id, Some(pig));
    let to = place(&s, pig) + Vec3::new(0.0, 5.0, 0.0);
    let (x, y, z) = (to.x, to.y, to.z);
    s.game.run_console_capture(&format!("tp @a {x} {y} {z}"));
    assert_eq!((camera(&s, id), place(&s, id)), (None, to));
}

#[test]
fn only_what_a_player_can_aim_at_takes_the_camera() {
    let (mut s, id, _) = watched("spectate-aim");
    let at = place(&s, id).to_array();
    let mut aimed = |kind: &str| {
        let e = s.game.summon(kind, at);
        let e = e.unwrap_or_else(|| panic!("no {kind}"));
        let yes = super::pickable(s.game.ent(e).expect("an entity"));
        s.game.remove_entity(e, magnetite_entity::Gone::Quiet);
        yes
    };
    for kind in [
        "pig",
        "armor_stand",
        "interaction",
        "oak_boat",
        "tnt_minecart",
        "end_crystal",
        "wind_charge",
        "shulker_bullet",
    ] {
        assert!(aimed(&format!("minecraft:{kind}")), "{kind}");
    }
    for kind in [
        "ender_dragon",
        "snowball",
        "egg",
        "experience_orb",
        "firework_rocket",
        "area_effect_cloud",
        "block_display",
        "marker",
    ] {
        assert!(!aimed(&format!("minecraft:{kind}")), "{kind}");
    }
}

#[test]
fn every_summonable_kind_can_be_summoned() {
    let (mut s, id, _) = watched("summon-all");
    let at = place(&s, id).to_array();
    let mut missing = Vec::new();
    for kind in magnetite_data::entities::ENTITY_TYPES
        .iter()
        .filter(|k| k.summonable)
    {
        match s.game.summon(kind.name, at) {
            Some(e) => s.game.remove_entity(e, magnetite_entity::Gone::Quiet),
            None => missing.push(kind.name),
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}
