// Locator bar waypoints.

use crate::game::Game;
use crate::view::View;
use magnetite_entity::IdBuild;
use magnetite_lattice::pool;
use magnetite_net::Burst;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    TrackedWaypoint, VarVec3i, WaypointColor, WaypointData, WaypointIcon, WaypointId, WaypointInfo,
};
use magnetite_world::ChunkPos;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

const REALLY_FAR: f64 = 332.0;
const STEP: u64 = 4;
const AZIMUTH_EPSILON: f32 = 0.008_726_646;
pub(crate) const DEFAULT_STYLE: &str = "minecraft:default";
// A receiver this far from where it last redid every pair redoes them all again.
const DRIFT: f64 = 16.0;
// Ticks of source changes kept.
const KEEP: usize = 8;
// Pair bits for a pair that depends on the receiver position.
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

#[derive(Clone, Copy)]
struct Conn {
    mode: Mode,
    // Number of the icon.
    icon: u32,
}

// Connections of one receiver by the place of the source.
#[derive(Default)]
struct Row {
    conns: Vec<Option<Conn>>,
    live: usize,
}

impl Row {
    // Makes room for this many places.
    fn fit(&mut self, places: usize) {
        if self.conns.len() < places {
            let want = places.next_multiple_of(16);
            self.conns.reserve_exact(want - self.conns.len());
            self.conns.resize(want, None);
        }
    }
}

// A set of places.
#[derive(Default)]
struct Places(Vec<u64>);

impl Places {
    fn insert(&mut self, place: u32) {
        let word = place as usize / 64;
        if self.0.len() <= word {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1 << (place % 64);
    }

    fn remove(&mut self, place: u32) {
        if let Some(w) = self.0.get_mut(place as usize / 64) {
            *w &= !(1 << (place % 64));
        }
    }

    fn contains(&self, place: u32) -> bool {
        self.0
            .get(place as usize / 64)
            .is_some_and(|w| w >> (place % 64) & 1 != 0)
    }

    fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().enumerate().flat_map(|(i, &word)| {
            let mut left = word;
            std::iter::from_fn(move || {
                let bit = (left != 0).then(|| left.trailing_zeros())?;
                left &= left - 1;
                Some(i as u32 * 64 + bit)
            })
        })
    }
}

impl FromIterator<u32> for Places {
    fn from_iter<T: IntoIterator<Item = u32>>(places: T) -> Self {
        let mut out = Self::default();
        places.into_iter().for_each(|p| out.insert(p));
        out
    }
}

// No source is at this place.
const NOBODY: u32 = u32::MAX;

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
    watch: Places,
    unstable: Vec<u32>,
}

// A source as it was last tick.
struct Snap {
    uuid: Uuid,
    pos: [f64; 3],
    dim: u8,
    spectator: bool,
    range: f64,
    icon: Arc<WaypointIcon>,
    icon_number: u32,
    place: u32,
    epoch: u64,
}

impl Snap {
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
    // Counts runs.
    epoch: u64,
    last: HashMap<i32, Snap, IdBuild>,
    // Places of the sources that changed.
    changes: VecDeque<(u64, Vec<u32>, Vec<u32>)>,
    views: Ids,
    // Who has each place.
    uuids: Vec<Uuid>,
    free: Vec<u32>,
    // Places of sources that went away and may still be in a row.
    gone: HashMap<i32, u32, IdBuild>,
    icons: Icons,
}

// Numbers icons so rows compare them fast. No number is used twice.
#[derive(Default)]
struct Icons {
    known: Vec<(Arc<WaypointIcon>, u32)>,
    next: u32,
}

// Icons remembered at most.
const MOST_ICONS: usize = 64;

impl Icons {
    fn number(&mut self, icon: &Arc<WaypointIcon>) -> u32 {
        if let Some((_, n)) = self.known.iter().find(|(i, _)| *i == *icon) {
            return *n;
        }
        if self.known.len() >= MOST_ICONS {
            self.known.remove(0);
        }
        self.next = self.next.wrapping_add(1);
        self.known.push((icon.clone(), self.next));
        self.next
    }
}

