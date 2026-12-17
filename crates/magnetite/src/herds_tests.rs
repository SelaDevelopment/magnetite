// Tests of parrots on shoulders, herds and ramming goats.

use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::server;
use crate::plugin_events::fake;
use crate::plugin_player::{load, save};
use magnetite_data::entity_data::player as slots;
use magnetite_jvm::events as ev;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;
use std::rc::Rc;

fn near(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    s.game
        .summon(kind, [p.x + 1.0, p.y, p.z])
        .expect("an animal")
}

fn at(s: &mut TestServer, id: i32) -> &mut GameEntity {
    s.game.entities.get_mut(id).expect("an entity")
}

// A player who stands on firm ground with a parrot next to them.
fn with_parrot(name: &str, variant: i32) -> (TestServer, i32, i32) {
    let (mut s, id) = server(name);
    let parrot = near(&mut s, id, "minecraft:parrot");
    let e = at(&mut s, parrot);
    let index = magnetite_data::entity_data::parrot::DATA_VARIANT_ID.index;
    e.meta.set(index, MetaValue::Int(variant));
    assert!(e.tame(id));
    at(&mut s, id).on_ground = true;
    (s, id, parrot)
}

fn shown(s: &mut TestServer, id: i32) -> [Option<MetaValue>; 2] {
    let e = at(s, id);
    [
        slots::DATA_SHOULDER_PARROT_LEFT.index,
        slots::DATA_SHOULDER_PARROT_RIGHT.index,
    ]
    .map(|i| e.meta.get(i).cloned())
}

fn parrots(s: &TestServer) -> Vec<(i32, Vec3, SpawnReason)> {
    let all = s.game.entities.ids();
    all.into_iter()
        .filter_map(|id| s.game.ent(id))
        .filter(|e| e.kind.name == "minecraft:parrot" && !e.removed)
        .map(|e| (e.id, e.pos, e.birth.reason))
        .collect()
}

fn links(s: &TestServer, id: i32) -> Links {
    s.game.ent(id).expect("an entity").links()
}

#[test]
fn a_parrot_rides_a_shoulder_and_flies_off_again() {
    let (mut s, id, parrot) = with_parrot("herd-perch", 3);
    s.game.herd(HerdOp::Perch { parrot, owner: id });
    assert!(parrots(&s).is_empty());
    assert_eq!(
        shown(&mut s, id)[0],
        Some(MetaValue::OptionalUnsignedInt(Some(3)))
    );
    let mut saved = Compound::new();
    save(at(&mut s, id), &mut saved);
    let left = saved.get("ShoulderEntityLeft").and_then(Tag::as_compound);
    let kind = left.and_then(|c| c.get("id")).and_then(Tag::as_str);
    assert_eq!(kind, Some("minecraft:parrot"), "the player saves it");
    set_shoulder(at(&mut s, id), 0, None);
    load(at(&mut s, id), &saved);
    assert_eq!(
        shown(&mut s, id)[0],
        Some(MetaValue::OptionalUnsignedInt(Some(3)))
    );

    // It stays for a second at least.
    s.game.herd(HerdOp::FlyOff(id));
    assert!(parrots(&s).is_empty());
    s.game.tick += PERCH_TICKS + 1;
    let (pos, uuid) = (at(&mut s, id).pos, at(&mut s, id).uuid);
    s.game.herd(HerdOp::FlyOff(id));
    let out = parrots(&s);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1, pos + Vec3::new(0.0, SHOULDER, 0.0));
    assert_eq!(out[0].2, SpawnReason::ShoulderEntity);
    let back = s.game.ent(out[0].0).expect("a parrot");
    assert_eq!(back.mob().expect("a mob").x.owner, Some(id));
    assert_eq!(back.owner_uuid(), Some(uuid));
    assert_eq!(
        shown(&mut s, id)[0],
        Some(MetaValue::OptionalUnsignedInt(None))
    );
}

#[test]
fn both_shoulders_carry_one_parrot_each() {
    let (mut s, id, first) = with_parrot("herd-two", 1);
    let more = [
        near(&mut s, id, "minecraft:parrot"),
        near(&mut s, id, "minecraft:parrot"),
    ];
    for parrot in [first, more[0], more[1]] {
        s.game.herd(HerdOp::Perch { parrot, owner: id });
    }
    assert_eq!(parrots(&s).len(), 1, "the third one finds no place");
    assert!(
        shown(&mut s, id)
            .iter()
            .all(|m| matches!(m, Some(MetaValue::OptionalUnsignedInt(Some(_)))))
    );
}

