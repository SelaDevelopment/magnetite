// Plugin calls on entities that wait for their event.

use super::*;
use crate::host_mobs::write;
use crate::host_ops::op;
use magnetite_command::Lists;
use magnetite_entity::{Rng, Vec3, new_mob};
use magnetite_jvm::wire::{WireReader, WireWriter};
use parking_lot::Mutex;
use std::sync::atomic::AtomicI32;

pub(crate) fn host(name: &str) -> GameHost {
    let dir = std::env::temp_dir().join(format!("magnetite-fresh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let lists = Arc::new(Mutex::new(Lists::load(&dir, false, 4)));
    GameHost::new(lists, Arc::new(AtomicI32::new(50)))
}

fn mob(kind: &str) -> Fresh {
    let kind = magnetite_data::entities::by_name(kind).unwrap();
    new_mob(0, kind, Vec3::new(1.5, 64.0, 1.5), Rng::new(3)).unwrap()
}

// True when plugin calls find the entity.
fn known(h: &GameHost, id: i32) -> bool {
    let mut w = WireWriter::new();
    w.int(id);
    h.host_call(op::MOB_GET, 0, &w.finish()).is_ok()
}

fn change(h: &GameHost, id: i32, kind: i32, rest: impl FnOnce(&mut WireWriter)) {
    let mut w = WireWriter::new();
    w.int(id).int(kind);
    rest(&mut w);
    h.mob_write(0, &mut WireReader::new(&w.finish())).unwrap();
}

#[test]
fn changes_during_the_event_reach_the_entity() {
    let h = host("change");
    let mut asked = 0;
    let left = show_on(&h, 0, vec![mob("minecraft:zombie")], &mut |names| {
        asked += 1;
        let id = names[0].id;
        assert!(id >= 50, "plugins get a real id");
        assert!(known(&h, id));
        change(&h, id, write::HEALTH, |w| {
            w.double(7.0);
        });
        change(&h, id, write::VELOCITY, |w| {
            w.double(0.0).double(2.0).double(0.0);
        });
        change(&h, id, write::NAME, |w| {
            w.str("{\"text\":\"Bob\"}").int(1);
        });
    });
    assert_eq!(asked, 1);
    let e = &left[0];
    assert_eq!(e.mob().unwrap().health, 7.0);
    assert_eq!(e.vel.y, 2.0);
    assert!(
        MobRec::of(&spawned(left.into_iter().next().unwrap()))
            .name
            .contains("Bob")
    );
    assert!(h.ops.lock().pending.is_empty());
}

#[test]
fn an_entity_a_plugin_removes_does_not_come_back() {
    let h = host("remove");
    let two = vec![mob("minecraft:zombie"), mob("minecraft:pig")];
    let mut gone = 0;
    let left = show_on(&h, 0, two, &mut |names| {
        gone = names[0].id;
        change(&h, gone, write::REMOVE, |_| {});
    });
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].kind.name, "minecraft:pig");
    assert!(!known(&h, gone));
    assert!(known(&h, left[0].id));
}
