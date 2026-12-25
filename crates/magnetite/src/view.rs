use crate::game::GameEntity;
use crate::known::{Known, KnownChunks};
use crate::pace::Every;
use crate::sight::{Lens, Rules};
use crate::tick_detail::{Clock, Part};
use magnetite_data::entities::EntityTypeInfo;
use magnetite_entity::{Body, IdBuild, PubState, Store, ThingKind, Vec3, player_type};
use magnetite_lattice::ChunkMap;
use magnetite_net::{Burst, Link};
use magnetite_protocol::packets::play::{
    AddEntity, BundleDelimiter, ChunkBatchFinished, ChunkBatchStart, Delta, EntityPositionSync,
    EntityVec3, ForgetLevelChunk, KeepAlivePlay, MoveEntityPos, MoveEntityPosRot, MoveEntityRot,
    ProjectilePower, RemoveEntities, RotateHead, SetChunkCacheCenter, SetEntityData, SetEntityLink,
    SetEntityMotion, SetPassengers, Sound, TeleportEntity,
};
use magnetite_protocol::types::{Angle, DataValue, LpVec3, VarInt};
use magnetite_protocol::{Packet, read_varint};
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Shared packet bytes.
type Bytes = Arc<Vec<u8>>;

/// What new trackers receive.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pairing {
    pub pos: [f64; 3],
    pub yaw: u8,
    pub pitch: u8,
    pub head: u8,
    pub vel: [f64; 3],
}

/// How clients follow the moves of an entity.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Flight {
    /// Something put it elsewhere this tick.
    pub teleported: bool,
    /// Clients simulate its moves themselves.
    pub simulated: bool,
    /// Every update carries the exact position.
    pub precise: bool,
    /// Every update carries position and rotation.
    pub arrow: bool,
    /// Glides with an elytra.
    pub gliding: bool,
    /// Acceleration of a fireball.
    pub power: Option<f64>,
}

impl Flight {
    /// Reads an entity and clears its teleport mark.
    pub fn of(e: &mut GameEntity) -> Self {
        let things = match &e.body {
            Body::Thing(t) => match &t.kind {
                ThingKind::Arrow { .. } => (true, true),
                ThingKind::Tnt { .. } => (true, false),
                _ => (
                    magnetite_entity::projectile_hooks::is_projectile(e.kind.name),
                    false,
                ),
            },
            Body::Item(_) | Body::Orb(_) | Body::Falling(_) => (true, false),
            Body::Mob(m) => (
                e.kind.name == "minecraft:ender_dragon" && m.is_dead_or_dying(),
                false,
            ),
            Body::Player(_) => (false, false),
        };
        let falls = match &e.body {
            Body::Falling(_) => true,
            Body::Thing(t) => matches!(t.kind, ThingKind::Tnt { .. }),
            _ => false,
        };
        Self {
            teleported: std::mem::take(&mut e.teleported),
            simulated: things.0,
            precise: falls && (e.horizontal_collision || e.vertical_collision)
                || e.happy_ghast_still(),
            arrow: things.1,
            gliding: crate::player_pose::gliding(e),
            power: e.fireball_accel(),
        }
    }
}

/// Published entity used for tracking.
pub(crate) struct Snapshot {
    pub id: i32,
    /// Dimension index.
    pub dim: u8,
    pub uuid: Uuid,
    pub kind: &'static EntityTypeInfo,
    pub state: PubState,
    /// Ticks since the entity entered the world.
    pub ticks: u64,
    /// Synched data for new trackers.
    pub meta: Arc<Vec<DataValue>>,
    /// Encoded data update with the values that changed this tick.
    pub dirty: Option<Bytes>,
    pub needs_sync: bool,
    pub sync_velocity: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub is_item: bool,
    pub flight: Flight,
    /// Type specific data of the add entity packet.
    pub data: i32,
    /// Entities riding this one.
    pub passengers: Vec<i32>,
    /// Vehicle this entity rides.
    pub vehicle: Option<i32>,
    /// Holder of the lead this entity is tied to.
    pub leash: Option<i32>,
    /// State for new trackers.
    pub pairing: Pairing,
    /// Movement packets every tracker receives this tick.
    pub moves: Burst,
    /// The other packets every tracker receives this tick.
    pub updates: Burst,
    /// The last tick with movement packets.
    pub moved_at: u64,
    /// The whole position for trackers that missed movement packets.
    pub whole: Burst,
    /// Attribute packet for new trackers.
    pub attributes: Option<Bytes>,
    /// Equipment packet for new trackers.
    pub equip: Option<Bytes>,
}

// Outboxes up to this length are walked whole by every view.
const SMALL_OUTBOX: usize = 32;

// How long a client may take to answer a keep alive. Test clients never answer.
const ANSWER_TIME: Duration = Duration::from_secs(if cfg!(test) { 3600 } else { 30 });

/// Outbox entries by tracked entity and by chunk.
#[derive(Default)]
pub(crate) struct OutIndex {
    tracking: HashMap<i32, Vec<u32>, IdBuild>,
    near: HashMap<ChunkPos, Vec<u32>, IdBuild>,
    /// Sounds that carry further than the chunks searched.
    far: Vec<u32>,
}

// Blocks searched around a view for nearby entries.
const NEAR_BLOCKS: f64 = 64.0;

// Blocks a sound packet carries.
fn earshot(bytes: &[u8]) -> f64 {
    // The volume sits before the pitch and the seed at the end of the packet.
    let is_sound = read_varint(&mut &bytes[..]).is_ok_and(|id| id == Sound::ID);
    let tail = bytes.len().checked_sub(16).filter(|_| is_sound);
    let volume = tail
        .and_then(|at| bytes.get(at..at + 4)?.try_into().ok())
        .map_or(1.0, f32::from_be_bytes);
    if volume > 1.0 {
        16.0 * f64::from(volume)
    } else {
        16.0
    }
}

// True when a listener this far from a sound hears it.
fn hears(distance_sqr: f64, bytes: &[u8]) -> bool {
    distance_sqr < 256.0 || distance_sqr < earshot(bytes).powi(2)
}

impl OutIndex {
    pub fn new(outbox: &[Outgoing]) -> Self {
        let mut index = Self::default();
        if outbox.len() <= SMALL_OUTBOX {
            return index;
        }
        for (i, o) in outbox.iter().enumerate() {
            match o {
                Outgoing::Tracking(id, _) => index.tracking.entry(*id).or_default().push(i as u32),
                Outgoing::Sound(_, b) | Outgoing::SoundExcept(_, b, _)
                    if earshot(b) > NEAR_BLOCKS =>
                {
                    index.far.push(i as u32)
                }
                Outgoing::Sound(at, _)
                | Outgoing::SoundExcept(at, _, _)
                | Outgoing::EventExcept(at, _, _) => index
                    .near
                    .entry(ChunkPos::of_block(at.x, at.z))
                    .or_default()
                    .push(i as u32),
            }
        }
        index
    }

    // Entries a view may receive. Events reach sixty four blocks.
    fn candidates(&self, tracked: &HashMap<i32, u64, IdBuild>, at: ChunkPos) -> Vec<u32> {
        let mut out = self.far.clone();
        if self.tracking.len() <= tracked.len() {
            for (id, l) in &self.tracking {
                if tracked.contains_key(id) {
                    out.extend_from_slice(l);
                }
            }
        } else {
            for id in tracked.keys() {
                if let Some(l) = self.tracking.get(id) {
                    out.extend_from_slice(l);
                }
            }
        }
        for dx in -4..=4 {
            for dz in -4..=4 {
                if let Some(l) = self.near.get(&ChunkPos::new(at.x + dx, at.z + dz)) {
                    out.extend_from_slice(l);
                }
            }
        }
        out.sort_unstable();
        out
    }
}

