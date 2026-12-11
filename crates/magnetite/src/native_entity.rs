// Entities other than players for native plugins, from a mirror of the published entity state.

use crate::game::{Game, GameEntity};
use crate::host_mobs::MobWrite;
use magnetite_api::entity::{Entity, EntityId};
use magnetite_api::key::Key;
use magnetite_api::snapshot::EntitySnapshot;
use magnetite_api::text::Component as ApiComponent;
use magnetite_api::tick::WriteOutcome;
use magnetite_api::world::{Location, Vec3, WorldId};
use magnetite_api::{Error, Result, Uuid};
use magnetite_protocol::types::MetaValue;
use magnetite_text::Component;
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Entity data index of the custom name.
const DATA_CUSTOM_NAME: u8 = 2;

/// What plugins know about one entity.
#[derive(Debug, Clone)]
pub(crate) struct Rec {
    pub id: i32,
    pub uuid: Uuid,
    pub kind: &'static str,
    pub dim: u8,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub health: Option<f32>,
    pub max_health: f32,
    pub name: Option<Component>,
    pub alive: bool,
    /// Spawned by a plugin and not in the world yet.
    pub embryo: bool,
}

impl Rec {
    /// Record of an entity as it is now.
    pub(crate) fn of(e: &GameEntity, embryo: bool) -> Self {
        let mob = e.mob();
        Self {
            id: e.id,
            uuid: e.uuid,
            kind: e.kind.name,
            dim: e.dim,
            pos: e.pos.to_array(),
            vel: e.vel.to_array(),
            yaw: e.yaw,
            pitch: e.pitch,
            health: mob.map(|m| m.health),
            max_health: mob.map_or(0.0, |m| m.max_health),
            name: custom_name(e),
            alive: embryo || e.is_alive(),
            embryo,
        }
    }
}

fn custom_name(e: &GameEntity) -> Option<Component> {
    match e.meta.get(DATA_CUSTOM_NAME) {
        Some(MetaValue::OptionalComponent(Some(c))) => Some(c.clone()),
        _ => None,
    }
}

/// A change plugins asked for, applied in the main window.
pub(crate) enum Op {
    /// A new entity, already built with its id, for a dimension.
    Spawn(u8, Box<GameEntity>),
    /// A write shared with the Java bridge.
    Mob(i32, MobWrite),
    /// Sets or clears the custom name, keeping its visibility.
    Name(i32, Option<Component>),
    /// Moves a player, across worlds when the dimension differs.
    Travel {
        id: i32,
        dim: u8,
        pos: [f64; 3],
        rot: [f32; 2],
    },
}

/// Entities, player velocities and loaded chunks as of the last mirror, plus queued changes.
#[derive(Default)]
pub(crate) struct Mirror {
    pub recs: RwLock<HashMap<i32, Rec>>,
    /// Velocity of each player.
    pub player_vel: RwLock<HashMap<i32, [f64; 3]>>,
    /// Player moves not applied yet, as dimension plus position and rotation.
    pub moves: RwLock<HashMap<i32, (u8, [f64; 5])>>,
    pub ops: Mutex<Vec<Op>>,
    /// Loaded chunk keys by dimension.
    pub chunks: crate::worlds::PerDim<RwLock<Arc<HashSet<i64>>>>,
    /// Tick of the last mirror.
    pub tick: AtomicU64,
    // The mirror is only kept up to date once a plugin asked for entities.
    pub queried: AtomicBool,
    // Set after the first mirror that followed a query.
    pub ready: AtomicBool,
    pub chunks_queried: AtomicBool,
}

impl Mirror {
    pub(crate) fn rec(&self, id: i32) -> Option<Rec> {
        self.queried.store(true, Ordering::Relaxed);
        self.recs.read().get(&id).cloned()
    }

    /// Queues a change and shows it to reads at once.
    pub(crate) fn push(&self, op: Op) {
        self.queried.store(true, Ordering::Relaxed);
        let mut ops = self.ops.lock();
        self.overlay(&op);
        ops.push(op);
    }

