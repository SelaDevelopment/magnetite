// Live mobs for the ABI 4 host call. Reads answer from a mirror.

use crate::game::{Game, GameEntity};
use crate::host_ops::Pending;
use crate::plugin_events::{item, parse_item};
use crate::world_access;
use magnetite_entity::{Aabb, Effect, Gone, Vec3, entity_hooks, mth};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_text::Component;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use uuid::Uuid;

const DATA_CUSTOM_NAME: u8 = 2;
const DATA_CUSTOM_NAME_VISIBLE: u8 = 3;

/// Write kinds of the entity write operation.
pub(crate) mod write {
    pub const HEALTH: i32 = 0;
    pub const TARGET: i32 = 1;
    pub const EQUIP: i32 = 2;
    pub const REMOVE: i32 = 3;
    pub const TELEPORT: i32 = 4;
    pub const NAME: i32 = 5;
    pub const AI: i32 = 6;
    pub const VELOCITY: i32 = 7;
    pub const AGE: i32 = 8;
}

/// What plugins know about one non player entity.
#[derive(Clone)]
pub(crate) struct MobRec {
    pub id: i32,
    pub kind: String,
    pub uuid: Uuid,
    pub dim: u8,
    pub pos: [f64; 3],
    /// The space it takes.
    pub bbox: Aabb,
    pub vel: [f64; 3],
    pub rot: [f32; 2],
    pub health: f32,
    pub max_health: f32,
    pub alive: bool,
    /// A plugin or the world took it away.
    pub gone: bool,
    pub living: bool,
    /// Its spawn event still runs.
    pub joining: bool,
    pub no_ai: bool,
    pub name: String,
    pub name_visible: bool,
    pub baby: bool,
    pub on_ground: bool,
    pub target: i32,
    pub age: i32,
    pub fire: i32,
    pub equip: Vec<ItemStack>,
}

impl MobRec {
    pub(crate) fn of(e: &GameEntity) -> Self {
        let mob = e.mob();
        let name = match e.meta.get(DATA_CUSTOM_NAME) {
            Some(MetaValue::OptionalComponent(Some(c))) => c.to_json().to_string(),
            _ => String::new(),
        };
        Self {
            id: e.id,
            kind: e.kind.name.to_owned(),
            uuid: e.uuid,
            dim: e.dim,
            pos: e.pos.to_array(),
            bbox: e.bbox(),
            vel: e.vel.to_array(),
            // A mob looks where its head turns.
            rot: [mob.map_or(e.yaw, |_| e.head_yaw), e.pitch],
            health: mob.map_or_else(|| e.stand_health().unwrap_or(0.0), |m| m.health),
            max_health: mob.map_or_else(|| e.stand_max_health().unwrap_or(0.0), |m| m.max_health),
            alive: e.is_alive() && !e.removed,
            gone: e.removed,
            living: mob.is_some(),
            joining: false,
            no_ai: mob.is_some_and(|m| m.x.no_ai),
            name,
            name_visible: matches!(
                e.meta.get(DATA_CUSTOM_NAME_VISIBLE),
                Some(MetaValue::Boolean(true))
            ),
            baby: e.is_young(),
            on_ground: e.on_ground,
            target: mob.and_then(|m| m.x.target).unwrap_or(-1),
            age: e.age as i32,
            // Armor stands keep their own fire ticks.
            fire: mob.map_or_else(|| e.stand_fire().unwrap_or(0), |m| m.x.fire_ticks),
            equip: mob.map_or_else(
                || e.stand_slots(true).into_iter().map(|(_, s)| s).collect(),
                |m| {
                    let eq = &m.x.equip;
                    // The body and saddle slots come last.
                    eq.slots
                        .iter()
                        .chain([&eq.body, &eq.saddle])
                        .cloned()
                        .collect()
                },
            ),
        }
    }

    // The world and chunk it stands in.
    fn chunk(&self) -> InChunk {
        let at = |v: f64| (v / 16.0).floor() as i32;
        (self.dim, [at(self.pos[0]), at(self.pos[2])])
    }