#[test]
fn a_parrot_that_may_not_spawn_stays_on_the_shoulder() {
    let (mut s, id, parrot) = with_parrot("herd-cancel", 2);
    s.game.herd(HerdOp::Perch { parrot, owner: id });
    s.game.tick += PERCH_TICKS + 1;
    let asked = Rc::new(Cell::new(false));
    let seen = asked.clone();
    fake::answer(ev::ENTITY_SPAWN, move |payload| {
        let shoulder = String::from_utf8_lossy(payload).contains("SHOULDER_ENTITY");
        seen.set(seen.get() || shoulder);
        vec![1]
    });
    s.game.herd(HerdOp::FlyOff(id));
    fake::forget();
    assert!(asked.get());
    assert!(parrots(&s).is_empty());
    assert_eq!(
        shown(&mut s, id)[0],
        Some(MetaValue::OptionalUnsignedInt(Some(2)))
    );
    s.game.herd(HerdOp::FlyOff(id));
    assert_eq!(parrots(&s).len(), 1);
}

#[test]
fn a_fall_or_a_hit_scares_parrots() {
    let (mut s, id, parrot) = with_parrot("herd-scare", 2);
    let flies = |e: &GameEntity| {
        let mut fx = Vec::new();
        unsettle(e, &mut fx);
        !fx.is_empty()
    };
    at(&mut s, id).fall_distance = 3.0;
    assert!(!flies(at(&mut s, id)), "nobody sits there");
    at(&mut s, id).fall_distance = 0.0;
    s.game.herd(HerdOp::Perch { parrot, owner: id });
    assert!(!flies(at(&mut s, id)));
    at(&mut s, id).fall_distance = 0.6;
    assert!(flies(at(&mut s, id)));
    at(&mut s, id).fall_distance = 0.0;
    at(&mut s, id).in_water = true;
    assert!(flies(at(&mut s, id)));
    at(&mut s, id).in_water = false;
    s.game.tick += PERCH_TICKS + 1;
    s.game
        .run_console_capture("damage @a[limit=1] 1 minecraft:generic");
    assert_eq!(parrots(&s).len(), 1, "a hit scares it off");
}

#[test]
fn spectators_carry_no_parrots() {
    let (mut s, id, parrot) = with_parrot("herd-ghost", 2);
    s.game.herd(HerdOp::Perch { parrot, owner: id });
    s.game.tick += PERCH_TICKS + 1;
    s.game.run_console_capture("gamemode spectator @a");
    assert_eq!(parrots(&s).len(), 1);
    assert!(!may_carry(at(&mut s, id)));
}

#[test]
fn llamas_form_one_line() {
    let (mut s, id) = server("herd-llamas");
    let [a, b, c] = [0; 3].map(|_| near(&mut s, id, "minecraft:llama"));
    let join = |s: &mut TestServer, mob, leader| s.game.herd(HerdOp::Join { mob, leader });
    join(&mut s, b, a);
    join(&mut s, c, a);
    assert_eq!(links(&s, b).ahead, Some(a));
    assert_eq!(links(&s, a).behind, Some(b));
    assert_eq!(links(&s, c).ahead, None, "only one walks behind a llama");
    join(&mut s, c, b);
    assert_eq!(links(&s, c).ahead, Some(b));
    s.game.herd(HerdOp::Leave(b));
    assert_eq!((links(&s, b).ahead, links(&s, a).behind), (None, None));
    assert_eq!(links(&s, c).ahead, Some(b), "the rest stays together");
}

#[test]
fn a_school_has_a_limit() {
    let (mut s, id) = server("herd-fish");
    let fish: Vec<i32> = (0..7)
        .map(|_| near(&mut s, id, "minecraft:salmon"))
        .collect();
    for &mob in &fish[1..] {
        s.game.herd(HerdOp::Join {
            mob,
            leader: fish[0],
        });
    }
    let most = most_in_school("minecraft:salmon");
    assert_eq!(links(&s, fish[0]).size, most);
    let behind = fish.iter().filter(|f| links(&s, **f).ahead.is_some());
    assert_eq!(behind.count() as i32, most - 1);
    s.game.herd(HerdOp::Leave(fish[1]));
    assert_eq!(links(&s, fish[0]).size, most - 1);
}

#[test]
fn a_goat_pushes_whom_it_rams() {
    let (mut s, id) = server("herd-ram");
    let [goat, sheep] = ["minecraft:goat", "minecraft:sheep"].map(|k| near(&mut s, id, k));
    let full = at(&mut s, sheep).mob().expect("a mob").health;
    for victim in [sheep, id] {
        at(&mut s, victim).vel = Vec3::ZERO;
        s.game.herd(HerdOp::Ram {
            goat,
            victim,
            damage: 2.0,
            power: 2.0,
            yaw: -90.0,
        });
    }
    let e = at(&mut s, sheep);
    assert_eq!(e.mob().expect("a mob").health, full - 2.0);
    assert!(e.vel.x > 0.5, "east, {:?}", e.vel);
    assert!(at(&mut s, id).vel.x > 0.5);
}
