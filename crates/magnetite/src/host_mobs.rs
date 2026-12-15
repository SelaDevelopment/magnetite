// Live mobs for the ABI 4 host call. Reads answer from a mirror.

use crate::game::{Game, GameEntity};
use crate::host_ops::Pending;
use crate::plugin_events::{item, parse_item};
use magnetite_entity::birth::{Birth, SpawnReason};
use magnetite_entity::{Effect, Vec3};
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
    pub vel: [f64; 3],
    pub rot: [f32; 2],
    pub health: f32,
    pub max_health: f32,
    pub alive: bool,
    pub living: bool,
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
            vel: e.vel.to_array(),
            rot: [e.yaw, e.pitch],
            health: mob.map_or(0.0, |m| m.health),
            max_health: mob.map_or(0.0, |m| m.max_health),
            alive: e.is_alive(),
            living: mob.is_some(),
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
            equip: mob.map_or_else(Vec::new, |m| m.x.equip.slots.to_vec()),
        }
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
            | i32::from(self.living) << 5;
        w.int(flags).int(self.target).int(self.age).int(self.fire);
        w.str(&self.name);
        w.int(self.equip.len() as i32);
        for s in &self.equip {
            item(w, s);
        }
    }
}

/// Records of the non player entities.
#[derive(Default)]
pub(crate) struct Mirror {
    recs: HashMap<i32, MobRec>,
    // Filled by the first search by unique id.
    ids: Option<HashMap<Uuid, i32>>,
}

impl From<HashMap<i32, MobRec>> for Mirror {
    fn from(recs: HashMap<i32, MobRec>) -> Self {
        Self { recs, ids: None }
    }
}

impl Mirror {
    pub fn insert(&mut self, id: i32, rec: MobRec) {
        if let Some(ids) = &mut self.ids {
            ids.insert(rec.uuid, id);
        }
        self.recs.insert(id, rec);
    }

    pub fn remove(&mut self, id: i32) {
        self.recs.remove(&id);
    }

    pub fn get(&self, id: i32) -> Option<&MobRec> {
        self.recs.get(&id)
    }

    fn find(&mut self, uuid: Uuid) -> Option<&MobRec> {
        let recs = &self.recs;
        let ids = self
            .ids
            .get_or_insert_with(|| recs.iter().map(|(&id, r)| (r.uuid, id)).collect());
        self.recs.get(ids.get(&uuid)?).filter(|r| r.uuid == uuid)
    }
}

/// A change to a non player entity.
pub(crate) enum MobWrite {
    Health(f32),
    Target(i32),
    Equip(usize, ItemStack),
    Remove,
    Teleport(u8, [f64; 3], [f32; 2]),
    Name(String, bool),
    Ai(bool),
    Velocity([f64; 3]),
    Age(i32),
}

impl crate::host::GameHost {
    // Rebuilds the mirror when the main window may read the game and it is older than this tick.
    fn refresh_mobs(&self) {
        let stale = {
            let mut ops = self.ops.lock();
            ops.mobs_queried = true;
            ops.mobs_tick
        };
        // The list of the last tick is good enough for events.
        if !crate::world_access::in_main_window() {
            return;
        }
        let fresh = crate::world_access::game(|g| {
            (stale != g.tick + 1).then(|| (g.tick + 1, g.mob_records()))
        });
        if let Some(Some((tick, mut mobs))) = fresh {
            let mut ops = self.ops.lock();
            // Entities spawned this tick are still queued.
            for p in &ops.pending {
                if let Pending::Spawn(_, e) = p {
                    mobs.insert(e.id, MobRec::of(e));
                }
            }
            ops.mobs = mobs.into();
            ops.mobs_tick = tick;
        }
    }

    /// Lists the non player entities of a world.
    pub(crate) fn mob_list(&self, dim: u8, w: &mut WireWriter) {
        self.refresh_mobs();
        let ops = self.ops.lock();
        let mut recs: Vec<&MobRec> = ops.mobs.recs.values().filter(|m| m.dim == dim).collect();
        recs.sort_by_key(|m| m.id);
        w.int(recs.len() as i32);
        for m in recs {
            m.write(w);
        }
    }

    /// One entity by id.
    pub(crate) fn mob_get(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let uuid = match r.long().zip(r.long()) {
            Some((hi, lo)) if id < 0 => Some(Uuid::from_u64_pair(hi as u64, lo as u64)),
            _ => None,
        };
        self.refresh_mobs();
        let mut ops = self.ops.lock();
        let rec = match uuid {
            Some(uuid) => ops.mobs.find(uuid),
            None => ops.mobs.get(id),
        };
        rec.ok_or(-1)?.write(w);
        Ok(())
    }