/// A receiver due this tick with what its connections depend on.
pub(crate) struct Recv<'a> {
    pub rid: i32,
    pub pos: [f64; 3],
    pub dim: u8,
    pub spectator: bool,
    /// Sorted ids of the vehicles it rides.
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
    icon_number: u32,
    place: u32,
    // Track, update and untrack packets every receiver of this tick shares.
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
            icon_number: 0,
            place: NOBODY,
            shared: Default::default(),
        }
    }

    // Encoded packet.
    #[cfg(test)]
    fn encoded(&self, op: i32, mode: Option<Mode>) -> Bytes {
        let mut b = Burst::new();
        self.encode_into(op, mode, &mut b);
        b.to_packets().remove(0)
    }

    // Adds the packet to a burst.
    fn encode_into(&self, op: i32, mode: Option<Mode>, out: &mut Burst) {
        let make = || Arc::new(packet(op, self.uuid, &self.icon, mode).to_bytes());
        // Block and chunk packets carry the current source position.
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

// The receiver seen from the source.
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
            // The icon of last tick is kept while it is the same.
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
        // Worlds whose players see the locator bar.
        let shown: Vec<u8> = {
            let rule = magnetite_command::rules::id::LOCATOR_BAR;
            let cmd = &self.world.cmd;
            let on = |d: &u8| cmd.rules_of(crate::dimension::name(*d)).bool(rule);
            self.worlds.defs.keys().copied().filter(on).collect()
        };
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
            .filter(|(rid, view)| {
                (**rid as u64).wrapping_add(tick).is_multiple_of(STEP) && !view.is_behind()
            })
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
                        .filter(|_| shown.contains(&e.dim))
                        .map_or(0.0, |p| p.survival.attrs.value("waypoint_receive_range")),
                    bar: view,
                })
            })
            .collect();
        c.lap(crate::tick_detail::Part::WayDue);
        let waypoints = &mut self.waypoints;
        self.lattice
            .pool()
            .install(|| waypoints.run(tick, !shown.is_empty(), &ids, sources, due));
        c.lap(crate::tick_detail::Part::WayRun);
    }
}