/// Entity packet or sound produced during the tick.
pub(crate) enum Outgoing {
    /// Sent to players tracking the entity.
    Tracking(i32, Bytes),
    /// Sent to players in earshot.
    Sound(Vec3, Bytes),
    /// Sound for everyone in earshot but one player.
    SoundExcept(Vec3, Bytes, i32),
    /// Level event within sixty four blocks for everyone but one player.
    EventExcept(Vec3, Bytes, i32),
}

// Vanilla VecDeltaCodec encode.
fn enc(v: f64) -> i64 {
    (v * 4096.0 + 0.5).floor() as i64
}

fn precision_loss(v: f64) -> f64 {
    enc(v) as f64 / 4096.0 - v
}

fn pack(deg: f32) -> u8 {
    Angle::from_degrees(deg).0
}

fn delta(base: [f64; 3], pos: [f64; 3]) -> Option<Delta> {
    let d = |i: usize| i16::try_from(enc(pos[i]) - enc(base[i])).ok();
    Some(Delta {
        dx: d(0)?,
        dy: d(1)?,
        dz: d(2)?,
    })
}

// Items that hit something resync fully when the short form would lose precision.
fn needs_full_precision(s: &Snapshot, d: Delta, pos: [f64; 3]) -> bool {
    if !s.is_item {
        return false;
    }
    let (lx, lz) = (precision_loss(pos[0]) != 0.0, precision_loss(pos[2]) != 0.0);
    (s.vertical_collision && (d.dx != 0 && lx || d.dz != 0 && lz))
        || (s.horizontal_collision && (d.dx != 0 && lz || d.dz != 0 && lx))
}

fn lp(v: [f64; 3]) -> LpVec3 {
    LpVec3 {
        x: v[0],
        y: v[1],
        z: v[2],
    }
}

type Spiral = Arc<Vec<(i32, i32)>>;

/// Chunks from the center to the last one a client gets.
pub(crate) fn chunk_reach(view_distance: i32) -> i32 {
    view_distance + 1
}

// A client draws a chunk only once it has the chunks around it.
fn sees(view_distance: i32, dx: i32, dz: i32) -> bool {
    let past = |d: i32| i64::from((d.abs() - 2).max(0));
    let (x, z) = (past(dx), past(dz));
    x * x + z * z < i64::from(view_distance) * i64::from(view_distance)
}

// Offsets of the chunks a client gets ordered like a stable sort by squared distance.
fn spiral(vd: i32) -> Spiral {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<i32, Spiral>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    cache
        .lock()
        .entry(vd)
        .or_insert_with(|| {
            let r = chunk_reach(vd);
            let mut v: Vec<(i32, i32)> = (-r..=r)
                .flat_map(|dx| (-r..=r).map(move |dz| (dx, dz)))
                .filter(|&(dx, dz)| sees(vd, dx, dz))
                .collect();
            v.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
            Arc::new(v)
        })
        .clone()
}

/// Per entity broadcast state shared by all trackers.
pub(crate) struct EntityTracker {
    base: [f64; 3],
    yaw: u8,
    pitch: u8,
    head: u8,
    vel: [f64; 3],
    on_ground: bool,
    teleport_delay: u32,
    // Sat on a vehicle at the last update.
    was_riding: bool,
    /// The last tick with movement packets.
    pub moved_at: u64,
}

// The chunk of a position.
fn chunk_at(pos: [f64; 3]) -> ChunkPos {
    ChunkPos::of_block(pos[0], pos[2])
}

impl EntityTracker {
    pub fn new(st: &PubState) -> Self {
        Self {
            base: [st.x, st.y, st.z],
            yaw: pack(st.yaw),
            pitch: pack(st.pitch),
            head: pack(st.head_yaw),
            vel: [st.vx, st.vy, st.vz],
            on_ground: st.on_ground,
            teleport_delay: 0,
            was_riding: false,
            moved_at: 0,
        }
    }

    // Sends the whole position and starts over from it.
    fn resync(&mut self, s: &Snapshot, out: &mut Burst) {
        let st = s.state;
        out.push(&position_sync(s.id, &st));
        *self = Self {
            vel: self.vel,
            was_riding: self.was_riding,
            moved_at: self.moved_at,
            ..Self::new(&st)
        };
    }

    /// Brings the state that new trackers start from up to date.
    pub fn catch_up(&mut self, s: &Snapshot, out: &mut Burst) {
        let pos = [s.state.x, s.state.y, s.state.z];
        if s.vehicle.is_some() {
            // Clients place riders by their vehicle.
            self.base = pos;
            self.was_riding = true;
        } else if s.kind.id == player_type().id && chunk_at(self.base) != chunk_at(pos) {
            // A player shown in a chunk the client lacks would stay frozen there.
            self.resync(s, out);
        }
        if !s.flight.teleported {
            return;
        }
        if s.flight.simulated || !s.kind.has_update_interval() {
            let at = |v: [f64; 3]| EntityVec3 {
                x: v[0],
                y: v[1],
                z: v[2],
            };
            out.push(&TeleportEntity {
                id: s.id,
                pos: at(pos),
                delta: at([s.state.vx, s.state.vy, s.state.vz]),
                yaw: s.state.yaw,
                pitch: s.state.pitch,
                relatives: 0,
                on_ground: s.state.on_ground,
            });
        } else {
            self.resync(s, out);
        }
    }

    /// Adds the state that trackers without the last movement packets need.
    pub fn whole(&self, s: &Snapshot, out: &mut Burst) {
        let st = s.state;
        if self.was_riding {
            out.push(&MoveEntityRot {
                id: s.id,
                on_ground: self.on_ground,
                yaw: Angle(self.yaw),
                pitch: Angle(self.pitch),
            });
            out.push(&RotateHead {
                id: s.id,
                head_yaw: Angle(self.head),
            });
            return;
        }
        // The next short moves count from the last sent position.
        let [x, y, z] = self.base;
        out.push(&position_sync(
            s.id,
            &PubState {
                x,
                y,
                z,
                on_ground: self.on_ground,
                ..st
            },
        ));
        if s.kind.track_deltas {
            out.push(&SetEntityMotion {
                id: s.id,
                movement: lp(self.vel),
            });
        }
    }

    /// State a tracker added now starts from.
    pub fn pairing(&self) -> Pairing {
        Pairing {
            pos: self.base,
            yaw: self.yaw,
            pitch: self.pitch,
            head: self.head,
            vel: self.vel,
        }
    }

