// Every loaded world side by side.

use crate::game::{Game, GameEntity, run_tiles, teleport};
use crate::life_events::Respawning;
use crate::native_plugins::Stage;
use crate::plugin_gen::Helper;
use crate::portal_hooks::{self, Exit};
use crate::survival::Spot;
use crate::view::Outgoing;
use magnetite_anvil::ChunkStorage;
use magnetite_api::tick::Phase;
use magnetite_block::Level;
use magnetite_chunkgen::ChunkGen;
use magnetite_data::blocks;
use magnetite_entity::entity_hooks;
use magnetite_entity::{Edges, Vec3, mth};
use magnetite_lattice::ChunkMap;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    EntityEvent, GameEvent, Respawn, SetChunkCacheRadius, SetHeldSlot, SetPlayerInventory,
    SetSimulationDistance, SpawnInfo,
};
use magnetite_protocol::types::{BlockPos, GlobalPos};
use magnetite_world::{Chunk, ChunkPos, FlatGenerator};
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};

pub(crate) use magnetite_data::dims::{END, NETHER, OVERWORLD};

/// Namespaced key of a dimension id.
pub(crate) fn name(dim: u8) -> &'static str {
    magnetite_data::dims::key_of(dim)
}

/// The vanilla world a world counts as by its type.
pub(crate) fn main_of(dim: u8) -> u8 {
    match magnetite_data::dims::type_of(dim).key {
        "minecraft:overworld" => OVERWORLD,
        "minecraft:the_nether" => NETHER,
        "minecraft:the_end" => END,
        _ => dim,
    }
}

/// Dimension id of a namespaced key.
pub(crate) fn from_name(name: &str) -> Option<u8> {
    magnetite_data::dims::id_of(name)
}

/// True when a world has rain and thunder.
pub(crate) fn has_weather(dim: u8) -> bool {
    let t = magnetite_data::dims::type_of(dim);
    dim != END && t.has_skylight && !t.has_ceiling
}

/// Id of a dimension in the dimension type registry clients get.
pub(crate) fn network_type(dim: u8) -> i32 {
    magnetite_data::dims::type_of(dim).network_id as i32
}

/// Vanilla end spawn block.
const END_SPAWN: [i32; 3] = [100, 50, 0];

/// Per world state that is not one of the plain Game fields.
#[derive(Default)]
pub(crate) struct Extra {
    /// Nether portal blocks by chunk.
    pub portals: HashMap<ChunkPos, Vec<[i32; 3]>>,
    /// Chunks that stay loaded.
    pub forced: BTreeSet<[i32; 2]>,
    /// Ender pearl tickets by chunk with the tick they run out.
    pub pearl_tickets: HashMap<ChunkPos, u64>,
    /// Plugin chunk tickets by chunk with the plugins holding them.
    pub plugin_tickets: BTreeMap<ChunkPos, BTreeSet<String>>,
    /// Chunks players left.
    pub left: crate::unloading::Left,
    /// Points of interest of the loaded chunks.
    pub pois: crate::poi::PoiIndex,
    /// Shulker boxes that are not closed.
    pub lids: crate::box_lids::Lids,
    /// The dragon fight of an end world once it ticked.
    pub fight: Option<Box<crate::end_fight::Fight>>,
    /// Sleeping players at the last tick.
    pub sleepers: crate::survival::SleepStatus,
    /// Timers of the special spawners and the known hives.
    pub spawners: crate::spawners::Spawners,
    /// Blocks that got another shape since mobs last walked.
    pub reshaped: Vec<[i32; 3]>,
    /// The tiles that ran last.
    pub ticked: crate::plugin_tiles::Ticked,
}

/// A world that is not the active one.
pub(crate) struct WorldSlot {
    pub dim: u8,
    chunks: ChunkMap,
    generator: FlatGenerator,
    chunkgen: Option<ChunkGen>,
    load_requests: Mutex<HashSet<ChunkPos>>,
    outbox: Vec<Outgoing>,
    mob_spawn: crate::spawning::SpawnState,
    spawn: [f64; 3],
    disk: Arc<ChunkStorage>,
    entity_chunks: HashSet<ChunkPos>,
    queue: VecDeque<ChunkPos>,
    extra: Extra,
}

/// Which portal block an entity stands in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PortalKind {
    Nether,
    End,
    Gateway,
}

impl PortalKind {
    // Number of the kind in plugin events.
    fn code(self) -> i32 {
        self as i32
    }
}

/// Portal progress of one entity.
pub(crate) struct Proc {
    kind: PortalKind,
    time: i32,
    entry: [i32; 3],
    inside: bool,
    cooldown: i32,
}

/// What a player remembers across dimensions.
#[derive(Default, Clone)]
pub(crate) struct PlayerTravel {
    /// The credits were shown once.
    pub seen_credits: bool,
    /// The credits are on screen and the client will ask to respawn.
    pub won_game: bool,
    /// The next change of the world ends the credits.
    pub credits_end: bool,
}

/// Where an entity goes.
pub(crate) struct Arrival {
    pub dim: u8,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Added to the yaw.
    pub keep: u8,
}

/// Requests from stage code.
pub(crate) enum Request {
    /// The credits are over.
    CreditsDone(i32),
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// Queues a request from code that runs inside the parallel stages.
pub(crate) fn request(r: Request) {
    REQUESTS.lock().push(r);
}

/// Everything about the dimensions of a game.
pub(crate) struct Dims {
    pub active: u8,
    others: Vec<WorldSlot>,
    pub cur: Extra,
    procs: HashMap<i32, Proc>,
    /// World list generation plugins last got.
    pub published: u64,
}

impl Dims {
    /// The per world state of a loaded world.
    pub fn extra_mut(&mut self, dim: u8) -> Option<&mut Extra> {
        if dim == self.active {
            return Some(&mut self.cur);
        }
        self.others
            .iter_mut()
            .find(|s| s.dim == dim)
            .map(|s| &mut s.extra)
    }

    /// The per world state of a loaded world.
    pub fn extra(&self, dim: u8) -> Option<&Extra> {
        if dim == self.active {
            return Some(&self.cur);
        }
        self.others.iter().find(|s| s.dim == dim).map(|s| &s.extra)
    }

    /// The terrain generators of the waiting worlds.
    pub fn waiting_generators(&self) -> impl Iterator<Item = &ChunkGen> {
        self.others.iter().filter_map(|s| s.chunkgen.as_ref())
    }

    /// The natural spawning state of a waiting world.
    pub fn waiting_spawn(&self, dim: u8) -> Option<&crate::spawning::SpawnState> {
        self.others
            .iter()
            .find(|s| s.dim == dim)
            .map(|s| &s.mob_spawn)
    }

    pub fn new() -> Self {
        Self {
            active: OVERWORLD,
            others: Vec::new(),
            cur: Extra::default(),
            procs: HashMap::new(),
            published: u64::MAX,
        }
    }
}

struct BlockIds {
    nether_portal: u32,
    end_portal: u32,
    end_gateway: u32,
}

fn ids() -> &'static BlockIds {
    static IDS: OnceLock<BlockIds> = OnceLock::new();
    IDS.get_or_init(|| BlockIds {
        nether_portal: magnetite_block::state::block_id_of("minecraft:nether_portal"),
        end_portal: magnetite_block::state::block_id_of("minecraft:end_portal"),
        end_gateway: magnetite_block::state::block_id_of("minecraft:end_gateway"),
    })
}

// Finds the portal blocks an entity touches.
fn touched_portals(
    e: &GameEntity,
    tick: u64,
    bs: impl Fn([i32; 3]) -> u32,
) -> Vec<(PortalKind, [i32; 3])> {
    crate::blocks::touched(e, tick, bs, |st| portal_kind(st).is_some())
        .into_iter()
        .filter_map(|(at, st)| Some((portal_kind(st)?, at)))
        .collect()
}

/// The kind of portal a block is.
pub(crate) fn portal_kind(st: u32) -> Option<PortalKind> {
    let id = magnetite_block::state::block_id(st);
    if id == ids().nether_portal {
        Some(PortalKind::Nether)
    } else if id == ids().end_gateway {
        Some(PortalKind::Gateway)
    } else {
        (id == ids().end_portal).then_some(PortalKind::End)
    }
}

// False for entities no portal takes.
fn uses_portals(e: &GameEntity) -> bool {
    match e.kind.name {
        "minecraft:wither" => e.plugin_state().is_some_and(|p| p.portals),
        "minecraft:ender_dragon" | "minecraft:fishing_bobber" => false,
        "minecraft:creaking" => e.creaking_home().is_none(),
        _ => e.player().is_none_or(|p| p.survival.sleeping.is_none()),
    }
}

pub(crate) fn is_nether_portal(state: u32) -> bool {
    magnetite_block::state::block_id(state) == ids().nether_portal
}