    // What a queued change looks like before it is applied.
    fn overlay(&self, op: &Op) {
        match op {
            Op::Spawn(_, e) => {
                self.recs.write().insert(e.id, Rec::of(e, true));
            }
            Op::Travel { id, dim, pos, rot } => {
                let at = [pos[0], pos[1], pos[2], f64::from(rot[0]), f64::from(rot[1])];
                self.moves.write().insert(*id, (*dim, at));
            }
            Op::Mob(id, MobWrite::Velocity(v)) => match self.recs.write().get_mut(id) {
                Some(r) => r.vel = *v,
                None => {
                    self.player_vel.write().insert(*id, *v);
                }
            },
            Op::Mob(id, w) => {
                let mut recs = self.recs.write();
                let Some(r) = recs.get_mut(id) else {
                    return;
                };
                match w {
                    MobWrite::Health(h) => {
                        r.health = Some(h.max(0.0).min(r.max_health));
                        r.alive = *h > 0.0;
                    }
                    MobWrite::Remove => r.alive = false,
                    MobWrite::Teleport(dim, pos, rot) => {
                        r.dim = *dim;
                        r.pos = *pos;
                        r.yaw = rot[0];
                        r.pitch = rot[1];
                    }
                    _ => {}
                }
            }
            Op::Name(id, name) => {
                if let Some(r) = self.recs.write().get_mut(id) {
                    r.name.clone_from(name);
                }
            }
        }
    }

    /// True when a chunk of a dimension was loaded at the last mirror.
    pub(crate) fn chunk_loaded(&self, dim: u8, key: i64) -> bool {
        self.chunks_queried.store(true, Ordering::Relaxed);
        self.chunks[dim].read().contains(&key)
    }
}

/// A mob or thing as a plugin handle.
pub(crate) struct NativeEntity {
    /// What was known when the handle was made, used until the mirror is running.
    pub seed: Rec,
    pub key: Key,
    pub mirror: Arc<Mirror>,
}

impl NativeEntity {
    fn live(&self) -> Option<Rec> {
        let rec = self.mirror.rec(self.seed.id);
        if rec.is_none() && !self.mirror.ready.load(Ordering::Relaxed) {
            return Some(self.seed.clone());
        }
        rec
    }

    fn alive(&self) -> Result<Rec> {
        match self.live() {
            Some(r) if r.alive => Ok(r),
            _ => Err(Error::EntityGone(self.id())),
        }
    }

    fn queue(&self, w: MobWrite) -> Result<WriteOutcome> {
        self.alive()?;
        self.mirror.push(Op::Mob(self.seed.id, w));
        Ok(WriteOutcome::Deferred)
    }
}

pub(crate) fn key_of(kind: &str) -> Key {
    Key::parse(kind).unwrap_or_else(|_| Key::minecraft("pig"))
}

/// Location of a position in a dimension.
pub(crate) fn location(dim: u8, p: [f64; 3], yaw: f32, pitch: f32) -> Location {
    Location {
        world: WorldId::from_raw(u32::from(dim)),
        position: Vec3::new(p[0], p[1], p[2]),
        yaw,
        pitch,
    }
}

/// Checks a teleport target and returns its dimension.
pub(crate) fn target_dim(to: &Location) -> Result<u8> {
    let p = to.position;
    if ![p.x, p.y, p.z].iter().all(|v| v.is_finite())
        || !to.yaw.is_finite()
        || !to.pitch.is_finite()
    {
        return Err(Error::InvalidArgument("the location is not finite".into()));
    }
    if p.x.abs() >= 3.0e7 || p.z.abs() >= 3.0e7 {
        return Err(Error::InvalidArgument(
            "the location is outside the world".into(),
        ));
    }
    u8::try_from(to.world.raw())
        .ok()
        .filter(|d| magnetite_data::dims::is_live(*d))
        .ok_or(Error::WorldNotLoaded(to.world))
}

/// Checks a velocity.
pub(crate) fn check_velocity(v: Vec3) -> Result<[f64; 3]> {
    let v = [v.x, v.y, v.z];
    if v.iter().all(|c| c.is_finite()) {
        Ok(v)
    } else {
        Err(Error::InvalidArgument("the velocity is not finite".into()))
    }
}

impl Entity for NativeEntity {
    fn id(&self) -> EntityId {
        EntityId::new(self.seed.id as u32, 0)
    }

    fn uuid(&self) -> Uuid {
        self.seed.uuid
    }

    fn entity_type(&self) -> &Key {
        &self.key
    }

    fn is_valid(&self) -> bool {
        self.live().is_some_and(|r| r.alive)
    }

    fn is_embryo(&self) -> bool {
        self.live().is_some_and(|r| r.embryo)
    }

    fn location(&self) -> Result<Location> {
        let r = self.alive()?;
        Ok(location(r.dim, r.pos, r.yaw, r.pitch))
    }

    fn velocity(&self) -> Result<Vec3> {
        let r = self.alive()?;
        Ok(Vec3::new(r.vel[0], r.vel[1], r.vel[2]))
    }

    fn health(&self) -> Result<Option<f32>> {
        Ok(self.alive()?.health)
    }