    /// Writes the record.
    pub(crate) fn write(&self, w: &mut WireWriter) {
        let (hi, lo) = self.uuid.as_u64_pair();
        w.int(self.id)
            .str(&self.kind)
            .long(hi as i64)
            .long(lo as i64);
        w.int(i32::from(self.dim));
        for c in self.pos.iter().chain(&self.vel) {
            w.double(*c);
        }
        w.double(f64::from(self.rot[0]));
        w.double(f64::from(self.rot[1]));
        w.double(f64::from(self.health));
        w.double(f64::from(self.max_health));
        let flags = i32::from(self.alive)
            | i32::from(self.no_ai) << 1
            | i32::from(self.name_visible) << 2
            | i32::from(self.baby) << 3
            | i32::from(self.on_ground) << 4
            | i32::from(self.living) << 5
            | i32::from(self.joining) << 6
            | i32::from(self.gone) << 7;
        w.int(flags).int(self.target).int(self.age).int(self.fire);
        w.str(&self.name);
        w.int(self.equip.len() as i32);
        for s in &self.equip {
            item(w, s);
        }
    }
}

// A world and one of its chunks.
type InChunk = (u8, [i32; 2]);

/// Records of the non player entities.
#[derive(Default)]
pub(crate) struct Mirror {
    recs: HashMap<i32, MobRec>,
    // Filled by the first search by unique id.
    ids: Option<HashMap<Uuid, i32>>,
    // The entities of each chunk since the first search by place.
    chunks: Option<HashMap<InChunk, Vec<i32>>>,
    // Entities that may have changed their chunk since.
    moved: Vec<i32>,
}

impl From<HashMap<i32, MobRec>> for Mirror {
    fn from(recs: HashMap<i32, MobRec>) -> Self {
        Self {
            recs,
            ids: None,
            chunks: None,
            moved: Vec::new(),
        }
    }
}

impl Mirror {
    pub fn get_mut(&mut self, id: i32) -> Option<&mut MobRec> {
        if self.chunks.is_some() {
            self.moved.push(id);
        }
        self.recs.get_mut(&id)
    }

    pub fn insert(&mut self, id: i32, rec: MobRec) {
        if let Some(ids) = &mut self.ids {
            ids.insert(rec.uuid, id);
        }
        if self.chunks.is_some() {
            self.moved.push(id);
        }
        self.recs.insert(id, rec);
    }

    pub fn remove(&mut self, id: i32) {
        self.recs.remove(&id);
    }

    pub fn get(&self, id: i32) -> Option<&MobRec> {
        self.recs.get(&id)
    }

    /// Copies of the records whose entities can stand in an area.
    pub fn near(&mut self, dim: u8, area: &Aabb) -> Vec<MobRec> {
        let recs = &self.recs;
        let Some(wanted) = crate::near::chunks(area) else {
            let here = recs.values().filter(|m| m.dim == dim && m.touches(area));
            return here.cloned().collect();
        };
        let chunks = self.chunks.get_or_insert_with(|| {
            let mut out: HashMap<_, Vec<i32>> = HashMap::new();
            for (&id, rec) in recs {
                out.entry(rec.chunk()).or_default().push(id);
            }
            out
        });
        for id in self.moved.drain(..) {
            if let Some(rec) = recs.get(&id) {
                let there = chunks.entry(rec.chunk()).or_default();
                if !there.contains(&id) {
                    there.push(id);
                }
            }
        }
        let mut out = Vec::new();
        for chunk in wanted {
            let there = chunks.get(&(dim, chunk)).into_iter().flatten();
            // An entity that moved on is in the list of its new chunk too.
            let known = there.filter_map(|id| recs.get(id));
            let near = known.filter(|m| m.chunk() == (dim, chunk) && m.touches(area));
            out.extend(near.cloned());
        }
        out
    }

    fn find(&mut self, uuid: Uuid) -> Option<&MobRec> {
        let recs = &self.recs;
        let ids = self
            .ids
            .get_or_insert_with(|| recs.iter().map(|(&id, r)| (r.uuid, id)).collect());
        let rec = self.recs.get(ids.get(&uuid)?);
        rec.filter(|r| r.uuid == uuid && !r.gone)
    }
}

/// How a plugin puts an item on an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Put {
    /// With the equip sound.
    Heard,
    /// Without a sound.
    Silent,
    /// As a change of the stack that is there.
    Edit,
}