fn axis_of(state: u32) -> usize {
    usize::from(magnetite_block::state::prop(state, "axis") == Some("z")) * 2
}

// Floor division of a block coordinate into chunks.
pub(crate) fn chunk_of(p: [i32; 3]) -> ChunkPos {
    ChunkPos::new(p[0] >> 4, p[2] >> 4)
}

/// True when a block y is inside the build height of a dimension.
pub(crate) fn in_build_height(dim: impl Into<DimRef>, y: i32) -> bool {
    let (min, max) = y_range(dim.into().0);
    (min..=max).contains(&y)
}

/// A dimension by index or by name.
pub(crate) struct DimRef(u8);

impl From<u8> for DimRef {
    fn from(d: u8) -> Self {
        Self(d)
    }
}

impl From<&str> for DimRef {
    fn from(n: &str) -> Self {
        Self(from_name(n).unwrap_or(OVERWORLD))
    }
}

/// Dimension of the min and max build y.
fn y_range(dim: u8) -> (i32, i32) {
    magnetite_data::dims::y_range(dim)
}

fn logical_height(dim: u8) -> i32 {
    magnetite_data::dims::type_of(dim).logical_height
}

/// Spiral of column offsets around the origin.
fn spiral(radius: i32) -> Vec<[i32; 2]> {
    let dirs = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    let legs = 4 * radius;
    let (mut leg, mut leg_size, mut leg_index) = (-1i32, 0i32, 0i32);
    // The cursor starts one south of the center.
    let mut last = [0, 1];
    let mut out = Vec::new();
    loop {
        let d = dirs[((leg + 4) % 4) as usize];
        let cur = [last[0] + d[0], last[1] + d[1]];
        last = cur;
        if leg_index >= leg_size {
            if leg >= legs {
                break;
            }
            leg += 1;
            leg_index = 0;
            leg_size = leg / 2 + 1;
        }
        leg_index += 1;
        out.push(cur);
    }
    out
}

/// Largest rectangle of matching blocks around a block.
fn largest_rectangle(
    center: [i32; 3],
    axis: usize,
    limit: i32,
    test: &dyn Fn([i32; 3]) -> bool,
) -> ([i32; 3], i32, i32) {
    let step = |p: [i32; 3], a: usize, n: i32| {
        let mut q = p;
        q[a] += n;
        q
    };
    let limit_of = |from: [i32; 3], a: usize, sign: i32, max: i32| {
        let mut n = 0;
        while n < max && test(step(from, a, sign * (n + 1))) {
            n += 1;
        }
        n
    };
    let neg1 = limit_of(center, axis, -1, limit);
    let pos1 = limit_of(center, axis, 1, limit);
    let center1 = neg1 as usize;
    let mut bounds = vec![(0i32, 0i32); (neg1 + 1 + pos1) as usize];
    bounds[center1] = (
        limit_of(center, 1, -1, limit),
        limit_of(center, 1, 1, limit),
    );
    let center2 = bounds[center1].0;
    for i in 1..=neg1 {
        let last = bounds[center1 - (i as usize - 1)];
        let at = step(center, axis, -i);
        bounds[center1 - i as usize] = (limit_of(at, 1, -1, last.0), limit_of(at, 1, 1, last.1));
    }
    for i in 1..=pos1 {
        let last = bounds[center1 + i as usize - 1];
        let at = step(center, axis, i);
        bounds[center1 + i as usize] = (limit_of(at, 1, -1, last.0), limit_of(at, 1, 1, last.1));
    }
    let (mut min1, mut min2, mut size1, mut size2) = (0, 0, 0, 0);
    let mut columns = vec![0i32; bounds.len()];
    for i2 in (0..=center2).rev() {
        for (i1, b) in bounds.iter().enumerate() {
            let min = center2 - b.0;
            let max = center2 + b.1;
            columns[i1] = if i2 >= min && i2 <= max {
                max + 1 - i2
            } else {
                0
            };
        }
        let ((start, end), height) = max_rectangle(&columns);
        let new1 = 1 + end - start;
        if new1 * height > size1 * size2 {
            min1 = start;
            min2 = i2;
            size1 = new1;
            size2 = height;
        }
    }
    let mut corner = step(center, axis, min1 - center1 as i32);
    corner[1] += min2 - center2;
    (corner, size1, size2)
}

// Largest rectangle under a histogram.
fn max_rectangle(columns: &[i32]) -> ((i32, i32), i32) {
    let (mut max_start, mut max_end, mut max_height) = (0i32, 0i32, 0i32);
    let mut stack: Vec<usize> = vec![0];
    for column in 1..=columns.len() {
        let height = if column == columns.len() {
            0
        } else {
            columns[column]
        };
        while let Some(&top) = stack.last() {
            let stack_height = columns[top];
            if height >= stack_height {
                stack.push(column);
                break;
            }
            stack.pop();
            let start = stack.last().map_or(0, |&t| t as i32 + 1);
            if stack_height * (column as i32 - start) > max_height * (max_end - max_start) {
                max_end = column as i32;
                max_start = start;
                max_height = stack_height;
            }
        }
        if stack.is_empty() {
            stack.push(column);
        }
    }
    ((max_start, max_end - 1), max_height)
}

fn scan_portals(chunk: &Chunk) -> Vec<[i32; 3]> {
    let id = ids().nether_portal;
    let mut out = Vec::new();
    for (si, s) in chunk.sections.iter().enumerate() {
        if s.is_empty() {
            continue;
        }
        let y0 = chunk.section_y(si);
        s.blocks.for_each_where(
            |v| magnetite_block::state::block_id(v) == id,
            |i, _| {
                out.push([
                    chunk.pos.x * 16 + (i & 15) as i32,
                    y0 + (i >> 8) as i32,
                    chunk.pos.z * 16 + ((i >> 4) & 15) as i32,
                ]);
            },
        );
    }
    out
}