    /// Spawns an entity of a type from optional saved data and returns its record at once.
    pub(crate) fn mob_spawn(
        &self,
        dim: u8,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let kind = r.str().ok_or(-1)?.to_owned();
        let pos = [
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
        ];
        // Saved data may follow.
        let tag = match r.bytes() {
            Some([]) => Default::default(),
            Some(mut b) => match magnetite_nbt::read_network(&mut b) {
                Ok(Some(magnetite_nbt::Tag::Compound(c))) => c,
                _ => return Err(-1),
            },
            None => Default::default(),
        };
        let id = self.entity_ids.fetch_add(1, Ordering::Relaxed);
        let mut e: GameEntity = magnetite_entity::spawned(
            magnetite_entity::nbt::entity_from_nbt(&kind, Vec3::from_array(pos), &tag, id)
                .ok_or(-1)?,
        );
        e.dim = dim;
        e.birth = Birth {
            reason: match r.str() {
                Some(name) => SpawnReason::by_name(name).unwrap_or_default(),
                None => SpawnReason::Custom,
            },
            ..Birth::default()
        };
        // A fresh mob rolls its gear before the plugin can change it.
        e.finalize_equipment(crate::survival::rules::difficulty());
        let rec = MobRec::of(&e);
        rec.write(w);
        // Passengers load after their vehicle and ride it at once.
        let tags: Vec<magnetite_nbt::Compound> = match tag.get("Passengers") {
            Some(magnetite_nbt::Tag::List(l)) => {
                l.iter().filter_map(|t| t.as_compound().cloned()).collect()
            }
            _ => Vec::new(),
        };
        let mut ops = self.ops.lock();
        ops.mobs.insert(id, rec);
        ops.pending.push(Pending::Spawn(dim, Box::new(e)));
        if !tags.is_empty() {
            ops.pending.push(Pending::Riders {
                dim,
                vehicle: id,
                tags,
            });
        }
        Ok(())
    }

    /// Queues one write.
    pub(crate) fn mob_write(&self, world: u8, r: &mut WireReader<'_>) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let kind = r.int().ok_or(-1)?;
        let mut ops = self.ops.lock();
        let rec = ops.mobs.recs.get_mut(&id).ok_or(-1)?;
        let w = match kind {
            write::HEALTH => {
                let h = r.double().ok_or(-1)? as f32;
                rec.health = h.clamp(0.0, rec.max_health);
                rec.alive = rec.health > 0.0;
                MobWrite::Health(h)
            }
            write::TARGET => {
                rec.target = r.int().ok_or(-1)?;
                MobWrite::Target(rec.target)
            }
            write::EQUIP => {
                let slot = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                let stack = parse_item(r.bytes().ok_or(-1)?);
                if let Some(s) = rec.equip.get_mut(slot) {
                    *s = stack.clone();
                }
                MobWrite::Equip(slot, stack)
            }
            write::REMOVE => {
                rec.alive = false;
                MobWrite::Remove
            }
            write::TELEPORT => {
                let pos = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                let rot = [r.double().ok_or(-1)? as f32, r.double().ok_or(-1)? as f32];
                rec.pos = pos;
                rec.rot = rot;
                rec.dim = world;
                MobWrite::Teleport(world, pos, rot)
            }
            write::NAME => {
                let json = r.str().ok_or(-1)?.to_owned();
                rec.name.clone_from(&json);
                rec.name_visible = r.int().ok_or(-1)? != 0;
                MobWrite::Name(json, rec.name_visible)
            }
            write::AI => {
                rec.no_ai = r.int().ok_or(-1)? == 0;
                MobWrite::Ai(rec.no_ai)
            }
            write::VELOCITY => {
                let v = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                rec.vel = v;
                MobWrite::Velocity(v)
            }
            write::AGE => {
                rec.age = r.int().ok_or(-1)?;
                rec.baby = rec.age < 0;
                MobWrite::Age(rec.age)
            }
            _ => return Err(-1),
        };
        // An entity that still waits to spawn takes the write at once.
        let queued = ops.pending.iter_mut().find_map(|p| match p {
            Pending::Spawn(dim, e) if e.id == id => Some((*dim, e)),
            _ => None,
        });
        let w = match queued {
            Some((dim, e)) => write_queued(e, dim, w),
            None => Some(w),
        };
        if let Some(w) = w {
            ops.pending.push(Pending::Mob(id, w));
        }
        Ok(())
    }
}

// Writes to an entity that is in no world yet. Returns what has to wait until it is.
fn write_queued(e: &mut GameEntity, dim: u8, w: MobWrite) -> Option<MobWrite> {
    match w {
        MobWrite::Remove => e.removed = true,
        MobWrite::Teleport(to, pos, rot) if to == dim => {
            e.pos = Vec3::from_array(pos);
            e.old_pos = e.pos;
            [e.yaw, e.pitch] = rot;
            (e.head_yaw, e.body_yaw) = (e.yaw, e.yaw);
        }
        MobWrite::Age(age) => e.apply_age(age),
        w => return write_fields(e, w),
    }
    None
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
        MobWrite::Equip(slot, stack) => e.set_equipment(slot, stack),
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

    /// Records of every non player entity.
    pub(crate) fn mob_records(&self) -> HashMap<i32, MobRec> {
        let mut out = HashMap::new();
        for id in self.entities.ids() {
            // Safe because the callers run in the commit and main phases with no stage running.
            let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                continue;
            };
            if e.is_player() || e.removed {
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
        let mobs = self.mob_records();
        let mut ops = self.host.ops.lock();
        ops.mobs = mobs.into();
        ops.mobs_tick = self.tick + 1;
    }

    /// Applies one queued entity write.
    pub(crate) fn apply_mob_write(&mut self, id: i32, w: MobWrite) {
        match w {
            MobWrite::Health(h) if h <= 0.0 => {
                self.kill(id);
            }
            MobWrite::Remove => self.apply_effects(vec![Effect::Remove(id)]),
            MobWrite::Teleport(dim, pos, rot) => self.teleport_mob(id, dim, pos, rot),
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

    fn teleport_mob(&mut self, id: i32, dim: u8, pos: [f64; 3], rot: [f32; 2]) {
        let from = self.dim_of(id);
        if from == dim {
            self.with_dim(dim, |g| g.move_entity(id, pos, Some(rot)));
            return;
        }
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
