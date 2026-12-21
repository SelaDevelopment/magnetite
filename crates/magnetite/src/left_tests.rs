use super::*;
use crate::game::test_server::TestServer;
use crate::host_ops::op;
use crate::plugin_server::sub;
use crate::world_access;
use magnetite_entity::Gone;
use magnetite_jvm::Host as _;
use magnetite_jvm::wire::{WireReader, WireWriter};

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
    plugin(&mut s, |h| assert_eq!(flags(h, id), None));
}