impl Game {
    /// Name of the active dimension.
    pub(crate) fn dim_name(&self) -> &'static str {
        name(self.dims.active)
    }

    /// Keys of every world of the server.
    pub(crate) fn world_keys(&self) -> Vec<String> {
        self.worlds.keys()
    }

    /// Dimensions with a loaded world.
    pub(crate) fn loaded_dims(&self) -> Vec<u8> {
        let mut v: Vec<u8> = std::iter::once(self.dims.active)
            .chain(self.dims.others.iter().map(|s| s.dim))
            .collect();
        v.sort_unstable();
        v
    }

    // Entity read for phases where no stage runs.
    pub(crate) fn ent(&self, id: i32) -> Option<&GameEntity> {
        // Safe because dimension code runs in the commit and main phases.
        unsafe { self.entities.get_shared(id) }
    }

    /// Dimension an entity is in.
    pub(crate) fn dim_of(&self, id: i32) -> u8 {
        self.ent(id).map_or(OVERWORLD, |e| e.dim)
    }

    /// Players of the active world.
    pub(crate) fn world_views(&self) -> impl Iterator<Item = (&i32, &crate::view::View)> {
        let d = self.dims.active;
        self.views.iter().filter(move |(_, v)| v.dim == d)
    }

    fn swap_with(&mut self, s: &mut WorldSlot) {
        use std::mem::swap;
        swap(&mut self.chunks, &mut s.chunks);
        swap(&mut self.generator, &mut s.generator);
        swap(&mut self.chunkgen, &mut s.chunkgen);
        swap(&mut self.load_requests, &mut s.load_requests);
        swap(&mut self.outbox, &mut s.outbox);
        swap(&mut self.mob_spawn, &mut s.mob_spawn);
        swap(&mut self.spawn, &mut s.spawn);
        swap(&mut self.dims.cur, &mut s.extra);
        self.store
            .swap_world(&mut s.disk, &mut s.entity_chunks, &mut s.queue);
    }

    fn make_slot(&mut self, dim: u8) -> Option<WorldSlot> {
        let def = self.worlds.get(dim).filter(|_| dim != OVERWORLD)?.clone();
        let threads = (crate::worldgen::threads(&self.config) / 2).max(1);
        let (chunkgen, generator): (Option<ChunkGen>, FlatGenerator) =
            match crate::worldgen::build(&def, threads) {
                Ok(g) => g,
                Err(e) => {
                    tracing::error!("cannot start {} generation: {e}", name(dim));
                    return None;
                }
            };
        let disk = self.store.open_dimension(&crate::worlds::folder(dim));
        if let Some(cg) = &chunkgen {
            cg.set_storage(disk.clone(), self.store.time.clone());
            let atlas = crate::atlas::Atlas {
                generator: cg.generator().clone(),
                saved: disk.clone(),
            };
            self.maps.lock().atlas.insert(dim, atlas);
        }
        let extra = Extra {
            portals: self.read_portal_index(dim),
            forced: self.store.read_chunk_tickets(dim),
            ..Extra::default()
        };
        tracing::info!("loaded {}", name(dim));
        Some(WorldSlot {
            dim,
            chunks: ChunkMap::default(),
            generator,
            chunkgen,
            load_requests: Mutex::new(HashSet::new()),
            outbox: Vec::new(),
            mob_spawn: Default::default(),
            // Far away.
            spawn: [1.0e9, 64.0, 1.0e9],
            disk,
            entity_chunks: HashSet::new(),
            queue: VecDeque::new(),
            extra,
        })
    }

    /// Makes a dimension the active world. False when it cannot load.
    pub(crate) fn enter(&mut self, dim: u8) -> bool {
        if self.dims.active == dim {
            return true;
        }
        let at = match self.dims.others.iter().position(|s| s.dim == dim) {
            Some(i) => i,
            None => {
                let Some(slot) = self.make_slot(dim) else {
                    return false;
                };
                self.dims.others.push(slot);
                self.dims.others.len() - 1
            }
        };
        self.settle_monsters();
        self.settle_clocks();
        let mut slot = self.dims.others.swap_remove(at);
        self.swap_with(&mut slot);
        slot.dim = self.dims.active;
        self.dims.active = dim;
        crate::world_access::set_active(dim);
        self.switch_rules(dim);
        self.world.cmd.border.absolute_max = self.config.max_world_size;
        self.native.set_dim(dim);
        self.dims.others.push(slot);
        true
    }

    /// Loaded chunks and spawn state of a loaded world.
    pub(crate) fn peek_world(&self, dim: u8) -> Option<(&ChunkMap, &crate::spawning::SpawnState)> {
        if dim == self.dims.active {
            return Some((&self.chunks, &self.mob_spawn));
        }
        let slot = self.dims.others.iter().find(|s| s.dim == dim)?;
        Some((&slot.chunks, &slot.mob_spawn))
    }

    /// Loaded chunks and chunk generator of a loaded world.
    pub(crate) fn peek_world_gen(&self, dim: u8) -> Option<(&ChunkMap, Option<&ChunkGen>)> {
        if dim == self.dims.active {
            return Some((&self.chunks, self.chunkgen.as_ref()));
        }
        let slot = self.dims.others.iter().find(|s| s.dim == dim)?;
        Some((&slot.chunks, slot.chunkgen.as_ref()))
    }

    /// Runs code in another world and comes back.
    pub(crate) fn with_dim<R>(&mut self, dim: u8, f: impl FnOnce(&mut Game) -> R) -> Option<R> {
        let before = self.dims.active;
        if !self.enter(dim) {
            return None;
        }
        let r = f(self);
        self.enter(before);
        Some(r)
    }

    fn portal_file(&self, dim: u8) -> std::path::PathBuf {
        self.store.root.join(format!(
            "data/magnetite_portals_{}.dat",
            crate::worlds::file_part(dim)
        ))
    }

    fn read_portal_index(&self, dim: u8) -> HashMap<ChunkPos, Vec<[i32; 3]>> {
        let mut out: HashMap<ChunkPos, Vec<[i32; 3]>> = HashMap::new();
        let Some(tag) = self.store.files.read(&self.portal_file(dim)) else {
            return out;
        };
        if let Some(Tag::List(list)) = tag.get("portals") {
            for t in list {
                if let Tag::IntArray(a) = t
                    && a.len() == 3
                {
                    let p = [a[0], a[1], a[2]];
                    out.entry(chunk_of(p)).or_default().push(p);
                }
            }
        }
        out
    }

    /// Queues the portal index of the active world for saving.
    pub(crate) fn save_portal_index(&self) {
        let list: Vec<Tag> = self
            .dims
            .cur
            .portals
            .values()
            .flatten()
            .map(|p| Tag::IntArray(p.to_vec()))
            .collect();
        let mut tag = Compound::new();
        tag.insert("portals".into(), Tag::List(list));
        self.store
            .files
            .write(self.portal_file(self.dims.active), tag, false);
    }

    /// Rescans new chunks for nether portal blocks and points of interest.
    pub(crate) fn index_chunks(&mut self, added: &[ChunkPos]) {
        let dir = self
            .store
            .root
            .join(crate::worlds::folder(self.dims.active));
        let compression = magnetite_anvil::Compression::from_name(&self.config.region_compression)
            .unwrap_or(magnetite_anvil::Compression::Zlib);
        self.dims.cur.pois.open(&dir, compression);
        for pos in added {
            let found = match self.chunks.get(pos) {
                Some(c) => {
                    // Safe because this runs on the tick thread outside the stages.
                    let chunk = unsafe { c.get() };
                    self.dims.cur.pois.scan(chunk);
                    scan_portals(chunk)
                }
                None => continue,
            };
            if found.is_empty() {
                self.dims.cur.portals.remove(pos);
            } else {
                self.dims.cur.portals.insert(*pos, found);
            }
        }
    }

    /// Keeps the portal and point of interest indexes current after block writes.
    pub(crate) fn note_portal_writes(&mut self, changes: &[magnetite_light::BlockChange]) {
        for c in changes {
            let now = self.bs(c.pos);
            self.dims.cur.pois.changed(c.pos, c.old, now);
            if blocks::collision_boxes(c.old) != blocks::collision_boxes(now) {
                self.dims.cur.reshaped.push(c.pos);
            }
            let was = is_nether_portal(c.old);
            let is = is_nether_portal(now);
            if was == is {
                continue;
            }
            let list = self.dims.cur.portals.entry(chunk_of(c.pos)).or_default();
            if is {
                if !list.contains(&c.pos) {
                    list.push(c.pos);
                }
            } else {
                list.retain(|p| *p != c.pos);
            }
        }
    }

    /// Lets mobs of the active world plan paths again that run by changed blocks.
    pub(crate) fn plan_paths_again(&mut self) {
        let changed = std::mem::take(&mut self.dims.cur.reshaped);
        if changed.is_empty() {
            return;
        }
        let mut sections: BTreeMap<[i32; 3], Vec<[i32; 3]>> = BTreeMap::new();
        for p in changed {
            sections.entry(p.map(|v| v >> 4)).or_default().push(p);
        }
        let dim = self.dims.active;
        for id in self.entities.ids() {
            if let Some(e) = self.entities.get_mut(id).filter(|e| e.dim == dim) {
                e.blocks_changed(&sections);
            }
        }
    }

    /// Block state at a position.
    pub(crate) fn bs(&self, p: [i32; 3]) -> u32 {
        match self.chunks.get(&chunk_of(p)) {
            // Safe because this runs on the tick thread outside the stages.
            Some(c) => unsafe { c.get() }.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize),
            None => 0,
        }
    }

    // Loads the chunks that cover a square of blocks and waits for them.
    fn load_square(&mut self, center: [i32; 2], radius: i32) {
        let (x0, x1) = ((center[0] - radius) >> 4, (center[0] + radius) >> 4);
        let (z0, z1) = ((center[1] - radius) >> 4, (center[1] + radius) >> 4);
        let all: Vec<ChunkPos> = (x0..=x1)
            .flat_map(|x| (z0..=z1).map(move |z| ChunkPos::new(x, z)))
            .filter(|p| !self.chunks.contains_key(p))
            .collect();
        if let Some(cg) = self.chunkgen.clone()
            && !all.is_empty()
        {
            self.sync_old_chunks();
            self.sync_edge_chunks(&all);
            cg.request_all(all.iter().copied());
        }
        for p in all {
            self.ensure_chunk(p);
        }
    }

    /// Closest portal block to a position inside a square.
    fn find_portal(&mut self, near: [i32; 3], radius: i32) -> Option<[i32; 3]> {
        let edges = self.world_info().edges();
        loop {
            let (x0, x1) = ((near[0] - radius) >> 4, (near[0] + radius) >> 4);
            let (z0, z1) = ((near[2] - radius) >> 4, (near[2] + radius) >> 4);
            let mut best: Option<([i32; 3], i64)> = None;
            for cx in x0..=x1 {
                for cz in z0..=z1 {
                    let Some(list) = self.dims.cur.portals.get(&ChunkPos::new(cx, cz)) else {
                        continue;
                    };
                    for &p in list {
                        if (p[0] - near[0]).abs() > radius
                            || (p[2] - near[2]).abs() > radius
                            || edges.is_some_and(|b| !b.holds_block(p[0], p[2]))
                        {
                            continue;
                        }
                        let d: i64 = (0..3).map(|i| ((p[i] - near[i]) as i64).pow(2)).sum();
                        let better = match best {
                            None => true,
                            Some((b, bd)) => d < bd || (d == bd && p[1] < b[1]),
                        };
                        if better {
                            best = Some((p, d));
                        }
                    }
                }
            }
            let (p, _) = best?;
            self.ensure_chunk(chunk_of(p));
            if is_nether_portal(self.bs(p)) {
                return Some(p);
            }
            // The index was stale.
            if let Some(l) = self.dims.cur.portals.get_mut(&chunk_of(p)) {
                l.retain(|q| *q != p);
            }
        }
    }

    // One above the highest block that stops motion or holds fluid.
    pub(crate) fn motion_blocking_y(&self, x: i32, z: i32) -> i32 {
        use magnetite_data::blocks::{Fluid, fluid, is_solid};
        let (min, max) = y_range(self.dims.active);
        let mut y = max;
        while y >= min {
            let s = self.bs([x, y, z]);
            if is_solid(s) || fluid(s) != Fluid::None {
                return y + 1;
            }
            y -= 1;
        }
        min
    }

    fn can_replace(&self, p: [i32; 3]) -> bool {
        use magnetite_data::blocks::{Fluid, fluid};
        let s = self.bs(p);
        magnetite_block::state::is_replaceable(s) && fluid(s) == Fluid::None
    }

    fn can_host_frame(&self, origin: [i32; 3], dir: [i32; 2], cw: [i32; 2], offset: i32) -> bool {
        for width in -1..3 {
            for height in -1..4 {
                let p = [
                    origin[0] + dir[0] * width + cw[0] * offset,
                    origin[1] + height,
                    origin[2] + dir[1] * width + cw[1] * offset,
                ];
                if height < 0 && !magnetite_data::blocks::is_solid(self.bs(p)) {
                    return false;
                }
                if height >= 0 && !self.can_replace(p) {
                    return false;
                }
            }
        }
        true
    }

    /// Builds a portal.
    fn create_portal(
        &mut self,
        id: i32,
        origin: [i32; 3],
        axis: usize,
        room: i32,
    ) -> Option<[i32; 3]> {
        use magnetite_block::{flags, set_block};
        let mut solid: Vec<([i32; 3], u32)> = Vec::new();
        let dir = if axis == 0 { [1, 0] } else { [0, 1] };
        // Clockwise seen from above.
        let cw = if axis == 0 { [0, 1] } else { [-1, 0] };
        let (min_y, max_y) = y_range(self.dims.active);
        let max_placeable = max_y.min(min_y + logical_height(self.dims.active) - 1);
        self.load_square([origin[0], origin[2]], room + 1);
        let edges = self.world_info().edges();
        let mut full: Option<([i32; 3], f64)> = None;
        let mut partial: Option<([i32; 3], f64)> = None;
        let dist =
            |p: [i32; 3]| -> f64 { (0..3).map(|i| ((p[i] - origin[i]) as f64).powi(2)).sum() };
        for off in spiral(room) {
            let (x, z) = (origin[0] + off[0], origin[2] + off[1]);
            let inside = |b: Edges| b.holds_block(x, z) && b.holds_block(x + dir[0], z + dir[1]);
            if !edges.is_none_or(inside) {
                continue;
            }
            let height = max_placeable.min(self.motion_blocking_y(x, z));
            let mut y = height;
            while y >= min_y {
                let mut p = [x, y, z];
                if self.can_replace(p) {
                    let first_empty = y;
                    while y > min_y && self.can_replace([x, y - 1, z]) {
                        y -= 1;
                    }
                    if y + 4 <= max_placeable {
                        let delta = first_empty - y;
                        if delta <= 0 || delta >= 3 {
                            p[1] = y;
                            if self.can_host_frame(p, dir, cw, 0) {
                                let d = dist(p);
                                if self.can_host_frame(p, dir, cw, -1)
                                    && self.can_host_frame(p, dir, cw, 1)
                                    && full.is_none_or(|(_, fd)| fd > d)
                                {
                                    full = Some((p, d));
                                }
                                if full.is_none() && partial.is_none_or(|(_, pd)| pd > d) {
                                    partial = Some((p, d));
                                }
                            }
                        }
                    }
                }
                y -= 1;
            }
        }
        let corner = match full.or(partial) {
            Some((p, _)) => p,
            None => {
                let min_start = (min_y + 1).max(70);
                let max_start = max_placeable - 9;
                if max_start < min_start {
                    return None;
                }
                let p = Vec3::new(
                    f64::from(origin[0] - dir[0]),
                    f64::from(origin[1].clamp(min_start, max_start)),
                    f64::from(origin[2] - dir[1]),
                );
                let p = edges.map_or(p, |b| b.clamp(p)).to_array().map(mth::floor);
                let obsidian = magnetite_block::state::default_of("minecraft:obsidian");
                for b in -1..2 {
                    for w in 0..2 {
                        for h in -1..3 {
                            let at = [
                                p[0] + w * dir[0] + b * cw[0],
                                p[1] + h,
                                p[2] + w * dir[1] + b * cw[1],
                            ];
                            solid.push((at, if h < 0 { obsidian } else { 0 }));
                        }
                    }
                }
                p
            }
        };
        let obsidian = magnetite_block::state::default_of("minecraft:obsidian");
        let portal = magnetite_block::state::with(
            magnetite_block::state::default_of("minecraft:nether_portal"),
            "axis",
            if axis == 0 { "x" } else { "z" },
        );
        let at = |w: i32, h: i32| {
            [
                corner[0] + w * dir[0],
                corner[1] + h,
                corner[2] + w * dir[1],
            ]
        };
        for w in -1..3 {
            for h in -1..4 {
                if w == -1 || w == 2 || h == -1 || h == 3 {
                    solid.push((at(w, h), obsidian));
                }
            }
        }
        let inner = (0..2).flat_map(|w| (0..3).map(move |h| (at(w, h), portal)));
        let inner: Vec<_> = inner.collect();
        let whole: Vec<_> = solid.iter().chain(&inner).copied().collect();
        self.with_level(|level| {
            if magnetite_block::plugin::portal("NETHER_PAIR", id, &whole) {
                return None;
            }
            for (p, s) in solid {
                set_block(level, p, s, flags::ALL);
            }
            for (p, s) in inner {
                set_block(level, p, s, flags::CLIENTS | flags::KNOWN_SHAPE);
            }
            Some(corner)
        })
    }

    /// Where an entity arrives through a nether portal.
    fn nether_arrival(&mut self, id: i32, entry: [i32; 3], exit: &Exit) -> Option<Arrival> {
        let e = self.ent(id)?;
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        let size = e.size();
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        let entry_state = self.bs(entry);
        let (entry_axis, source) = if magnetite_block::state::has(entry_state, "axis") {
            let a = axis_of(entry_state);
            let rect = largest_rectangle(entry, a, 21, &|p| self.bs(p) == entry_state);
            (a, Some(rect))
        } else {
            (0, None)
        };
        // Relative position of the entity inside the entry portal.
        let rel = match source {
            Some((corner, w, h)) => {
                let wd = w as f64 - width;
                let hd = h as f64 - height;
                let right = if wd > 0.0 {
                    let start = corner[entry_axis] as f64 + width / 2.0;
                    ((pos[entry_axis] - start) / wd).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let up = if hd > 0.0 {
                    ((pos[1] - corner[1] as f64) / hd).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fwd_axis = if entry_axis == 0 { 2 } else { 0 };
                [right, up, pos[fwd_axis] - (corner[fwd_axis] as f64 + 0.5)]
            }
            None => [0.5, 0.0, 0.0],
        };
        let approx = [exit.at[0], exit.at[1], exit.at[2]].map(|v| v.floor() as i32);
        let spectator = crate::survival::is_spectator(e);
        // Everything below happens in the exit world.
        if !self.enter(exit.dim) {
            return None;
        }
        let found = self.find_portal(approx, exit.search);
        let (corner, w, h) = if let Some(p) = found {
            let st = self.bs(p);
            let (c, w, h) = largest_rectangle(p, axis_of(st), 21, &|q| self.bs(q) == st);
            (c, w, h)
        } else if exit.create && !spectator {
            (self.create_portal(id, approx, entry_axis, exit.room)?, 2, 3)
        } else {
            return None;
        };
        let bottom_state = self.bs(corner);
        let axis_here = if magnetite_block::state::has(bottom_state, "axis") {
            axis_of(bottom_state)
        } else {
            0
        };
        let right = width / 2.0 + (w as f64 - width) * rel[0];
        let up = (h as f64 - height) * rel[1];
        let fwd = 0.5 + rel[2];
        let aligned = axis_here == 0;
        let x = corner[0] as f64 + if aligned { right } else { fwd };
        let z = corner[2] as f64 + if aligned { fwd } else { right };
        Some(Arrival {
            dim: exit.dim,
            pos: [x, corner[1] as f64 + up, z],
            yaw: if entry_axis == axis_here { 0.0 } else { 90.0 },
            pitch: 0.0,
            keep: 3,
        })
    }

    // Where a nether portal leads before a portal is looked for.
    fn nether_exit(&self, e: &GameEntity, to: u8) -> Exit {
        let from = self.dims.active;
        let scale = magnetite_data::dims::type_of(from).coordinate_scale
            / magnetite_data::dims::type_of(to).coordinate_scale;
        let inside = |v: f64, lo: f64, hi: f64| mth::clamp(v, lo, hi - 1.0e-5);
        let (mut x, mut z) = (e.pos.x * scale, e.pos.z * scale);
        if let Some(b) = self.world.cmd.border_of(name(to)) {
            x = inside(x, b.min_x(), b.max_x());
            z = inside(z, b.min_z(), b.max_z());
        }
        let nether = magnetite_data::dims::type_of(to).coordinate_scale > 1.0;
        Exit {
            dim: to,
            at: [x.floor(), e.pos.y.floor(), z.floor(), 0.0, 0.0],
            search: if nether { 16 } else { 128 },
            create: true,
            room: 16,
        }
    }

    // Where an end portal leads. Mobs that leave the end go to the world spawn.
    fn end_exit(&mut self, player: bool, to: u8) -> Exit {
        let at = if to == END {
            [
                f64::from(END_SPAWN[0]) + 0.5,
                f64::from(END_SPAWN[1]) - if player { 1.0 } else { 0.0 },
                f64::from(END_SPAWN[2]) + 0.5,
                90.0,
                0.0,
            ]
        } else {
            let here = self.dims.active;
            let p = self
                .with_dim(to, Game::mob_spot)
                .unwrap_or([0.5, 80.0, 0.5]);
            self.enter(here);
            let [yaw, pitch] = self.world.spawn_rot.map(f64::from);
            [p[0], p[1], p[2], yaw, pitch]
        };
        Exit {
            dim: to,
            at,
            search: 0,
            create: true,
            room: 0,
        }
    }

    // A player leaves the end for its respawn point.
    fn leave_end(&mut self, id: i32) -> Option<Arrival> {
        let (dim, spot, missing) = self.respawn_target(id);
        if missing && let Some(p) = self.ent(id).and_then(|e| e.player()) {
            p.link.send(&GameEvent {
                event: 0,
                param: 0.0,
            });
        }
        let saved = self
            .entities
            .get_mut(id)
            .and_then(crate::survival::state)
            .is_some_and(|s| s.spawn.is_some());
        let mut at = Respawning {
            dim,
            pos: spot.pos,
            yaw: spot.yaw,
            pitch: spot.pitch,
            bed: saved && !missing,
            anchor: false,
            reason: "END_PORTAL",
        };
        if let Some(moved) = crate::plugin_events::respawn(id, &at)
            && self.worlds.contains(moved.dim)
        {
            at = moved;
        }
        Some(self.facing(id, at.dim, at.pos, [at.yaw, at.pitch]))
    }

    // An arrival that looks in a fixed direction.
    fn facing(&self, id: i32, dim: u8, pos: [f64; 3], rot: [f32; 2]) -> Arrival {
        Arrival {
            dim,
            pos,
            yaw: self.ent(id).map_or(0.0, |e| rot[0] - e.yaw),
            pitch: rot[1],
            keep: 3,
        }
    }

    /// Dimension and place of a respawn and whether the saved point was lost.
    pub(crate) fn respawn_target(&mut self, id: i32) -> (u8, Spot, bool) {
        let spawn = self
            .entities
            .get_mut(id)
            .and_then(|e| crate::survival::state(e).and_then(|s| s.spawn.clone()));
        let here = self.dims.active;
        let own = spawn.as_ref().and_then(|s| {
            let spot = self.with_dim(s.dim, |g| g.own_spot(s)).flatten()?;
            Some((s.dim, spot, false))
        });
        let r = own.unwrap_or_else(|| {
            let (dim, spot) = self.common_spot();
            (dim, spot, spawn.is_some())
        });
        self.enter(here);
        r
    }

    /// Obsidian platform of the end spawn.
    pub(crate) fn make_end_platform(&mut self, id: i32) {
        use magnetite_block::{destroy_block, flags, set_block};
        let origin = [END_SPAWN[0], END_SPAWN[1] - 1, END_SPAWN[2]];
        for dx in -2..=2 {
            for dz in -2..=2 {
                self.ensure_chunk(chunk_of([origin[0] + dx, 0, origin[2] + dz]));
            }
        }
        let obsidian = magnetite_block::state::default_of("minecraft:obsidian");
        self.with_level(|level| {
            let mut blocks = Vec::new();
            for dz in -2..=2 {
                for dx in -2..=2 {
                    for dy in -1..3 {
                        let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                        blocks.push((p, if dy == -1 { obsidian } else { 0 }));
                    }
                }
            }
            blocks.retain(|(p, want)| level.block(*p) != *want);
            if magnetite_block::plugin::portal("END_PLATFORM", id, &blocks) {
                return;
            }
            for (p, want) in blocks {
                destroy_block(level, p, true, flags::LIMIT);
                set_block(level, p, want, flags::ALL);
            }
        });
    }

    // Seconds an entity must stand in a nether portal.
    fn portal_delay(&self, e: &GameEntity) -> i32 {
        let Some(p) = e.player() else {
            return 0;
        };
        let rules = &self.world.cmd.rules;
        let name = if p.game_mode == magnetite_command::GameMode::Survival
            || p.game_mode == magnetite_command::GameMode::Adventure
        {
            "players_nether_portal_default_delay"
        } else {
            "players_nether_portal_creative_delay"
        };
        match rules.by_name(name) {
            Some(magnetite_command::rules::Value::Int(v)) => v.max(0),
            _ => 80,
        }
    }

    /// Portal cooldown ticks left for an entity.
    pub(crate) fn portal_cooldown(&self, id: i32) -> i32 {
        self.dims.procs.get(&id).map_or(0, |p| p.cooldown)
    }

    /// Starts a portal cooldown for an entity.
    pub(crate) fn set_portal_cooldown(&mut self, id: i32, ticks: i32) {
        let p = self.dims.procs.entry(id).or_insert(Proc {
            kind: PortalKind::Nether,
            time: 0,
            entry: [0; 3],
            inside: false,
            cooldown: 0,
        });
        p.cooldown = ticks;
    }

    /// Runs portal contact.
    pub(crate) fn portal_tick(&mut self) {
        let dim = self.dims.active;
        let now = self.tick;
        let mut go: Vec<(i32, PortalKind, [i32; 3])> = Vec::new();
        let mut procs = std::mem::take(&mut self.dims.procs);
        let ids = self.entities.ids();
        // Portal contact only reads the world.
        let world = crate::scan::World::new(&self.entities, &self.chunks);
        let touches = crate::scan::each(self.lattice.pool(), &ids, |id| {
            let e = world.entity(id)?;
            if e.dim != dim || e.removed || crate::scan::rests(e, now) {
                return None;
            }
            let feels = e.is_alive() && e.feels_blocks() && !crate::survival::is_spectator(e);
            let touched = if feels {
                touched_portals(e, now, |p| world.state(p))
            } else {
                Vec::new()
            };
            Some((id, touched))
        });
        let rule = magnetite_command::rules::id::PLAYERS_NETHER_PORTAL_DEFAULT_DELAY;
        let quick = self.world.cmd.rules.int(rule) == 0;
        for (id, touched) in &touches {
            // A player falls anew behind a portal that takes it at once.
            if touched.iter().any(|t| t.0 != PortalKind::Nether || quick)
                && let Some(e) = self.entities.get_mut(*id)
                && e.is_player()
            {
                e.fall_distance = 0.0;
            }
        }
        for (id, touched) in touches {
            let Some(e) = self.ent(id) else {
                continue;
            };
            let player = e.is_player();
            let waiting = procs.get(&id).is_some_and(|p| p.cooldown > 0 || p.time > 0);
            if touched.is_empty() && !waiting {
                continue;
            }
            let mut touch = None;
            for (kind, at) in touched {
                let free = !portal_hooks::inside(e, at);
                if free
                    && e.vehicle.is_none()
                    && uses_portals(e)
                    && !portal_hooks::enter(e, kind.code(), at)
                {
                    touch = touch.or(Some((kind, at)));
                }
            }
            let delay = if player { 10 } else { 300 };
            let won = e.player().is_some_and(|p| p.travel.won_game);
            let p = procs.entry(id).or_insert(Proc {
                kind: PortalKind::Nether,
                time: 0,
                entry: [0; 3],
                inside: false,
                cooldown: 0,
            });
            if p.cooldown > 0 {
                p.cooldown -= 1;
            }
            if let Some((kind, at)) = touch
                && !won
            {
                if p.cooldown > 0 {
                    p.cooldown = delay;
                } else {
                    if p.kind != kind {
                        p.time = 0;
                    }
                    if !p.inside {
                        p.entry = at;
                    }
                    p.kind = kind;
                    p.inside = true;
                }
            }
            if p.inside {
                p.inside = false;
                let need = match p.kind {
                    PortalKind::Nether => self.portal_delay(e),
                    PortalKind::End | PortalKind::Gateway => 0,
                };
                let fire = p.time >= need;
                p.time += 1;
                if fire {
                    p.cooldown = delay;
                    go.push((id, p.kind, p.entry));
                }
            } else {
                p.time = (p.time - 4).max(0);
            }
        }
        procs.retain(|_, p| p.cooldown > 0 || p.time > 0);
        self.dims.procs = procs;
        for (id, kind, entry) in go {
            self.portal_travel(id, kind, entry);
        }
    }

    /// Takes a spectator through a portal it clicked.
    pub(crate) fn click_portal(&mut self, id: i32, at: [i32; 3]) {
        let Some(kind) = portal_kind(self.bs(at)) else {
            return;
        };
        let from = self.dims.active;
        let arrival = self.portal_arrival(id, kind, at);
        self.enter(from);
        if let Some(arrival) = arrival {
            self.set_camera(id, None);
            self.portal_teleport(id, kind, at, arrival);
            self.enter(from);
        } else if let Some(e) = self.ent(id) {
            crate::interact::place::red_overlay(e, "spectator.cannot_teleport", Vec::new());
        }
    }

    /// Takes an entity through the portal it stands in.
    fn portal_travel(&mut self, id: i32, kind: PortalKind, entry: [i32; 3]) {
        let from = self.dims.active;
        // The credits come first for a player who never saw them.
        if kind == PortalKind::End
            && from == END
            && let Some(e) = self.entities.get_mut(id)
            && let Some(p) = e.player_mut()
            && !p.travel.seen_credits
        {
            p.travel.seen_credits = true;
            p.travel.won_game = true;
            p.link
                .won_game
                .store(true, std::sync::atomic::Ordering::Relaxed);
            p.link.send(&GameEvent {
                event: 4,
                param: 0.0,
            });
            return;
        }
        if let Some(a) = self.portal_arrival(id, kind, entry) {
            self.enter(from);
            self.portal_teleport(id, kind, entry, a);
        }
        self.enter(from);
    }

    // Finds the exit of a portal and asks plugins before one is built.
    fn portal_arrival(&mut self, id: i32, kind: PortalKind, entry: [i32; 3]) -> Option<Arrival> {
        let from = self.dims.active;
        let code = kind.code();
        let to = match kind {
            PortalKind::Gateway => {
                let pos = self.gateway_exit(entry)?;
                self.enter(from);
                return Some(Arrival {
                    dim: from,
                    pos,
                    yaw: 0.0,
                    pitch: self.ent(id)?.pitch,
                    keep: 3,
                });
            }
            PortalKind::Nether if from == NETHER => OVERWORLD,
            PortalKind::Nether => NETHER,
            PortalKind::End if from == END => OVERWORLD,
            PortalKind::End => END,
        };
        let e = self.ent(id)?;
        let player = e.is_player();
        // Only the nether portal block tells plugins that an entity is ready.
        let to = match kind {
            PortalKind::Nether => portal_hooks::ready(e, code, to),
            _ => Some(to),
        };
        let to = to.filter(|d| self.worlds.contains(*d))?;
        if kind == PortalKind::End && from == END && player {
            return self.leave_end(id);
        }
        let first = if kind == PortalKind::Nether {
            self.nether_exit(self.ent(id)?, to)
        } else {
            self.end_exit(player, to)
        };
        let exit = portal_hooks::travel(self.ent(id)?, code, first)
            .filter(|x| self.worlds.contains(x.dim))?;
        if kind == PortalKind::Nether {
            return self.nether_arrival(id, entry, &exit);
        }
        let untouched = exit.create && exit.at[..3] == first.at[..3];
        if untouched && exit.dim == END && self.enter(END) {
            self.make_end_platform(id);
            self.enter(from);
        }
        let [x, y, z, yaw, pitch] = exit.at;
        Some(self.facing(id, exit.dim, [x, y, z], [yaw as f32, pitch as f32]))
    }

    // Tells plugins about the teleport behind a portal and moves the entity.
    fn portal_teleport(&mut self, id: i32, kind: PortalKind, entry: [i32; 3], mut a: Arrival) {
        use crate::plugin_events::cause;
        let Some(e) = self.ent(id) else {
            return;
        };
        let (player, speed) = (e.is_player(), e.vel.to_array());
        let rot = [e.yaw + a.yaw, a.pitch];
        let there = |p: [f64; 3], r: [f32; 2]| [p[0], p[1], p[2], f64::from(r[0]), f64::from(r[1])];
        let asked = if kind == PortalKind::Gateway {
            portal_hooks::gateway(e, entry, a.dim, there(a.pos, rot))
        } else {
            let why = if kind == PortalKind::Nether {
                cause::NETHER_PORTAL
            } else {
                cause::END_PORTAL
            };
            self.teleport_event(id, why, a.dim, a.pos, Some(rot))
                .map(|(dim, pos, r)| (dim, there(pos, r)))
        };
        let Some((mut dim, mut at)) = asked else {
            return;
        };
        let mut after = speed;
        if !player && let Some(e) = self.ent(id) {
            // An entity a plugin sends elsewhere stands still there.
            if (dim, at) != (a.dim, there(a.pos, rot)) {
                after = [0.0; 3];
            }
            (dim, at, after) = portal_hooks::leave(e, dim, at, after);
        }
        if !self.worlds.contains(dim) {
            return;
        }
        if (dim, at) != (a.dim, there(a.pos, rot)) {
            let [x, y, z, yaw, pitch] = at;
            a = self.facing(id, dim, [x, y, z], [yaw as f32, pitch as f32]);
        }
        if self.move_to(id, &a)
            && after != speed
            && let Some(e) = self.entities.get_mut(id)
        {
            e.vel = magnetite_entity::Vec3::from_array(after);
        }
    }

    /// Moves an entity and its passengers to another world and tells a player about it.
    pub(crate) fn move_to(&mut self, id: i32, a: &Arrival) -> bool {
        let Some(e) = self.ent(id) else {
            return false;
        };
        let from = e.dim;
        let root = [e.pos.x, e.pos.y, e.pos.z];
        let mut group = vec![id];
        let mut i = 0;
        while i < group.len() {
            if let Some(p) = self.ent(group[i]) {
                group.extend(p.passengers.iter().copied());
            }
            i += 1;
        }
        if !self.enter(from) || !self.enter(a.dim) {
            return false;
        }
        if from != a.dim {
            for &g in &group {
                if self
                    .ent(g)
                    .is_some_and(|e| e.is_player() && !crate::survival::is_dead(e))
                {
                    self.as_player(g, crate::containers::leave_world);
                }
            }
        }
        self.enter(from);
        if from != a.dim {
            let mut fx = Vec::new();
            for &g in &group {
                if let Some(e) = self.entities.get_mut(g).filter(|e| e.leash.is_some()) {
                    let drop = entity_hooks::unleash(e, "UNKNOWN", None, false);
                    e.unleash(drop.unwrap_or(false), &mut fx);
                }
            }
            self.apply_effects(fx);
        }
        // Detach in the old world.
        for &g in &group {
            self.detach(g);
        }
        self.enter(a.dim);
        let (dx, dy, dz) = (a.pos[0] - root[0], a.pos[1] - root[1], a.pos[2] - root[2]);
        for &g in &group {
            let Some(e) = self.entities.get_mut(g) else {
                continue;
            };
            e.dim = a.dim;
            e.pos.x += dx;
            e.pos.y += dy;
            e.pos.z += dz;
            let to = e.pos;
            e.start_way();
            if let Some(st) = crate::survival::state(e) {
                st.put_at(to);
            }
            if g == id {
                e.yaw += a.yaw;
                e.head_yaw = e.yaw;
                e.pitch = a.pitch;
            }
            e.needs_sync = true;
            self.trackers.remove(&g);
            self.pairing.remove(&g);
            self.attach(g);
            let state = self.ent(g).map(|e| e.pub_state());
            if let (Some(state), Some(p)) = (state, self.entities.published(g)) {
                p.publish(&state);
            }
        }
        if let Some(v) = self.views.get_mut(&id) {
            v.dim = a.dim;
            self.host.player_dims.write().insert(id, a.dim);
        }
        // The cooldown goes along.
        if let Some(p) = self.dims.procs.get_mut(&id) {
            p.time = 0;
            p.inside = false;
        }
        if self.views.contains_key(&id) {
            self.send_dimension_change(id, a.keep, from != a.dim, from, root);
            if from != a.dim {
                crate::plugin_events::changed_world(id, from);
            }
        }
        true
    }

    // Takes an entity out of the chunk list of the active world.
    fn detach(&mut self, id: i32) {
        self.tell_removed(id);
        let Some(e) = self.ent(id) else {
            return;
        };
        let (chunk, kind) = (e.chunk, e.kind);
        if let Some(c) = self.chunks.get_mut(&chunk) {
            c.inner_mut().entities.retain(|&x| x != id);
        }
        self.mob_spawn.removed(id, kind);
    }

    // Puts an entity into the chunk list of the active world at its position.
    fn attach(&mut self, id: i32) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        e.chunk = e.chunk_of_pos();
        let (chunk, kind) = (e.chunk, e.kind);
        self.ensure_chunk(chunk);
        if let Some(c) = self.chunks.get_mut(&chunk) {
            c.inner_mut().entities.push(id);
        }
        self.mob_spawn.added(id, kind);
        self.tell_added(id);
    }

    /// Spawn info for the dimension change packet of the active world.
    pub(crate) fn spawn_info_here(
        &self,
        mode: magnetite_command::GameMode,
        previous: i32,
        last_death: Option<([i32; 3], u8)>,
        cooldown: i32,
    ) -> SpawnInfo {
        let dim = self.dim_name();
        SpawnInfo {
            dimension_type: network_type(self.dims.active),
            dimension: dim.into(),
            game_mode: mode.id() as i32,
            previous_game_mode: previous,
            is_flat: self.is_flat(),
            last_death: last_death.map(|(p, d)| GlobalPos {
                dimension: name(d).into(),
                pos: BlockPos {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                },
            }),
            portal_cooldown: cooldown,
            sea_level: self.sea_level(),
        }
    }

    // Packets of ServerPlayer.teleport for a changed dimension.
    fn send_dimension_change(&mut self, id: i32, keep: u8, changed: bool, old: u8, root: [f64; 3]) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let at = [e.pos.x, e.pos.y, e.pos.z];
        let credits = e.player_mut();
        if credits.is_some_and(|p| std::mem::take(&mut p.travel.credits_end)) {
            crate::advancements::won(e);
        } else if changed {
            let main = (main_of(old), main_of(e.dim));
            crate::advancements::changed_dimension(e, main);
            if main != (old, e.dim) {
                crate::advancements::changed_dimension(e, (old, e.dim));
            }
            crate::advancements::nether_travel(e, main, root);
        }
        let Some(p) = e.player_mut() else {
            return;
        };
        if changed {
            p.loading = crate::player_events::LOADING_TICKS;
        }
        let link = p.link.clone();
        let host = p.host.clone();
        let mode = p.game_mode;
        let inventory = p.inventory.slots.clone();
        let selected = p.inventory.selected;
        let last_death = p.survival.last_death;
        if let Some(st) = crate::survival::state(e) {
            // The client forgot health, food and experience with the old level.
            st.started = false;
        }
        let uuid = e.uuid;
        let cooldown = self.dims.procs.get(&id).map_or(0, |p| p.cooldown);
        if changed {
            let previous = self.entities.get(id).map_or(-1, |_| {
                host.record()[crate::host::field::PREVIOUS_GAME_MODE] as i32
            });
            let info = self.spawn_info_here(mode, previous, last_death, cooldown);
            link.send(&Respawn {
                spawn: info,
                data_to_keep: keep,
            });
            link.send(&self.difficulty_packet(self.dims.active));
            let level = self.lists.lock().level(uuid);
            link.send(&EntityEvent {
                entity_id: id,
                event: 24 + level as i8,
            });
            self.host.refresh.lock().push(id);
            if let Some(v) = self.views.get_mut(&id) {
                v.reset();
            }
            link.send(&host.abilities());
            link.send(&self.spawn_packet());
        }
        if let Some(e) = self.entities.get_mut(id) {
            teleport(e, at);
        }
        if changed {
            link.send(&GameEvent {
                event: GameEvent::LEVEL_CHUNKS_LOAD_START,
                param: 0.0,
            });
            let send =
                crate::host_world_queries::send_of(self.dims.active, self.config.view_distance);
            if let Some(v) = self.views.get_mut(&id) {
                v.set_server_view(send);
            }
            link.send(&SetChunkCacheRadius {
                radius: send
                    .min(host.state.lock()[crate::host::field::VIEW_DISTANCE].max(2) as i32),
            });
            link.send(&SetSimulationDistance {
                distance: self.player_sim_distance(id),
            });
            self.send_level_info(id, &link);
            self.send_rules(id, &link);
            for (i, item) in inventory.into_iter().enumerate() {
                if !item.is_empty() {
                    link.send(&SetPlayerInventory {
                        slot: i as i32,
                        item,
                    });
                }
            }
            link.send(&SetHeldSlot {
                slot: selected as i32,
            });
        }
    }

    /// Credits are over.
    fn finish_credits(&mut self, id: i32) {
        let ok = self
            .entities
            .get_mut(id)
            .and_then(|e| e.player_mut())
            .is_some_and(|p| {
                let won = std::mem::take(&mut p.travel.won_game);
                p.travel.credits_end = won;
                won
            });
        if !ok {
            return;
        }
        let (dim, spot, invalid) = self.respawn_target(id);
        if invalid && let Some(e) = self.entities.get_mut(id) {
            if let Some(p) = e.player() {
                p.link.send(&GameEvent {
                    event: 0,
                    param: 0.0,
                });
            }
            crate::life_events::lose_spawn(e);
        }
        let saved = self
            .entities
            .get_mut(id)
            .and_then(crate::survival::state)
            .is_some_and(|s| s.spawn.is_some());
        let mut at = Respawning {
            dim,
            pos: spot.pos,
            yaw: spot.yaw,
            pitch: spot.pitch,
            bed: saved && !invalid,
            anchor: false,
            reason: "END_PORTAL",
        };
        if let Some(moved) = crate::plugin_events::respawn(id, &at)
            && self.worlds.contains(moved.dim)
        {
            at = moved;
        }
        let a = Arrival {
            dim: at.dim,
            pos: at.pos,
            yaw: 0.0,
            pitch: 0.0,
            keep: 3,
        };
        if let Some(e) = self.entities.get_mut(id) {
            e.yaw = at.yaw;
            e.pitch = at.pitch;
        }
        let here = self.dims.active;
        if self.dim_of(id) != self.dims.active {
            self.enter(self.dim_of(id));
        }
        self.move_to(id, &a);
        crate::life_events::respawned(id, &at);
        self.enter(here);
    }

    /// Handles requests queued by stage code. Runs in the commit phase.
    pub(crate) fn dimension_requests(&mut self) {
        let list = std::mem::take(&mut *REQUESTS.lock());
        for r in list {
            match r {
                Request::CreditsDone(id) => self.finish_credits(id),
            }
        }
    }

    /// Saves and drops the worlds besides the overworld that nobody is in.
    pub(crate) fn unload_idle_dims(&mut self) {
        let peopled = self.peopled_dims();
        let idle: Vec<u8> = self
            .dims
            .others
            .iter()
            .filter(|s| s.dim != OVERWORLD && !Self::slot_busy(s, &peopled))
            .map(|s| s.dim)
            .collect();
        for dim in idle {
            let before = self.dims.active;
            if before == dim {
                continue;
            }
            self.unload_dim(dim);
            self.enter(before);
        }
    }

    /// Saves a waiting world and drops it.
    pub(crate) fn unload_dim(&mut self, dim: u8) {
        if dim == OVERWORLD || !self.enter(dim) {
            return;
        }
        self.save_world_chunks();
        self.save_portal_index();
        self.store
            .write_chunk_tickets(self.dims.active, &self.dims.cur.forced);
        if let Some((path, tag)) = self.raids.unload(dim, true) {
            self.store.files.write(path, tag, false);
        }
        // The slot goes away.
        self.enter(OVERWORLD);
        self.drop_slot(dim, true);
    }

    /// Drops the waiting slot of a world. Unsaved state goes with save off.
    pub(crate) fn drop_slot(&mut self, dim: u8, save: bool) {
        if let Some(i) = self.dims.others.iter().position(|s| s.dim == dim) {
            let slot = self.dims.others.swap_remove(i);
            if let Some(cg) = &slot.chunkgen {
                if save {
                    cg.finish(&mut Helper::new(self, cg));
                } else {
                    cg.prune(|_| false);
                }
            }
            if save {
                let folder = crate::worlds::folder(dim);
                self.store
                    .close_dimension(folder, slot.disk, slot.extra.pois);
            }
            self.forget_sim_area(dim);
            tracing::info!("unloaded {}", name(dim));
        }
    }

    /// Saves every chunk of the active world.
    fn save_world_chunks(&mut self) {
        let all: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        for p in all {
            self.unload_chunk(p);
        }
        if let Some(cg) = &self.chunkgen {
            cg.save_frontier();
        }
    }

    // True when a waiting world has players.
    fn slot_busy(s: &WorldSlot, peopled: &[u64; 4]) -> bool {
        !s.extra.forced.is_empty()
            || !s.extra.pearl_tickets.is_empty()
            || !s.extra.plugin_tickets.is_empty()
            || s.extra.left.asks()
            || !s.load_requests.lock().is_empty()
            || peopled[s.dim as usize >> 6] & (1 << (s.dim & 63)) != 0
    }

    // Worlds with players as a bit set.
    fn peopled_dims(&self) -> [u64; 4] {
        let mut set = [0u64; 4];
        for v in self.views.values() {
            set[v.dim as usize >> 6] |= 1 << (v.dim & 63);
        }
        set
    }

    /// Ticks the loaded worlds that have players or forced chunks. Idle worlds cost nothing.
    pub(crate) fn tick_dims(&mut self) {
        self.dimension_requests();
        let peopled = self.peopled_dims();
        let busy: Vec<u8> = self
            .dims
            .others
            .iter()
            .filter(|s| s.dim != OVERWORLD && Self::slot_busy(s, &peopled))
            .map(|s| s.dim)
            .collect();
        for d in busy {
            if !self.enter(d) {
                continue;
            }
            self.lap(5);
            self.host.desk.begin(0);
            let tiles = self.ingest_world();
            self.lap(0);
            self.host.desk.begin(2);
            let world = self.world_info();
            {
                let shared = crate::game::Shared {
                    entities: &self.entities,
                    tick: self.tick,
                    chat_in: &self.chat_in,
                    commands: &self.commands,
                    suggestions: &self.suggestions,
                    bridge: self.bridge.as_ref(),
                    lending: &self.lending,
                    out: &self.tile_out,
                    world,
                    spawn: &self.mob_spawn,
                    maps: &self.maps,
                    lists: &self.lists,
                    sim: &self.sim_set,
                    pois: &self.dims.cur.pois,
                    lids: &self.dims.cur.lids,
                    scoreboard: &self.world.cmd.scoreboard,
                    host: &self.host,
                    dragons: &self.dragons,
                };
                // Native plugins see this world in their tile context, events and tasks.
                let native = self.native.clone();
                let serve = self.bridge.is_some().then_some(&self.lending);
                run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, |lease| {
                    let _n = native.stage_guard(lease.tile(), Phase::Players, lease);
                    crate::game::players_stage(lease, &shared)
                });
            }
            // Player events reach listeners before the world stage.
            self.flush_player_events();
            self.lap(2);
            self.host.desk.begin(3);
            self.plan_paths_again();
            {
                let shared = crate::game::Shared {
                    entities: &self.entities,
                    tick: self.tick,
                    chat_in: &self.chat_in,
                    commands: &self.commands,
                    suggestions: &self.suggestions,
                    bridge: self.bridge.as_ref(),
                    lending: &self.lending,
                    out: &self.tile_out,
                    world,
                    spawn: &self.mob_spawn,
                    maps: &self.maps,
                    lists: &self.lists,
                    sim: &self.sim_set,
                    pois: &self.dims.cur.pois,
                    lids: &self.dims.cur.lids,
                    scoreboard: &self.world.cmd.scoreboard,
                    host: &self.host,
                    dragons: &self.dragons,
                };
                let native = self.native.clone();
                let serve = self.bridge.is_some().then_some(&self.lending);
                if self.world.cmd.tick.runs {
                    run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, |lease| {
                        let _n = native.stage_guard(lease.tile(), Phase::World, lease);
                        native.lease_tasks(Stage::World, lease, &shared);
                        let _e = crate::plugin_events::enter(&shared, lease);
                        crate::world_tick::world_stage(lease, &shared)
                    });
                    self.lap(3);
                    self.begin_spawning();
                }
                self.host.desk.begin(4);
                run_tiles(&self.lattice, serve, &mut self.chunks, &tiles, |lease| {
                    let _n = native.stage_guard(lease.tile(), Phase::Entities, lease);
                    native.lease_tasks(Stage::Entities, lease, &shared);
                    let _e = crate::plugin_events::enter(&shared, lease);
                    crate::entities::entities_stage(lease, &shared)
                });
            }
            self.lap(4);
            self.host.desk.begin(5);
            self.lap_tiles();
            self.note_ticked(tiles);
            self.lattice.commit(&mut self.chunks);
            self.apply_tile_work();
            self.entity_block_hooks();
            self.block_effects();
            self.dragons_tick();
            self.portal_tick();
            if self.world.cmd.tick.runs {
                self.end_tick();
                crate::raids::tick(self);
                self.bells_tick();
                self.lids_tick();
                crate::traders::tick(self);
                crate::spawners::tick(self);
                crate::hives::tick(self);
            }
            self.save_tick();
        }
        self.enter(OVERWORLD);
        if self.tick.is_multiple_of(100) {
            self.unload_idle_dims();
        }
    }

    /// Moves a dead player into another world without packets.
    pub(crate) fn silent_move(&mut self, id: i32, dim: u8) {
        let from = self.dim_of(id);
        self.enter(from);
        self.detach(id);
        self.enter(dim);
        if let Some(e) = self.entities.get_mut(id) {
            e.dim = dim;
            e.chunk = ChunkPos::new(i32::MAX, i32::MAX);
        }
        if let Some(v) = self.views.get_mut(&id) {
            v.dim = dim;
        }
        let kind = self.ent(id).map(|e| e.kind);
        if let Some(k) = kind {
            self.mob_spawn.added(id, k);
        }
        self.tell_added(id);
    }

    /// Teleports an entity to a position in a named dimension.
    pub(crate) fn teleport_dimension(
        &mut self,
        id: i32,
        dim: &str,
        pos: [f64; 3],
        rot: Option<[f32; 2]>,
    ) -> bool {
        let Some(d) = from_name(dim).filter(|d| self.worlds.contains(*d)) else {
            return false;
        };
        let here = self.dims.active;
        crate::vehicles::unseat(self, id);
        let r = rot.unwrap_or_else(|| self.ent(id).map_or([0.0; 2], |e| [e.yaw, e.pitch]));
        if self.dim_of(id) == d {
            self.move_entity(id, pos, rot);
            return true;
        }
        if let Some(e) = self.entities.get_mut(id) {
            e.yaw = 0.0;
        }
        let a = Arrival {
            dim: d,
            pos,
            yaw: r[0],
            pitch: r[1],
            keep: 3,
        };
        let ok = self.move_to(id, &a);
        self.enter(here);
        ok
    }
}