/// A change to a non player entity.
pub(crate) enum MobWrite {
    Health(f32),
    Target(i32),
    Equip(usize, ItemStack, Put),
    Remove,
    Teleport(u8, [f64; 3], [f32; 2], i32),
    Name(String, bool),
    Ai(bool),
    Velocity([f64; 3]),
    Age(i32),
}

impl MobWrite {
    /// Shows a change that still waits in what plugins read.
    pub(crate) fn show(&self, rec: &mut MobRec) {
        match self {
            Self::Health(h) => {
                rec.health = mth::clamp(*h, 0.0, rec.max_health);
                rec.alive = rec.health > 0.0;
            }
            Self::Target(t) => rec.target = *t,
            Self::Equip(slot, stack, _) => {
                if let Some(s) = rec.equip.get_mut(*slot) {
                    s.clone_from(stack);
                }
            }
            Self::Remove => (rec.alive, rec.gone) = (false, true),
            Self::Teleport(dim, pos, rot, _) => {
                let way = Vec3::from_array(*pos) - Vec3::from_array(rec.pos);
                rec.bbox = crate::near::shifted(&rec.bbox, way);
                (rec.dim, rec.pos, rec.rot) = (*dim, *pos, *rot);
            }
            Self::Name(json, visible) => {
                rec.name.clone_from(json);
                rec.name_visible = *visible;
            }
            Self::Ai(no_ai) => rec.no_ai = *no_ai,
            Self::Velocity(v) => rec.vel = *v,
            Self::Age(age) => (rec.age, rec.baby) = (*age, *age < 0),
        }
    }
}

impl crate::host_ops::Ops {
    // Records of the entities that still wait.
    fn queued_records(&self) -> Vec<(i32, MobRec)> {
        let queued = self.pending.iter().filter_map(|p| match p {
            Pending::Spawn(_, e) => Some(e),
            _ => None,
        });
        queued
            .map(|e| {
                let rec = MobRec {
                    joining: self.asking.contains(&e.id),
                    ..MobRec::of(e)
                };
                (e.id, rec)
            })
            .collect()
    }
}

impl crate::host::GameHost {
    // Rebuilds the mirror in the main window when entities joined since it was made.
    fn refresh_mobs(&self) {
        let made = {
            let mut ops = self.ops.lock();
            ops.mobs_queried = true;
            ops.mobs_joined
        };
        // The list of the last tick is good enough for events.
        if !world_access::in_main_window() {
            return;
        }
        let fresh = world_access::game(|g| {
            let joined = Some(g.entities.joined());
            (made != joined).then(|| (joined, g.mob_records(None)))
        });
        if let Some(Some((joined, mut mobs))) = fresh {
            let mut ops = self.ops.lock();
            // Entities whose spawn event runs are still queued.
            mobs.extend(ops.queued_records());
            ops.mobs = mobs.into();
            ops.mobs_joined = joined;
        }
    }

    // The record of an entity as it is now. None outside the main window.
    fn live_mob(&self, id: i32) -> Option<Option<MobRec>> {
        if let Some(mut rec) = crate::lent::with(id, |e| MobRec::of(e)) {
            rec.joining = self.ops.lock().asking.contains(&id);
            return Some(Some(self.with_writes(rec)));
        }
        if let Some(rec) = self.with_left(id, MobRec::of) {
            return Some(Some(rec));
        }
        if !world_access::in_main_window() {
            return None;
        }
        let queued = || {
            let ops = self.ops.lock();
            ops.pending.iter().find_map(|p| match p {
                Pending::Spawn(_, e) if e.id == id => Some(MobRec {
                    joining: ops.asking.contains(&id),
                    ..MobRec::of(e)
                }),
                _ => None,
            })
        };
        let there = world_access::entity(id, |_, e| {
            (!e.is_player() && !e.removed).then(|| MobRec::of(e))
        })?;
        let there = there.flatten().map(|mut rec| {
            rec.joining = self.ops.lock().asking.contains(&id);
            self.with_writes(rec)
        });
        Some(there.or_else(queued))
    }

    // A record with the changes that wait until a running event ends.
    fn with_writes(&self, mut rec: MobRec) -> MobRec {
        for p in &self.ops.lock().pending {
            if let Pending::Mob(id, w) = p
                && *id == rec.id
            {
                w.show(&mut rec);
            }
        }
        rec
    }

