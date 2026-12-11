// Locator bar waypoints, shown through tracked waypoint packets and redone only on changed pairs.

use crate::game::Game;
use crate::view::View;
use magnetite_entity::IdBuild;
use magnetite_net::Burst;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    TrackedWaypoint, VarVec3i, WaypointColor, WaypointData, WaypointIcon, WaypointId, WaypointInfo,
};
use magnetite_world::ChunkPos;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

const REALLY_FAR: f64 = 332.0;
const STEP: u64 = 4;
const AZIMUTH_EPSILON: f32 = 0.008_726_646;
const DEFAULT_STYLE: &str = "minecraft:default";
// A receiver this far from where it last redid every pair redoes them all again.
const DRIFT: f64 = 16.0;
// Ticks of source changes kept, a receiver that waited longer redoes every pair.
const KEEP: usize = 8;
// Pair bits for a pair that depends on the receiver position, changed again, or connected.
const WATCH: u8 = 1;
const UNSTABLE: u8 = 2;
const KEPT: u8 = 4;

type Bytes = Arc<Vec<u8>>;
type Ids = HashSet<i32, IdBuild>;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Azimuth(f32),
    Block([i32; 3]),
    Chunk([i32; 2]),
}

struct Conn {
    mode: Mode,
    uuid: Uuid,
    icon: Arc<WaypointIcon>,
}

// Connections of one receiver by source id.
type Row = HashMap<i32, Conn, IdBuild>;

/// What a receiver has loaded and where its packets go.
pub(crate) trait Bar: Sync {
    /// Whether the client has this chunk loaded.
    fn has_chunk(&self, pos: ChunkPos) -> bool;
    /// Changes whenever the loaded chunks may have changed.
    fn chunks_version(&self) -> u64;
    /// Sends gathered packets in order.
    fn send(&self, packets: Burst);
}

impl Bar for View {
    fn has_chunk(&self, pos: ChunkPos) -> bool {
        View::has_chunk(self, pos)
    }

    fn chunks_version(&self) -> u64 {
        View::chunks_version(self)
    }

    fn send(&self, packets: Burst) {
        // One message per receiver instead of one per packet.
        self.link.send_burst(packets);
    }
}

// What a row depends on besides the positions.
#[derive(PartialEq)]
struct Key {
    dim: u8,
    spectator: bool,
    rides: Vec<i32>,
    receive: u64,
    enabled: bool,
    chunks: u64,
}

// The connections of one receiver and what they were last worked out from.
struct RowState {
    conns: Row,
    key: Key,
    epoch: u64,
    pos: [f64; 3],
    // Receiver position when every pair was last redone.
    anchor: [f64; 3],
    watch: Ids,
    unstable: Vec<i32>,
}

// A source as it was last tick.
struct Snap {
    uuid: Uuid,
    pos: [f64; 3],
    dim: u8,
    spectator: bool,
    range: f64,
    icon: Arc<WaypointIcon>,
    epoch: u64,
}

impl Snap {
    fn same(&self, s: &Source) -> bool {
        self.pos == s.pos && self.same_block(s)
    }

    // Everything but the exact position is the same and the source is still in the same block.
    fn same_block(&self, s: &Source) -> bool {
        self.uuid == s.uuid
            && block_of(self.pos) == block_of(s.pos)
            && self.dim == s.dim
            && self.spectator == s.spectator
            && self.range == s.range
            && Arc::ptr_eq(&self.icon, &s.icon)
    }
}

#[derive(Default)]
pub(crate) struct Waypoints {
    rows: HashMap<i32, RowState, IdBuild>,
    // Counts runs, receivers keep the run they were last done in.
    epoch: u64,
    last: HashMap<i32, Snap, IdBuild>,
    // Source ids that changed, appeared or went by run, then those that only moved in a block.
    changes: VecDeque<(u64, Vec<i32>, Vec<i32>)>,
    views: Ids,
    // Players that left since the last prune.
    left: Vec<i32>,
}

