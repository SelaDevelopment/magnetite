// Entities a plugin made that wait until it adds them to a world.

use crate::game::GameEntity;
use crate::host::GameHost;
use crate::host_mobs::{MobWrite, write_queued};
use crate::host_ops::{Ops, Pending};
use crate::shown_rides::Ride;
use crate::world_access;
use magnetite_entity::birth::SpawnReason;
use magnetite_jvm::wire::{WireReader, WireWriter};
use std::collections::HashSet;
use uuid::Uuid;

/// What a plugin does with an entity it made.
pub(crate) mod act {
    /// Adds it to a world.
    pub const JOIN: i32 = 0;
    /// Throws it away.
    pub const FORGET: i32 = 1;
    /// Asks if it still waits.
    pub const WAITS: i32 = 2;
    /// Tells of entities no plugin has any more.
    pub const RELEASE: i32 = 3;
}

// Rider and vehicle of a queued riding change.
fn pair(p: &Pending) -> Option<(i32, i32)> {
    let Pending::MobState(id, key, v) = p else {
        return None;
    };
    match crate::host_species::ride_of(*id, key, v)? {
        Ride::Mount { rider, vehicle } | Ride::Drop { rider, vehicle } => Some((rider, vehicle)),
        Ride::Leave { .. } | Ride::Empty { .. } => None,
    }
}

// True for work about one of the entities.
fn about(p: &Pending, held: &HashSet<i32>) -> bool {
    let of = match p {
        Pending::Spawn(_, e) => e.id,
        Pending::Away(id)
        | Pending::Mob(id, _)
        | Pending::MobState(id, ..)
        | Pending::Thing(id, ..) => *id,
        _ => return false,
    };
    held.contains(&of) || pair(p).is_some_and(|(rider, _)| held.contains(&rider))
}

/// Splits writes into those that can land and leaves the others in the list.
pub(crate) fn split_ready<T>(list: &mut Vec<(i32, T)>, held: &HashSet<i32>) -> Vec<(i32, T)> {
    let all = std::mem::take(list);
    if held.is_empty() {
        return all;
    }
    let (stay, ready) = all.into_iter().partition(|(id, _)| held.contains(id));
    *list = stay;
    ready
}

impl Ops {
    // The entities whose work has to wait.
    fn held(&self) -> HashSet<i32> {
        let away = self.pending.iter().filter_map(|p| match p {
            Pending::Away(id) => Some(*id),
            _ => None,
        });
        self.kept.iter().copied().chain(away).collect()
    }

    /// True for an entity that did not join its world yet.
    pub(crate) fn waits_for(&self, id: i32) -> bool {
        self.pending.iter().any(|p| match p {
            Pending::Spawn(_, e) => e.id == id,
            Pending::Away(of) => *of == id,
            _ => false,
        })
    }

    /// Takes the work that can land now.
    pub(crate) fn take_ready(&mut self) -> Vec<Pending> {
        let held = self.held();
        let all = std::mem::take(&mut self.pending);
        if held.is_empty() {
            return all;
        }
        let (stay, ready) = all.into_iter().partition(|p| about(p, &held));
        self.pending = stay;
        ready
    }

    /// True when some work can land now.
    pub(crate) fn ready(&self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let held = self.held();
        self.pending.iter().any(|p| !about(p, &held))
    }

    /// The entities that will ride one that waits too.
    pub(crate) fn riders_of(&self, id: i32) -> Vec<i32> {
        let mut out = self.stack_of(id);
        let direct = |rider: &i32| {
            let mut rides = self.pending.iter().rev().filter_map(pair);
            rides.find(|p| p.0 == *rider).is_some_and(|p| p.1 == id)
        };
        out.retain(|rider| *rider != id && direct(rider));
        out
    }

    // An entity with everything that rides it.
    fn stack_of(&self, id: i32) -> Vec<i32> {
        let mut out = vec![id];
        let mut i = 0;
        while let Some(&vehicle) = out.get(i) {
            for (rider, _) in self
                .pending
                .iter()
                .filter_map(pair)
                .filter(|r| r.1 == vehicle)
            {
                if !out.contains(&rider) {
                    out.push(rider);
                }
            }
            i += 1;
        }
        out
    }

    /// Notes the waiting entities that share the uuid of a new one.
    pub(crate) fn copied(&mut self, uuid: Uuid) {
        let same = self.pending.iter().filter_map(|p| match p {
            Pending::Spawn(_, e) if e.uuid == uuid => Some(e.id),
            _ => None,
        });
        self.twins.extend(same);
    }