    // Puts the record of an entity as it is now into the mirror.
    fn relearn(&self, id: i32) {
        match self.live_mob(id) {
            Some(Some(rec)) => self.ops.lock().mobs.insert(id, rec),
            Some(None) => {
                if let Some(rec) = self.ops.lock().mobs.get_mut(id) {
                    (rec.alive, rec.gone) = (false, true);
                }
            }
            None => {}
        }
    }

    /// Lists the non player entities of a world.
    pub(crate) fn mob_list(&self, dim: u8, w: &mut WireWriter) {
        self.ops.lock().mobs_queried = true;
        let live = world_access::in_main_window()
            .then(|| world_access::game(|g| g.mob_records(Some(dim))))
            .flatten();
        if let Some(mut mobs) = live {
            let ops = self.ops.lock();
            mobs.retain(|id, _| !ops.visiting.contains(id));
            for p in &ops.pending {
                match p {
                    Pending::Spawn(d, e)
                        if *d == dim && !e.removed && !ops.asking.contains(&e.id) =>
                    {
                        mobs.insert(e.id, MobRec::of(e));
                    }
                    Pending::Mob(id, w) => {
                        if let Some(rec) = mobs.get_mut(id) {
                            w.show(rec);
                        }
                    }
                    _ => {}
                }
            }
            drop(ops);
            let mut recs: Vec<MobRec> = mobs.into_values().filter(|m| !m.gone).collect();
            recs.sort_by_key(|m| m.id);
            w.int(recs.len() as i32);
            for m in recs {
                self.show_record(&m, w);
            }
            return;
        }
        let ops = self.ops.lock();
        let here = |m: &&MobRec| m.dim == dim && !m.gone && !ops.asking.contains(&m.id);
        let mut recs: Vec<&MobRec> = ops.mobs.recs.values().filter(here).collect();
        recs.sort_by_key(|m| m.id);
        w.int(recs.len() as i32);
        for m in recs {
            self.show_record(m, w);
        }
    }

    /// Writes the record of an entity a plugin gets to hold.
    pub(crate) fn show_record(&self, rec: &MobRec, w: &mut WireWriter) {
        self.left.lock().hold(rec.id);
        rec.write(w);
    }

    /// One entity by id.
    pub(crate) fn mob_get(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let uuid = match r.long().zip(r.long()) {
            Some((hi, lo)) if id < 0 => Some(Uuid::from_u64_pair(hi as u64, lo as u64)),
            _ => None,
        };
        self.ops.lock().mobs_queried = true;
        let id = match uuid {
            None => id,
            Some(uuid) => {
                let known = self.ops.lock().mobs.find(uuid).map(|r| r.id);
                let known = known.or_else(|| {
                    self.refresh_mobs();
                    self.ops.lock().mobs.find(uuid).map(|r| r.id)
                });
                // Nobody finds an entity that no world has yet.
                let known = known.filter(|id| !self.ops.lock().kept.contains(id));
                known.ok_or(-1)?
            }
        };
        // A part of a dragon names the dragon as its target.
        if let Some(dragon) = self.dragon_of(id) {
            let rec = MobRec {
                id,
                kind: "magnetite:dragon_part".into(),
                target: dragon,
                ..self.mob_record(dragon).ok_or(-1)?
            };
            rec.write(w);
            return Ok(());
        }
        let rec = self.mob_record(id).ok_or(-1)?;
        self.show_record(&rec, w);
        Ok(())
    }

    fn mob_record(&self, id: i32) -> Option<MobRec> {
        match self.live_mob(id) {
            Some(live) => live,
            None => self.ops.lock().mobs.get(id).cloned(),
        }
    }