    /// Adding the packets for every tracker to the burst.
    pub fn send_changes(&mut self, s: &Snapshot, out: &mut Burst) {
        let st = s.state;
        let periodic = s.kind.has_update_interval()
            && s.ticks.is_multiple_of(s.kind.update_interval.max(1) as u64);
        if s.needs_sync || periodic || s.dirty.is_some() {
            let (yaw, pitch) = (pack(st.yaw), pack(st.pitch));
            let riding = s.vehicle.is_some();
            let rotated = yaw != self.yaw || pitch != self.pitch || s.flight.arrow && !riding;
            let pos = [st.x, st.y, st.z];
            self.teleport_delay += u32::from(!riding);
            let moved: f64 = (0..3).map(|i| (pos[i] - self.base[i]).powi(2)).sum();
            let send_pos =
                moved >= 7.62939453125e-6 || s.ticks.is_multiple_of(60) || s.flight.arrow;
            let whole = s.flight.precise
                || self.teleport_delay > 400
                || self.was_riding
                || self.on_ground != st.on_ground;
            // The move packet.
            let movement = if riding {
                rotated.then_some(Movement::Rot)
            } else if whole {
                self.on_ground = st.on_ground;
                self.teleport_delay = 0;
                Some(Movement::Sync)
            } else if send_pos {
                Some(
                    match delta(self.base, pos).filter(|&d| !needs_full_precision(s, d, pos)) {
                        Some(d) if rotated => Movement::PosRot(d),
                        Some(d) => Movement::Pos(d),
                        None => Movement::Sync,
                    },
                )
            } else if rotated {
                Some(Movement::Rot)
            } else {
                None
            };
            self.was_riding = riding;
            if !riding && (s.needs_sync || s.kind.track_deltas || s.flight.gliding) {
                let v = [st.vx, st.vy, st.vz];
                let diff: f64 = (0..3).map(|i| (v[i] - self.vel[i]).powi(2)).sum();
                let len: f64 = v.iter().map(|x| x * x).sum();
                if diff > 1.0e-7 || diff > 0.0 && len == 0.0 {
                    self.vel = v;
                    let motion = SetEntityMotion {
                        id: s.id,
                        movement: lp(v),
                    };
                    if let Some(power) = s.flight.power {
                        out.push(&BundleDelimiter);
                        out.push(&motion);
                        out.push(&ProjectilePower { id: s.id, power });
                        out.push(&BundleDelimiter);
                    } else {
                        out.push(&motion);
                    }
                }
            }
            if let Some(m) = movement {
                let (has_pos, has_rot) = match m {
                    Movement::Sync => {
                        out.push(&position_sync(s.id, &st));
                        self.head = pack(st.head_yaw);
                        (true, true)
                    }
                    Movement::PosRot(d) => {
                        out.push(&MoveEntityPosRot {
                            id: s.id,
                            delta: d,
                            yaw: Angle(yaw),
                            pitch: Angle(pitch),
                            on_ground: st.on_ground,
                        });
                        (true, true)
                    }
                    Movement::Pos(d) => {
                        out.push(&MoveEntityPos {
                            id: s.id,
                            delta: d,
                            on_ground: st.on_ground,
                        });
                        (true, false)
                    }
                    Movement::Rot => {
                        out.push(&MoveEntityRot {
                            id: s.id,
                            on_ground: st.on_ground,
                            yaw: Angle(yaw),
                            pitch: Angle(pitch),
                        });
                        (false, true)
                    }
                };
                if has_pos {
                    self.base = pos;
                }
                if has_rot {
                    self.yaw = yaw;
                    self.pitch = pitch;
                }
            }
            let head = pack(st.head_yaw);
            if head != self.head {
                out.push(&RotateHead {
                    id: s.id,
                    head_yaw: Angle(head),
                });
                self.head = head;
            }
        }
        if s.sync_velocity {
            out.push(&SetEntityMotion {
                id: s.id,
                movement: lp([st.vx, st.vy, st.vz]),
            });
        }
    }
}

fn position_sync(id: i32, st: &PubState) -> EntityPositionSync {
    EntityPositionSync {
        id,
        x: st.x,
        y: st.y,
        z: st.z,
        yaw: st.yaw,
        pitch: st.pitch,
        head_yaw: st.head_yaw,
        on_ground: st.on_ground,
    }
}

// The move packet sendChanges picked.
#[derive(Clone, Copy)]
enum Movement {
    Sync,
    PosRot(Delta),
    Pos(Delta),
    Rot,
}

/// Client tracking range of players in chunks.
const PLAYER_TRACKING_RANGE: i32 = 32;

/// Entities of one world by chunk in a compact form.
pub(crate) struct Candidates {
    chunks: HashMap<ChunkPos, Group, IdBuild>,
    list: Vec<Cand>,
    // The entities that came into their chunk or have more to send than movement.
    busy: Vec<Cand>,
    // The entities that went out of their chunk since last tick.
    left: Vec<i32>,
    // Packed packets of the entities in list order. Movement comes before the other updates.
    bytes: Vec<u8>,
    // Packed whole positions in list order.
    wholes: Vec<u8>,
}

// The entities of one chunk in the candidate list.
#[derive(Clone)]
struct Group {
    range: std::ops::Range<u32>,
    // Its part of the busy list.
    busy: std::ops::Range<u32>,
    // Smallest and largest scaled type range of the entities that are not players.
    min_range: i32,
    max_range: i32,
    players: bool,
    // The box the entity positions span.
    span: [f64; 4],
    // All packets of the chunk. None when an entity came in or has packets too long to copy.
    all: Option<Packed>,
}

impl Group {
    // True when every entity of the chunk is in range of a viewer at x.
    fn covered(&self, x: f64, z: f64, view_blocks: i32, player_range: Option<i32>) -> bool {
        let mut r = if self.min_range == i32::MAX {
            i32::MAX
        } else {
            self.min_range.min(view_blocks)
        };
        if self.players
            && let Some(p) = player_range
        {
            r = r.min(p);
        }
        if r == i32::MAX {
            return true;
        }
        // The farthest corner of the box is at least as far as every entity in it.
        let dx = (x - self.span[0]).abs().max((x - self.span[1]).abs());
        let dz = (z - self.span[2]).abs().max((z - self.span[3]).abs());
        let r = f64::from(r);
        dx * dx + dz * dz <= r * r
    }

    // True when no entity of the chunk is in range of a viewer at x.
    fn apart(&self, x: f64, z: f64, view_blocks: i32, player_range: Option<i32>) -> bool {
        let mut r = self.max_range.min(view_blocks);
        if self.players {
            match player_range {
                Some(p) => r = r.max(p),
                None => return false,
            }
        }
        // The nearest point of the box is at least as near as every entity in it.
        let dx = (self.span[0] - x).max(x - self.span[1]).max(0.0);
        let dz = (self.span[2] - z).max(z - self.span[3]).max(0.0);
        let r = f64::from(r);
        dx * dx + dz * dz > r * r
    }
}

/// The chunk each entity of a world was in last tick.
#[derive(Default)]
pub(crate) struct Members {
    chunks: HashMap<i32, ChunkPos, IdBuild>,
}

// What tracking reads of one entity.
#[derive(Clone, Copy)]
struct Cand {
    x: f64,
    z: f64,
    id: i32,
    // Index in the snapshot.
    idx: u32,
    // Type tracking range in blocks scaled by the broadcast percentage.
    range: i32,
    // The movement packets of this tick.
    moves: Packed,
    // The other packets of this tick. None when some are too long to copy.
    updates: Option<Packed>,
    // The whole position.
    whole: Packed,
    // The last tick with movement packets.
    moved_at: u64,
    // The entity was not in this chunk last tick.
    entered: bool,
}

// A stretch of packed bytes and its packets.
#[derive(Clone, Copy, Default)]
struct Packed {
    start: u32,
    end: u32,
    count: u32,
}

impl Packed {
    // Copies a burst. None when some of its packets are too long to copy.
    fn copy(burst: &Burst, bytes: &mut Vec<u8>) -> Option<Self> {
        let packed = burst.packed()?;
        let start = bytes.len() as u32;
        bytes.extend_from_slice(packed);
        Some(Self {
            start,
            end: bytes.len() as u32,
            count: burst.len() as u32,
        })
    }
}