    fn custom_name(&self) -> Result<Option<ApiComponent>> {
        Ok(self
            .alive()?
            .name
            .as_ref()
            .map(crate::native_plugins::from_text))
    }

    fn teleport(&self, to: Location) -> Result<WriteOutcome> {
        let dim = target_dim(&to)?;
        let p = to.position;
        self.queue(MobWrite::Teleport(dim, [p.x, p.y, p.z], [to.yaw, to.pitch]))
    }

    fn set_velocity(&self, velocity: Vec3) -> Result<WriteOutcome> {
        let v = check_velocity(velocity)?;
        self.queue(MobWrite::Velocity(v))
    }

    fn set_health(&self, health: f32) -> Result<WriteOutcome> {
        let r = self.alive()?;
        if r.health.is_none() {
            return Err(Error::InvalidArgument(format!("{} has no health", r.kind)));
        }
        if !(0.0..=r.max_health).contains(&health) {
            return Err(Error::InvalidArgument(format!(
                "health must be between 0 and {}",
                r.max_health
            )));
        }
        self.queue(MobWrite::Health(health))
    }

    fn set_custom_name(&self, name: Option<ApiComponent>) -> Result<WriteOutcome> {
        self.alive()?;
        let name = name.as_ref().map(crate::native_plugins::to_text);
        self.mirror.push(Op::Name(self.seed.id, name));
        Ok(WriteOutcome::Deferred)
    }

    fn remove(&self) -> Result<WriteOutcome> {
        self.queue(MobWrite::Remove)
    }

    fn snapshot(&self) -> Result<EntitySnapshot> {
        let r = self.alive()?;
        Ok(EntitySnapshot {
            id: self.id(),
            uuid: r.uuid,
            entity_type: self.key.clone(),
            location: location(r.dim, r.pos, r.yaw, r.pitch),
            velocity: Vec3::new(r.vel[0], r.vel[1], r.vel[2]),
            health: r.health,
            tick: self.mirror.tick.load(Ordering::Relaxed),
        })
    }
}

