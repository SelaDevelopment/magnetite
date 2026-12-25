// Puts new entities where plugin calls find them while their events run.

use crate::host::GameHost;
use crate::host_mobs::MobRec;
use crate::host_ops::Pending;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::projectile_hooks::Named;
use magnetite_entity::{Gone, entity_hooks, spawned, unspawned};
use std::sync::{Arc, OnceLock};

static HOST: OnceLock<Arc<GameHost>> = OnceLock::new();

/// Remembers the host plugin calls go through.
pub(crate) fn init(host: Arc<GameHost>) {
    let _ = HOST.set(host);
    fresh::set_shower(show);
}

fn show(dim: Option<u8>, list: Vec<Fresh>, ask: &mut dyn FnMut(&[Named<'static>])) -> Vec<Fresh> {
    let Some(host) = HOST.get() else {
        let names: Vec<_> = list.iter().map(Named::of).collect();
        ask(&names);
        return list;
    };
    show_on(
        host,
        dim.unwrap_or_else(crate::plugin_events::current_dim),
        list,
        ask,
    )
}

// Queues the entities like ones a plugin spawned and takes them back after the event.
fn show_on(
    host: &GameHost,
    dim: u8,
    list: Vec<Fresh>,
    ask: &mut dyn FnMut(&[Named<'static>]),
) -> Vec<Fresh> {
    let mut names = Vec::with_capacity(list.len());
    {
        let mut ops = host.ops.lock();
        for e in list {
            let mut e = spawned(e);
            if e.id <= 0 {
                e.id = magnetite_entity::take_id(&host.entity_ids, e.kind.name);
            }
            e.dim = dim;
            // Plugins see the gear a mob spawns with.
            let special = crate::loot_world::special_at(dim, e.pos);
            e.finalize_equipment(crate::survival::rules::difficulty(), special);
            names.push(Named::of(&e));
            ops.asking.push(e.id);
            let rec = MobRec {
                joining: true,
                ..MobRec::of(&e)
            };
            ops.mobs.insert(e.id, rec);
            ops.pending.push(Pending::Spawn(dim, Box::new(e)));
        }
    }
    ask(&names);
    let mut ops = host.ops.lock();
    let mut left = Vec::with_capacity(names.len());
    let mut gone = Vec::new();
    ops.asking.retain(|id| !names.iter().any(|n| n.id == *id));
    for n in &names {
        if let Some(rec) = ops.mobs.get_mut(n.id) {
            rec.joining = false;
        }
        let at = ops
            .pending
            .iter()
            .position(|p| matches!(p, Pending::Spawn(_, e) if e.id == n.id));
        let Some(Pending::Spawn(_, e)) = at.map(|at| ops.pending.remove(at)) else {
            continue;
        };
        if e.removed {
            ops.mobs.remove(n.id);
            gone.push(e);
        } else {
            left.extend(unspawned(*e));
        }
    }
    drop(ops);
    for mut e in gone {
        host.departures.lock().note(&e, Gone::Plugin);
        entity_hooks::gone(&mut e, Gone::Plugin);
        host.left.lock().keep((*e).into());
    }
    left
}

/// The host plugin calls go through.
pub(crate) fn host() -> Option<&'static GameHost> {
    HOST.get().map(|h| &**h)
}

/// Forgets an entity that does not spawn.
pub(crate) fn forget(id: i32) {
    if let Some(host) = HOST.get() {
        host.ops.lock().mobs.remove(id);
    }
}

#[cfg(test)]
#[path = "fresh_tests.rs"]
pub(crate) mod fresh_tests;