impl Candidates {
    /// Groups the snapshot entities of a world by chunk and notes the entities that changed chunk.
    pub fn new(snapshot: &[Snapshot], dim: u8, range_percent: i32, members: &mut Members) -> Self {
        let player = player_type().id;
        let mut order: Vec<(ChunkPos, u32)> = snapshot
            .iter()
            .enumerate()
            .filter(|(_, s)| s.dim == dim)
            .map(|(i, s)| (ChunkPos::new(s.state.chunk_x, s.state.chunk_z), i as u32))
            .collect();
        order.sort_unstable_by_key(|&(c, i)| (c.x, c.z, i));
        let mut out = Self {
            chunks: HashMap::default(),
            list: Vec::with_capacity(order.len()),
            busy: Vec::new(),
            left: Vec::new(),
            bytes: Vec::new(),
            wholes: Vec::new(),
        };
        let mut now = HashMap::with_capacity_and_hasher(order.len(), IdBuild::default());
        // Entities that were here last tick.
        let mut old = 0;
        for (c, i) in order {
            let s = &snapshot[i as usize];
            let at = out.list.len() as u32;
            let start = out.bytes.len() as u32;
            let moves = Packed::copy(&s.moves, &mut out.bytes).unwrap_or_default();
            let updates = Packed::copy(&s.updates, &mut out.bytes);
            let whole = Packed::copy(&s.whole, &mut out.wholes).unwrap_or_default();
            let last = members.chunks.get(&s.id);
            old += usize::from(last.is_some());
            if last.is_some_and(|&l| l != c) {
                out.left.push(s.id);
            }
            out.list.push(Cand {
                x: s.state.x,
                z: s.state.z,
                id: s.id,
                idx: i,
                range: if s.kind.id == player {
                    -1
                } else {
                    // Vanilla getScaledTrackingDistance scales every type range.
                    s.kind.client_tracking_range * 16 * range_percent / 100
                },
                moves,
                updates,
                whole,
                moved_at: s.moved_at,
                entered: last != Some(&c),
            });
            now.insert(s.id, c);
            let cand = out.list[at as usize];
            let range = if cand.range < 0 { i32::MAX } else { cand.range };
            let first = out.busy.len() as u32;
            if cand.entered || cand.updates.is_none_or(|u| u.count > 0) {
                out.busy.push(cand);
            }
            let end = out.busy.len() as u32;
            let own = cand.updates.filter(|_| !cand.entered).map(|u| Packed {
                start,
                end: out.bytes.len() as u32,
                count: moves.count + u.count,
            });
            // The list is sorted by chunk.
            out.chunks
                .entry(c)
                .and_modify(|g| {
                    g.range.end = at + 1;
                    g.min_range = g.min_range.min(range);
                    g.max_range = g.max_range.max(cand.range);
                    g.players |= cand.range < 0;
                    g.busy.end = end;
                    g.all = g.all.zip(own).map(|(a, b)| Packed {
                        start: a.start,
                        end: b.end,
                        count: a.count + b.count,
                    });
                    g.span = [
                        g.span[0].min(cand.x),
                        g.span[1].max(cand.x),
                        g.span[2].min(cand.z),
                        g.span[3].max(cand.z),
                    ];
                })
                .or_insert(Group {
                    range: at..at + 1,
                    min_range: range,
                    max_range: cand.range.max(0),
                    players: cand.range < 0,
                    busy: first..end,
                    span: [cand.x, cand.x, cand.z, cand.z],
                    all: own,
                });
        }
        // Some are gone from this world.
        if old < members.chunks.len() {
            let gone = |id: &&i32| !now.contains_key(*id);
            out.left.extend(members.chunks.keys().filter(gone));
        }
        members.chunks = now;
        out
    }
}

/// Per player network view with loaded chunks.
pub(crate) struct Frame<'a> {
    pub tick: u64,
    /// Ticks between two movement updates of players whose packets plugins read.
    pub every: Every,
    pub chunks: &'a ChunkMap,
    pub entities: &'a Store<GameEntity>,
    pub snapshot: &'a [Snapshot],
    pub cands: &'a Candidates,
    pub outbox: &'a [Outgoing],
    pub index: &'a OutIndex,
    pub requests: &'a Mutex<HashSet<ChunkPos>>,
    /// Entity tracking range in percent.
    pub range_percent: i32,
    /// What plugins hid from players.
    pub rules: Option<&'a Rules>,
    /// Grows with every change of the rules.
    pub rules_version: u64,
    pub watch: Watch,
}

/// What plugins want to hear from the views.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Watch {
    pub chunks: bool,
    pub track: bool,
    pub untrack: bool,
}

/// Something a view did that plugins hear about after the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Seen {
    Chunk {
        at: ChunkPos,
        loaded: bool,
    },
    /// An entity came into range and waits for the answer of plugins.
    Wants(i32),
    Lost(i32),
}

/// The parts of a frame entity tracking reads.
#[derive(Clone, Copy)]
struct Track<'a> {
    tick: u64,
    snapshot: &'a [Snapshot],
    cands: &'a Candidates,
    range_percent: i32,
    lens: Option<Lens<'a>>,
    near: Pace,
    far: Pace,
}

// Chunks around a player that get movement more often on a late tick.
const NEAR: i32 = 2;

// What a client gets of the movement of this tick.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    // Every packet.
    Each,
    // Nothing because packet plugins still hold older packets or slow the tick down.
    Skip,
    // The whole position of everything that moved since this tick.
    Since(u64),
}

// A stretch of packed bytes waiting to be copied into a burst.
#[derive(Default)]
struct Run(Packed);

impl Run {
    // Extends the run when the bytes follow on.
    fn add(&mut self, next: Packed, bytes: &[u8], out: &mut Burst) {
        if next.count == 0 {
            return;
        }
        if self.0.count > 0 && self.0.end == next.start {
            self.0.end = next.end;
            self.0.count += next.count;
            return;
        }
        self.flush(bytes, out);
        self.0 = next;
    }

    fn flush(&mut self, bytes: &[u8], out: &mut Burst) {
        let Packed { start, end, count } = std::mem::take(&mut self.0);
        if count > 0 {
            out.push_packed(&bytes[start as usize..end as usize], count as usize);
        }
    }
}

pub(crate) struct View {
    id: i32,
    /// Dimension index of the player.
    pub dim: u8,
    pub link: Arc<Link>,
    view_distance: i32,
    // Server view distance.
    server_view: i32,
    // Offsets of the view square nearest first.
    spiral: Spiral,
    center: Option<ChunkPos>,
    sent: HashSet<ChunkPos, IdBuild>,
    // Bumped whenever the sent chunks change.
    sent_version: u64,
    /// Every chunk of the view square was sent.
    complete: bool,
    /// Tracked entity ids with the last tick they were visible.
    tracked: HashMap<i32, u64, IdBuild>,
    // Chunks whose entities were all tracked or all out of range.
    known: KnownChunks,
    // The dimension the known chunks belong to.
    known_dim: u8,
    // Room for the packets of the next update.
    room: usize,
    /// Players whose tab list entry the client does not have.
    pub tab_hidden: HashSet<i32, IdBuild>,
    /// Whether the client shows the scoreboard of the server.
    pub server_board: bool,
    /// What plugins hear about after the stage.
    pub seen: Vec<Seen>,
    /// Entities plugins already know the client loses.
    pub told: HashSet<i32, IdBuild>,
    watch: Watch,
    rules_version: u64,
    // Entities plugins let the client have.
    allowed: HashSet<i32, IdBuild>,
    // Entities plugins keep from the client with the last tick they were in range.
    refused: HashMap<i32, u64, IdBuild>,
    /// Entities that came into the world this tick and are tracked now.
    newborn: Vec<i32>,
    keepalive_sent: Instant,
    keepalive_pending: Option<(i64, Instant)>,
    /// The first tick whose movement in the chunks around the client missed.
    pub missed: Option<u64>,
    // The same for the other chunks.
    missed_far: Option<u64>,
    /// Packet plugins were behind at the last update.
    pub waits: bool,
}

// Movement waits while packet plugins hold packets this long.
const MOST_BEHIND: Duration = Duration::from_millis(100);

/// Ticks between two looks at how often packet plugins were behind.
const SHARE_TICKS: u64 = 1200;
/// Ticks between two warnings about it.
const WARN_TICKS: u64 = 12_000;
/// Percent of held back updates worth a warning.
const MUCH: u64 = 10;