/// A receiver due this tick with what its connections depend on.
pub(crate) struct Recv<'a> {
    pub rid: i32,
    pub pos: [f64; 3],
    pub dim: u8,
    pub spectator: bool,
    /// Sorted ids of the vehicles it rides, directly or not.
    pub rides: Vec<i32>,
    pub receive: f64,
    pub bar: &'a dyn Bar,
}

/// A player that put itself on the locator bar.
pub(crate) struct Source {
    pub id: i32,
    pub uuid: Uuid,
    pub pos: [f64; 3],
    pub dim: u8,
    pub spectator: bool,
    pub range: f64,
    pub icon: Arc<WaypointIcon>,
    // Track, update and untrack packets every receiver of this tick shares, made on first use.
    shared: [OnceLock<Bytes>; 5],
}

impl Source {
    pub fn new(
        id: i32,
        uuid: Uuid,
        pos: [f64; 3],
        dim: u8,
        spectator: bool,
        range: f64,
        icon: Arc<WaypointIcon>,
    ) -> Self {
        Self {
            id,
            uuid,
            pos,
            dim,
            spectator,
            range,
            icon,
            shared: Default::default(),
        }
    }

    // Encoded packet, shared by receivers when it does not depend on where they are.
    #[cfg(test)]
    fn encoded(&self, op: i32, mode: Option<Mode>) -> Bytes {
        let mut b = Burst::new();
        self.encode_into(op, mode, &mut b);
        b.to_packets().remove(0)
    }

    // Adds the packet to a burst, copying the bytes receivers share without touching their count.
    fn encode_into(&self, op: i32, mode: Option<Mode>, out: &mut Burst) {
        let make = || Arc::new(packet(op, self.uuid, &self.icon, mode).to_bytes());
        // Block and chunk packets carry the current source position, the same for everyone.
        let slot = match (op, mode) {
            (0, Some(Mode::Block(_))) => 0,
            (0, Some(Mode::Chunk(_))) => 1,
            (2, Some(Mode::Block(_))) => 2,
            (2, Some(Mode::Chunk(_))) => 3,
            _ => {
                out.push(&packet(op, self.uuid, &self.icon, mode));
                return;
            }
        };
        out.push_shared(self.shared[slot].get_or_init(make));
    }

    #[cfg(test)]
    fn untrack(&self) -> Bytes {
        self.shared[4]
            .get_or_init(|| Arc::new(untrack(self.uuid).to_bytes()))
            .clone()
    }

    fn untrack_into(&self, out: &mut Burst) {
        out.push_shared(self.shared[4].get_or_init(|| Arc::new(untrack(self.uuid).to_bytes())));
    }
}

fn packet(op: i32, uuid: Uuid, icon: &WaypointIcon, mode: Option<Mode>) -> TrackedWaypoint {
    let data = match mode {
        None => WaypointData::Empty,
        Some(Mode::Azimuth(a)) => WaypointData::Azimuth(a),
        Some(Mode::Block(p)) => WaypointData::Position(VarVec3i {
            x: p[0],
            y: p[1],
            z: p[2],
        }),
        Some(Mode::Chunk(c)) => WaypointData::Chunk { x: c[0], z: c[1] },
    };
    TrackedWaypoint {
        operation: op,
        waypoint: WaypointInfo {
            id: WaypointId::Uuid(uuid),
            icon: icon.clone(),
            data,
        },
    }
}

// The untrack packet carries the default icon.
fn untrack(uuid: Uuid) -> TrackedWaypoint {
    let icon = WaypointIcon {
        style: DEFAULT_STYLE.into(),
        color: None,
    };
    packet(1, uuid, &icon, None)
}

fn block_of(p: [f64; 3]) -> [i32; 3] {
    [
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    ]
}