impl Game {
    /// Refreshes the mirror plugins read, when they asked for entities or loaded chunks.
    pub(crate) fn native_mirror(&mut self) {
        let mirror = self.native.mirror().clone();
        if !self.native.is_active() {
            return;
        }
        if mirror.chunks_queried.load(Ordering::Relaxed) {
            self.native_chunks(&mirror);
        }
        self.native_tile_stats();
        if !mirror.queried.load(Ordering::Relaxed) {
            return;
        }
        let mut recs = HashMap::new();
        let mut vel = HashMap::new();
        for id in self.entities.ids() {
            let Some(p) = self.entities.published(id).map(|p| p.read()) else {
                continue;
            };
            // Safe because the publish phase runs on the Server thread with no stage running.
            let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                continue;
            };
            if e.is_player() {
                vel.insert(id, [p.vx, p.vy, p.vz]);
                continue;
            }
            if e.removed {
                continue;
            }
            let mob = e.mob();
            recs.insert(
                id,
                Rec {
                    id,
                    uuid: e.uuid,
                    kind: e.kind.name,
                    dim: e.dim,
                    pos: [p.x, p.y, p.z],
                    vel: [p.vx, p.vy, p.vz],
                    yaw: p.yaw,
                    pitch: p.pitch,
                    health: mob.map(|m| m.health),
                    max_health: mob.map_or(0.0, |m| m.max_health),
                    name: custom_name(e),
                    alive: p.alive,
                    embryo: false,
                },
            );
        }
        let ops = mirror.ops.lock();
        *mirror.recs.write() = recs;
        *mirror.player_vel.write() = vel;
        // Changes queued since the main window stay visible until they apply.
        for op in ops.iter() {
            mirror.overlay(op);
        }
        drop(ops);
        mirror.tick.store(self.tick, Ordering::Relaxed);
        mirror.ready.store(true, Ordering::Relaxed);
    }

    // Publishes loaded chunks of every world when their count changed, and each second.
    fn native_chunks(&self, mirror: &Mirror) {
        for d in 0..=u8::MAX {
            let slot = &mirror.chunks[d];
            if !self.worlds.contains(d) {
                // A world that went away keeps no chunks.
                if self.tick.is_multiple_of(20) && !slot.read().is_empty() {
                    *slot.write() = Arc::default();
                }
                continue;
            }
            let map = self.chunk_map_of(d);
            let len = map.map_or(0, |m| m.len());
            if slot.read().len() == len && !self.tick.is_multiple_of(20) {
                continue;
            }
            let keys: HashSet<i64> = map
                .into_iter()
                .flat_map(|m| m.keys())
                .map(|p| i64::from(p.x) & 0xffff_ffff | i64::from(p.z) << 32)
                .collect();
            *slot.write() = Arc::new(keys);
        }
    }

    /// Applies the entity changes plugins queued.
    pub(crate) fn native_ops(&mut self) {
        let mirror = self.native.mirror().clone();
        let ops = std::mem::take(&mut *mirror.ops.lock());
        for op in ops {
            match op {
                Op::Spawn(dim, e) => {
                    let pos = e.pos.to_array();
                    let reason = crate::plugin_events::reason::CUSTOM;
                    // Java plugins hear the spawn like one of their own.
                    if crate::spawn_hooks::own_event(e.kind.name)
                        || !crate::plugin_events::spawn(e.kind.name, pos, reason, Some(dim))
                    {
                        self.with_dim(dim, |g| g.add_entity(*e));
                    }
                }
                Op::Mob(id, w) => self.apply_mob_write(id, w),
                Op::Name(id, name) => {
                    if let Some(e) = self.entities.get_mut(id) {
                        e.meta
                            .set(DATA_CUSTOM_NAME, MetaValue::OptionalComponent(name));
                    }
                }
                Op::Travel { id, dim, pos, rot } => self.native_travel(id, dim, pos, rot),
            }
        }
    }

    // Moves a player within its world or into another one, like the teleport command.
    fn native_travel(&mut self, id: i32, dim: u8, pos: [f64; 3], rot: [f32; 2]) {
        let mirror = self.native.mirror().clone();
        if self.views.contains_key(&id) {
            let from = self.dim_of(id);
            let name = crate::dimension::name(dim);
            self.with_dim(from, |g| g.teleport_dimension(id, name, pos, Some(rot)));
            // Reads see the new place before the next publish.
            if let Some(e) = self.ent(id) {
                let at = [
                    e.pos.x,
                    e.pos.y,
                    e.pos.z,
                    f64::from(e.yaw),
                    f64::from(e.pitch),
                ];
                let now = e.dim;
                self.host.positions.write().insert(id, at);
                self.host.player_dims.write().insert(id, now);
            }
        }
        mirror.moves.write().remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pig(id: i32) -> Rec {
        Rec {
            id,
            uuid: Uuid::nil(),
            kind: "minecraft:pig",
            dim: 0,
            pos: [0.0; 3],
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            health: Some(10.0),
            max_health: 10.0,
            name: None,
            alive: true,
            embryo: false,
        }
    }

    #[test]
    fn queued_writes_show_before_they_apply() {
        let m = Mirror::default();
        m.recs.write().insert(7, pig(7));
        m.push(Op::Mob(
            7,
            MobWrite::Teleport(1, [1.0, 2.0, 3.0], [90.0, 0.0]),
        ));
        m.push(Op::Mob(7, MobWrite::Velocity([0.0, 0.5, 0.0])));
        m.push(Op::Name(7, Some(Component::text("Rusty"))));
        m.push(Op::Mob(7, MobWrite::Health(-1.0)));
        let r = m.rec(7).unwrap();
        assert_eq!((r.dim, r.pos, r.yaw), (1, [1.0, 2.0, 3.0], 90.0));
        assert_eq!(r.vel, [0.0, 0.5, 0.0]);
        assert_eq!(r.name.map(|n| n.plain_text()).as_deref(), Some("Rusty"));
        assert_eq!((r.health, r.alive), (Some(0.0), false));
        // A velocity for an id without a record is a player velocity.
        m.push(Op::Mob(9, MobWrite::Velocity([1.0, 0.0, 0.0])));
        assert_eq!(m.player_vel.read().get(&9), Some(&[1.0, 0.0, 0.0]));
        assert_eq!(m.ops.lock().len(), 5);
    }

    #[test]
    fn teleport_targets_are_checked() {
        let ok = Location::new(WorldId::from_raw(2), 1.0, 64.0, 1.0);
        assert_eq!(target_dim(&ok).unwrap(), 2);
        // Other tests register worlds from id 3 upward in the shared registry, so ask for the last id.
        assert!(target_dim(&Location::new(WorldId::from_raw(255), 0.0, 0.0, 0.0)).is_err());
        assert!(target_dim(&Location::new(WorldId::from_raw(0), f64::NAN, 0.0, 0.0)).is_err());
        assert!(target_dim(&Location::new(WorldId::from_raw(0), 4.0e7, 0.0, 0.0)).is_err());
        assert!(check_velocity(Vec3::new(0.0, f64::INFINITY, 0.0)).is_err());
    }
}