/// How often movement waited for packet plugins.
#[derive(Default)]
pub(crate) struct Held {
    all: u64,
    held: u64,
    warned: Option<u64>,
}

impl Held {
    /// Counts the clients of a tick. Returns the percent that waited when a warning is due.
    pub fn count(&mut self, tick: u64, all: u64, held: u64) -> Option<u64> {
        self.all += all;
        self.held += held;
        if !tick.is_multiple_of(SHARE_TICKS) {
            return None;
        }
        let share = self.held * 100 / self.all.max(1);
        (self.all, self.held) = (0, 0);
        let due = self.warned.is_none_or(|at| tick >= at + WARN_TICKS);
        (share >= MUCH && due).then(|| {
            self.warned = Some(tick);
            share
        })
    }
}

// Chunks one tick sends through packet plugins.
const MOST_HOOKED_CHUNKS: f32 = 16.0;

impl View {
    pub fn new(id: i32, link: Arc<Link>, view_distance: i32) -> Self {
        Self {
            id,
            dim: 0,
            link,
            view_distance,
            server_view: view_distance,
            spiral: spiral(view_distance),
            center: None,
            sent: HashSet::default(),
            sent_version: 0,
            complete: false,
            tracked: HashMap::default(),
            known: KnownChunks::default(),
            known_dim: 0,
            room: 0,
            tab_hidden: HashSet::default(),
            server_board: true,
            seen: Vec::new(),
            told: HashSet::default(),
            watch: Watch::default(),
            rules_version: 0,
            allowed: HashSet::default(),
            refused: HashMap::default(),
            newborn: Vec::new(),
            keepalive_sent: Instant::now(),
            keepalive_pending: None,
            missed: None,
            missed_far: None,
            waits: false,
        }
    }

    /// Forgets loaded chunks and tracked entities after a respawn packet reset the client level.
    pub fn reset(&mut self) {
        if self.watch.chunks {
            let gone = self
                .sent
                .iter()
                .map(|&at| Seen::Chunk { at, loaded: false });
            self.seen.extend(gone);
        }
        if self.watch.untrack {
            self.seen
                .extend(self.tracked.keys().map(|&id| Seen::Lost(id)));
        }
        self.allowed.clear();
        self.refused.clear();
        self.center = None;
        self.sent.clear();
        self.sent_version += 1;
        self.complete = false;
        self.tracked.clear();
        self.known.clear();
    }

    /// Whether the client has this chunk loaded.
    pub fn has_chunk(&self, pos: ChunkPos) -> bool {
        self.sent.contains(&pos)
    }