fn chunk_of(p: [f64; 3]) -> [i32; 2] {
    [(p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4]
}

// The receiver seen from the source, turned a quarter clockwise.
fn azimuth(from: [f64; 3], to: [f64; 3]) -> f32 {
    let (dx, dz) = (to[0] - from[0], to[2] - from[2]);
    dx.atan2(-dz) as f32
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (x * x + y * y + z * z).sqrt()
}

impl Game {
    // The players that put themselves on the locator bar.
    fn waypoint_sources(&self) -> Vec<Source> {
        let mut out = Vec::with_capacity(self.views.len());
        let cmd = &self.world.cmd;
        for (&id, v) in &self.views {
            // Safe because this runs in the main window while no stage touches entities.
            let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                continue;
            };
            let Some(p) = e.player() else {
                continue;
            };
            let sneaking = p.host.flags.load(std::sync::atomic::Ordering::Relaxed)
                & crate::host::flag::SNEAKING
                != 0;
            let range = if sneaking {
                0.0
            } else {
                p.survival.attrs.value("waypoint_transmit_range")
            };
            if range <= 0.0 {
                continue;
            }
            let uuid = v.link.uuid();
            let set = cmd.waypoint_icons.get(&uuid);
            let team_rgb = cmd.scoreboard.team_of(&v.link.profile.name).and_then(|t| {
                t.color.map(|i| {
                    if i == 0 {
                        0xcc_c0_b0
                    } else {
                        magnetite_command::score::COLORS[i].rgb()
                    }
                })
            });
            let rgb = set
                .and_then(|s| s.0)
                .map(|c| c as u32 & 0xff_ffff)
                .or(team_rgb);
            let style = set.and_then(|s| s.1.as_deref()).unwrap_or(DEFAULT_STYLE);
            let color = rgb.map(|c| WaypointColor {
                r: (c >> 16) as u8,
                g: (c >> 8) as u8,
                b: c as u8,
            });
            // The icon of last tick is kept while it is the same, so comparing it is cheap.
            let icon = match self.waypoints.last.get(&id) {
                Some(l) if l.icon.style == style && l.icon.color == color => l.icon.clone(),
                _ => Arc::new(WaypointIcon {
                    style: style.to_owned(),
                    color,
                }),
            };
            out.push(Source::new(
                id,
                uuid,
                [e.pos.x, e.pos.y, e.pos.z],
                e.dim,
                crate::survival::is_spectator(e),
                range,
                icon,
            ));
        }
        out
    }

    /// Keeps the locator bars of the players in step with where the others are.
    pub(crate) fn waypoints_tick(&mut self) {
        let mut c = crate::tick_detail::Clock::start();
        let ids: Vec<i32> = self.views.keys().copied().collect();
        let enabled = self
            .world
            .cmd
            .rules
            .bool(magnetite_command::rules::id::LOCATOR_BAR);
        let sources = if ids.is_empty() {
            Vec::new()
        } else {
            self.waypoint_sources()
        };
        c.lap(crate::tick_detail::Part::WaySources);
        let tick = self.tick;
        let entities = &self.entities;
        // Safe because this runs in the main window while no stage touches entities.
        let peek = |id: i32| unsafe { entities.get_shared(id) };
        let due: Vec<Recv<'_>> = self
            .views
            .iter()
            .filter(|(rid, _)| (**rid as u64).wrapping_add(tick).is_multiple_of(STEP))
            .filter_map(|(&rid, view)| {
                let e = peek(rid)?;
                let mut rides = Vec::new();
                let mut cur = e.vehicle;
                while let Some(v) = cur {
                    if rides.contains(&v) {
                        break;
                    }
                    rides.push(v);
                    cur = peek(v).and_then(|x| x.vehicle);
                }
                rides.sort_unstable();
                Some(Recv {
                    rid,
                    pos: [e.pos.x, e.pos.y, e.pos.z],
                    dim: e.dim,
                    spectator: crate::survival::is_spectator(e),
                    rides,
                    receive: e
                        .player()
                        .map_or(0.0, |p| p.survival.attrs.value("waypoint_receive_range")),
                    bar: view,
                })
            })
            .collect();
        c.lap(crate::tick_detail::Part::WayDue);
        let waypoints = &mut self.waypoints;
        self.lattice
            .pool()
            .install(|| waypoints.run(tick, enabled, &ids, sources, due));
        c.lap(crate::tick_detail::Part::WayRun);
    }
}