/// Moves a dead player to the world of the respawn point first. True when it handled the respawn.
pub(crate) fn respawn_elsewhere(game: &mut Game, id: i32, reason: &'static str) -> bool {
    let cur = game.dim_of(id);
    if cur != game.dims.active {
        return false;
    }
    let spawn = game
        .entities
        .get_mut(id)
        .and_then(|e| crate::survival::state(e).and_then(|s| s.spawn.clone()));
    let target = match &spawn {
        Some(s) if s.dim != OVERWORLD => {
            let found = game.with_dim(s.dim, |g| g.own_spot(s)).flatten();
            found.map_or(OVERWORLD, |_| s.dim)
        }
        _ => OVERWORLD,
    };
    if target == cur {
        return false;
    }
    game.silent_move(id, target);
    crate::survival::come_back(game, id, reason, cur);
    game.enter(cur);
    true
}

impl Game {
    /// Points of interest of a loaded dimension.
    pub(crate) fn pois_of(&self, dim: u8) -> Option<&crate::poi::PoiIndex> {
        if self.dims.active == dim {
            return Some(&self.dims.cur.pois);
        }
        self.dims
            .others
            .iter()
            .find(|s| s.dim == dim)
            .map(|s| &s.extra.pois)
    }

    /// Chunks of a loaded dimension.
    pub(crate) fn extra_of(&mut self, dim: u8) -> Option<&mut Extra> {
        self.dims.extra_mut(dim)
    }

    pub(crate) fn chunk_map_of(&self, dim: u8) -> Option<&ChunkMap> {
        if self.dims.active == dim {
            return Some(&self.chunks);
        }
        self.dims
            .others
            .iter()
            .find(|s| s.dim == dim)
            .map(|s| &s.chunks)
    }

    /// Publishes which worlds are loaded and lands the blocks plugins changed.
    pub(crate) fn plugin_worlds(&mut self) {
        let loaded = self.loaded_dims();
        self.host.worlds_loaded.set(&loaded);
        self.publish_worlds();
        self.apply_block_writes();
    }
}

#[cfg(test)]
#[path = "other_world_tests.rs"]
mod other_world_tests;