    /// Chunks the client has loaded.
    pub fn sent_chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.sent.iter().copied()
    }

    /// Entities the client tracks now.
    pub fn tracked_entities(&self) -> impl Iterator<Item = i32> + '_ {
        self.tracked.keys().copied()
    }

    /// Ids of every entity plugins believe the client has.
    pub fn promised_entities(&self) -> impl Iterator<Item = i32> + '_ {
        self.tracked_entities().chain(self.allowed.iter().copied())
    }

    /// True when an entity at a position is in range of the player.
    pub fn reaches(&self, me: Vec3, at: Vec3, kind: &EntityTypeInfo, percent: i32) -> bool {
        let range = kind.client_tracking_range * 16 * percent / 100;
        let range = f64::from(range.min(self.view_distance * 16));
        let (dx, dz) = (at.x - me.x, at.z - me.z);
        let chunk = ChunkPos::new((at.x.floor() as i32) >> 4, (at.z.floor() as i32) >> 4);
        self.has_chunk(chunk) && dx * dx + dz * dz <= range * range
    }

    /// True when the client tracks this entity.
    pub fn tracks(&self, id: i32) -> bool {
        self.tracked.contains_key(&id)
    }

    /// Takes back the word to plugins that an entity will show. True when it was to show or did.
    pub fn loses(&mut self, id: i32) -> bool {
        self.allowed.remove(&id) || self.tracks(id)
    }

    /// Forgets a tracked entity so the next publish spawns it again. True when it was tracked.
    pub fn untrack(&mut self, id: i32) -> bool {
        // Whole chunks are no longer known to be tracked.
        self.known.clear();
        self.tracked.remove(&id).is_some()
    }

    /// Takes the answer of plugins about an entity in range.
    pub fn answer(&mut self, id: i32, refused: bool, tick: u64) {
        if refused {
            self.refused.insert(id, tick);
        } else {
            self.allowed.insert(id);
        }
    }

    fn unload(&mut self, at: ChunkPos, out: &mut Burst) {
        self.sent_version += 1;
        self.sent.remove(&at);
        self.known.forget(at);
        out.push(&ForgetLevelChunk { x: at.x, z: at.z });
        if self.watch.chunks {
            self.seen.push(Seen::Chunk { at, loaded: false });
        }
    }

    /// Changes whenever the loaded chunks of the client may have changed.
    pub fn chunks_version(&self) -> u64 {
        self.sent_version
    }

    /// Chunk the view is centered on.
    pub fn center(&self) -> Option<ChunkPos> {
        self.center
    }

    /// View distance of the client in chunks.
    pub fn view_distance(&self) -> i32 {
        self.view_distance
    }

    /// Sets the server view distance.
    pub fn set_server_view(&mut self, distance: i32) {
        self.server_view = distance;
        let mut out = Burst::new();
        self.fit_distance(&mut out);
        self.flush(out);
    }

    // Sends what one update gathered as one message.
    fn flush(&self, out: Burst) {
        crate::tick_detail::count(Part::Packets, out.len() as u64);
        self.link.send_burst(out);
    }

    // Follows the client view distance inside the server one.
    fn fit_distance(&mut self, out: &mut Burst) {
        let want = self.link.view_distance().clamp(2, self.server_view.max(2));
        if want == self.view_distance {
            return;
        }
        self.view_distance = want;
        self.spiral = spiral(want);
        self.complete = false;
        if let Some(center) = self.center {
            let gone: Vec<ChunkPos> = self
                .sent
                .iter()
                .copied()
                .filter(|p| !sees(want, p.x - center.x, p.z - center.z))
                .collect();
            for p in gone {
                self.unload(p, out);
            }
        }
    }

    pub fn update(&mut self, f: &Frame<'_>) {
        let Some(me) = f.entities.published(self.id).map(|p| p.read()) else {
            return;
        };
        let mut c = Clock::start();
        self.watch = f.watch;
        if self.rules_version != f.rules_version {
            self.rules_version = f.rules_version;
            self.known.clear();
        }
        let lens = f.rules.and_then(|r| r.lens(self.id));
        // Everything this update sends goes out as one batch.
        let mut out = Burst::with_room(self.room);
        self.fit_distance(&mut out);
        let center = ChunkPos::new(me.chunk_x, me.chunk_z);
        let [near, far] = self.pace(f.tick, f.every, center);
        self.stream_chunks(center, f.chunks, f.requests, &mut out);
        c.lap(Part::Stream);
        self.deliver(&me, f.outbox, f.index, lens, &mut out);
        c.lap(Part::Deliver);
        let track = Track {
            near,
            far,
            tick: f.tick,
            snapshot: f.snapshot,
            cands: f.cands,
            range_percent: f.range_percent,
            lens,
        };
        self.track(&track, &me, center, &mut out);
        self.first_events(f.outbox, f.index, &mut out);
        c.lap(Part::Track);
        self.room = out.packed_len() * 5 / 4;
        self.flush(out);
        self.keepalive();
        c.lap(Part::Keepalive);
    }

    /// True when packet plugins see the packets of this client.
    pub fn is_hooked(&self) -> bool {
        self.link.pipe_id() != 0
    }

    /// True while packet plugins need too long for the packets of this client.
    pub fn is_behind(&self) -> bool {
        self.is_hooked() && self.link.behind() >= MOST_BEHIND
    }

    // Leaves movement out while packet plugins are behind or slow the tick down.
    fn pace(&mut self, tick: u64, every: Every, center: ChunkPos) -> [Pace; 2] {
        self.waits = self.is_behind();
        let (waits, hooked) = (self.waits, self.is_hooked());
        let now = tick.wrapping_add(self.id as u64);
        let turn = |every: u64| !waits && (!hooked || now.is_multiple_of(every));
        // Far chunks may have come near.
        if self.center != Some(center) {
            self.missed = self.missed_far.or(self.missed);
        }
        // Entities that came near must not get steps from a place the client does not know.
        if self.missed_far.is_some() {
            self.missed.get_or_insert(tick);
        }
        let pace = |missed: &mut Option<u64>, every: u64| {
            if turn(every) {
                return missed.take().map_or(Pace::Each, Pace::Since);
            }
            missed.get_or_insert(tick);
            Pace::Skip
        };
        [
            pace(&mut self.missed, every.near),
            pace(&mut self.missed_far, every.far),
        ]
    }

    /// Sends a chunk again on the next update.
    pub(crate) fn resend_chunk(&mut self, p: ChunkPos) {
        if self.sent.remove(&p) {
            self.known.forget(p);
            self.sent_version += 1;
            self.complete = false;
        }
    }

    fn stream_chunks(
        &mut self,
        center: ChunkPos,
        chunks: &ChunkMap,
        requests: &Mutex<HashSet<ChunkPos>>,
        out: &mut Burst,
    ) {
        let vd = self.view_distance;
        if self.center != Some(center) {
            self.center = Some(center);
            out.push(&SetChunkCacheCenter {
                x: center.x,
                z: center.z,
            });
            let gone: Vec<ChunkPos> = self
                .sent
                .iter()
                .copied()
                .filter(|p| !sees(vd, p.x - center.x, p.z - center.z))
                .collect();
            for p in gone {
                self.unload(p, out);
            }
            self.complete = false;
        }
        // New chunks wait for packet plugins as well.
        if self.complete || self.waits {
            return;
        }
        let most = if self.link.pipe_id() == 0 {
            64.0
        } else {
            MOST_HOOKED_CHUNKS
        };
        // Missing chunks load while the client is busy with earlier batches.
        let budget = if self.link.chunks.is_open() {
            self.link.chunks.rate().ceil().clamp(1.0, most) as usize
        } else {
            0
        };
        let mut batch = Vec::new();
        let mut unloaded = Vec::new();
        let mut missing = false;
        // Nearest first without sorting every tick.
        for &(dx, dz) in self.spiral.iter() {
            let p = ChunkPos::new(center.x + dx, center.z + dz);
            if self.sent.contains(&p) {
                continue;
            }
            missing = true;
            match chunks.get(&p) {
                // Safe because P7 only reads chunks and no stage runs concurrently.
                Some(cell) if batch.len() < budget => {
                    batch.push((p, unsafe { cell.get() }.packet_bytes()))
                }
                Some(_) => {}
                None if unloaded.len() < 256 => unloaded.push(p),
                None => {}
            }
            if batch.len() >= budget && unloaded.len() >= 256 {
                break;
            }
        }
        if !missing {
            self.complete = true;
            return;
        }
        if !unloaded.is_empty() {
            requests.lock().extend(unloaded);
        }
        if batch.is_empty() {
            return;
        }
        out.push(&ChunkBatchStart);
        let n = batch.len() as i32;
        self.sent_version += 1;
        for (p, chunk) in batch {
            self.sent.insert(p);
            out.push_shared(&chunk);
            if self.watch.chunks {
                self.seen.push(Seen::Chunk {
                    at: p,
                    loaded: true,
                });
            }
        }
        out.push(&ChunkBatchFinished { size: n });
        self.link.chunks.sent();
    }

    // Entity events go to current trackers and sounds to players in earshot.
    fn deliver(
        &self,
        me: &PubState,
        outbox: &[Outgoing],
        index: &OutIndex,
        lens: Option<Lens<'_>>,
        out: &mut Burst,
    ) {
        // Sounds of a hidden player stay away as well.
        let skips = |id: i32| id == self.id || lens.is_some_and(|l| l.hides(id));
        let pos = Vec3::new(me.x, me.y, me.z);
        // A long outbox is read through the index.
        let picked: Vec<u32> = if outbox.len() <= SMALL_OUTBOX {
            (0..outbox.len() as u32).collect()
        } else {
            index.candidates(&self.tracked, ChunkPos::of_block(me.x, me.z))
        };
        for o in picked.iter().map(|&i| &outbox[i as usize]) {
            match o {
                Outgoing::Tracking(id, bytes) if self.tracked.contains_key(id) => {
                    out.push_shared(bytes)
                }
                Outgoing::Sound(..) | Outgoing::SoundExcept(..) if self.waits => {}
                Outgoing::Sound(at, bytes) if hears(at.distance_sqr(pos), bytes) => {
                    out.push_shared(bytes)
                }
                Outgoing::SoundExcept(at, bytes, skip)
                    if !skips(*skip) && hears(at.distance_sqr(pos), bytes) =>
                {
                    out.push_shared(bytes)
                }
                Outgoing::EventExcept(at, bytes, skip)
                    if !skips(*skip) && at.distance_sqr(pos) < 64.0 * 64.0 =>
                {
                    out.push_shared(bytes)
                }
                _ => {}
            }
        }
    }

    // Events of entities that came into the world this tick go out after their pairing.
    fn first_events(&mut self, outbox: &[Outgoing], index: &OutIndex, out: &mut Burst) {
        for id in std::mem::take(&mut self.newborn) {
            let picked: Vec<u32> = if outbox.len() <= SMALL_OUTBOX {
                (0..outbox.len() as u32).collect()
            } else {
                index.tracking.get(&id).cloned().unwrap_or_default()
            };
            for o in picked.iter().map(|&i| &outbox[i as usize]) {
                if let Outgoing::Tracking(of, bytes) = o
                    && *of == id
                {
                    out.push_shared(bytes);
                }
            }
        }
    }

    // Vanilla pairing data.
    fn pair(&self, s: &Snapshot, out: &mut Burst) {
        let p = s.pairing;
        out.push(&AddEntity {
            id: s.id,
            uuid: s.uuid,
            kind: s.kind.id as i32,
            x: p.pos[0],
            y: p.pos[1],
            z: p.pos[2],
            velocity: lp(p.vel),
            pitch: Angle(p.pitch),
            yaw: Angle(p.yaw),
            head_yaw: Angle(p.head),
            data: s.data,
        });
        if !s.meta.is_empty() {
            out.push(&SetEntityData {
                id: s.id,
                values: s.meta.to_vec(),
            });
        }
        if let Some(b) = &s.attributes {
            out.push_shared(b);
        }
        if let Some(b) = &s.equip {
            out.push_shared(b);
        }
    }

    fn track(&mut self, t: &Track<'_>, me: &PubState, center: ChunkPos, out: &mut Burst) {
        let Track {
            tick,
            snapshot,
            cands,
            range_percent,
            lens,
            near,
            far,
        } = *t;
        let hidden = |id: i32| id == self.id || lens.is_some_and(|l| l.hides(id));
        if self.known_dim != self.dim {
            self.known.clear();
            self.known_dim = self.dim;
        }
        let view_blocks = self.view_distance * 16;
        let player_range = PLAYER_TRACKING_RANGE * 16 * range_percent / 100;
        // Players stay visible anywhere in the view square.
        let all_players = player_range >= view_blocks;
        let player_sq = f64::from(player_range * player_range);
        let player_limit = (!all_players).then_some(player_range);
        let vd = self.view_distance;
        // Only chunks in the view square hold trackable entities. Walk the smaller set.
        let side = 2 * vd + 1;
        self.known.fit(side);
        let square = (side * side) as usize;
        let mut lists: Vec<(ChunkPos, &Group)> = Vec::with_capacity(cands.chunks.len().min(square));
        if cands.chunks.len() < square {
            let near = cands
                .chunks
                .iter()
                .filter(|(c, _)| c.distance(center) <= vd);
            lists.extend(near.map(|(c, g)| (*c, g)));
        } else {
            for dx in -vd..=vd {
                let row = (-vd..=vd).map(|dz| ChunkPos::new(center.x + dx, center.z + dz));
                lists.extend(row.filter_map(|c| cands.chunks.get(&c).map(|g| (c, g))));
            }
        }
        let mut fresh: Vec<usize> = Vec::new();
        // Update bytes of neighbouring entities lie next to each other.
        let mut run = Run::default();
        let mut wholes = Run::default();
        // Entities in range that were tracked already.
        let (mut confirmed, mut added) = (0usize, 0usize);
        // Chunks taken whole.
        let mut whole: Vec<std::ops::Range<u32>> = Vec::new();
        // Entities that wait for the answer of plugins.
        let mut asked: Vec<i32> = Vec::new();
        // Entities that are out of range now.
        let mut gone: Vec<i32> = Vec::new();
        for (chunk, g) in lists {
            // Entities in chunks the client does not have are not tracked.
            let known = self.known.get(chunk, tick);
            if known.is_none() && !self.sent.contains(&chunk) {
                continue;
            }
            // None of them was in range last tick and none is now.
            let apart = g.apart(me.x, me.z, view_blocks, player_limit);
            if apart && known == Some(Known::Nobody) && g.all.is_some() {
                self.known.note(chunk, tick, Known::Nobody);
                continue;
            }
            let players_here = self.center.is_some_and(|c| c.distance(chunk) <= vd);
            let mut list = &cands.list[g.range.start as usize..g.range.end as usize];
            let covered = players_here && g.covered(me.x, me.z, view_blocks, player_limit);
            // Every entity of a chunk taken whole last tick that is still in it stays tracked.
            let kept = covered && self.refused.is_empty() && known == Some(Known::Every);
            let pace = if chunk.distance(center) <= NEAR {
                near
            } else {
                far
            };
            // The client has every entity of this chunk and gets all its packets at once.
            if kept
                && pace == Pace::Each
                && lens.is_none()
                && chunk != center
                && let Some(all) = g.all
            {
                confirmed += list.len();
                run.add(all, &cands.bytes, out);
                whole.push(g.range.clone());
                self.known.note(chunk, tick, Known::Every);
                continue;
            }
            // Without movement only the busy entities have something to send.
            if kept && pace == Pace::Skip && lens.is_none() && chunk != center {
                confirmed += list.len();
                list = &cands.busy[g.busy.start as usize..g.busy.end as usize];
                confirmed -= list.len();
            }
            // An entity here waits for the answer of plugins.
            let mut waiting = false;
            for c in list {
                if hidden(c.id) {
                    continue;
                }
                let mut pace = pace;
                if kept && !c.entered {
                    confirmed += 1;
                } else {
                    let in_range = covered || {
                        let (dx, dz) = (c.x - me.x, c.z - me.z);
                        if c.range < 0 {
                            players_here && (all_players || dx * dx + dz * dz <= player_sq)
                        } else {
                            // The type range capped by the view distance.
                            let r = c.range.min(view_blocks) as f64;
                            dx * dx + dz * dz <= r * r
                        }
                    };
                    if !in_range {
                        if self.tracked.remove(&c.id).is_some() {
                            gone.push(c.id);
                        }
                        continue;
                    }
                    if let Some(at) = self.refused.get_mut(&c.id) {
                        *at = tick;
                        continue;
                    }
                    if self.watch.track
                        && !self.tracked.contains_key(&c.id)
                        && !self.allowed.remove(&c.id)
                    {
                        self.seen.push(Seen::Wants(c.id));
                        asked.push(c.id);
                        waiting = true;
                        continue;
                    }
                    if self.tracked.insert(c.id, tick).is_none() {
                        added += 1;
                        // The pairing data is from before the movement of this tick.
                        pace = Pace::Each;
                        run.flush(&cands.bytes, out);
                        let s = &snapshot[c.idx as usize];
                        self.pair(s, out);
                        if s.ticks == 0 {
                            self.newborn.push(c.id);
                        }
                        if !s.passengers.is_empty() || s.vehicle.is_some() {
                            fresh.push(c.idx as usize);
                        }
                        if let Some(h) = s.leash {
                            out.push(&SetEntityLink {
                                source_id: s.id,
                                dest_id: h,
                            });
                        }
                    } else {
                        confirmed += 1;
                    }
                }
                match pace {
                    Pace::Each => run.add(c.moves, &cands.bytes, out),
                    Pace::Skip => {}
                    Pace::Since(at) if c.moved_at >= at => wholes.add(c.whole, &cands.wholes, out),
                    Pace::Since(_) => {}
                }
                match c.updates {
                    Some(updates) => run.add(updates, &cands.bytes, out),
                    None => {
                        run.flush(&cands.bytes, out);
                        out.append(&snapshot[c.idx as usize].updates);
                    }
                }
            }
            if kept {
                whole.push(g.range.clone());
            }
            // Every entity of a covered chunk is tracked now.
            if covered && !waiting {
                self.known.note(chunk, tick, Known::Every);
            } else if apart {
                self.known.note(chunk, tick, Known::Nobody);
            }
        }
        run.flush(&cands.bytes, out);
        wholes.flush(&cands.wholes, out);
        // An entity in range of its new chunk was marked above.
        for id in &cands.left {
            if self.tracked.get(id).is_some_and(|&at| at != tick) {
                self.tracked.remove(id);
                gone.push(*id);
            }
        }
        // More left when chunks went away or plugins hid something.
        let left = confirmed + added != self.tracked.len();
        let taken: u64 = whole.iter().map(|r| r.len() as u64).sum();
        crate::tick_detail::count(Part::TrackWhole, taken);
        crate::tick_detail::count(
            Part::TrackEach,
            ((confirmed + added) as u64).saturating_sub(taken),
        );
        crate::tick_detail::count(Part::TrackLeft, u64::from(left));
        if left {
            for r in &whole {
                for c in &cands.list[r.start as usize..r.end as usize] {
                    if !hidden(c.id) && !asked.contains(&c.id) {
                        self.tracked.insert(c.id, tick);
                    }
                }
            }
            let stale = self.tracked.extract_if(|_, seen| *seen != tick);
            gone.extend(stale.map(|(id, _)| id));
        }
        // Riders and their vehicles are linked once both are known to the client.
        for i in fresh {
            let s = &snapshot[i];
            let mut send = |id: i32, list: &[i32]| {
                out.push(&SetPassengers {
                    vehicle: id,
                    passengers: list.iter().map(|&p| VarInt(p)).collect(),
                });
            };
            if !s.passengers.is_empty() {
                send(s.id, &s.passengers);
            }
            if let Some(v) = s.vehicle
                && self.tracked.contains_key(&v)
                && let Some(vs) = snapshot.iter().find(|x| x.id == v)
            {
                send(v, &vs.passengers);
            }
        }
        if !gone.is_empty() {
            if self.watch.untrack {
                self.seen.extend(gone.iter().map(|&id| Seen::Lost(id)));
            }
            out.push(&RemoveEntities {
                ids: gone.into_iter().map(VarInt).collect(),
            });
        }
        self.refused.retain(|_, at| *at == tick);
        if !self.watch.track {
            self.allowed.clear();
        }
    }

    fn keepalive(&mut self) {
        if let Some((id, at)) = self.keepalive_pending {
            if self.link.keepalive_ack.load(Ordering::Relaxed) == id {
                self.keepalive_pending = None;
            } else if at.elapsed() > ANSWER_TIME {
                let reason = Component::translate("disconnect.timeout", vec![]);
                self.link.expel(reason, "TIMEOUT");
                return;
            }
        }
        if self.keepalive_pending.is_none()
            && self.keepalive_sent.elapsed() > Duration::from_secs(15)
        {
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_millis() as i64);
            self.keepalive_sent = Instant::now();
            self.keepalive_pending = Some((id, Instant::now()));
            self.link.send(&KeepAlivePlay { id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;

    #[test]
    fn delta_codec_matches_java_rounding() {
        assert_eq!(enc(0.5 / 4096.0), 1);
        assert_eq!(enc(-0.5 / 4096.0), 0);
        let d = delta([0.0, 0.0, 0.0], [1.0, -0.25, 0.0]).unwrap();
        assert_eq!((d.dx, d.dy, d.dz), (4096, -1024, 0));
        assert!(delta([0.0; 3], [9.0, 0.0, 0.0]).is_none());
    }

    // A loud sound reaches sixteen blocks for each step of volume.
    #[test]
    fn loud_sounds_carry_further() {
        let sound = |volume| {
            let at = Vec3::new(0.0, 64.0, 0.0);
            let name = "minecraft:item.goat_horn.sound.0";
            let packet = magnetite_entity::sound_packet(name, 7, at, volume, 1.0, 1).unwrap();
            Outgoing::Sound(at, packet)
        };
        let heard = |outbox: &[Outgoing], x: f64| {
            let index = OutIndex::new(outbox);
            let at = ChunkPos::of_block(x, 0.0);
            let all: Vec<u32> = if outbox.len() <= SMALL_OUTBOX {
                (0..outbox.len() as u32).collect()
            } else {
                index.candidates(&HashMap::default(), at)
            };
            let near = |i: &&u32| match &outbox[**i as usize] {
                Outgoing::Sound(p, b) => hears(p.distance_sqr(Vec3::new(x, 64.0, 0.0)), b),
                _ => false,
            };
            all.iter().filter(near).count()
        };
        for copies in [1, 40] {
            let horns: Vec<Outgoing> = (0..copies).map(|_| sound(16.0)).collect();
            assert_eq!(heard(&horns, 250.0), copies);
            assert_eq!(heard(&horns, 260.0), 0);
            let quiet: Vec<Outgoing> = (0..copies).map(|_| sound(0.5)).collect();
            assert_eq!(heard(&quiet, 15.0), copies);
            assert_eq!(heard(&quiet, 17.0), 0);
            let bells: Vec<Outgoing> = (0..copies).map(|_| sound(2.0)).collect();
            assert_eq!(heard(&bells, 31.0), copies);
            assert_eq!(heard(&bells, 33.0), 0);
        }
    }

    // Every view tracks exactly the entities the vanilla range rules pick.
    fn tracking_rules(percent: i32) {
        use magnetite_world::ChunkPos;
        let mut s = TestServer::with_config(&format!("tracking-rules-{percent}"), |c| {
            c.entity_broadcast_range_percentage = percent;
        });
        s.join(0, 40, false);
        s.ingest();
        assert_eq!(s.game.views.len(), 40);
        s.drain();
        for x in -20..=20 {
            for z in -20..=20 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        let mut seed = 5u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let y = s.game.spawn[1];
        let kinds = ["minecraft:cow", "minecraft:zombie", "minecraft:armor_stand"];
        let mut mobs = Vec::new();
        for k in kinds {
            for _ in 0..30 {
                let at = [next(500) as f64 - 250.0, y, next(500) as f64 - 250.0];
                mobs.extend(s.game.summon(k, at));
            }
        }
        let ids: Vec<i32> = s.game.views.keys().copied().collect();
        let mut checked = 0;
        for step in 0..120 {
            // Some mobs wander.
            for &m in &mobs {
                if next(3) == 0
                    && let Some(e) = s.game.entities.get_mut(m)
                {
                    e.pos.x += next(31) as f64 * 0.1 - 1.5;
                    e.pos.z += next(31) as f64 * 0.1 - 1.5;
                    e.chunk = e.chunk_of_pos();
                    let state = e.pub_state();
                    if let Some(p) = s.game.entities.published(m) {
                        p.publish(&state);
                    }
                }
            }
            if step % 7 == 3 {
                let gone = mobs.swap_remove(next(mobs.len() as u64) as usize);
                s.game.remove_entity(gone, magnetite_entity::Gone::Discard);
                let at = [next(500) as f64 - 250.0, y, next(500) as f64 - 250.0];
                mobs.extend(s.game.summon(kinds[step % 3], at));
            }
            for (n, &id) in ids.iter().enumerate() {
                let Some(e) = s.game.entities.get_mut(id) else {
                    continue;
                };
                if step == 0 {
                    e.pos.x = next(400) as f64 - 200.0;
                    e.pos.z = next(400) as f64 - 200.0;
                } else if n % 3 != 0 {
                    e.pos.x = (e.pos.x + next(9) as f64 - 4.0).clamp(-300.0, 300.0);
                    e.pos.z = (e.pos.z + next(9) as f64 - 4.0).clamp(-300.0, 300.0);
                }
                e.chunk = e.chunk_of_pos();
                let state = e.pub_state();
                if let Some(p) = s.game.entities.published(id) {
                    p.publish(&state);
                }
            }
            s.game.tick += 1;
            s.game.publish();
            s.drain();
            if step < 60 {
                continue;
            }
            let player = magnetite_entity::player_type().id;
            let all: Vec<(i32, magnetite_entity::PubState)> = s
                .game
                .entities
                .ids()
                .into_iter()
                .filter_map(|i| s.game.entities.published(i).map(|p| (i, p.read())))
                .collect();
            for (&vid, v) in &s.game.views {
                let me = all.iter().find(|a| a.0 == vid).expect("player").1;
                let (vd, center) = (v.view_distance(), v.center().expect("center"));
                let mut want: Vec<i32> = all
                    .iter()
                    .filter(|(i, st)| {
                        let chunk = ChunkPos::new(st.chunk_x, st.chunk_z);
                        let (dx, dz) = (st.x - me.x, st.z - me.z);
                        let kind = magnetite_data::entities::by_id(st.kind).expect("kind");
                        let in_range = if st.kind == player {
                            let pr = 32 * 16 * percent / 100;
                            center.distance(chunk) <= vd
                                && (pr >= vd * 16 || dx * dx + dz * dz <= f64::from(pr * pr))
                        } else {
                            let r = (kind.client_tracking_range * 16 * percent / 100).min(vd * 16);
                            let r = r as f64;
                            center.distance(chunk) <= vd && dx * dx + dz * dz <= r * r
                        };
                        *i != vid && in_range && v.has_chunk(chunk)
                    })
                    .map(|a| a.0)
                    .collect();
                let mut got: Vec<i32> = v.tracked_entities().collect();
                want.sort_unstable();
                got.sort_unstable();
                assert_eq!(got, want, "view {vid} at step {step}");
                checked += got.len();
            }
        }
        assert!(checked > 5_000, "only {checked} tracked pairs were checked");
    }

    #[test]
    fn tracking_matches_the_range_rules() {
        tracking_rules(100);
    }

    #[test]
    fn tracking_matches_the_range_rules_at_a_smaller_range() {
        tracking_rules(40);
    }
}

#[cfg(test)]
#[path = "view_pace_tests.rs"]
mod pace_tests;