impl Waypoints {
    /// One tick of upkeep, the due receivers redo what changed for them and send it.
    pub(crate) fn run(
        &mut self,
        tick: u64,
        enabled: bool,
        ids: &[i32],
        sources: Vec<Source>,
        due: Vec<Recv<'_>>,
    ) {
        if ids.is_empty() {
            self.rows.clear();
            self.last.clear();
            self.changes.clear();
            self.views.clear();
            self.left.clear();
            return;
        }
        self.epoch += 1;
        let epoch = self.epoch;
        self.note_views(ids);
        if tick.is_multiple_of(100) {
            self.prune();
        }
        self.note_sources(&sources);
        let by_id: HashMap<i32, usize, IdBuild> =
            sources.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        let mut jobs: Vec<(Recv<'_>, Option<RowState>)> = due
            .into_iter()
            .map(|r| {
                let st = self.rows.remove(&r.rid);
                (r, st)
            })
            .collect();
        // Sources that changed since each due receiver was last done, shared by those done together.
        let oldest = self.changes.front().map_or(epoch, |c| c.0);
        let mut since: BTreeMap<u64, Since> = BTreeMap::new();
        for (_, st) in &jobs {
            if let Some(st) = st
                && st.epoch + 1 >= oldest
                && !since.contains_key(&st.epoch)
            {
                let mut list: Vec<i32> = self
                    .changes
                    .iter()
                    .filter(|c| c.0 > st.epoch)
                    .flat_map(|c| c.1.iter().copied())
                    .collect();
                list.sort_unstable();
                list.dedup();
                let set = list.iter().copied().collect();
                let moved = self
                    .changes
                    .iter()
                    .filter(|c| c.0 > st.epoch)
                    .flat_map(|c| c.2.iter().copied())
                    .collect();
                since.insert(st.epoch, (list, set, moved));
            }
        }
        let ctx = Ctx {
            sources: &sources,
            by_id: &by_id,
            enabled,
        };
        jobs.par_iter_mut().for_each(|(r, st)| {
            let r = &*r;
            let key = Key {
                dim: r.dim,
                spectator: r.spectator,
                rides: r.rides.clone(),
                receive: r.receive.to_bits(),
                enabled,
                chunks: r.bar.chunks_version(),
            };
            let changed = match st {
                Some(st) if st.key == key && distance(r.pos, st.anchor) < DRIFT => {
                    since.get(&st.epoch)
                }
                _ => None,
            };
            let state = st.get_or_insert_with(|| RowState {
                conns: Row::default(),
                key: Key {
                    dim: 0,
                    spectator: false,
                    rides: Vec::new(),
                    receive: 0,
                    enabled: false,
                    chunks: 0,
                },
                epoch: 0,
                pos: r.pos,
                anchor: r.pos,
                watch: Ids::default(),
                unstable: Vec::new(),
            });
            state.key = key;
            let mut out = Burst::new();
            match changed {
                // Redoing everything is as cheap once most sources changed.
                Some((list, set, moved)) if list.len() * 2 < ctx.sources.len() => {
                    ctx.partial(r, state, (list.as_slice(), set, moved), &mut out)
                }
                _ => ctx.full(r, state, &mut out),
            }
            state.epoch = epoch;
            state.pos = r.pos;
            if !out.is_empty() {
                r.bar.send(out);
            }
        });
        for (r, st) in jobs {
            if let Some(st) = st {
                self.rows.insert(r.rid, st);
            }
        }
    }

    // Notes the players that left, their rows and connections go at the next prune.
    fn note_views(&mut self, ids: &[i32]) {
        if ids.len() == self.views.len() && ids.iter().all(|id| self.views.contains(id)) {
            return;
        }
        let now: Ids = ids.iter().copied().collect();
        self.left
            .extend(self.views.iter().filter(|id| !now.contains(id)).copied());
        self.views = now;
    }

    // Drops rows of players that left and connections to them, without packets.
    fn prune(&mut self) {
        let views = &self.views;
        self.rows.retain(|r, _| views.contains(r));
        let left: Vec<i32> = std::mem::take(&mut self.left)
            .into_iter()
            .filter(|id| !views.contains(id))
            .collect();
        if left.is_empty() {
            return;
        }
        for st in self.rows.values_mut() {
            for id in &left {
                st.conns.remove(id);
            }
        }
    }

    // Compares the sources with last tick and notes the ids that changed.
    fn note_sources(&mut self, sources: &[Source]) {
        let epoch = self.epoch;
        let mut changed = Vec::new();
        let mut moved = Vec::new();
        for s in sources {
            match self.last.get_mut(&s.id) {
                Some(l) if l.same(s) => l.epoch = epoch,
                // Only pairs that watch the exact position notice a move inside the block.
                Some(l) if l.same_block(s) => {
                    moved.push(s.id);
                    l.pos = s.pos;
                    l.epoch = epoch;
                }
                _ => {
                    changed.push(s.id);
                    self.last.insert(
                        s.id,
                        Snap {
                            uuid: s.uuid,
                            pos: s.pos,
                            dim: s.dim,
                            spectator: s.spectator,
                            range: s.range,
                            icon: s.icon.clone(),
                            epoch,
                        },
                    );
                }
            }
        }
        if self.last.len() != sources.len() {
            self.last.retain(|&id, l| {
                let keep = l.epoch == epoch;
                if !keep {
                    changed.push(id);
                }
                keep
            });
        }
        self.changes.push_back((epoch, changed, moved));
        while self.changes.len() > KEEP {
            self.changes.pop_front();
        }
    }
}

// Sources changed since a run, sorted and as a set, then the ids that only moved inside their block.
type Since = (Vec<i32>, Ids, Ids);

// What every due receiver of a run reads.
struct Ctx<'a> {
    sources: &'a [Source],
    by_id: &'a HashMap<i32, usize, IdBuild>,
    enabled: bool,
}

