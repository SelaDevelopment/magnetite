// Entities a plugin made that wait until it adds them to a world.

use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use crate::host_mobs::{MobRec, MobWrite, write_queued};
use crate::host_ops::{Ops, Pending};
use crate::host_species::{Val, riding};
use crate::shown_rides::Ride;
use crate::view::Outgoing;
use crate::world_access;
use magnetite_entity::Taken;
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

/// The entities whose work may have to wait.
pub(crate) struct Held {
    // Those a plugin did not add yet.
    kept: HashSet<i32>,
    // Those a change works on.
    away: HashSet<i32>,
}

impl Held {
    /// True when work on an entity waits. An action runs on one that is in no world too.
    pub(crate) fn stops(&self, id: i32, acts: bool) -> bool {
        self.away.contains(&id) || !acts && self.kept.contains(&id)
    }

    fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.away.is_empty()
    }

    // True for queued work that has to wait.
    fn about(&self, p: &Pending) -> bool {
        match p {
            Pending::Spawn(_, e) => self.stops(e.id, false),
            Pending::Away(id, _) => self.stops(*id, false),
            Pending::Mob(id, w) => self.stops(*id, !matches!(w, MobWrite::Teleport(..))),
            Pending::MobState(id, key, _) => {
                self.stops(*id, !riding(key))
                    || pair(p).is_some_and(|(rider, _)| self.stops(rider, false))
            }
            Pending::Thing(id, ..) => self.stops(*id, true),
            _ => false,
        }
    }
}

// Lets a waiting entity join a world.
fn arrive(e: &mut GameEntity, dim: u8, why: SpawnReason) {
    e.dim = dim;
    // A saved reason stays.
    if e.birth.told.is_some() {
        e.birth.told = Some(why);
    } else {
        e.birth.reason = why;
    }
}

impl Ops {
    // The entities whose work has to wait.
    fn held(&self) -> Held {
        let away = self.pending.iter().filter_map(|p| match p {
            Pending::Away(id, _) => Some(*id),
            _ => None,
        });
        Held {
            kept: self.kept.clone(),
            away: away.collect(),
        }
    }

    // Takes a waiting entity and leaves its place in the queue.
    fn borrow(&mut self, id: i32) -> Option<(u8, Box<GameEntity>)> {
        let found = |p: &&mut Pending| matches!(p, Pending::Spawn(_, e) if e.id == id);
        let place = self.pending.iter_mut().find(found)?;
        match std::mem::replace(place, Pending::Away(id, None)) {
            Pending::Spawn(dim, e) => Some((dim, e)),
            _ => None,
        }
    }

    // Puts a waiting entity back. False for one that was thrown away meanwhile.
    fn give_back(&mut self, dim: u8, mut e: Box<GameEntity>) -> bool {
        let id = e.id;
        let place = |p: &&mut Pending| matches!(p, Pending::Away(of, _) if *of == id);
        let Some(p) = self.pending.iter_mut().find(place) else {
            return false;
        };
        let mut to = dim;
        if let Pending::Away(_, Some((dim, why))) = p {
            to = *dim;
            arrive(&mut e, to, *why);
        }
        *p = Pending::Spawn(to, e);
        true
    }

    // Moves the riding changes of an entity to the one that took its place.
    fn hand_over(&mut self, old: i32, new: i32) {
        for p in &mut self.pending {
            if let Pending::MobState(id, key, v) = p
                && riding(key)
            {
                if *id == old {
                    *id = new;
                }
                if v.int() == Some(old) {
                    *v = Val::Long(i64::from(new));
                }
            }
        }
    }

    /// The uuid of an entity that waits in the queue.
    pub(crate) fn uuid_of(&self, id: i32) -> Option<Uuid> {
        self.pending.iter().find_map(|p| match p {
            Pending::Spawn(_, e) if e.id == id => Some(e.uuid),
            _ => None,
        })
    }