impl Waypoints {
    /// One tick of upkeep.
    pub(crate) fn run(
        &mut self,
        tick: u64,
        enabled: bool,
        ids: &[i32],
        mut sources: Vec<Source>,
        due: Vec<Recv<'_>>,
    ) {
        if ids.is_empty() {
            self.rows.clear();
            self.last.clear();
            self.changes.clear();
            self.views.clear();
            self.uuids.clear();
            self.free.clear();
            self.gone.clear();
            return;
        }
        self.epoch += 1;
        let epoch = self.epoch;
        self.note_views(ids);
        if tick.is_multiple_of(100) {
            self.prune();
        }
        self.note_sources(&mut sources);
        let mut at_place = vec![NOBODY; self.uuids.len()];
        for (i, s) in sources.iter().enumerate() {
            at_place[s.place as usize] = i as u32;
        }
        let mut jobs: Vec<(Recv<'_>, Option<RowState>)> = due
            .into_iter()
            .map(|r| {
                let st = self.rows.remove(&r.rid);
                (r, st)
            })
            .collect();
        // Sources that changed since each due receiver was last done.
        let oldest = self.changes.front().map_or(epoch, |c| c.0);
        let mut since: BTreeMap<u64, Since> = BTreeMap::new();
        for (_, st) in &jobs {
            if let Some(st) = st
                && st.epoch + 1 >= oldest
                && !since.contains_key(&st.epoch)
            {
                let mut list: Vec<u32> = self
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
            at_place: &at_place,
            uuids: &self.uuids,
            enabled,
        };
        pool::each_mut(&mut jobs, 4, |(r, st)| {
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
                watch: Places::default(),
                unstable: Vec::new(),
            });
            state.key = key;
            state.conns.fit(ctx.uuids.len());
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

    // Notes the players that left.
    fn note_views(&mut self, ids: &[i32]) {
        if ids.len() == self.views.len() && ids.iter().all(|id| self.views.contains(id)) {
            return;
        }
        self.views = ids.iter().copied().collect();
    }

    // Drops rows of players that left and frees the places no row needs.
    fn prune(&mut self) {
        let views = &self.views;
        self.rows.retain(|r, _| views.contains(r));
        let (rows, free) = (&self.rows, &mut self.free);
        self.gone.retain(|_, place| {
            let has = |st: &RowState| {
                let conn = st.conns.conns.get(*place as usize);
                conn.is_some_and(Option::is_some)
            };
            let held = rows.values().any(has);
            if !held {
                free.push(*place);
            }
            held
        });
    }

    // Compares the sources with last tick and notes the places of those that changed.
    fn note_sources(&mut self, sources: &mut [Source]) {
        let epoch = self.epoch;
        let mut changed = Vec::new();
        let mut moved = Vec::new();
        for s in sources.iter_mut() {
            match self.last.get_mut(&s.id) {
                Some(l) if l.same_block(s) => {
                    // Only pairs that watch the exact position notice a move inside the block.
                    if l.pos != s.pos {
                        moved.push(l.place);
                        l.pos = s.pos;
                    }
                    l.epoch = epoch;
                    (s.place, s.icon_number) = (l.place, l.icon_number);
                }
                old => {
                    let same = old.as_ref().filter(|l| Arc::ptr_eq(&l.icon, &s.icon));
                    let number = same.map(|l| l.icon_number);
                    s.place = match old {
                        Some(l) => l.place,
                        // A source that comes back gets its old place.
                        None => self
                            .gone
                            .remove(&s.id)
                            .or_else(|| self.free.pop())
                            .unwrap_or_else(|| {
                                self.uuids.push(s.uuid);
                                self.uuids.len() as u32 - 1
                            }),
                    };
                    self.uuids[s.place as usize] = s.uuid;
                    s.icon_number = number.unwrap_or_else(|| self.icons.number(&s.icon));
                    changed.push(s.place);
                    self.last.insert(
                        s.id,
                        Snap {
                            uuid: s.uuid,
                            pos: s.pos,
                            dim: s.dim,
                            spectator: s.spectator,
                            range: s.range,
                            icon: s.icon.clone(),
                            icon_number: s.icon_number,
                            place: s.place,
                            epoch,
                        },
                    );
                }
            }
        }
        if self.last.len() != sources.len() {
            let gone = &mut self.gone;
            self.last.retain(|&id, l| {
                let keep = l.epoch == epoch;
                if !keep {
                    changed.push(l.place);
                    gone.insert(id, l.place);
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

// Sources changed since a run.
type Since = (Vec<u32>, Places, Places);

// What every due receiver of a run reads.
struct Ctx<'a> {
    sources: &'a [Source],
    // Index of the source at each place.
    at_place: &'a [u32],
    uuids: &'a [Uuid],
    enabled: bool,
}

impl Ctx<'_> {
    // The source at a place when the receiver can see it.
    fn seen_at(&self, r: &Recv<'_>, place: u32) -> Option<&Source> {
        let i = *self.at_place.get(place as usize)?;
        self.sources.get(i as usize).filter(|s| self.seen(r, s))
    }

    fn seen(&self, r: &Recv<'_>, s: &Source) -> bool {
        s.id != r.rid && s.dim == r.dim && self.enabled && r.receive > 0.0
    }

    // Redoes every pair of a receiver.
    fn full(&self, r: &Recv<'_>, st: &mut RowState, out: &mut Burst) {
        st.watch.0.fill(0);
        st.unstable.clear();
        let mut kept = 0;
        for s in self.sources {
            if self.seen(r, s) {
                let bits = redo(r, &mut st.conns, s, out);
                kept += usize::from(bits & KEPT != 0);
                if bits & WATCH != 0 {
                    st.watch.insert(s.place);
                }
                if bits & UNSTABLE != 0 {
                    st.unstable.push(s.place);
                }
            }
        }
        st.anchor = r.pos;
        // Every connection left belongs to a source seen above.
        if kept == st.conns.live {
            return;
        }
        for place in 0..self.uuids.len() as u32 {
            if self.seen_at(r, place).is_none() {
                self.cut(&mut st.conns, place, out);
            }
        }
    }

    // Ends the connection to a place.
    fn cut(&self, row: &mut Row, place: u32, out: &mut Burst) {
        if row.conns[place as usize].take().is_some() {
            row.live -= 1;
            out.push(&untrack(self.uuids[place as usize]));
        }
    }

    // Redoes the pairs whose source changed.
    fn partial(
        &self,
        r: &Recv<'_>,
        st: &mut RowState,
        since: (&[u32], &Places, &Places),
        out: &mut Burst,
    ) {
        let (changed, set, moved) = since;
        let mut extra = std::mem::take(&mut st.unstable);
        // Pairs that depend on exact positions follow every move.
        if r.pos != st.pos {
            extra.extend(st.watch.iter());
        } else {
            extra.extend(st.watch.iter().filter(|&p| moved.contains(p)));
        }
        extra.retain(|&p| !set.contains(p));
        extra.sort_unstable();
        extra.dedup();
        for &place in changed.iter().chain(&extra) {
            let bits = match self.seen_at(r, place) {
                Some(s) => redo(r, &mut st.conns, s, out),
                None => {
                    self.cut(&mut st.conns, place, out);
                    0
                }
            };
            if bits & WATCH != 0 {
                st.watch.insert(place);
            } else {
                st.watch.remove(place);
            }
            if bits & UNSTABLE != 0 {
                st.unstable.push(place);
            }
        }
    }
}

// Updates the connection of a receiver to a source it sees and sends the change.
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
        Mode::Azimuth(_) => ignore || !far || visible(cur_chunk),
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
    let place = &mut row.conns[s.place as usize];
    let after = match place {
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
                if next.is_some() || conn.icon != s.icon_number {
                    let m = next.unwrap_or(conn.mode);
                    conn.mode = m;
                    conn.icon = s.icon_number;
                    s.encode_into(2, Some(m), out);
                    Some((m, true))
                } else {
                    Some((conn.mode, false))
                }
            } else if let Some(m) = make() {
                *conn = Conn {
                    mode: m,
                    icon: s.icon_number,
                };
                s.encode_into(0, Some(m), out);
                Some((m, true))
            } else {
                s.untrack_into(out);
                *place = None;
                row.live -= 1;
                None
            }
        }
        None => make().map(|m| {
            *place = Some(Conn {
                mode: m,
                icon: s.icon_number,
            });
            row.live += 1;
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