    // Lets an entity and its riders join a world.
    fn join(&mut self, id: i32, dim: u8, why: SpawnReason) {
        let mut ids = self.stack_of(id);
        ids.retain(|id| self.kept.remove(id));
        self.twins.retain(|id| !ids.contains(id));
        self.asking.retain(|id| !ids.contains(id));
        let mine = |p: &mut Pending| matches!(p, Pending::Spawn(_, e) if ids.contains(&e.id));
        let mut spawns: Vec<Pending> = self.pending.extract_if(.., mine).collect();
        // The vehicle joins before its riders.
        spawns.sort_by_key(|p| match p {
            Pending::Spawn(_, e) => ids.iter().position(|id| *id == e.id),
            _ => None,
        });
        for p in &mut spawns {
            if let Pending::Spawn(to, e) = p {
                (*to, e.dim) = (dim, dim);
                // A saved reason stays.
                if e.birth.told.is_some() {
                    e.birth.told = Some(why);
                } else {
                    e.birth.reason = why;
                }
            }
        }
        for p in &mut self.pending {
            // Plugins hear nothing about riders that sat down before.
            if let Pending::MobState(of, key, _) = p
                && key == "ride"
                && ids.contains(of)
            {
                "seat".clone_into(key);
            }
        }
        spawns.append(&mut self.pending);
        self.pending = spawns;
        for id in ids {
            if let Some(rec) = self.mobs.get_mut(id) {
                (rec.joining, rec.dim) = (false, dim);
            }
        }
    }
}

impl GameHost {
    /// The entities whose work has to wait.
    pub(crate) fn held(&self) -> HashSet<i32> {
        self.ops.lock().held()
    }

    /// Changes an entity that waits to join or one that left. The change may ask plugins.
    pub(crate) fn change_queued<R>(
        &self,
        id: i32,
        change: impl FnOnce(u8, &mut GameEntity) -> R,
    ) -> Option<R> {
        let found = |p: &&mut Pending| matches!(p, Pending::Spawn(_, e) if e.id == id);
        let taken = self.ops.lock().pending.iter_mut().find(found).map(|p| {
            // Its place in the queue stays.
            std::mem::replace(p, Pending::Away(id))
        });
        let Some(Pending::Spawn(dim, mut e)) = taken else {
            return self.change_left(id, |e| change(e.dim, e));
        };
        let out = magnetite_entity::apart(id, || change(dim, &mut e));
        let mut ops = self.ops.lock();
        // One that was thrown away meanwhile does not come back.
        let place = |p: &&mut Pending| matches!(p, Pending::Away(of) if *of == id);
        if let Some(p) = ops.pending.iter_mut().find(place) {
            *p = Pending::Spawn(dim, e);
        }
        Some(out)
    }

    // True when the world has the uuid of an entity or of one of its riders.
    fn twin_of(&self, id: i32, dim: u8) -> bool {
        let uuids: Vec<Uuid> = {
            let ops = self.ops.lock();
            let ids = ops.stack_of(id);
            let of = |p: &Pending| match p {
                // A new entity has a uuid of its own.
                Pending::Spawn(_, e) if ids.contains(&e.id) => {
                    let old = e.birth.told.is_some() || ops.twins.contains(&e.id);
                    old.then_some(e.uuid)
                }
                _ => None,
            };
            ops.pending.iter().filter_map(of).collect()
        };
        world_access::game(|g| g.knows_uuid(dim, &uuids)) == Some(true)
    }

    /// Adds an entity a plugin made to a world or throws it away.
    pub(crate) fn kept_op(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let (what, id) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
        if what == act::RELEASE {
            // The first number tells how many ids follow.
            let ids: Vec<i32> = (0..id).map_while(|_| r.int()).collect();
            self.left.lock().release(&ids);
            w.int(1);
            return Ok(());
        }
        let waits = self.ops.lock().kept.contains(&id);
        match what {
            act::FORGET if waits => self.drop_spawn(id),
            act::JOIN if waits => {
                let dim = self.world_dim(r.int().ok_or(-1)?).ok_or(-1)?;
                if self.twin_of(id, dim) {
                    w.int(0);
                    return Ok(());
                }
                let why = r.str().and_then(SpawnReason::by_name).unwrap_or_default();
                // A place may follow.
                if r.int() == Some(1) {
                    let mut at = [0.0; 5];
                    for v in &mut at {
                        *v = r.double().ok_or(-1)?;
                    }
                    let [x, y, z, yaw, pitch] = at;
                    let turn = [yaw as f32, pitch as f32];
                    let go = MobWrite::Teleport(dim, [x, y, z], turn, 0);
                    if let Some(rec) = self.ops.lock().mobs.get_mut(id) {
                        go.show(rec);
                    }
                    self.change_queued(id, |_, e| write_queued(e, dim, go));
                }
                self.ops.lock().join(id, dim, why);
            }
            act::WAITS | act::FORGET | act::JOIN => {}
            _ => return Err(-1),
        }
        w.int(i32::from(waits));
        Ok(())
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