impl Ctx<'_> {
    fn seen(&self, r: &Recv<'_>, s: &Source) -> bool {
        s.id != r.rid && s.dim == r.dim && self.enabled && r.receive > 0.0
    }

    // Redoes every pair of a receiver, the sources it no longer sees are dropped.
    fn full(&self, r: &Recv<'_>, st: &mut RowState, out: &mut Burst) {
        st.watch.clear();
        st.unstable.clear();
        let mut kept = 0;
        for s in self.sources {
            if self.seen(r, s) {
                let bits = redo(r, &mut st.conns, s, out);
                kept += usize::from(bits & KEPT != 0);
                // The watch set was cleared above and ids come once, so nothing is removed.
                if bits & WATCH != 0 {
                    st.watch.insert(s.id);
                }
                if bits & UNSTABLE != 0 {
                    st.unstable.push(s.id);
                }
            }
        }
        st.anchor = r.pos;
        // Every connection left belongs to a source seen above, so none goes.
        if kept == st.conns.len() {
            return;
        }
        st.conns.retain(|sid, c| {
            let keep = self
                .by_id
                .get(sid)
                .is_some_and(|&i| self.seen(r, &self.sources[i]));
            if !keep {
                out.push(&untrack(c.uuid));
            }
            keep
        });
    }

    // Redoes the pairs whose source changed, plus those that depend on where the receiver is.
    fn partial(
        &self,
        r: &Recv<'_>,
        st: &mut RowState,
        since: (&[i32], &Ids, &Ids),
        out: &mut Burst,
    ) {
        let (changed, set, moved) = since;
        let mut extra = std::mem::take(&mut st.unstable);
        // Pairs that depend on exact positions follow every move, the others only block changes.
        if r.pos != st.pos {
            extra.extend(st.watch.iter().copied());
        } else {
            extra.extend(st.watch.iter().copied().filter(|id| moved.contains(id)));
        }
        extra.retain(|id| !set.contains(id));
        extra.sort_unstable();
        extra.dedup();
        for &id in changed.iter().chain(&extra) {
            let bits = match self.by_id.get(&id) {
                Some(&i) if self.seen(r, &self.sources[i]) => {
                    redo(r, &mut st.conns, &self.sources[i], out)
                }
                _ => {
                    if let Some(c) = st.conns.remove(&id) {
                        out.push(&untrack(c.uuid));
                    }
                    0
                }
            };
            note(st, id, bits);
        }
    }
}

