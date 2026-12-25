use super::*;
use crate::game::test_server::TestServer;
use crate::host_ops::op;
use crate::plugin_events::fake;
use crate::plugin_server::sub;
use crate::world_access;
use magnetite_entity::Gone;
use magnetite_jvm::Host as _;
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::{WireReader, WireWriter};
use std::cell::Cell;
use std::rc::Rc;

const RELEASE: i32 = 3;
const GONE: i32 = 1 << 7;

fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&GameHost) -> R) -> R {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    let r = world_access::plugin_code(&s.game, || f(&host));
    s.game.send_gathered();
    r
}

// Flags of an entity or none when nobody knows it.
fn flags(h: &GameHost, id: i32) -> Option<i32> {
    let mut w = WireWriter::new();
    w.int(id);
    let out = h.call(op::MOB_GET, 0, &w.finish()).ok()?;
    let mut r = WireReader::new(&out);
    assert_eq!(r.int(), Some(id));
    r.str();
    r.long();
    r.long();
    r.int();
    for _ in 0..10 {
        r.double();
    }
    r.int()
}

fn set(h: &GameHost, id: i32, key: &str, value: i64) {
    let mut w = WireWriter::new();
    w.int(id).str(key).int(1);
    crate::host_species::Val::Long(value).write(&mut w);
    h.call(op::MOB_STATE, 0, &w.finish()).expect("a write");
}

fn size(h: &GameHost, id: i32) -> Option<i64> {
    let mut w = WireWriter::new();
    w.int(id).str("size").int(0);
    let out = h.call(op::MOB_STATE, 0, &w.finish()).ok()?;
    let v = crate::host_species::Val::read(&mut WireReader::new(&out))?;
    match v {
        crate::host_species::Val::Long(n) => Some(n),
        _ => None,
    }
}

fn seen_by(h: &GameHost, id: i32) -> Option<i32> {
    let mut w = WireWriter::new();
    w.int(id).int(0);
    let out = h
        .call(crate::plugin_entity_api::QUERY, 0, &w.finish())
        .ok()?;
    WireReader::new(&out).int()
}

fn release(h: &GameHost, id: i32) {
    let mut w = WireWriter::new();
    w.int(sub::KEPT).int(RELEASE).int(1).int(id);
    h.call(op::SERVER, 0, &w.finish()).expect("an answer");
}

#[test]
fn plugins_still_read_an_entity_that_left() {
    let (mut s, _, y) = crate::mob_world::tests::world("left-read");
    let at = [6.5, f64::from(y), 6.5];
    let id = s.game.summon("minecraft:slime", at).expect("a slime");
    plugin(&mut s, |h| {
        let now = flags(h, id).expect("a record");
        assert_eq!(now & (GONE | 1), 1);
        set(h, id, "size", 4);
        assert_eq!(seen_by(h, id), Some(1), "the player is told of it at once");
    });
    s.game.remove_entity(id, Gone::Plugin);
    plugin(&mut s, |h| {
        let now = flags(h, id).expect("a kept record");
        assert_eq!(now & GONE, GONE);
        assert_eq!(size(h, id), Some(4), "it keeps its state");
        set(h, id, "size", 2);
        assert_eq!(size(h, id), Some(2), "a plugin may still write");
        assert_eq!(seen_by(h, id), Some(0), "nobody sees it");
        release(h, id);
        assert_eq!(flags(h, id), None, "nothing is left after that");
    });
}

#[test]
fn an_entity_no_plugin_holds_is_forgotten() {
    let (mut s, _, y) = crate::mob_world::tests::world("left-forget");
    let at = [6.5, f64::from(y), 6.5];
    let id = s.game.summon("minecraft:cow", at).expect("a cow");
    s.game.remove_entity(id, Gone::Plugin);
    assert!(!s.game.host.left.lock().has(id));
    assert!(s.game.host.left.lock().resting.is_empty());
    plugin(&mut s, |h| assert_eq!(flags(h, id), None));
}

// Hits an entity once and lets the hit land.
fn hurt(h: &GameHost, id: i32) {
    let mut w = WireWriter::new();
    w.int(id).int(crate::plugin_entity::sub::DAMAGE).double(1.0);
    w.int(-1).str("minecraft:generic").int(0);
    h.call(op::ENTITY, 0, &w.finish()).expect("damage");
    h.settle();
}

fn zombify(h: &GameHost, id: i32) {
    let mut w = WireWriter::new();
    w.int(id).str("zombify");
    crate::host_species::Val::None.write(&mut w);
    h.call(op::MOB_ACTION, 0, &w.finish()).expect("a zombie");
}

fn explode(h: &GameHost, at: [f64; 3]) {
    let mut w = WireWriter::new();
    w.int(crate::host_level::world::EXPLODE);
    for v in [at[0], at[1], at[2], 3.0] {
        w.double(v);
    }
    w.int(0).int(0).int(-1).int(0);
    h.call(crate::host_level::op::WORLD_ACT, 0, &w.finish())
        .expect("an explosion");
}

type Act = fn(&GameHost, i32, [f64; 3]);

// Runs an action on an entity in the event of a hit on it.
fn taken_in_its_event(name: &str, kind: &'static str, act: Act) {
    crate::plugin_events::hook_hurts();
    let (mut s, _, y) = crate::mob_world::tests::world(name);
    let at = [6.5, f64::from(y), 6.5];
    let id = s.game.summon(kind, at).expect("an entity");
    let host = s.game.host.clone();
    let cow = Rc::new(Cell::new(None));
    let found = cow.clone();
    let once = Cell::new(true);
    fake::answer(ev::MOB_DAMAGE, move |_| {
        if once.replace(false) {
            act(&host, id, at);
            // The next entity must not take the place of the old one.
            let there = world_access::game_mut(|g| g.entities.contains(id));
            assert_eq!(there, Some(false), "the entity left at once");
            let next = world_access::game_mut(|g| g.summon("minecraft:cow", at)).flatten();
            found.set(next);
            let whole = crate::lent::with(id, |e| e.id == id && e.kind.name == kind && e.removed);
            assert_eq!(whole, Some(true));
        }
        Vec::new()
    });
    plugin(&mut s, |h| hurt(h, id));
    fake::forget();
    let cow = cow.get().and_then(|id| s.game.entities.get(id));
    let health = cow.and_then(|e| Some(e.mob()?.health));
    assert_eq!(
        health,
        Some(10.0),
        "the hit stays with the entity it was for"
    );
    assert_eq!(s.game.host.left.lock().resting.len(), 1);
    s.tick();
    assert!(s.game.host.left.lock().resting.is_empty());
}

#[test]
fn an_entity_that_leaves_in_its_own_event_stays_whole() {
    taken_in_its_event("left-event", "minecraft:villager", |h, id, _| {
        zombify(h, id);
    });
}

#[test]
fn an_entity_plugins_let_go_of_in_its_own_event_stays_whole() {
    taken_in_its_event("left-let-go", "minecraft:villager", |h, id, _| {
        flags(h, id).expect("a record");
        zombify(h, id);
        assert!(h.left.lock().has(id));
        release(h, id);
        assert!(!h.left.lock().has(id));
    });
}

#[test]
fn an_entity_blown_up_in_its_own_event_stays_whole() {
    taken_in_its_event("left-blast", "minecraft:armor_stand", |h, _, at| {
        explode(h, at);
    });
}