    /// Queues one write.
    pub(crate) fn mob_write(&self, world: u8, r: &mut WireReader<'_>) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let kind = r.int().ok_or(-1)?;
        let w = match kind {
            write::HEALTH => MobWrite::Health(r.double().ok_or(-1)? as f32),
            write::TARGET => MobWrite::Target(r.int().ok_or(-1)?),
            write::EQUIP => {
                let slot = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                let stack = parse_item(r.bytes().ok_or(-1)?);
                let put = match r.int() {
                    Some(1) => Put::Silent,
                    Some(2) => Put::Edit,
                    _ => Put::Heard,
                };
                MobWrite::Equip(slot, stack, put)
            }
            write::REMOVE => MobWrite::Remove,
            write::TELEPORT => {
                let mut at = [0.0; 5];
                for v in &mut at {
                    *v = r.double().ok_or(-1)?;
                }
                let [x, y, z, yaw, pitch] = at;
                let rot = [yaw as f32, pitch as f32];
                MobWrite::Teleport(world, [x, y, z], rot, r.int().ok_or(-1)?)
            }
            write::NAME => {
                let json = r.str().ok_or(-1)?.to_owned();
                MobWrite::Name(json, r.int().ok_or(-1)? != 0)
            }
            write::AI => MobWrite::Ai(r.int().ok_or(-1)? == 0),
            write::VELOCITY => {
                let mut v = [0.0; 3];
                for c in &mut v {
                    *c = r.double().ok_or(-1)?;
                }
                MobWrite::Velocity(v)
            }
            write::AGE => MobWrite::Age(r.int().ok_or(-1)?),
            _ => return Err(-1),
        };
        if self.left.lock().has(id) {
            // What left the world does not move any more.
            if !matches!(w, MobWrite::Teleport(..)) {
                self.change_left(id, |e| write_queued(e, e.dim, w));
            }
            return Ok(());
        }
        self.relearn(id);
        let (kept, visited) = {
            let mut ops = self.ops.lock();
            w.show(ops.mobs.recs.get_mut(&id).ok_or(-1)?);
            (ops.kept.contains(&id), ops.visiting.contains(&id))
        };
        if kept && !visited && matches!(w, MobWrite::Remove) {
            // No world ever sees it.
            self.change_queued(id, |_, e| entity_hooks::gone(e, Gone::Plugin));
            self.drop_spawn(id);
            return Ok(());
        }
        // An entity that still waits to spawn takes the write at once.
        let mut w = Some(w);
        self.change_queued(id, |dim, e| {
            w = w.take().and_then(|w| write_queued(e, dim, w));
        });
        // So does one the running event is about.
        let mut land = |e: &mut GameEntity| {
            w = w.take().and_then(|w| match visited {
                true => write_queued(e, e.dim, w),
                false => write_fields(e, w),
            });
        };
        if crate::lent::with(id, &mut land).is_none() && visited {
            world_access::game_mut(|g| g.entities.get_mut(id).map(land));
        }
        if let Some(w) = w {
            self.ops.lock().pending.push(Pending::Mob(id, w));
        }
        Ok(())
    }
}

/// Writes to an entity that is in no world yet. Returns what has to wait until it is.
pub(crate) fn write_queued(e: &mut GameEntity, dim: u8, w: MobWrite) -> Option<MobWrite> {
    match w {
        MobWrite::Remove => {
            // It leaves right after it joined.
            e.removed = true;
            return Some(w);
        }
        MobWrite::Teleport(to, pos, rot, _) if to == dim => {
            e.pos = Vec3::from_array(pos);
            e.start_way();
            [e.yaw, e.pitch] = rot;
            (e.head_yaw, e.body_yaw) = (e.yaw, e.yaw);
        }
        MobWrite::Age(age) => e.apply_age(age),
        w => return write_fields(e, w),
    }
    None
}

// Puts a stack in an equipment slot the way a plugin asked.
fn equip(e: &mut GameEntity, (slot, stack): (usize, ItemStack), put: Put, fx: &mut Vec<Effect>) {
    let old = e.equipment(slot);
    if e.stand_health().is_some() {
        e.stand_put(slot, stack, fx);
    } else if put == Put::Edit {
        e.leave_equipment(slot, stack);
    } else {
        e.set_equipment(slot, stack);
    }
    if put == Put::Heard && e.age > 0 {
        fx.extend(e.slot_sound(slot, &old));
    }
}