fn note(st: &mut RowState, id: i32, bits: u8) {
    if bits & WATCH != 0 {
        st.watch.insert(id);
    } else if !st.watch.is_empty() {
        st.watch.remove(&id);
    }
    if bits & UNSTABLE != 0 {
        st.unstable.push(id);
    }
}

// Updates the connection of a receiver to a source it sees and sends the change, like vanilla.
fn redo(r: &Recv<'_>, row: &mut Row, s: &Source, out: &mut Burst) -> u8 {
    let dist = distance(s.pos, r.pos);
    let limit = s.range.min(r.receive);
    // Only then does the distance decide whether the source ignores the receiver.
    let by_distance = !r.spectator && !s.spectator && r.rides.binary_search(&s.id).is_err();
    let ignore = if r.spectator {
        false
    } else if by_distance {
        dist >= limit
    } else {
        true
    };
    let far = dist > REALLY_FAR;
    let visible = |c: [i32; 2]| r.bar.has_chunk(ChunkPos::new(c[0], c[1]));
    let cur_block = block_of(s.pos);
    let cur_chunk = chunk_of(s.pos);
    let make = || -> Option<Mode> {
        if ignore {
            None
        } else if far {
            Some(Mode::Azimuth(azimuth(s.pos, r.pos)))
        } else if !visible(cur_chunk) {
            Some(Mode::Chunk(cur_chunk))
        } else {
            Some(Mode::Block(cur_block))
        }
    };
    let broken = |mode: Mode| match mode {
        Mode::Azimuth(_) => ignore || visible(cur_chunk) || !far,
        Mode::Block(last) => {
            ignore || (0..3).map(|i| (last[i] - cur_block[i]).abs()).sum::<i32>() > 1
        }
        Mode::Chunk(last) => {
            ignore
                || (last[0] - cur_chunk[0])
                    .abs()
                    .max((last[1] - cur_chunk[1]).abs())
                    > 1
                || visible(last)
        }
    };
    let after = match row.get_mut(&s.id) {
        Some(conn) => {
            if !broken(conn.mode) {
                let next = match conn.mode {
                    Mode::Azimuth(last) => {
                        let now = azimuth(s.pos, r.pos);
                        ((now - last).abs() > AZIMUTH_EPSILON).then_some(Mode::Azimuth(now))
                    }
                    Mode::Block(last) => (last != cur_block).then_some(Mode::Block(cur_block)),
                    Mode::Chunk(last) => (last != cur_chunk).then_some(Mode::Chunk(cur_chunk)),
                };
                let icon_changed = !Arc::ptr_eq(&conn.icon, &s.icon) && *conn.icon != *s.icon;
                if next.is_some() || icon_changed {
                    let m = next.unwrap_or(conn.mode);
                    conn.mode = m;
                    conn.icon = s.icon.clone();
                    s.encode_into(2, Some(m), out);
                    Some((m, true))
                } else {
                    Some((conn.mode, false))
                }
            } else if let Some(m) = make() {
                *conn = Conn {
                    mode: m,
                    uuid: s.uuid,
                    icon: s.icon.clone(),
                };
                s.encode_into(0, Some(m), out);
                Some((m, true))
            } else {
                s.untrack_into(out);
                row.remove(&s.id);
                None
            }
        }
        None => make().map(|m| {
            row.insert(
                s.id,
                Conn {
                    mode: m,
                    uuid: s.uuid,
                    icon: s.icon.clone(),
                },
            );
            s.encode_into(0, Some(m), out);
            (m, true)
        }),
    };
    let mut bits = 0;
    if let Some((m, fresh)) = after {
        bits |= KEPT;
        if matches!(m, Mode::Azimuth(_)) {
            bits |= WATCH;
        }
        // A chunk connection moved into view or an azimuth in view breaks again unchanged.
        if fresh && broken(m) {
            bits |= UNSTABLE;
        }
    }
    // Near the range a step of the receiver can make the source ignore it or not.
    let gap = (dist - limit).abs();
    if by_distance && (gap < 2.0 * DRIFT || gap.is_nan()) {
        bits |= WATCH;
    }
    bits
}

#[cfg(test)]
#[path = "waypoints_tests.rs"]
mod tests;