    /// True for an entity that did not join its world yet.
    pub(crate) fn waits_for(&self, id: i32) -> bool {
        self.pending.iter().any(|p| match p {
            Pending::Spawn(_, e) => e.id == id,
            Pending::Away(of, _) => *of == id,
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
        let (stay, ready) = all.into_iter().partition(|p| held.about(p));
        self.pending = stay;
        ready
    }

    /// True when some work can land now.
    pub(crate) fn ready(&self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let held = self.held();
        self.pending.iter().any(|p| !held.about(p))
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
                *to = dim;
                arrive(e, dim, why);
            }
        }
        for p in &mut self.pending {
            // One that a change holds joins after it.
            if let Pending::Away(of, how) = p
                && ids.contains(of)
            {
                *how = Some((dim, why));
            }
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
    pub(crate) fn held(&self) -> Held {
        self.ops.lock().held()
    }

    /// Changes an entity that waits to join or one that left. The change may ask plugins.
    pub(crate) fn change_queued<R>(
        &self,
        id: i32,
        change: impl FnOnce(u8, &mut GameEntity) -> R,
    ) -> Option<R> {
        let taken = self.ops.lock().borrow(id);
        let Some((dim, mut e)) = taken else {
            return self.change_left(id, |e| change(e.dim, e));
        };
        let out = magnetite_entity::apart(id, || change(dim, &mut e));
        self.ops.lock().give_back(dim, e);
        Some(out)
    }

    /// True for a waiting entity that an action runs on now.
    pub(crate) fn visits(&self, id: i32) -> bool {
        self.ops.lock().visiting.contains(&id)
    }

    /// Lets a new entity take the queued tags and rides of a waiting one it replaces.
    pub(crate) fn hand_over(&self, old: i32, new: i32) {
        self.entity_ops.lock().hand_over(old, new);
        self.ops.lock().hand_over(old, new);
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

// Waiting entities that stand in the store until the action on them ends.
struct Visit<'a> {
    game: &'a mut Game,
    ids: Vec<i32>,
    // World that was active before.
    before: u8,
    // Packets that waited before.
    sent: usize,
}

impl Drop for Visit<'_> {
    fn drop(&mut self) {
        // No client knows these entities.
        let of = &self.ids;
        let mut at = 0;
        self.game.outbox.retain(|o| {
            at += 1;
            at <= self.sent || !matches!(o, Outgoing::Tracking(id, _) if of.contains(id))
        });
        for &id in &self.ids {
            self.game.end_visit(id);
        }
        self.game.enter(self.before);
    }
}

impl Game {
    // Puts a waiting entity into the store. No list or client learns of it.
    fn begin_visit(&mut self, id: i32) -> bool {
        let taken = {
            let mut ops = self.host.ops.lock();
            if !ops.kept.contains(&id) {
                return false;
            }
            let Some(taken) = ops.borrow(id) else {
                return false;
            };
            ops.visiting.push(id);
            taken
        };
        let (dim, mut e) = taken;
        e.dim = dim;
        e.chunk = e.chunk_of_pos();
        let state = e.pub_state();
        self.entities.lodge(id, *e, state);
        true
    }

    // Puts a waiting entity back into the queue.
    fn end_visit(&mut self, id: i32) {
        let e = self.entities.remove(id).map(Taken::into_inner);
        self.host.ops.lock().visiting.retain(|v| *v != id);
        let Some(e) = e else {
            // The action took it away.
            self.host.drop_spawn(id);
            return;
        };
        // A move may have put it into the list of a chunk.
        let (dim, chunk) = (e.dim, e.chunk);
        self.with_dim(dim, |g| {
            if let Some(c) = g.chunks.get_mut(&chunk) {
                c.inner_mut().entities.retain(|&x| x != id);
            }
        });
        let mut ops = self.host.ops.lock();
        let rec = MobRec {
            joining: ops.asking.contains(&id),
            ..MobRec::of(&e)
        };
        if ops.give_back(dim, Box::new(e)) {
            ops.mobs.insert(id, rec);
        }
    }

    /// Runs an action that finds its entities even when a plugin did not add them yet.
    pub(crate) fn visiting<R>(&mut self, ids: &[i32], f: impl FnOnce(&mut Self) -> R) -> R {
        if self.host.ops.lock().kept.is_empty() {
            return f(self);
        }
        let mut there: Vec<i32> = Vec::new();
        for &id in ids {
            if self.begin_visit(id) {
                there.push(id);
            }
        }
        let Some(&first) = there.first() else {
            return f(self);
        };
        let mut visit = Visit {
            before: self.dims.active,
            game: self,
            ids: there,
            sent: 0,
        };
        let lead = ids.first().copied().unwrap_or(first);
        let dim = visit.game.dim_of(lead);
        visit.game.enter(dim);
        visit.sent = visit.game.outbox.len();
        magnetite_entity::apart(first, || f(visit.game))
    }

    /// Runs an action in the world of its first entity.
    pub(crate) fn on_entities<R>(&mut self, ids: &[i32], f: impl FnOnce(&mut Self) -> R) -> R {
        self.visiting(ids, |g| {
            let before = g.dims.active;
            if let Some(dim) = ids.first().and_then(|&id| g.ent(id)).map(|e| e.dim) {
                g.enter(dim);
            }
            let out = f(g);
            g.enter(before);
            out
        })
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