// Writes that only change the entity itself. Returns the others.
fn write_fields(e: &mut GameEntity, w: MobWrite) -> Option<MobWrite> {
    match w {
        MobWrite::Health(h) if h > 0.0 => e.set_health(h),
        MobWrite::Target(t) => {
            if let Some(m) = e.mob_mut() {
                m.x.target = (t >= 0).then_some(t);
                m.x.aggressive = t >= 0;
            }
        }
        MobWrite::Equip(slot, stack, _) => e.set_equipment(slot, stack),
        MobWrite::Name(json, visible) => {
            let name = (!json.is_empty()).then(|| Component::from_json_str(&json));
            e.meta
                .set(DATA_CUSTOM_NAME, MetaValue::OptionalComponent(name));
            e.meta
                .set(DATA_CUSTOM_NAME_VISIBLE, MetaValue::Boolean(visible));
        }
        MobWrite::Ai(no_ai) => {
            if let Some(m) = e.mob_mut() {
                m.x.no_ai = no_ai;
            }
        }
        MobWrite::Velocity(v) => {
            e.vel = Vec3::from_array(v);
            e.needs_sync = true;
            e.sync_velocity = true;
        }
        w => return Some(w),
    }
    None
}

impl Game {
    /// Lets plugins find the entities that joined from an id on.
    pub(crate) fn show_entities_since(&self, next: i32) {
        if self.host.entity_ids.load(Ordering::Relaxed) == next {
            return;
        }
        let mut ops = self.host.ops.lock();
        for id in self.entities.ids().into_iter().filter(|&id| id >= next) {
            // Safe because the main window runs with no stage touching entities.
            if let Some(e) = unsafe { self.entities.get_shared(id) }
                && !e.is_player()
            {
                ops.mobs.insert(id, MobRec::of(e));
            }
        }
    }

    /// Records of the non player entities of one world or of all.
    pub(crate) fn mob_records(&self, dim: Option<u8>) -> HashMap<i32, MobRec> {
        let mut out = HashMap::new();
        for id in self.entities.ids() {
            // Safe because the callers run in the commit and main phases with no stage running.
            let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                continue;
            };
            if e.is_player() || e.removed || dim.is_some_and(|d| d != e.dim) {
                continue;
            }
            out.insert(id, MobRec::of(e));
        }
        out
    }

    /// Keeps the mirror fresh once plugins asked for entities.
    pub(crate) fn publish_mobs(&self) {
        if !self.host.ops.lock().mobs_queried {
            return;
        }
        let mut mobs = self.mob_records(None);
        let mut ops = self.host.ops.lock();
        mobs.extend(ops.queued_records());
        ops.mobs = mobs.into();
        ops.mobs_joined = Some(self.entities.joined());
    }

    /// Applies one queued entity write.
    pub(crate) fn apply_mob_write(&mut self, id: i32, w: MobWrite) {
        match w {
            MobWrite::Health(h) if h <= 0.0 => self.die(id),
            MobWrite::Remove => self.apply_effects(vec![Effect::Remove(id, Gone::Plugin)]),
            MobWrite::Equip(slot, stack, put) => {
                let mut fx = Vec::new();
                if let Some(e) = self.entities.get_mut(id) {
                    equip(e, (slot, stack), put, &mut fx);
                }
                self.apply_effects(fx);
            }
            MobWrite::Teleport(dim, pos, rot, keep) => self.teleport_mob(id, (dim, pos, rot), keep),
            MobWrite::Age(age) => {
                let drops = self
                    .world
                    .cmd
                    .rules
                    .bool(magnetite_command::rules::id::MOB_DROPS);
                let mut fx = Vec::new();
                if let Some(e) = self.entities.get_mut(id) {
                    e.apply_age(age);
                    // A turtle grown up this way sheds its scute at once.
                    e.turtle_scute_now(drops, &mut fx);
                }
                self.apply_effects(fx);
            }
            w => {
                if let Some(e) = self.entities.get_mut(id) {
                    write_fields(e, w);
                }
            }
        }
    }

    // The relative flags name what the entity keeps of its speed.
    fn teleport_mob(&mut self, id: i32, (dim, pos, rot): (u8, [f64; 3], [f32; 2]), keep: i32) {
        let from = self.dim_of(id);
        if let Some(e) = self.entities.get_mut(id) {
            e.vel = crate::game::kept_speed(e, rot, keep);
        }
        if from == dim {
            self.with_dim(dim, |g| g.move_entity_keeping(id, pos, Some(rot), keep));
            return;
        }
        crate::vehicles::unseat(self, id);
        let yaw = self.ent(id).map_or(0.0, |e| rot[0] - e.yaw);
        let arrival = crate::dimension::Arrival {
            dim,
            pos,
            yaw,
            pitch: rot[1],
            keep: 0,
        };
        self.move_to(id, &arrival);
    }
}
