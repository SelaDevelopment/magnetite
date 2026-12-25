// Background chunk generation in vanilla status order.

use magnetite_anvil::{
    BelowZero, BiomeUpgrade, BlendingInfo, ChunkStorage, HeldOld, OldChunkData, ProtoContent,
    ProtoData, Stage, below_zero_of, blending_of, is_upgrading, read_chunk_in, read_old,
    read_proto, stage_of, write_proto,
};
use magnetite_light::{Neighbourhood, light_chunk, section_mask};
use magnetite_nbt::Compound;
use magnetite_world::{BitMask, Chunk, ChunkPos, ColumnBiomes, Section, is_air};
use magnetite_worldgen::blending::{
    BlendSource, Blender, BlendingData, HEIGHT_RANGE_CHUNKS, OldChunk, Side, StatesChunk,
    border_ticks,
};
use magnetite_worldgen::feature::WriteLimits;
use magnetite_worldgen::generator::TerrainInput;
use magnetite_worldgen::packed::PackedTerrain;
use magnetite_worldgen::structure::{SavedStarts, Starts, StructureGenerator};
use magnetite_worldgen::{
    Dimension, Grown, HeightmapKind, NoiseBlocks, TerrainBlocks, TerrainChunk, WorldGenerator,
};
use parking_lot::{Condvar, Mutex, MutexGuard};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};

pub mod spawn;

// Cheap hash for chunk positions.
#[derive(Default)]
struct Fx(u64);

impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_i32(&mut self, v: i32) {
        self.write_u64(u64::from(v as u32));
    }
}

type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;
type Set<K> = HashSet<K, BuildHasherDefault<Fx>>;

enum Slot {
    // A terrain job is running.
    Pending,
    // Packed terrain with every decoration write so far.
    Ready(PackedTerrain),
    // Lent to a running decoration.
    Busy,
}

#[derive(Default)]
struct State {
    terrain: Map<ChunkPos, Slot>,
    decorated: Set<ChunkPos>,
    decorating: Set<ChunkPos>,
    wanted: Set<ChunkPos>,
    // Wanted chunks whose inputs changed since the scheduler last looked at them.
    pending: Set<ChunkPos>,
    finals: Map<ChunkPos, Chunk>,
    delivered: Set<ChunkPos>,
    // Final chunks waiting for light.
    unlit: Map<ChunkPos, Chunk>,
    // Final blocks kept until every chunk around them is lit.
    blocks: Map<ChunkPos, Arc<Vec<Section>>>,
    // Non empty section bits of every chunk with terrain.
    masks: Map<ChunkPos, BitMask>,
    lighting: Set<ChunkPos>,
    lit: Set<ChunkPos>,
    // Disk checks of wanted chunks.
    probing: Set<ChunkPos>,
    probed: Set<ChunkPos>,
    // Chunks that are complete on disk.
    disk_full: Set<ChunkPos>,
    // Final blocks read from disk only to light a neighbour.
    disk_blocks: Set<ChunkPos>,
    loading_blocks: Set<ChunkPos>,
    // Saved entities of chunks that were read from disk.
    entities: Map<ChunkPos, Vec<Compound>>,
    // Generation frontier chunks that changed since they were saved.
    dirty: Set<ChunkPos>,
    // Ores that landed in the copy of a complete chunk.
    landed: Map<ChunkPos, Ores>,
    // Ores that landed in chunks the game holds.
    sent_ores: Vec<(ChunkPos, Ores)>,
}

/// Blocks a vanilla ore wrote into a complete chunk.
pub type Ores = Vec<([i32; 3], u32)>;

fn land(chunk: &mut Chunk, ores: Ores) {
    for ([x, y, z], state) in ores {
        chunk.land_block((x & 15) as usize, y, (z & 15) as usize, state);
    }
}

impl State {
    // Takes in a chunk past its last decoration.
    fn finish(
        &mut self,
        chunk: Chunk,
        blocks: Arc<Vec<Section>>,
        mask: BitMask,
        entities: Vec<Compound>,
    ) {
        let pos = chunk.pos;
        if !entities.is_empty() {
            self.entities.insert(pos, entities);
        }
        self.terrain.remove(&pos);
        self.dirty.remove(&pos);
        self.masks.insert(pos, mask);
        self.blocks.insert(pos, blocks);
        self.unlit.insert(pos, chunk);
    }

    // Marks the wanted chunks near a changed chunk for the next schedule.
    fn touch(&mut self, p: ChunkPos, r: i32) {
        for q in square(p, r) {
            if self.wanted.contains(&q) {
                self.pending.insert(q);
            }
        }
    }
}

// What the disk holds for a chunk.
enum Disk {
    Nothing,
    // Complete chunk.
    Full(Option<Box<Chunk>>, Vec<Compound>),
    // Generation state.
    Proto(PackedTerrain, bool, BitMask),
}

struct Storage {
    chunks: Arc<ChunkStorage>,
    time: Arc<AtomicI64>,
}

// Non empty chunk section bits of flat block states from the bottom of the build height.
fn states_mask(states: &[u32]) -> BitMask {
    let mut m = BitMask::EMPTY;
    for (i, s) in states.chunks(4096).enumerate() {
        if s.iter().any(|&b| !is_air(b)) {
            m.set(i);
        }
    }
    m
}

/// The vanilla stages a plugin world keeps for one chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Density and aquifer.
    pub noise: bool,
    /// Surface rules.
    pub surface: bool,
    pub carvers: bool,
    /// Features and structure pieces.
    pub decorations: bool,
}

impl Plan {
    /// Every vanilla stage.
    pub const VANILLA: Plan = Plan {
        noise: true,
        surface: true,
        carvers: true,
        decorations: true,
    };
}

/// Plugin generation around the vanilla stages like a Paper chunk generator.
pub trait Stages: Send + Sync {
    /// The vanilla stages to keep for a chunk.
    fn plan(&self, pos: ChunkPos) -> Plan;
    /// Runs plugin terrain steps on the states from min_y and the block biomes.
    fn terrain(
        &self,
        pos: ChunkPos,
        steps: u32,
        min_y: i32,
        states: &mut [u32],
        biomes: &mut ColumnBiomes,
    );
    /// Runs block populators for a center chunk over its 3x3 square and what it holds.
    fn populate(
        &self,
        center: ChunkPos,
        min_y: i32,
        states: &mut [Vec<u32>],
        biomes: &mut [Arc<ColumnBiomes>],
        content: &mut [ProtoContent],
    ) -> Grown;
    /// The first free y of a column before decoration.
    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32>;
    /// True when terrain and decoration stay vanilla and only populate runs.
    fn populate_only(&self) -> bool {
        false
    }
}

/// What a thread does for the workers while it waits for them.
pub trait Serve {
    /// Tells whether a worker asked for something.
    fn asked(&self) -> bool;
    /// Does what the workers asked for.
    fn run(&mut self);
}

/// Only waits.
impl Serve for () {
    fn asked(&self) -> bool {
        false
    }

    fn run(&mut self) {}
}

// How long a waiting thread sleeps at most before it looks again.
const NAP: std::time::Duration = std::time::Duration::from_millis(50);

struct Inner {
    generator: Arc<WorldGenerator>,
    // Plugin stages of a plugin world.
    stages: Option<Arc<dyn Stages>>,
    // Dimension id the finished chunks belong to.
    dim: u8,
    starts: Arc<Starts>,
    pool: rayon::ThreadPool,
    state: Mutex<State>,
    done: Condvar,
    jobs: AtomicUsize,
    decorations: AtomicUsize,
    storage: OnceLock<Storage>,
    // Jobs waiting for a free worker.
    queue: Mutex<Queue>,
    running: AtomicUsize,
    // Jobs that ended in a panic and never count down.
    failed: AtomicUsize,
    // What the first of them said.
    failure: OnceLock<String>,
    // The thread that takes the chunks knows of it.
    told: AtomicBool,
    // Jobs ran since the last rest.
    worked: AtomicBool,
    workers: usize,
    seq: AtomicU64,
    focus: Mutex<Vec<Focus>>,
    // Bumped whenever the focus list changes.
    focus_gen: AtomicU64,
    // Blending data of saved chunks from older versions.
    old: Mutex<Map<ChunkPos, OldSlot>>,
    // Noise biomes of chunks before decoration.
    noise: Mutex<Map<ChunkPos, Arc<Vec<u32>>>>,
    // Blending data and post processing of chunks in generation.
    proto: Mutex<Map<ChunkPos, ProtoMeta>>,
}

impl Inner {
    fn structures(&self) -> StructureGenerator<'_> {
        StructureGenerator::with_starts(&self.generator, &self.starts)
    }
}

#[derive(Clone, Default)]
struct ProtoMeta {
    blending: Option<Compound>,
    retrogen: Option<Compound>,
    // Decoration writes only below zero.
    cap: bool,
    // The vanilla spawn step skips a chunk that still upgrades.
    upgrading: bool,
    // Structure data a saved chunk had.
    structures: Compound,
    // Block entities, entities and ticks of the chunk so far.
    content: ProtoContent,
}

#[derive(Clone, Default)]
struct OldSlot {
    info: Option<BlendingInfo>,
    data: Option<Arc<BlendingData>>,
}

// A saved old chunk as blending samples it.
struct OldView<'a> {
    data: &'a OldChunkData,
    min_y: i32,
    height: i32,
}

impl OldChunk for OldView<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let i = y - self.min_y;
        if !(0..self.height).contains(&i) {
            return 0;
        }
        self.data.states[((i * 16 + z) * 16 + x) as usize]
    }

    fn world_surface_wg(&self, x: i32, z: i32) -> Option<i32> {
        let ws = self.data.world_surface_wg.as_ref()?;
        Some(ws[(z * 16 + x) as usize] - 1)
    }

    fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> Option<u32> {
        let noise = self.data.noise_biomes.as_ref()?;
        let ly = (qy - (self.min_y >> 2)).clamp(0, (self.height >> 2) - 1);
        noise
            .get(((ly * 4 + (qz & 3)) * 4 + (qx & 3)) as usize)
            .copied()
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> u32 {
        let y = y.clamp(self.min_y, self.min_y + self.height - 1);
        self.data.biomes.get(x, y, z)
    }
}

// An old chunk the game holds as blending samples it.
struct HeldView<'a> {
    blocks: &'a HeldOld,
    biomes: &'a ColumnBiomes,
    min_y: i32,
    height: i32,
}

impl OldChunk for HeldView<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }

    fn world_surface_wg(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }

    fn noise_biome(&self, _qx: i32, _qy: i32, _qz: i32) -> Option<u32> {
        None
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> u32 {
        let y = y.clamp(self.min_y, self.min_y + self.height - 1);
        self.biomes.get(x, y, z)
    }
}

// Terrain of a complete chunk as decoration next to it reads it.
fn full_terrain(c: &Chunk) -> TerrainChunk {
    let (min_y, height) = (c.min_y(), (c.sections.len() * 16) as i32);
    let mut states = Vec::with_capacity((height * 256) as usize);
    for y in min_y..min_y + height {
        for z in 0..16 {
            for x in 0..16 {
                states.push(c.block(x, y, z));
            }
        }
    }
    TerrainChunk {
        blocks: TerrainBlocks::from_states(min_y, states),
        biomes: Arc::new(c.column_biomes()),
        noise_biomes: None,
        post: Vec::new(),
    }
}

// The lent copy of a complete chunk with the ores that landed in it.
fn with_ores(t: &PackedTerrain, ores: &Ores) -> PackedTerrain {
    let mut t = t.unpack();
    let blocks = &mut t.blocks.blocks;
    for ([x, y, z], state) in ores {
        let i = ((y - blocks.min_y) * 256 + (z & 15) * 16 + (x & 15)) as usize;
        blocks.states[i] = *state;
    }
    PackedTerrain::pack(&t)
}

// Saved chunks around a new chunk as the blender sees them.
struct Saved<'a>(&'a ChunkGen);

impl BlendSource for Saved<'_> {
    fn old_around(&self, center: ChunkPos, range: i32) -> bool {
        self.0
            .inner
            .storage
            .get()
            .is_some_and(|st| st.chunks.is_old_chunk_around(center, range))
    }

    fn blending_data(&self, pos: ChunkPos) -> Option<Arc<BlendingData>> {
        self.0.blending_data(pos)
    }

    fn old_sections(&self, pos: ChunkPos) -> Option<(i32, i32)> {
        self.0.old_info(pos).map(|i| (i.min_section, i.max_section))
    }
}

// How long queued priorities may lag behind moving players.
const REFRESH: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Default)]
struct Queue {
    heap: std::collections::BinaryHeap<Queued>,
    index: FocusIndex,
    // Focus generation the index was built from.
    built: u64,
    built_at: Option<std::time::Instant>,
}

struct Queued {
    pos: ChunkPos,
    bias: f32,
    seq: u64,
    prio: f32,
    job: Box<dyn FnOnce() + Send>,
}

impl PartialEq for Queued {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}

impl Eq for Queued {}

impl PartialOrd for Queued {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Queued {
    // The heap pops the greatest.
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.prio.total_cmp(&self.prio).then(o.seq.cmp(&self.seq))
    }
}

// A player position in chunks with the unit vector of the looking direction.
#[derive(Clone, Copy, PartialEq)]
struct Focus {
    x: f32,
    z: f32,
    dx: f32,
    dz: f32,
}

// Lower is sooner.
fn priority(pos: ChunkPos, bias: f32, focus: &[Focus]) -> f32 {
    let mut best = f32::MAX;
    for f in focus {
        let (dx, dz) = (pos.x as f32 + 0.5 - f.x, pos.z as f32 + 0.5 - f.z);
        let d = dx.hypot(dz);
        let ahead = if d > 0.01 {
            (dx * f.dx + dz * f.dz) / d
        } else {
            1.0
        };
        best = best.min(d * (1.5 - 0.5 * ahead));
    }
    if best == f32::MAX { -bias } else { best - bias }
}

// Side of a focus grid cell in chunks.
const CELL: f32 = 8.0;

fn cell_of(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (z / CELL).floor() as i32)
}

// Player focus bucketed by area.
#[derive(Default)]
struct FocusIndex {
    all: Vec<Focus>,
    cells: Map<(i32, i32), Vec<Focus>>,
}

impl FocusIndex {
    fn new(all: Vec<Focus>) -> Self {
        let mut cells: Map<(i32, i32), Vec<Focus>> = Map::default();
        for f in &all {
            cells.entry(cell_of(f.x, f.z)).or_default().push(*f);
        }
        Self { all, cells }
    }

    // Same value as priority over every player.
    fn priority(&self, pos: ChunkPos, bias: f32) -> f32 {
        if self.all.len() <= 32 {
            return priority(pos, bias, &self.all);
        }
        let (cx, cz) = cell_of(pos.x as f32 + 0.5, pos.z as f32 + 0.5);
        let mut best = f32::MAX;
        for ring in 0..=4i32 {
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    if let Some(list) = self.cells.get(&(cx + dx, cz + dz)) {
                        best = best.min(priority(pos, 0.0, list));
                    }
                }
            }
            // Players in cells further out are at least this far away.
            if best <= ring as f32 * CELL {
                return best - bias;
            }
        }
        priority(pos, bias, &self.all)
    }
}

/// Generates finished chunks on its own thread pool.
#[derive(Clone)]
pub struct ChunkGen {
    inner: Arc<Inner>,
}

/// Counts for monitoring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GenStats {
    /// Terrain chunks held for the generation frontier.
    pub terrain: usize,
    /// Chunks waiting for generation.
    pub wanted: usize,
    /// Jobs queued or running.
    pub jobs: usize,
    /// Approximate heap bytes of the packed frontier terrain.
    pub terrain_bytes: usize,
}

// What a decoration job writes back for one chunk of its square.
enum WriteBack {
    Terrain(PackedTerrain),
    // Terrain that decoration did not touch.
    Same(PackedTerrain),
    Final(Box<Chunk>, Arc<Vec<Section>>, BitMask, Vec<Compound>),
}

// Structure starts of older saved chunks.
fn saved_starts(chunks: &ChunkStorage, pos: ChunkPos) -> Option<SavedStarts> {
    let s = chunks.saved_structures(pos)?;
    let (lo, hi) = magnetite_worldgen::retrogen::UPGRADE_HEIGHT;
    Some(SavedStarts {
        structures: s.structures,
        rerun: s.rerun,
        limit: s.upgrading.then_some((lo, hi - 1)),
    })
}

// Saved structure data of a chunk.
fn structure_references(sg: &StructureGenerator<'_>, pos: ChunkPos, saved: &Compound) -> Compound {
    use magnetite_nbt::Tag;
    let mut refs: std::collections::BTreeMap<String, Vec<i64>> = Default::default();
    let saved_map = |key: &str| saved.get(key).and_then(Tag::as_compound);
    for (id, list) in saved_map("References").into_iter().flatten() {
        if let Tag::LongArray(list) = list {
            refs.insert(id.to_string(), list.clone());
        }
    }
    for s in sg.starts_reaching(pos) {
        let id = if s.structure.contains(':') {
            s.structure.clone()
        } else {
            format!("minecraft:{}", s.structure)
        };
        let packed = (s.chunk.x as u32 as u64 | (s.chunk.z as u32 as u64) << 32) as i64;
        let list = refs.entry(id).or_default();
        if !list.contains(&packed) {
            list.push(packed);
        }
    }
    // Starts that begin in this chunk.
    let mut starts = Compound::new();
    for s in sg.cached_starts(pos).iter() {
        let id = if s.structure.contains(':') {
            s.structure.clone()
        } else {
            format!("minecraft:{}", s.structure)
        };
        // Searches for unexplored structures that found a saved start stay counted.
        let found = saved_map("starts")
            .and_then(|m| m.get(&id)?.as_compound()?.get("references")?.as_i64())
            .unwrap_or(0);
        if let Some(t) = magnetite_worldgen::structure::save::start_to_nbt(s, found as i32) {
            starts.insert(id, Tag::Compound(t));
        }
    }
    let mut out = Compound::new();
    out.insert("starts".into(), Tag::Compound(starts));
    out.insert(
        "References".into(),
        Tag::Compound(
            refs.into_iter()
                .map(|(k, v)| (k, Tag::LongArray(v)))
                .collect(),
        ),
    );
    out
}

static GENERATORS: OnceLock<Mutex<HashMap<String, Arc<WorldGenerator>>>> = OnceLock::new();

/// Forgets the kept generators and the data they were made from.
pub fn forget_generators() {
    magnetite_worldgen::forget_data();
    if let Some(kept) = GENERATORS.get() {
        kept.lock().clear();
    }
}

/// Forgets a kept generator so that it goes with its last user.
pub fn forget_generator(gone: &Arc<WorldGenerator>) {
    if let Some(kept) = GENERATORS.get() {
        kept.lock().retain(|_, g| !Arc::ptr_eq(g, gone));
    }
}

/// A generator kept by key until it is forgotten.
pub fn cached_generator(
    key: &str,
    make: impl FnOnce() -> Result<WorldGenerator, String>,
) -> Result<Arc<WorldGenerator>, String> {
    let cache = GENERATORS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(g) = cache.lock().get(key) {
        return Ok(g.clone());
    }
    let g = Arc::new(make()?);
    Ok(cache.lock().entry(key.to_owned()).or_insert(g).clone())
}

fn square(c: ChunkPos, r: i32) -> impl Iterator<Item = ChunkPos> {
    (-r..=r).flat_map(move |dz| (-r..=r).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
}

impl ChunkGen {
    /// Pipeline for a dimension and seed with the given worker count.
    pub fn new(dimension: Dimension, seed: i64, threads: usize) -> Result<Self, String> {
        let dim = match dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        };
        let key = format!("{dimension:?}/{seed}");
        let generator = cached_generator(&key, || WorldGenerator::new(dimension, seed))?;
        Self::with_generator(generator, threads, dim)
    }

    /// Pipeline around a generator for the chunks of a dimension id.
    pub fn with_generator(
        generator: Arc<WorldGenerator>,
        threads: usize,
        dim: u8,
    ) -> Result<Self, String> {
        Self::build(generator, threads, dim, None)
    }

    /// Pipeline of a plugin world.
    pub fn with_stages(
        generator: Arc<WorldGenerator>,
        threads: usize,
        dim: u8,
        stages: Arc<dyn Stages>,
    ) -> Result<Self, String> {
        Self::build(generator, threads, dim, Some(stages))
    }

    fn build(
        generator: Arc<WorldGenerator>,
        threads: usize,
        dim: u8,
        stages: Option<Arc<dyn Stages>>,
    ) -> Result<Self, String> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads.max(1))
            .thread_name(|i| format!("worldgen-{i}"))
            .build()
            .map_err(|e| e.to_string())?;
        let me = Self {
            inner: Arc::new(Inner {
                generator,
                stages,
                dim,
                starts: Arc::default(),
                pool,
                state: Mutex::new(State::default()),
                done: Condvar::new(),
                jobs: AtomicUsize::new(0),
                decorations: AtomicUsize::new(0),
                storage: OnceLock::new(),
                queue: Mutex::new(Queue::default()),
                running: AtomicUsize::new(0),
                failed: AtomicUsize::new(0),
                failure: OnceLock::new(),
                told: AtomicBool::new(false),
                worked: AtomicBool::new(false),
                workers: threads.max(1),
                seq: AtomicU64::new(0),
                focus: Mutex::new(Vec::new()),
                focus_gen: AtomicU64::new(0),
                old: Mutex::new(Map::default()),
                noise: Mutex::new(Map::default()),
                proto: Mutex::new(Map::default()),
            }),
        };
        // One time work such as the stronghold rings would otherwise delay the first chunk.
        let warm = me.inner.clone();
        std::thread::Builder::new()
            .name("worldgen-prewarm".into())
            .spawn(move || {
                let _ =
                    StructureGenerator::new(&warm.generator).starts_reaching(ChunkPos::new(0, 0));
                let _ = warm.generator.feature_order();
            })
            .map_err(|e| e.to_string())?;
        Ok(me)
    }

    /// Frees the buffers of the workers and runs a task on each when they rest after some work.
    pub fn after_work(&self, task: fn()) {
        if self.inner.running.load(Ordering::Relaxed) == 0
            && self.inner.worked.swap(false, Ordering::Relaxed)
        {
            self.inner.pool.spawn_broadcast(move |_| {
                magnetite_worldgen::pool::forget();
                task();
            });
        }
    }

    /// Tells the pipeline where players stand as x, z and yaw degrees.
    pub fn set_focus(&self, players: &[(f64, f64, f32)]) {
        let list: Vec<Focus> = players
            .iter()
            .map(|&(x, z, yaw)| {
                let r = yaw.to_radians();
                Focus {
                    x: (x / 16.0) as f32,
                    z: (z / 16.0) as f32,
                    dx: -r.sin(),
                    dz: r.cos(),
                }
            })
            .collect();
        let mut focus = self.inner.focus.lock();
        if *focus != list {
            *focus = list;
            self.inner.focus_gen.fetch_add(1, Ordering::Relaxed);
        }
    }

    // Rebuilds the focus index and queued priorities when players moved.
    fn refresh(&self, q: &mut Queue) {
        let gen_now = self.inner.focus_gen.load(Ordering::Relaxed);
        if gen_now == q.built || q.built_at.is_some_and(|t| t.elapsed() < REFRESH) {
            return;
        }
        let focus = self.inner.focus.lock().clone();
        q.index = FocusIndex::new(focus);
        q.built = gen_now;
        q.built_at = Some(std::time::Instant::now());
        let mut jobs = std::mem::take(&mut q.heap).into_vec();
        for j in &mut jobs {
            j.prio = q.index.priority(j.pos, j.bias);
        }
        q.heap = jobs.into();
    }

    // Queues a job and starts it when a worker is free.
    fn spawn_prio(&self, pos: ChunkPos, bias: f32, job: impl FnOnce() + Send + 'static) {
        let seq = self.inner.seq.fetch_add(1, Ordering::Relaxed);
        {
            let mut q = self.inner.queue.lock();
            self.refresh(&mut q);
            let prio = q.index.priority(pos, bias);
            q.heap.push(Queued {
                pos,
                bias,
                seq,
                prio,
                job: Box::new(job),
            });
        }
        self.pump();
    }

    fn pump(&self) {
        loop {
            let next = {
                let mut q = self.inner.queue.lock();
                if q.heap.is_empty()
                    || self.inner.running.load(Ordering::Relaxed) >= self.inner.workers
                {
                    return;
                }
                self.refresh(&mut q);
                self.inner.running.fetch_add(1, Ordering::Relaxed);
                q.heap.pop().expect("queue is not empty")
            };
            let me = self.clone();
            self.inner.pool.spawn(move || {
                me.attempt(next.job);
                me.inner.worked.store(true, Ordering::Relaxed);
                me.inner.running.fetch_sub(1, Ordering::Relaxed);
                me.pump();
            });
        }
    }

    /// The underlying generator.
    pub fn generator(&self) -> &Arc<WorldGenerator> {
        &self.inner.generator
    }

    /// Sea level of the dimension.
    pub fn sea_level(&self) -> i32 {
        self.inner.generator.random_state().settings().sea_level
    }

    /// Where a new world looks for its spawn.
    pub fn spawn_site(&self, ceiling: bool) -> spawn::Site {
        let g = &self.inner.generator;
        let layers = g.flat_layers().map(|l| g.min_y() + l.len() as i32);
        spawn::Site {
            origin: magnetite_worldgen::origin::origin(g.random_state()),
            height: layers.unwrap_or(64),
            ceiling,
        }
    }

    /// The block players of a new world spawn at.
    pub fn spawn_point(&self, ceiling: bool, serve: &mut impl Serve) -> [i32; 3] {
        let site = self.spawn_site(ceiling);
        spawn::find(&site, |pos| {
            let chunk = self.generate_now(pos, serve);
            let found = spawn::in_chunk(&chunk, &site);
            self.store(chunk);
            found
        })
    }

    /// Asks for a finished chunk.
    pub fn request(&self, pos: ChunkPos) {
        self.request_all([pos]);
    }

    /// Asks for several finished chunks at once.
    pub fn request_all(&self, list: impl IntoIterator<Item = ChunkPos>) {
        let mut s = self.inner.state.lock();
        for pos in list {
            if !s.delivered.contains(&pos) && s.wanted.insert(pos) {
                s.pending.insert(pos);
            }
        }
        if !s.pending.is_empty() {
            self.schedule(&mut s);
        }
    }

    /// Chunks of a list with a chunk beside them that nothing made yet.
    pub fn beside_missing(&self, mut list: Vec<ChunkPos>) -> Vec<ChunkPos> {
        let Some(st) = self.inner.storage.get() else {
            return Vec::new();
        };
        let mut open: Map<ChunkPos, Vec<ChunkPos>> = Map::default();
        {
            let s = self.inner.state.lock();
            for &p in &list {
                let bare = square(p, 1).filter(|q| !s.decorated.contains(q));
                open.insert(p, bare.collect());
            }
        }
        list.retain(|p| open[p].iter().any(|&q| !st.chunks.exists(q)));
        list
    }

    // Runs a job. A panic in it waits for the thread that takes the chunks.
    fn attempt(&self, job: impl FnOnce()) {
        let Err(panic) = catch_unwind(AssertUnwindSafe(job)) else {
            return;
        };
        let said = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        let _ = self
            .inner
            .failure
            .set(said.unwrap_or("no message").to_owned());
        self.inner.failed.fetch_add(1, Ordering::Relaxed);
        self.nudge();
    }

    // Jobs that still end.
    fn open_jobs(&self) -> usize {
        let failed = self.inner.failed.load(Ordering::Relaxed);
        self.inner
            .jobs
            .load(Ordering::Relaxed)
            .saturating_sub(failed)
    }

    /// True while requested chunks are missing or jobs run.
    pub fn is_busy(&self) -> bool {
        self.open_jobs() > 0 || !self.inner.state.lock().wanted.is_empty()
    }

    /// Finished chunks since the last call.
    pub fn poll(&self) -> Vec<Chunk> {
        self.poll_up_to(usize::MAX)
    }

    /// At most this many finished chunks nearest the players. The rest wait for the next call.
    pub fn poll_up_to(&self, max: usize) -> Vec<Chunk> {
        if let Some(why) = self.inner.failure.get()
            && !self.inner.told.swap(true, Ordering::Relaxed)
        {
            panic!("a chunk could not be generated: {why}");
        }
        let focus = (max < usize::MAX).then(|| self.inner.focus.lock().clone());
        let mut s = self.inner.state.lock();
        // Walk the smaller side.
        let mut ready: Vec<ChunkPos> = if s.finals.len() <= s.wanted.len() {
            s.finals
                .keys()
                .copied()
                .filter(|p| s.wanted.contains(p))
                .collect()
        } else {
            s.wanted
                .iter()
                .copied()
                .filter(|p| s.finals.contains_key(p))
                .collect()
        };
        if let Some(focus) = focus
            && ready.len() > max
        {
            let index = FocusIndex::new(focus);
            let mut ranked: Vec<(f32, ChunkPos)> =
                ready.iter().map(|&p| (index.priority(p, 0.0), p)).collect();
            ranked.select_nth_unstable_by(max, |a, b| a.0.total_cmp(&b.0));
            ready = ranked[..max].iter().map(|r| r.1).collect();
        }
        let mut out = Vec::with_capacity(ready.len());
        for p in ready {
            s.wanted.remove(&p);
            if let Some(c) = s.finals.remove(&p) {
                s.delivered.insert(p);
                s.probed.remove(&p);
                out.push(c);
            }
        }
        drop(s);
        for c in &out {
            self.note_loaded(c);
        }
        out
    }

    // Notes the biomes of a chunk the game now holds and the blocks of an old one.
    fn note_loaded(&self, c: &Chunk) {
        if let Some(st) = self.inner.storage.get() {
            st.chunks.set_loaded_biomes(c.pos, Some(c.column_biomes()));
            if let Some(h) = HeldOld::of(c) {
                st.chunks
                    .set_held_old(c.pos, Some((c.border_edits(), Arc::new(h))));
            }
        }
    }

    /// Where chunks and generation state are saved.
    pub fn set_storage(&self, chunks: Arc<ChunkStorage>, time: Arc<AtomicI64>) {
        let saved = chunks.clone();
        if self.inner.storage.set(Storage { chunks, time }).is_ok() {
            self.inner
                .structures()
                .set_saved_starts(Arc::new(move |pos| saved_starts(&saved, pos)));
        }
    }

    /// Saved entities of a chunk that poll just delivered.
    pub fn take_entities(&self, pos: ChunkPos) -> Vec<Compound> {
        self.inner
            .state
            .lock()
            .entities
            .remove(&pos)
            .unwrap_or_default()
    }

    /// Tells the pipeline the game unloaded a chunk after saving it.
    pub fn release(&self, chunk: &Chunk) {
        let mut s = self.inner.state.lock();
        s.delivered.remove(&chunk.pos);
        s.probed.remove(&chunk.pos);
        // Neighbours still waiting for light see the blocks as the game left them.
        if let Some(b) = s.blocks.get_mut(&chunk.pos) {
            *b = Arc::new(chunk.sections.clone());
        }
        drop(s);
        // Vanilla forgets the blending data of an unloaded chunk and samples it again from the save.
        if chunk.meta.blending_data.is_some() {
            self.inner.old.lock().remove(&chunk.pos);
        }
    }

    /// Takes back a chunk so a later request delivers it again.
    pub fn store(&self, chunk: Chunk) {
        let mut s = self.inner.state.lock();
        s.delivered.remove(&chunk.pos);
        // Neighbours still waiting for light see the blocks as the game left them.
        if let Some(b) = s.blocks.get_mut(&chunk.pos) {
            *b = Arc::new(chunk.sections.clone());
        }
        s.finals.insert(chunk.pos, chunk);
    }

    /// Blocks until a chunk is finished and returns it.
    pub fn generate_now(&self, pos: ChunkPos, serve: &mut impl Serve) -> Chunk {
        let mut s = self.inner.state.lock();
        s.delivered.remove(&pos);
        s.wanted.insert(pos);
        s.pending.insert(pos);
        self.schedule(&mut s);
        loop {
            if let Some(c) = s.finals.remove(&pos) {
                s.wanted.remove(&pos);
                s.delivered.insert(pos);
                drop(s);
                self.note_loaded(&c);
                return c;
            }
            if let Some(why) = self.inner.failure.get() {
                self.inner.told.store(true, Ordering::Relaxed);
                drop(s);
                panic!(
                    "the chunk {} {} could not be generated: {why}",
                    pos.x, pos.z
                );
            }
            self.nap(&mut s, serve);
        }
    }

    // Sleeps until something changed or does what a worker asked for without the lock.
    fn nap(&self, s: &mut MutexGuard<'_, State>, serve: &mut impl Serve) {
        if serve.asked() {
            MutexGuard::unlocked(s, || serve.run());
        } else {
            self.inner.done.wait_for(s, NAP);
        }
    }

    /// Wakes the thread that waits for this pipeline.
    pub fn nudge(&self) {
        // The lock keeps the call from falling between a look and the sleep after it.
        drop(self.inner.state.lock());
        self.inner.done.notify_all();
    }

    /// Drops requests and spare terrain outside the area still needed.
    pub fn prune(&self, keep: impl Fn(ChunkPos) -> bool) {
        let mut state = self.inner.state.lock();
        let s = &mut *state;
        s.wanted.retain(|p| keep(*p));
        s.pending.retain(|p| keep(*p));
        // Terrain that no decoration touched yet can be made again later without changes.
        let decorated = std::mem::take(&mut s.decorated);
        let dirty = std::mem::take(&mut s.dirty);
        let persisted = self.inner.storage.get().is_some();
        // State that reached the disk is read back when needed with saving on.
        s.terrain.retain(|p, slot| {
            keep(*p)
                || !matches!(slot, Slot::Ready(_))
                || if persisted {
                    dirty.contains(p)
                } else {
                    square(*p, 1).any(|c| decorated.contains(&c))
                }
        });
        s.decorated = decorated;
        s.dirty = dirty;
        s.delivered.retain(|p| keep(*p));
        s.probed.retain(|p| keep(*p));
        let (finals, unlit) = (&s.finals, &s.unlit);
        s.entities
            .retain(|p, _| keep(*p) || finals.contains_key(p) || unlit.contains_key(p));
        // Ores vanish with the copy they landed in.
        s.landed.retain(|p, _| s.terrain.contains_key(p));
        let terrain = &s.terrain;
        self.inner
            .noise
            .lock()
            .retain(|p, _| keep(*p) || terrain.contains_key(p));
        // Blending data of a chunk the game holds stays like that of a loaded vanilla chunk.
        let held: Set<ChunkPos> = self
            .inner
            .storage
            .get()
            .map(|st| st.chunks.held_old_list().into_iter().map(|h| h.0).collect())
            .unwrap_or_default();
        self.inner
            .old
            .lock()
            .retain(|p, _| keep(*p) || held.contains(p));
        self.inner
            .proto
            .lock()
            .retain(|p, _| keep(*p) || terrain.contains_key(p));
        let work: Vec<ChunkPos> = s.wanted.iter().chain(s.terrain.keys()).copied().collect();
        self.inner
            .starts
            .trim(work.iter().copied(), |p| s.decorated.contains(&p));
        drop(state);
        self.inner.structures().trim_shared(work);
    }

    /// Queues the generation state that changed since the last save.
    pub fn save_frontier(&self) {
        let Some(st) = self.inner.storage.get() else {
            return;
        };
        let jobs: Vec<(ChunkPos, PackedTerrain, bool)> = {
            let mut s = self.inner.state.lock();
            let dirty: Vec<ChunkPos> = s.dirty.iter().copied().collect();
            let mut out = Vec::new();
            for p in dirty {
                // A chunk lent to a running decoration stays dirty for the next save.
                if let Some(Slot::Ready(t)) = s.terrain.get(&p) {
                    out.push((p, t.clone(), s.decorated.contains(&p)));
                    s.dirty.remove(&p);
                } else if !matches!(s.terrain.get(&p), Some(Slot::Busy)) {
                    s.dirty.remove(&p);
                }
            }
            out
        };
        for (pos, packed, decorated) in jobs {
            let chunks = st.chunks.clone();
            let time = st.time.clone();
            self.inner.jobs.fetch_add(1, Ordering::Relaxed);
            let me = self.clone();
            let save = move || {
                let t = packed.unpack();
                // Chunks before decoration keep the noise biomes their noise biomes step made.
                let noise = t
                    .noise_biomes
                    .as_ref()
                    .filter(|_| !decorated)
                    .map(|n| n.to_vec());
                let meta = me.inner.proto.lock().get(&pos).cloned().unwrap_or_default();
                let data = ProtoData {
                    pos,
                    decorated,
                    min_y: t.blocks.blocks.min_y,
                    states: t.blocks.blocks.states,
                    world_surface: t.blocks.world_surface_wg,
                    ocean_floor: t.blocks.ocean_floor_wg,
                    biomes: t.biomes.as_ref().clone(),
                    noise_biomes: noise,
                    blending_data: meta.blending,
                    post_processing: t.post,
                    retrogen: meta.retrogen,
                    structures: structure_references(&me.inner.structures(), pos, &meta.structures),
                    content: meta.content,
                };
                chunks.save_raw(pos, write_proto(&data, time.load(Ordering::Relaxed)));
                me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
                me.inner.done.notify_all();
            };
            let me = self.clone();
            self.inner.pool.spawn(move || me.attempt(save));
        }
    }

    /// Stops generating and does what the last workers ask for.
    pub fn finish(&self, serve: &mut impl Serve) {
        let Some(st) = self.inner.storage.get() else {
            return;
        };
        {
            let mut s = self.inner.state.lock();
            s.wanted.clear();
            s.pending.clear();
            while self.open_jobs() > 0 {
                self.nap(&mut s, serve);
            }
        }
        self.save_frontier();
        {
            let mut s = self.inner.state.lock();
            while self.open_jobs() > 0 {
                self.nap(&mut s, serve);
            }
            // Finished chunks nobody took still hold generation work.
            let time = st.time.load(Ordering::Relaxed);
            let dim = self.inner.dim;
            let s = &mut *s;
            for c in s.finals.values_mut().chain(s.unlit.values_mut()) {
                c.dim = dim;
                st.chunks.save_chunk(magnetite_anvil::snapshot(c, time));
                if let Some(e) = s.entities.remove(&c.pos) {
                    st.chunks.save_entities(c.pos, e);
                }
            }
        }
    }

    /// Chunks decorated so far.
    pub fn decorated(&self) -> HashSet<ChunkPos> {
        self.inner.state.lock().decorated.iter().copied().collect()
    }

    /// Decoration jobs this pipeline ran.
    pub fn decoration_jobs(&self) -> usize {
        self.inner.decorations.load(Ordering::Relaxed)
    }

    /// Current counts.
    pub fn stats(&self) -> GenStats {
        let s = self.inner.state.lock();
        GenStats {
            terrain: s.terrain.len(),
            wanted: s.wanted.len(),
            jobs: self.inner.jobs.load(Ordering::Relaxed),
            terrain_bytes: s
                .terrain
                .values()
                .map(|t| match t {
                    Slot::Ready(p) => p.heap_bytes(),
                    _ => 0,
                })
                .sum(),
        }
    }

    // Starts every job whose inputs became ready.
    fn schedule(&self, s: &mut State) {
        let storage = self.inner.storage.get();
        let pending = std::mem::take(&mut s.pending);
        for w in pending {
            if !s.wanted.contains(&w) || s.finals.contains_key(&w) {
                continue;
            }
            // A saved chunk is read before anything is generated for it.
            if storage.is_some() && !s.probed.contains(&w) {
                // Generation state in memory is newer than the save.
                let held = !s.disk_full.contains(&w)
                    && (s.terrain.contains_key(&w) || s.unlit.contains_key(&w));
                if !held {
                    if s.probing.insert(w) {
                        self.spawn_probe(w);
                    }
                    continue;
                }
                if matches!(s.terrain.get(&w), Some(Slot::Pending)) {
                    continue;
                }
                s.probed.insert(w);
            }
            // Light needs the eight neighbours final.
            for center in square(w, 2) {
                if s.decorated.contains(&center) || s.decorating.contains(&center) {
                    continue;
                }
                // The disk check of a chunk also brings its terrain.
                if s.probing.contains(&center) {
                    continue;
                }
                // Saved state tells whether the chunk was decorated.
                if let Some(st) = storage
                    && !s.terrain.contains_key(&center)
                    && st.chunks.exists(center)
                {
                    s.terrain.insert(center, Slot::Pending);
                    self.spawn_terrain(center, false);
                    continue;
                }
                let mut ready = true;
                for t in square(center, 1) {
                    match s.terrain.get(&t) {
                        Some(Slot::Ready(_)) => {}
                        Some(_) => ready = false,
                        None if s.probing.contains(&t) => ready = false,
                        None => {
                            ready = false;
                            s.terrain.insert(t, Slot::Pending);
                            self.spawn_terrain(t, true);
                        }
                    }
                }
                if ready {
                    let nine: Vec<PackedTerrain> = square(center, 1)
                        .map(|t| match s.terrain.insert(t, Slot::Busy) {
                            Some(Slot::Ready(tc)) => tc,
                            _ => unreachable!("checked ready above"),
                        })
                        .collect();
                    s.decorating.insert(center);
                    self.spawn_decoration(center, nine);
                }
            }
            // A saved chunk whose whole square is decorated needs no decoration to become final.
            for p in square(w, 1) {
                if s.decorated.contains(&p)
                    && !s.disk_full.contains(&p)
                    && matches!(s.terrain.get(&p), Some(Slot::Ready(_)))
                    && square(p, 1).all(|c| s.decorated.contains(&c))
                    && let Some(Slot::Ready(t)) = s.terrain.insert(p, Slot::Busy)
                {
                    self.spawn_complete(p, t);
                }
            }
            if s.unlit.contains_key(&w) && !s.lighting.contains(&w) {
                let missing: Vec<ChunkPos> =
                    square(w, 1).filter(|p| !s.blocks.contains_key(p)).collect();
                if missing.is_empty() {
                    let chunk = s.unlit.remove(&w).expect("checked above");
                    let blocks: Vec<Arc<Vec<Section>>> =
                        square(w, 1).map(|p| s.blocks[&p].clone()).collect();
                    let masks: Vec<BitMask> = square(w, 2)
                        .map(|p| s.masks.get(&p).copied().unwrap_or_default())
                        .collect();
                    s.lighting.insert(w);
                    self.spawn_light(chunk, blocks, masks);
                } else if storage.is_some() {
                    // Neighbours that are complete on disk lend their blocks.
                    for p in missing {
                        if s.disk_full.contains(&p) && s.loading_blocks.insert(p) {
                            self.spawn_disk_blocks(p);
                        }
                    }
                }
            }
        }
    }

    // Gives a chunk past its last decoration everything beside its blocks.
    fn complete(&self, chunk: &mut Chunk) -> Vec<Compound> {
        let pos = chunk.pos;
        let meta = self.inner.proto.lock().remove(&pos).unwrap_or_default();
        chunk.meta.structures =
            structure_references(&self.inner.structures(), pos, &meta.structures);
        let storage = self.inner.storage.get();
        let time = storage.map_or(0, |st| st.time.load(Ordering::Relaxed));
        let mut entities = meta.content.fill(chunk, time);
        // Entities of a chunk that was complete in an older version are saved apart from it.
        if let Some(st) = storage {
            entities.extend(st.chunks.load_entities(pos).unwrap_or_default());
        }
        chunk.meta.blending_data = meta.blending;
        chunk.generated = !meta.upgrading;
        chunk.dim = self.inner.dim;
        // Finished chunks replace the saved generation state once they are saved.
        chunk.unsaved = true;
        entities
    }

    // Completes a saved chunk whose whole square was decorated before.
    fn spawn_complete(&self, pos: ChunkPos, terrain: PackedTerrain) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(pos, 4.0, move || {
            let g = &me.inner.generator;
            let mut chunk = g.chunk_from_terrain(pos, terrain.unpack());
            let entities = me.complete(&mut chunk);
            let blocks = Arc::new(chunk.sections.clone());
            let mask = section_mask(&chunk.sections);
            let mut s = me.inner.state.lock();
            s.finish(chunk, blocks, mask, entities);
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            // Light of the chunks around reads the blocks.
            s.touch(pos, 4);
            me.schedule(&mut s);
            me.inner.done.notify_all();
        });
    }

    // Reads what the disk holds for a chunk.
    fn read_disk(&self, pos: ChunkPos, want_chunk: bool) -> Disk {
        let Some(st) = self.inner.storage.get() else {
            return Disk::Nothing;
        };
        let tag = match st.chunks.load_raw(pos) {
            Ok(Some(t)) => t,
            Ok(None) => return Disk::Nothing,
            Err(_) => return Disk::Nothing,
        };
        let g = &self.inner.generator;
        let (min_y, height) = (g.min_y(), g.height());
        // Chunks saved before block biomes read the noise biomes around them.
        let neighbour = |p: ChunkPos| Some(self.neighbour_noise(p).to_vec());
        let upgrade = BiomeUpgrade {
            zoom_seed: g.zoom_seed(),
            neighbour: &neighbour,
        };
        // Vanilla decorates around a chunk of an older version before it completes it again.
        let complete =
            !is_upgrading(&tag) || (below_zero_of(&tag).is_none() && st.chunks.is_surrounded(pos));
        match stage_of(&tag) {
            Some(Stage::Full) if complete && !want_chunk => Disk::Full(None, Vec::new()),
            Some(Stage::Full) if complete => {
                let time = st.time.load(Ordering::Relaxed);
                match read_chunk_in(&tag, pos, time, self.inner.dim, &upgrade) {
                    Ok(chunk) => {
                        st.chunks.trust(pos);
                        let ents = st.chunks.load_entities(pos).unwrap_or_default();
                        Disk::Full(Some(Box::new(chunk)), ents)
                    }
                    Err(e) => {
                        tracing::warn!(
                            "chunk {} {} is corrupt, generating it again: {e}",
                            pos.x,
                            pos.z
                        );
                        st.chunks.set_aside(pos, &tag);
                        Disk::Nothing
                    }
                }
            }
            Some(stage) => match read_proto(&tag, (pos, self.inner.dim), min_y, height, &upgrade) {
                Ok(mut p) => {
                    st.chunks.trust(pos);
                    let below = below_zero_of(&tag);
                    let meta = ProtoMeta {
                        upgrading: p.spawned(),
                        blending: p.blending_data.take(),
                        retrogen: p.retrogen.take(),
                        cap: below.as_ref().is_some_and(|b| b.caps_writes),
                        structures: std::mem::take(&mut p.structures),
                        content: std::mem::take(&mut p.content),
                    };
                    self.inner.proto.lock().insert(pos, meta);
                    if stage == Stage::BelowZero
                        && let Some(b) = below
                    {
                        let t = self.below_zero_terrain(pos, p, &b);
                        let mask = states_mask(&t.blocks.blocks.states);
                        return Disk::Proto(PackedTerrain::pack(&t), false, mask);
                    }
                    let mask = states_mask(&p.states);
                    let noise = p.noise_biomes.map(Arc::new);
                    if let Some(n) = &noise {
                        self.inner.noise.lock().insert(pos, n.clone());
                    }
                    let t = TerrainChunk {
                        blocks: TerrainBlocks {
                            blocks: NoiseBlocks {
                                min_y: p.min_y,
                                height: (p.states.len() / 256) as i32,
                                states: p.states,
                            },
                            world_surface_wg: p.world_surface,
                            ocean_floor_wg: p.ocean_floor,
                        },
                        biomes: Arc::new(p.biomes),
                        noise_biomes: noise,
                        post: p.post_processing,
                    };
                    // A full chunk of an older version has its features.
                    let decorated = matches!(stage, Stage::Decorated | Stage::Full);
                    Disk::Proto(PackedTerrain::pack(&t), decorated, mask)
                }
                Err(e) => {
                    tracing::warn!(
                        "chunk {} {} is corrupt, generating it again: {e}",
                        pos.x,
                        pos.z
                    );
                    st.chunks.set_aside(pos, &tag);
                    Disk::Nothing
                }
            },
            None => {
                if magnetite_anvil::is_ancient(&tag) {
                    st.chunks.set_aside(pos, &tag);
                }
                Disk::Nothing
            }
        }
    }

    fn spawn_probe(&self, pos: ChunkPos) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(pos, 8.0, move || {
            let disk = me.read_disk(pos, true);
            let mut s = me.inner.state.lock();
            s.probing.remove(&pos);
            s.probed.insert(pos);
            match disk {
                Disk::Nothing => {}
                Disk::Full(chunk, ents) => {
                    s.disk_full.insert(pos);
                    s.decorated.insert(pos);
                    if let Some(mut chunk) = chunk {
                        if let Some(l) = s.landed.remove(&pos) {
                            land(&mut chunk, l);
                        }
                        s.entities.insert(pos, ents);
                        s.finals.insert(pos, *chunk);
                    }
                }
                Disk::Proto(t, decorated, mask) => {
                    if let std::collections::hash_map::Entry::Vacant(e) = s.terrain.entry(pos) {
                        e.insert(Slot::Ready(t));
                        s.masks.insert(pos, mask);
                        if decorated {
                            s.decorated.insert(pos);
                        }
                    }
                }
            }
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            // The probe changes state that wanted chunks up to three away read.
            s.touch(pos, 3);
            me.schedule(&mut s);
            me.inner.done.notify_all();
        });
    }

    // Loads the blocks of a complete saved chunk so a neighbour can be lit.
    fn spawn_disk_blocks(&self, pos: ChunkPos) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(pos, 8.0, move || {
            let disk = me.read_disk(pos, true);
            let mut s = me.inner.state.lock();
            s.loading_blocks.remove(&pos);
            if let Disk::Full(Some(chunk), _) = disk {
                s.masks.insert(pos, section_mask(&chunk.sections));
                s.blocks.insert(pos, Arc::new(chunk.sections));
                s.disk_blocks.insert(pos);
                s.lit.insert(pos);
            }
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            s.touch(pos, 1);
            me.schedule(&mut s);
            me.inner.done.notify_all();
        });
    }

    fn spawn_light(&self, mut chunk: Chunk, blocks: Vec<Arc<Vec<Section>>>, masks: Vec<BitMask>) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(chunk.pos, 6.0, move || {
            let pos = chunk.pos;
            let n = Neighbourhood {
                center: pos,
                min_y: chunk.min_y(),
                blocks: std::array::from_fn(|i| Some(blocks[i].as_slice())),
                masks: std::array::from_fn(|i| masks[i]),
            };
            chunk.light = light_chunk(&n);
            drop(blocks);
            let mut s = me.inner.state.lock();
            s.lighting.remove(&pos);
            s.lit.insert(pos);
            s.finals.insert(pos, chunk);
            for p in square(pos, 1) {
                if square(p, 1).all(|q| s.lit.contains(&q)) {
                    s.blocks.remove(&p);
                }
            }
            // A lit chunk unblocks no other job.
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            me.inner.done.notify_all();
        });
    }

    // Terrain for a chunk. A complete chunk is only noted as decorated.
    fn spawn_terrain(&self, pos: ChunkPos, need_terrain: bool) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(pos, 0.0, move || {
            let mut saved = None;
            match me.read_disk(pos, need_terrain) {
                Disk::Full(chunk, _) => {
                    let mut s = me.inner.state.lock();
                    s.decorated.insert(pos);
                    s.disk_full.insert(pos);
                    if !need_terrain {
                        s.terrain.remove(&pos);
                        me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
                        s.touch(pos, 3);
                        me.schedule(&mut s);
                        return;
                    }
                    drop(s);
                    // Decoration next to a complete chunk reads its saved blocks.
                    saved = chunk.map(|c| {
                        let t = full_terrain(&c);
                        let mask = states_mask(&t.blocks.blocks.states);
                        (PackedTerrain::pack(&t), true, mask)
                    });
                }
                Disk::Proto(t, decorated, mask) => saved = Some((t, decorated, mask)),
                Disk::Nothing => {}
            }
            let (t, decorated, mask) = saved.unwrap_or_else(|| {
                let t = me.terrain(pos);
                let mask = states_mask(&t.blocks.blocks.states);
                let r = (PackedTerrain::pack(&t), false, mask);
                magnetite_worldgen::pool::recycle(t.blocks.blocks.states);
                r
            });
            let mut s = me.inner.state.lock();
            s.masks.insert(pos, mask);
            if decorated {
                s.decorated.insert(pos);
            }
            s.terrain.insert(pos, Slot::Ready(t));
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            // Wanted chunks up to three away read this terrain through their decoration squares.
            s.touch(pos, 3);
            me.schedule(&mut s);
        });
    }

    // Leaves and fluids at the edges of a decorated old chunk that vanilla updates once it ticks.
    fn border_ticks(
        &self,
        center: ChunkPos,
        region: &magnetite_worldgen::DecoratedRegion,
    ) -> Option<Vec<[i32; 3]>> {
        let info = self.old_info(center)?;
        let data = BlendingData::new(info.min_section, info.max_section, None);
        let old = [(0, -1), (1, 0), (0, 1), (-1, 0)].map(|(dx, dz)| {
            self.old_info(ChunkPos::new(center.x + dx, center.z + dz))
                .is_some()
        });
        let chunk = StatesChunk {
            states: region.states(0, 0),
            min_y: self.inner.generator.min_y(),
        };
        let ticks = border_ticks(&chunk, &data, old);
        Some(
            ticks
                .into_iter()
                .map(|(x, y, z)| [center.x * 16 + x, y, center.z * 16 + z])
                .collect(),
        )
    }

    // Saved blending data of a chunk.
    fn old_info(&self, pos: ChunkPos) -> Option<BlendingInfo> {
        let st = self.inner.storage.get();
        if let Some(h) = st.and_then(|st| st.chunks.held_old(pos)) {
            return Some(h.blending.clone());
        }
        if let Some(slot) = self.inner.old.lock().get(&pos) {
            return slot.info.clone();
        }
        let st = st?;
        let info = if st.chunks.exists(pos) && st.chunks.is_old_chunk_around(pos, 0) {
            st.chunks
                .load_raw(pos)
                .ok()
                .flatten()
                .and_then(|t| blending_of(&t, self.inner.dim))
        } else {
            None
        };
        self.inner.old.lock().entry(pos).or_default().info = info.clone();
        info
    }

    // Blending data of an old chunk sampled once from its current blocks.
    fn blending_data(&self, pos: ChunkPos) -> Option<Arc<BlendingData>> {
        let info = self.old_info(pos).filter(|i| i.has_noise_biomes)?;
        if let Some(d) = self.inner.old.lock().get(&pos).and_then(|s| s.data.clone()) {
            return Some(d);
        }
        let st = self.inner.storage.get()?;
        let g = &self.inner.generator;
        let (min_y, height) = (g.min_y(), g.height());
        let mut new_sides = 0u8;
        for s in Side::ALL {
            let (dx, dz) = s.step();
            if self
                .old_info(ChunkPos::new(pos.x + dx, pos.z + dz))
                .is_none()
            {
                new_sides |= s.bit();
            }
        }
        let mut data =
            BlendingData::new(info.min_section, info.max_section, info.heights.as_deref());
        // A chunk the game holds is read as it is now like a live vanilla chunk.
        let held = st.chunks.held_old(pos).zip(st.chunks.loaded_biomes(pos));
        if let Some((blocks, biomes)) = &held {
            let view = HeldView {
                blocks,
                biomes,
                min_y,
                height,
            };
            data.calculate(&view, new_sides);
        } else {
            let tag = st.chunks.load_raw(pos).ok().flatten()?;
            let saved = read_old(&tag, self.inner.dim, min_y, height)?;
            let view = OldView {
                data: &saved,
                min_y,
                height,
            };
            data.calculate(&view, new_sides);
        }
        let data = Arc::new(data);
        let data = {
            let mut old = self.inner.old.lock();
            let slot = old.entry(pos).or_default();
            slot.info.get_or_insert(info);
            slot.data.get_or_insert(data).clone()
        };
        // A chunk still in generation saves the heights with its blending data like a vanilla proto chunk.
        if let Some(h) = data.saved_heights()
            && let Some(b) = self
                .inner
                .proto
                .lock()
                .get_mut(&pos)
                .and_then(|m| m.blending.as_mut())
        {
            magnetite_anvil::set_blend_heights(b, &h);
        }
        Some(data)
    }

    /// Heights blending found for a chunk from before blending.
    pub fn blend_heights(&self, pos: ChunkPos) -> Option<[f32; 16]> {
        self.inner
            .old
            .lock()
            .get(&pos)?
            .data
            .as_ref()?
            .saved_heights()
    }

    // The blender of a chunk.
    fn blender(&self, pos: ChunkPos) -> Option<Arc<Blender>> {
        Blender::of(pos, &Saved(self))
    }

    // Noise biomes the noise biomes step makes for a chunk.
    fn chunk_noise_biomes(&self, pos: ChunkPos) -> Arc<Vec<u32>> {
        if let Some(n) = self.inner.noise.lock().get(&pos) {
            return n.clone();
        }
        let n = self
            .inner
            .generator
            .blended_noise_biomes(pos, self.blender(pos).as_deref());
        self.inner.noise.lock().entry(pos).or_insert(n).clone()
    }

    // Noise biomes the vanilla biomes step reads from a chunk next to the one it upscales.
    fn neighbour_noise(&self, pos: ChunkPos) -> Arc<Vec<u32>> {
        let g = &self.inner.generator;
        let corners =
            |b: &ColumnBiomes| Arc::new(magnetite_anvil::corner_biomes(b, g.min_y(), g.height()));
        let st = self.inner.storage.get();
        // A chunk the game holds is complete.
        if let Some(b) = st.and_then(|st| st.chunks.loaded_biomes(pos)) {
            return corners(&b);
        }
        if let Some(n) = self.inner.noise.lock().get(&pos) {
            return n.clone();
        }
        let held = {
            let s = self.inner.state.lock();
            match (
                s.terrain.get(&pos),
                s.unlit.get(&pos).or_else(|| s.finals.get(&pos)),
            ) {
                (Some(Slot::Ready(t)), _) => Some(match t.noise_biomes() {
                    Some(n) => Err(n.clone()),
                    None => Ok(t.biomes().clone()),
                }),
                (_, Some(c)) => Some(Ok(Arc::new(c.column_biomes()))),
                _ => None,
            }
        };
        match held {
            Some(Err(n)) => return n,
            Some(Ok(b)) => return corners(&b),
            None => {}
        }
        if let Some(st) = st
            && st.chunks.exists(pos)
            && let Some(n) = st.chunks.neighbour_noise_biomes(pos, g.min_y(), g.height())
        {
            let n = Arc::new(n);
            return self.inner.noise.lock().entry(pos).or_insert(n).clone();
        }
        self.chunk_noise_biomes(pos)
    }

    // The vanilla retrogen of a chunk saved before the build height grew.
    fn below_zero_terrain(&self, pos: ChunkPos, p: ProtoData, below: &BelowZero) -> TerrainChunk {
        use magnetite_worldgen::retrogen;
        let g = &self.inner.generator;
        let min_y = g.min_y();
        let blender = self.blender(pos);
        let fresh = g.blended_noise_biomes(pos, blender.as_deref());
        let saved = p.noise_biomes.unwrap_or_else(|| fresh.to_vec());
        let noise = Arc::new(retrogen::noise_biomes(&saved, &fresh, min_y));
        self.inner.noise.lock().insert(pos, noise.clone());
        let own = noise.clone();
        let biomes = g.block_biomes_with(pos, &mut |q| {
            if q == pos {
                own.clone()
            } else {
                self.neighbour_noise(q)
            }
        });
        let input = TerrainInput {
            biomes: biomes.clone(),
            noise_biomes: noise.clone(),
            blender,
        };
        let fresh_terrain = g.terrain_chunk_from(pos, Some(&self.inner.structures()), input);
        let mut states = p.states;
        let (lo, hi) = retrogen::UPGRADE_HEIGHT;
        let from = ((lo.max(min_y) - min_y) * 256) as usize;
        let to = ((hi.max(min_y) - min_y) * 256) as usize;
        states[from..to].copy_from_slice(&fresh_terrain.blocks.blocks.states[from..to]);
        retrogen::replace_old_bedrock(&mut states, min_y);
        retrogen::bedrock_mask(&mut states, min_y, &below.missing_bedrock);
        // The saved marks stay and the terrain step adds those it made below zero.
        let mut post = p.post_processing;
        post.extend(
            fresh_terrain
                .post
                .into_iter()
                .filter(|q| (lo..hi).contains(&q[1])),
        );
        TerrainChunk {
            blocks: TerrainBlocks::from_states(min_y, states),
            biomes,
            noise_biomes: Some(noise),
            post,
        }
    }

    // Noise biomes, block biomes and blender of a new chunk.
    fn terrain_input(&self, pos: ChunkPos) -> TerrainInput {
        let g = &self.inner.generator;
        let near_old = self
            .inner
            .storage
            .get()
            .is_some_and(|st| st.chunks.is_old_chunk_around(pos, HEIGHT_RANGE_CHUNKS + 1));
        let noise_biomes = self.chunk_noise_biomes(pos);
        let own = noise_biomes.clone();
        let biomes = g.block_biomes_with(pos, &mut |p| {
            if p == pos {
                own.clone()
            } else {
                self.neighbour_noise(p)
            }
        });
        TerrainInput {
            biomes,
            noise_biomes,
            blender: if near_old { self.blender(pos) } else { None },
        }
    }

    // Terrain of a new chunk.
    fn terrain(&self, pos: ChunkPos) -> TerrainChunk {
        let g = &self.inner.generator;
        let input = self.terrain_input(pos);
        let Some(stages) = self.inner.stages.as_ref().filter(|s| !s.populate_only()) else {
            return g.terrain_chunk_from(pos, Some(&self.inner.structures()), input);
        };
        let plan = stages.plan(pos);
        let stage_plan = magnetite_worldgen::generator::StagePlan {
            noise: plan.noise,
            surface: plan.surface,
            carvers: plan.carvers,
        };
        let min_y = g.min_y();
        let sg = &self.inner.structures();
        g.terrain_chunk_hooked(pos, stage_plan, sg, input, &mut |steps, states, biomes| {
            stages.terrain(pos, steps, min_y, states, biomes)
        })
    }

    // Decorates a center chunk.
    fn decorate(
        &self,
        center: ChunkPos,
        nine: Vec<TerrainChunk>,
        complete: [bool; 9],
    ) -> Result<magnetite_worldgen::DecoratedRegion, String> {
        let g = &self.inner.generator;
        // A chunk that still upgrades keeps every write of its decoration below zero.
        let cap = self
            .inner
            .proto
            .lock()
            .get(&center)
            .is_some_and(|m| m.cap)
            .then_some(magnetite_worldgen::retrogen::UPGRADE_HEIGHT);
        let limits = WriteLimits { cap, complete };
        let structures = &self.inner.structures();
        let structures = Some(structures);
        let Some(stages) = &self.inner.stages else {
            let region = g.decorate_limited(center, nine, structures, limits)?;
            self.keep_content(center, &region);
            return Ok(region);
        };
        let mut region = if stages.populate_only() || stages.plan(center).decorations {
            g.decorate_limited(center, nine, structures, limits)?
        } else {
            g.undecorated(center, nine)?
        };
        // Populators see and change what the chunks hold so far.
        self.keep_content(center, &region);
        let mut content: Vec<ProtoContent> = {
            let proto = self.inner.proto.lock();
            let held = |p| proto.get(&p).map(|m| m.content.clone());
            square(center, 1)
                .map(|p| held(p).unwrap_or_default())
                .collect()
        };
        let (states, biomes) = region.tiles_mut();
        let grown = stages.populate(center, g.min_y(), states, biomes, &mut content);
        let mut proto = self.inner.proto.lock();
        for ((p, new), full) in square(center, 1).zip(content).zip(complete) {
            if !full && (proto.contains_key(&p) || !new.is_empty()) {
                proto.entry(p).or_default().content = new;
            }
        }
        drop(proto);
        region.mark_changed(grown.changed);
        region.add_ticks(grown.ticks);
        Ok(region)
    }

    // Keeps the block entities and entities a decoration placed until their chunks are complete.
    fn keep_content(&self, center: ChunkPos, region: &magnetite_worldgen::DecoratedRegion) {
        let mut proto = self.inner.proto.lock();
        for p in square(center, 1) {
            let (dx, dz) = (p.x - center.x, p.z - center.z);
            let placed = region.block_entities(dx, dz);
            let spawned = region.entities(dx, dz);
            if placed.is_empty() && spawned.is_empty() {
                continue;
            }
            let content = &mut proto.entry(p).or_default().content;
            for b in placed {
                content.put_block_entity(b.nbt.clone());
            }
            content.entities.extend(spawned.iter().map(|e| e.to_nbt()));
        }
    }

    // Keeps the ticks a decoration and its populators asked for.
    fn keep_ticks(&self, center: ChunkPos, region: &magnetite_worldgen::DecoratedRegion) {
        let mut proto = self.inner.proto.lock();
        for p in square(center, 1) {
            let ticks = region.ticks(p.x - center.x, p.z - center.z);
            if ticks.is_empty() {
                continue;
            }
            let content = &mut proto.entry(p).or_default().content;
            for fluid in [false, true] {
                let of_kind = ticks.iter().filter(|t| t.fluid == fluid);
                content.schedule(fluid, of_kind.map(|t| (t.pos, t.kind, t.priority)));
            }
        }
    }

    /// Ores that landed in chunks the game holds since the last call.
    pub fn take_ores(&self) -> Vec<(ChunkPos, Ores)> {
        std::mem::take(&mut self.inner.state.lock().sent_ores)
    }

    fn spawn_decoration(&self, center: ChunkPos, nine: Vec<PackedTerrain>) {
        self.inner.decorations.fetch_add(1, Ordering::Relaxed);
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(center, 3.0, move || {
            let g = &me.inner.generator;
            let mut originals: Vec<Option<PackedTerrain>> = nine.into_iter().map(Some).collect();
            let nine: Vec<TerrainChunk> = originals
                .iter()
                .flatten()
                .map(PackedTerrain::unpack)
                .collect();
            // Heightmaps and biomes are fixed after the terrain stage.
            let kept: Vec<_> = nine
                .iter()
                .map(|t| {
                    (
                        t.blocks.world_surface_wg.clone(),
                        t.blocks.ocean_floor_wg.clone(),
                        t.biomes.clone(),
                        t.blocks.blocks.min_y,
                        t.blocks.blocks.height,
                        t.noise_biomes.clone(),
                    )
                })
                .collect();
            // Complete chunks on disk only lend their blocks.
            let full: [bool; 9] = {
                let s = me.inner.state.lock();
                let mut around = square(center, 1);
                std::array::from_fn(|_| around.next().is_some_and(|p| s.disk_full.contains(&p)))
            };
            let mut region = me.decorate(center, nine, full);
            if let Ok(r) = &mut region
                && let Some(ticks) = me.border_ticks(center, r)
            {
                r.add_post(0, 0, ticks);
            }
            // Plugin populators may change biomes.
            let kept: Vec<_> = kept
                .into_iter()
                .enumerate()
                .map(|(i, mut k)| {
                    if let Ok(r) = &region {
                        k.2 = r.biomes((i % 3) as i32 - 1, (i / 3) as i32 - 1).clone();
                    }
                    k
                })
                .collect();
            let mut ores: Map<ChunkPos, Ores> = Map::default();
            if let Ok(r) = &region {
                me.keep_ticks(center, r);
                for (p, state) in r.landed() {
                    let pos = ChunkPos::new(p[0] >> 4, p[2] >> 4);
                    ores.entry(pos).or_default().push((*p, *state));
                }
            }
            let masks: Vec<Option<BitMask>> = square(center, 1)
                .enumerate()
                .map(|(i, p)| {
                    let (dx, dz) = (p.x - center.x, p.z - center.z);
                    region
                        .as_ref()
                        .ok()
                        .filter(|r| !full[i] && r.changed(dx, dz))
                        .map(|r| states_mask(r.states(dx, dz)))
                })
                .collect();
            // Lent chunks stay busy until written back.
            me.inner.noise.lock().remove(&center);
            let finals: Vec<bool> = {
                let mut s = me.inner.state.lock();
                s.decorating.remove(&center);
                s.decorated.insert(center);
                square(center, 1)
                    .enumerate()
                    .map(|(i, p)| !full[i] && square(p, 1).all(|c| s.decorated.contains(&c)))
                    .collect()
            };
            // Packing and chunk building run outside the lock.
            let backs: Vec<WriteBack> = square(center, 1)
                .zip(kept)
                .enumerate()
                .map(|(i, (pos, (ws, of, biomes, min_y, height, noise)))| {
                    let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
                    if full[i]
                        && let Some(t) = originals[i].take()
                    {
                        // Ores stay in the lent copy.
                        WriteBack::Same(match ores.get(&pos) {
                            Some(list) => with_ores(&t, list),
                            None => t,
                        })
                    } else if finals[i] {
                        let mut chunk = match &mut region {
                            Ok(r) => r.take_chunk(g, dx, dz),
                            Err(_) => g.generate_terrain(pos),
                        };
                        let entities = me.complete(&mut chunk);
                        let blocks = Arc::new(chunk.sections.clone());
                        let mask = section_mask(&chunk.sections);
                        WriteBack::Final(Box::new(chunk), blocks, mask, entities)
                    } else if i != 4
                        && let Some(o) = &originals[i]
                        && region.as_ref().is_ok_and(|r| {
                            !r.changed(dx, dz) && r.post(dx, dz).len() == o.post().len()
                        })
                    {
                        WriteBack::Same(originals[i].take().expect("checked above"))
                    } else {
                        // The decorated center drops its noise biomes.
                        let noise = if i == 4 { None } else { noise };
                        let (states, post) = match &mut region {
                            Ok(r) => (r.states(dx, dz).to_vec(), r.take_post(dx, dz)),
                            Err(_) => (Vec::new(), Vec::new()),
                        };
                        let tc = TerrainChunk {
                            blocks: TerrainBlocks {
                                blocks: NoiseBlocks {
                                    min_y,
                                    height,
                                    states,
                                },
                                world_surface_wg: ws,
                                ocean_floor_wg: of,
                            },
                            biomes,
                            noise_biomes: noise,
                            post,
                        };
                        WriteBack::Terrain(PackedTerrain::pack(&tc))
                    }
                })
                .collect();
            let mut s = me.inner.state.lock();
            for (pos, list) in ores {
                if let Some(c) = s.finals.get_mut(&pos) {
                    land(c, list);
                } else if s.delivered.contains(&pos) {
                    s.sent_ores.push((pos, list));
                } else {
                    s.landed.entry(pos).or_default().extend(list);
                }
            }
            for (i, (pos, back)) in square(center, 1).zip(backs).enumerate() {
                if let Some(m) = masks[i] {
                    s.masks.insert(pos, m);
                }
                match back {
                    WriteBack::Terrain(t) => {
                        s.terrain.insert(pos, Slot::Ready(t));
                        s.dirty.insert(pos);
                    }
                    WriteBack::Same(t) => {
                        s.terrain.insert(pos, Slot::Ready(t));
                    }
                    WriteBack::Final(chunk, blocks, mask, entities) => {
                        s.finish(*chunk, blocks, mask, entities);
                    }
                }
            }
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            // The square changed terrain.
            s.touch(center, 4);
            me.schedule(&mut s);
            me.inner.done.notify_all();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_worldgen::shape::GenTick;
    use std::sync::mpsc;
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    // An old chunk of stone up to a top y with blending data.
    fn old_stone(pos: ChunkPos, top: i32) -> Chunk {
        let mut c = Chunk::with_height(pos, 0, -64, 384);
        let stone = state("minecraft:stone");
        for y in -64..=top {
            for z in 0..16 {
                for x in 0..16 {
                    c.set_block(x, y, z, stone);
                }
            }
        }
        let mut blending = Compound::new();
        blending.insert("min_section".into(), magnetite_nbt::Tag::Int(-4));
        blending.insert("max_section".into(), magnetite_nbt::Tag::Int(20));
        c.meta.blending_data = Some(blending);
        c
    }

    #[test]
    fn blending_reads_held_old_chunks_as_they_are_now_and_keeps_their_heights() {
        let world = std::env::temp_dir().join(format!("magnetite-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&world);
        let storage = Arc::new(ChunkStorage::open(
            &world,
            magnetite_anvil::Compression::Zlib,
        ));
        let pos = ChunkPos::new(-1, 0);
        storage.save_chunk(magnetite_anvil::snapshot(&old_stone(pos, 63), 0));
        storage.flush();
        let g = ChunkGen::new(Dimension::Overworld, 12345, 1).unwrap();
        g.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        let calculated = |g: &ChunkGen| {
            let h = g.blend_heights(pos).expect("blending found heights");
            let found: Vec<f32> = h.into_iter().filter(|&v| v != f32::MAX).collect();
            assert!(!found.is_empty());
            found
        };
        // The game holds the chunk after a player built it up.
        let held = old_stone(pos, 99);
        let copy = HeldOld::of(&held).unwrap();
        storage.set_loaded_biomes(pos, Some(held.column_biomes()));
        storage.set_held_old(pos, Some((held.border_edits(), Arc::new(copy))));
        assert!(g.blending_data(pos).is_some());
        assert!(calculated(&g).iter().all(|&h| h == 99.0));
        // The heights go into the blending data the chunk saves.
        let mut saved = held.meta.blending_data.clone().unwrap();
        assert!(magnetite_anvil::set_blend_heights(
            &mut saved,
            &g.blend_heights(pos).unwrap()
        ));
        assert!(!magnetite_anvil::set_blend_heights(
            &mut saved,
            &g.blend_heights(pos).unwrap()
        ));
        // Blending samples the save again once the game lets it go.
        g.release(&held);
        storage.set_held_old(pos, None);
        storage.set_loaded_biomes(pos, None);
        assert!(g.blend_heights(pos).is_none());
        assert!(g.blending_data(pos).is_some());
        assert!(calculated(&g).iter().all(|&h| h == 63.0));
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn focus_changes_generation_order() {
        // One worker.
        let g = ChunkGen::new(Dimension::Overworld, 12345, 1).unwrap();
        let far = ChunkPos::new(400, 400);
        let near = ChunkPos::new(-400, -400);
        g.set_focus(&[(-400.0 * 16.0, -400.0 * 16.0, 0.0)]);
        g.request(far);
        g.request(near);
        let start = Instant::now();
        let first = loop {
            if let Some(c) = g.poll().first() {
                break c.pos;
            }
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "pipeline stalled"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(first, near);
    }

    #[test]
    fn capped_poll_hands_out_the_nearest_first() {
        let g = ChunkGen::new(Dimension::Overworld, 12345, 2).unwrap();
        let far = ChunkPos::new(300, 300);
        let near = ChunkPos::new(-300, -300);
        g.request(far);
        g.request(near);
        let start = Instant::now();
        while !(g.inner.state.lock().finals.contains_key(&far)
            && g.inner.state.lock().finals.contains_key(&near))
        {
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "pipeline stalled"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        g.set_focus(&[(-300.0 * 16.0, -300.0 * 16.0, 0.0)]);
        assert!(g.poll_up_to(0).is_empty());
        let first: Vec<ChunkPos> = g.poll_up_to(1).iter().map(|c| c.pos).collect();
        assert_eq!(first, [near]);
        let rest: Vec<ChunkPos> = g.poll_up_to(1).iter().map(|c| c.pos).collect();
        assert_eq!(rest, [far]);
        assert!(g.poll().is_empty());
    }

    #[test]
    fn priority_prefers_near_and_ahead() {
        // A player at the origin looking along positive z.
        let focus = [Focus {
            x: 0.0,
            z: 0.0,
            dx: 0.0,
            dz: 1.0,
        }];
        let p = |x, z| priority(ChunkPos::new(x, z), 0.0, &focus);
        assert!(p(0, 2) < p(0, 6));
        assert!(p(0, 4) < p(0, -4));
        assert!(p(3, 3) < p(3, -3));
        // Jobs that finish work already started go first at equal distance.
        assert!(
            priority(ChunkPos::new(0, 5), 6.0, &focus) < priority(ChunkPos::new(0, 5), 0.0, &focus)
        );
        // Without players only the bias and arrival order count.
        assert!(
            priority(ChunkPos::new(90, 90), 3.0, &[]) < priority(ChunkPos::new(0, 0), 0.0, &[])
        );
    }

    #[test]
    fn focus_index_matches_full_scan() {
        let mut seed = 99u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0
        };
        let focus: Vec<Focus> = (0..500)
            .map(|_| {
                let a = next() * 3.2;
                Focus {
                    x: next() * 300.0,
                    z: next() * 300.0,
                    dx: -a.sin(),
                    dz: a.cos(),
                }
            })
            .collect();
        let index = FocusIndex::new(focus.clone());
        for _ in 0..2000 {
            let pos = ChunkPos::new((next() * 400.0) as i32, (next() * 400.0) as i32);
            let bias = (next() + 1.0) * 4.0;
            assert_eq!(index.priority(pos, bias), priority(pos, bias, &focus));
        }
    }

    #[test]
    fn chunks_match_whole_region_generation() {
        let g = ChunkGen::new(Dimension::Overworld, 12345, 4).unwrap();
        let center = ChunkPos::new(3, -2);
        let start = Instant::now();
        for p in square(center, 1) {
            g.request(p);
        }
        let mut got: HashMap<ChunkPos, Chunk> = HashMap::new();
        while got.len() < 9 {
            for c in g.poll() {
                got.insert(c.pos, c);
            }
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "pipeline stalled"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // Every delivered chunk carries its light.
        assert!(
            got.values()
                .all(|c| c.light.lit && c.light.sources.len() == 256)
        );
        // The center has all neighbour writes.
        let c = &got[&center];
        let solid = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, z)))
            .filter(|&(x, z)| c.block(x, 40, z) != 0)
            .count();
        assert!(solid > 0, "terrain present");
        assert_eq!(g.stats().wanted, 0);
    }

    #[test]
    fn a_forgotten_generator_goes_with_its_last_job() {
        let g = cached_generator("forgotten-test", || {
            WorldGenerator::new(Dimension::Overworld, 77)
        })
        .unwrap();
        let left = Arc::downgrade(&g);
        let cg = ChunkGen::with_generator(g, 2, 0).unwrap();
        cg.request_all((0..6).map(|x| ChunkPos::new(x, 3)));
        forget_generator(cg.generator());
        cg.prune(|_| false);
        // Jobs still run without the pipeline.
        drop(cg);
        let start = Instant::now();
        while left.strong_count() > 0 {
            assert!(start.elapsed() < Duration::from_secs(120), "kept forever");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_pruned_pipeline_drops_its_starts_and_makes_them_again() {
        let near: Vec<ChunkPos> = (0..3).map(|x| ChunkPos::new(x, 0)).collect();
        let dir = std::env::temp_dir().join(format!("magnetite-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let new = || ChunkGen::new(Dimension::Overworld, 21, 2).unwrap();
        let (cg, plain) = (new(), new());
        let disk = ChunkStorage::open(&dir, magnetite_anvil::Compression::Zlib);
        cg.set_storage(Arc::new(disk), Arc::default());
        wait_for(&cg, &near[..2]);
        let start = Instant::now();
        // Terrain of running jobs still needs its starts.
        loop {
            cg.save_frontier();
            cg.prune(|_| false);
            let kept = cg.inner.starts.kept();
            if kept < 17 {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "{kept} kept");
            std::thread::sleep(Duration::from_millis(50));
        }
        let list = &near[2..];
        let (got, want) = (wait_for(&cg, list), wait_for(&plain, list));
        for p in list {
            assert_eq!(got[p].meta.structures, want[p].meta.structures);
        }
        drop(cg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spawn_is_dry_land() {
        let g = ChunkGen::new(Dimension::Overworld, 0, 2).unwrap();
        let [x, y, z] = g.spawn_point(false, &mut ());
        assert!(y > g.sea_level(), "spawn {x} {y} {z}");
        let pos = ChunkPos::new(x >> 4, z >> 4);
        // The spawn chunk was handed back.
        g.request(pos);
        let c = g
            .poll()
            .into_iter()
            .find(|c| c.pos == pos)
            .expect("stored spawn chunk");
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let below = c.block(lx, y - 1, lz);
        assert!(
            !magnetite_data::blocks::collision_boxes(below).is_empty(),
            "solid ground"
        );
        assert!(magnetite_data::blocks::collision_boxes(c.block(lx, y, lz)).is_empty());
    }

    use magnetite_worldgen::generator::steps;
    use std::sync::Mutex as StdMutex;

    fn state(name: &str) -> u32 {
        magnetite_data::blocks::default_state(name).unwrap()
    }

    fn stage_generator(seed: i64) -> Arc<WorldGenerator> {
        cached_generator(&format!("stages-test/{seed}"), || {
            WorldGenerator::new(Dimension::Overworld, seed)
        })
        .unwrap()
    }

    // Requests chunks and waits until all of them arrive.
    fn wait_for(g: &ChunkGen, list: &[ChunkPos]) -> HashMap<ChunkPos, Chunk> {
        g.request_all(list.iter().copied());
        let start = Instant::now();
        let mut got = HashMap::new();
        while got.len() < list.len() {
            for c in g.poll() {
                got.insert(c.pos, c);
            }
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "pipeline stalled"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        got
    }

    // A flat plugin world.
    #[derive(Default)]
    struct FlatStages {
        calls: StdMutex<Vec<(ChunkPos, u32)>>,
        populated: AtomicUsize,
    }

    impl Stages for FlatStages {
        fn plan(&self, _: ChunkPos) -> Plan {
            Plan {
                noise: false,
                surface: false,
                carvers: false,
                decorations: false,
            }
        }

        fn terrain(&self, pos: ChunkPos, s: u32, _: i32, states: &mut [u32], _: &mut ColumnBiomes) {
            self.calls.lock().unwrap().push((pos, s));
            if s & steps::NOISE != 0 {
                let layers = [
                    state("minecraft:bedrock"),
                    state("minecraft:dirt"),
                    state("minecraft:dirt"),
                    state("minecraft:grass_block"),
                ];
                for (y, l) in layers.into_iter().enumerate() {
                    states[y * 256..(y + 1) * 256].fill(l);
                }
            }
        }

        fn populate(
            &self,
            _: ChunkPos,
            _: i32,
            states: &mut [Vec<u32>],
            _: &mut [Arc<ColumnBiomes>],
            _: &mut [ProtoContent],
        ) -> Grown {
            self.populated.fetch_add(1, Ordering::Relaxed);
            states[4][(10 * 16 + 8) * 16 + 8] = state("minecraft:glowstone");
            Grown {
                changed: 1 << 4,
                ..Default::default()
            }
        }

        fn base_height(&self, _: i32, _: i32, _: HeightmapKind) -> Option<i32> {
            Some(-60)
        }
    }

    #[test]
    fn plugin_stages_replace_vanilla_terrain() {
        let stages = Arc::new(FlatStages::default());
        let g = ChunkGen::with_stages(stage_generator(77), 2, 0, stages.clone()).unwrap();
        let list: Vec<ChunkPos> = square(ChunkPos::new(5, -5), 1).collect();
        let got = wait_for(&g, &list);
        for c in got.values() {
            assert_eq!(c.block(3, -64, 3), state("minecraft:bedrock"));
            assert_eq!(c.block(3, -62, 3), state("minecraft:dirt"));
            assert_eq!(c.block(15, -61, 0), state("minecraft:grass_block"));
            assert_eq!(c.block(3, -60, 3), 0);
            assert_eq!(c.block(3, 40, 3), 0, "no vanilla noise");
            assert_eq!(c.block(8, -54, 8), state("minecraft:glowstone"));
            assert!(c.light.lit);
        }
        // Every chunk takes all steps in one call without vanilla stages in between.
        assert!(
            stages
                .calls
                .lock()
                .unwrap()
                .iter()
                .all(|&(_, s)| s == steps::NOISE | steps::SURFACE | steps::CAVES)
        );
        assert!(stages.populated.load(Ordering::Relaxed) >= 9);
        assert_eq!(g.spawn_point(false, &mut ()), [0, -60, 0]);
    }

    // Flat terrain whose populators need an answer from the waiting thread.
    #[derive(Default)]
    struct AskingStages {
        flat: FlatStages,
        desk: Arc<Desk>,
        gen_slot: OnceLock<ChunkGen>,
    }

    // Questions of the workers and how many got an answer.
    #[derive(Default)]
    struct Desk {
        questions: StdMutex<Vec<mpsc::Sender<ThreadId>>>,
        answered: AtomicUsize,
    }

    impl Serve for &Desk {
        fn asked(&self) -> bool {
            !self.questions.lock().unwrap().is_empty()
        }

        fn run(&mut self) {
            for q in std::mem::take(&mut *self.questions.lock().unwrap()) {
                q.send(std::thread::current().id()).unwrap();
                self.answered.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    impl Stages for AskingStages {
        fn plan(&self, pos: ChunkPos) -> Plan {
            self.flat.plan(pos)
        }

        fn terrain(
            &self,
            pos: ChunkPos,
            steps: u32,
            min_y: i32,
            states: &mut [u32],
            biomes: &mut ColumnBiomes,
        ) {
            self.flat.terrain(pos, steps, min_y, states, biomes);
        }

        fn populate(
            &self,
            _: ChunkPos,
            _: i32,
            _: &mut [Vec<u32>],
            _: &mut [Arc<ColumnBiomes>],
            _: &mut [ProtoContent],
        ) -> Grown {
            let (send, answer) = mpsc::channel();
            self.desk.questions.lock().unwrap().push(send);
            self.gen_slot.get().expect("the pipeline").nudge();
            let by = answer
                .recv_timeout(Duration::from_secs(30))
                .expect("the waiting thread answers");
            assert_ne!(by, std::thread::current().id());
            Grown::default()
        }

        fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
            self.flat.base_height(x, z, kind)
        }
    }

    #[test]
    fn a_thread_that_waits_for_a_chunk_answers_its_workers() {
        let stages = Arc::new(AskingStages::default());
        let g = ChunkGen::with_stages(stage_generator(79), 2, 0, stages.clone()).unwrap();
        assert!(stages.gen_slot.set(g.clone()).is_ok());
        let mut desk = &*stages.desk;
        let pos = ChunkPos::new(4, 7);
        let c = g.generate_now(pos, &mut desk);
        assert_eq!(c.pos, pos);
        assert_eq!(c.block(3, -64, 3), state("minecraft:bedrock"));
        assert!(stages.desk.answered.load(Ordering::Relaxed) >= 9);

        // Workers still get answers while the pipeline stops.
        let before = stages.desk.answered.load(Ordering::Relaxed);
        let (dir, storage) = test_world("asking");
        g.set_storage(storage, Arc::new(AtomicI64::new(0)));
        g.request(ChunkPos::new(40, 40));
        while !Serve::asked(&desk) {
            std::thread::yield_now();
        }
        g.finish(&mut desk);
        assert!(stages.desk.answered.load(Ordering::Relaxed) > before);
        drop(g);
        let _ = std::fs::remove_dir_all(dir);
    }

    // Keeps vanilla noise and surface.
    #[derive(Default)]
    struct GlassStages {
        calls: StdMutex<Vec<u32>>,
        saw_noise: AtomicUsize,
    }

    impl Stages for GlassStages {
        fn plan(&self, _: ChunkPos) -> Plan {
            Plan {
                noise: true,
                surface: true,
                carvers: false,
                decorations: false,
            }
        }

        fn terrain(
            &self,
            _: ChunkPos,
            s: u32,
            min_y: i32,
            states: &mut [u32],
            _: &mut ColumnBiomes,
        ) {
            self.calls.lock().unwrap().push(s);
            if s & steps::NOISE != 0 && states.iter().any(|&b| b != 0) {
                self.saw_noise.fetch_add(1, Ordering::Relaxed);
            }
            if s & steps::SURFACE != 0 {
                let y = (300 - min_y) as usize;
                states[y * 256..(y + 1) * 256].fill(state("minecraft:glass"));
            }
        }

        fn populate(
            &self,
            _: ChunkPos,
            _: i32,
            _: &mut [Vec<u32>],
            _: &mut [Arc<ColumnBiomes>],
            _: &mut [ProtoContent],
        ) -> Grown {
            Grown::default()
        }

        fn base_height(&self, _: i32, _: i32, _: HeightmapKind) -> Option<i32> {
            None
        }
    }

    #[test]
    fn plugin_stages_keep_the_planned_vanilla_stages() {
        let stages = Arc::new(GlassStages::default());
        let g = ChunkGen::with_stages(stage_generator(78), 2, 0, stages.clone()).unwrap();
        let center = ChunkPos::new(-20, 31);
        let got = wait_for(&g, &[center]);
        let c = &got[&center];
        assert_eq!(c.block(7, 300, 9), state("minecraft:glass"));
        assert_ne!(c.block(7, -60, 9), 0, "vanilla terrain below");
        let calls = stages.calls.lock().unwrap();
        // Noise runs before the vanilla surface.
        assert!(calls.contains(&steps::NOISE));
        assert!(calls.contains(&(steps::SURFACE | steps::CAVES)));
        assert!(!calls.contains(&(steps::NOISE | steps::SURFACE | steps::CAVES)));
        assert!(stages.saw_noise.load(Ordering::Relaxed) > 0);
    }

    // Vanilla terrain with a populator that sets a biome, a block, a chest with loot and a pig.
    #[derive(Default)]
    struct PopulateOnly {
        populated: AtomicUsize,
    }

    fn named(pairs: &[(&str, &str)]) -> Compound {
        let text = |s: &str| magnetite_nbt::Tag::String(s.into());
        pairs.iter().map(|&(k, v)| (k.into(), text(v))).collect()
    }

    impl Stages for PopulateOnly {
        fn plan(&self, _: ChunkPos) -> Plan {
            panic!("a populate only world never asks for a plan")
        }

        fn terrain(&self, _: ChunkPos, _: u32, _: i32, _: &mut [u32], _: &mut ColumnBiomes) {
            panic!("a populate only world keeps vanilla terrain")
        }

        fn populate(
            &self,
            center: ChunkPos,
            min_y: i32,
            states: &mut [Vec<u32>],
            biomes: &mut [Arc<ColumnBiomes>],
            content: &mut [ProtoContent],
        ) -> Grown {
            self.populated.fetch_add(1, Ordering::Relaxed);
            let top = states[4].len() / 256 - 1;
            states[4][top * 256 + 5 * 16 + 5] = state("minecraft:gold_block");
            let desert = magnetite_world::biome_id("minecraft:desert");
            let height = biomes[1].height();
            biomes[1] = Arc::new(ColumnBiomes::uniform(min_y, height, desert));
            // The center chunk gets a chest with loot and a pig.
            states[4][top * 256 + 5 * 16 + 6] = state("minecraft:chest");
            let mut chest = named(&[("id", "minecraft:chest"), ("LootTable", "test:loot")]);
            let spot = [center.x * 16 + 6, min_y + top as i32, center.z * 16 + 5];
            for (k, v) in ["x", "y", "z"].into_iter().zip(spot) {
                chest.insert(k.into(), magnetite_nbt::Tag::Int(v));
            }
            content[4].put_block_entity(chest);
            content[4].entities.push(named(&[("id", "minecraft:pig")]));
            // The gold block asks for the same tick twice.
            let at = [center.x * 16 + 5, min_y + top as i32, center.z * 16 + 5];
            let tick = GenTick::block(at, state("minecraft:gold_block")).after(7);
            Grown {
                changed: (1 << 4) | (1 << 1),
                ticks: vec![tick; 2],
                ..Default::default()
            }
        }

        fn base_height(&self, _: i32, _: i32, _: HeightmapKind) -> Option<i32> {
            None
        }

        fn populate_only(&self) -> bool {
            true
        }
    }

    #[test]
    fn populate_only_stages_keep_vanilla_and_add_their_writes() {
        let stages = Arc::new(PopulateOnly::default());
        let g = ChunkGen::with_stages(stage_generator(80), 2, 0, stages.clone()).unwrap();
        let center = ChunkPos::new(40, -12);
        let got = wait_for(&g, &[center]);
        let c = &got[&center];
        assert_ne!(c.block(4, -60, 4), 0, "vanilla terrain");
        assert_eq!(c.block(5, 319, 5), state("minecraft:gold_block"));
        let at = [center.x * 16 + 5, 319, center.z * 16 + 5];
        let asked = c.block_ticks.iter().filter(|t| t.pos == at);
        let dues: Vec<i64> = asked.map(|t| t.due).collect();
        assert_eq!(dues.len(), 1, "the same tick is kept once");
        // Every center in the square wrote its north neighbour desert.
        let desert = magnetite_world::biome_id("minecraft:desert");
        assert!(c.sections.iter().all(|s| s.biomes.get(0) == desert));
        let pigs = g.take_entities(center);
        assert_eq!(
            pigs.iter()
                .filter(|e| **e == named(&[("id", "minecraft:pig")]))
                .count(),
            1
        );
        let chest = c.block_entity(6, 319, 5).expect("the chest of the stage");
        assert_eq!(
            chest
                .data
                .get("LootTable")
                .and_then(magnetite_nbt::Tag::as_str),
            Some("test:loot")
        );
        assert!(stages.populated.load(Ordering::Relaxed) >= 9);
    }

    #[test]
    fn plugin_chunks_save_and_load_without_generating_again() {
        let dir = std::env::temp_dir().join(format!("magnetite-stages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Arc::new(ChunkStorage::open(&dir, magnetite_anvil::Compression::Zlib));
        let time = Arc::new(AtomicI64::new(0));
        let center = ChunkPos::new(2, 2);
        let first = Arc::new(FlatStages::default());
        let g = ChunkGen::with_stages(stage_generator(79), 2, 0, first.clone()).unwrap();
        g.set_storage(storage.clone(), time.clone());
        let got = wait_for(&g, &[center]);
        storage.save_chunk(magnetite_anvil::snapshot(&got[&center], 0));
        g.finish(&mut ());
        storage.flush();
        drop(g);

        let again = Arc::new(FlatStages::default());
        let g = ChunkGen::with_stages(stage_generator(79), 2, 0, again.clone()).unwrap();
        g.set_storage(storage.clone(), time);
        let loaded = wait_for(&g, &[center]);
        let c = &loaded[&center];
        assert_eq!(c.block(8, -54, 8), state("minecraft:glowstone"));
        assert_eq!(c.block(0, -64, 0), state("minecraft:bedrock"));
        assert!(
            !again
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|&(p, _)| p == center),
            "the saved chunk is not generated again"
        );
        drop(g);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Chunks of another seed saved with blending data around the new chunks the vanilla blend oracle made.
    fn is_old(x: i32, z: i32) -> bool {
        x <= -1 || z <= -2
    }

    #[test]
    fn new_chunks_blend_into_saved_old_chunks_like_vanilla() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../generated/oracle/worldgen");
        let (Ok(bin), Ok(names)) = (
            std::fs::read(dir.join("blend_12345_999.bin")),
            std::fs::read_to_string(dir.join("blend_12345_999_names.txt")),
        ) else {
            magnetite_data::skip_test("blend_12345_999.bin is missing, run cargo xtask fixtures");
            return;
        };
        let ids: Vec<u32> = names.lines().map(magnetite_world::biome_id).collect();
        let world = std::env::temp_dir().join(format!("magnetite-blend-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&world);
        let storage = Arc::new(ChunkStorage::open(
            &world,
            magnetite_anvil::Compression::Zlib,
        ));
        let old = WorldGenerator::new(Dimension::Overworld, 999).unwrap();
        let targets: Vec<ChunkPos> = (-1..=2)
            .flat_map(|z| (0..=3).map(move |x| ChunkPos::new(x, z)))
            .collect();
        let mut blending = Compound::new();
        blending.insert("min_section".into(), magnetite_nbt::Tag::Int(-4));
        blending.insert("max_section".into(), magnetite_nbt::Tag::Int(20));
        let mut near_old: Vec<Chunk> = Vec::new();
        for x in -9..=12 {
            for z in -10..=11 {
                if !is_old(x, z) {
                    continue;
                }
                let p = ChunkPos::new(x, z);
                // Blending samples chunks up to eight away.
                let near = targets
                    .iter()
                    .any(|t| (t.x - x).pow(2) + (t.z - z).pow(2) <= 64);
                let mut c = Chunk::with_height(p, 0, -64, 384);
                if near {
                    let t = old.terrain_chunk_with(p, false);
                    for (section, b) in c.sections.iter_mut().zip(&t.biomes.sections) {
                        section.biomes = b.clone();
                    }
                    for (i, &st) in t.blocks.blocks.states.iter().enumerate() {
                        if st != 0 {
                            let (x, y, z) = (i & 15, -64 + (i >> 8) as i32, i >> 4 & 15);
                            c.set_block(x, y, z, st);
                        }
                    }
                }
                c.meta.blending_data = Some(blending.clone());
                storage.save_chunk(magnetite_anvil::snapshot(&c, 0));
                if near {
                    near_old.push(c);
                }
            }
        }
        storage.flush();
        let mut failures = Vec::new();
        // Once from their saves and once with the game holding the old chunks.
        for held in [false, true] {
            if held {
                for c in &near_old {
                    storage.set_loaded_biomes(c.pos, Some(c.column_biomes()));
                    let copy = HeldOld::of(c).unwrap();
                    storage.set_held_old(c.pos, Some((c.border_edits(), Arc::new(copy))));
                }
            }
            let g = ChunkGen::new(Dimension::Overworld, 12345, 1).unwrap();
            g.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
            let generator = &g.inner.generator;
            let (quarts, blocks) = (96 * 16, 384 * 256);
            let mut at = 0;
            let short = |at: usize| u16::from_le_bytes([bin[at], bin[at + 1]]) as usize;
            while at < bin.len() {
                let x = i32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
                let z = i32::from_le_bytes(bin[at + 4..at + 8].try_into().unwrap());
                let pos = ChunkPos::new(x, z);
                let (noise_at, states_at) = (at + 8, at + 8 + quarts * 2);
                let biomes_at = states_at + blocks * 2;
                at = biomes_at + blocks * 2;
                let input = g.terrain_input(pos);
                assert!(input.blender.is_some(), "chunk {x} {z} sees no old chunks");
                let bad_noise = (0..quarts)
                    .filter(|&i| input.noise_biomes[i] != ids[short(noise_at + i * 2)])
                    .count();
                let bad_biomes = (0..blocks)
                    .filter(|&i| {
                        let (lx, y, lz) =
                            ((i & 15) as i32, -64 + (i >> 8) as i32, (i >> 4 & 15) as i32);
                        input.biomes.get(lx, y, lz) != ids[short(biomes_at + i * 2)]
                    })
                    .count();
                let t = generator.terrain_chunk_from(pos, None, input);
                let bad_states = (0..blocks)
                    .filter(|&i| t.blocks.blocks.states[i] != short(states_at + i * 2) as u32)
                    .count();
                if bad_noise + bad_biomes + bad_states > 0 {
                    failures.push(format!(
                        "held {held} chunk {x} {z} noise biomes {bad_noise} block biomes {bad_biomes} states {bad_states}"
                    ));
                }
            }
            drop(g);
        }
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn chunks_saved_before_the_height_grew_get_ground_below_zero() {
        use magnetite_nbt::Tag;
        let world = std::env::temp_dir().join(format!("magnetite-retrogen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&world);
        let storage = Arc::new(ChunkStorage::open(
            &world,
            magnetite_anvil::Compression::Zlib,
        ));
        let (stone, bedrock, glass) = (
            state("minecraft:stone"),
            state("minecraft:bedrock"),
            state("minecraft:glass"),
        );
        let pos = ChunkPos::new(3, 3);
        // A chunk of a world from before the build height grew.
        let sections: Vec<Tag> = (-4..20)
            .map(|sy: i32| {
                let mut states = vec![0u32; 4096];
                if (0..4).contains(&sy) {
                    states.fill(stone);
                }
                if sy == 0 {
                    for (col, s) in states.iter_mut().enumerate().take(256) {
                        *s = if col == 5 { 0 } else { bedrock };
                    }
                    states[256 * 10] = glass;
                }
                let mut c = Compound::new();
                c.insert("Y".into(), Tag::Byte(sy as i8));
                c.insert(
                    "block_states".into(),
                    Tag::Compound(magnetite_anvil::block_states_tag(&states)),
                );
                let plains = magnetite_world::biome_id("minecraft:plains");
                c.insert(
                    "biomes".into(),
                    Tag::Compound(magnetite_anvil::biomes_tag(&[plains; 64])),
                );
                Tag::Compound(c)
            })
            .collect();
        let mut retro = Compound::new();
        retro.insert("target_status".into(), Tag::from("minecraft:spawn"));
        retro.insert(
            "missing_bedrock".into(),
            Tag::LongArray(vec![1 << 5, 0, 0, 0]),
        );
        let mut tag = Compound::new();
        tag.insert("DataVersion".into(), Tag::Int(4600));
        tag.insert("xPos".into(), Tag::Int(pos.x));
        tag.insert("zPos".into(), Tag::Int(pos.z));
        tag.insert("yPos".into(), Tag::Int(-4));
        tag.insert("status".into(), Tag::from("minecraft:empty"));
        tag.insert("below_zero_retrogen".into(), Tag::Compound(retro));
        tag.insert("sections".into(), Tag::List(sections));
        assert_eq!(stage_of(&tag), Some(Stage::BelowZero));
        storage.save_raw(pos, tag);
        storage.flush();
        let g = ChunkGen::new(Dimension::Overworld, 12345, 2).unwrap();
        g.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        let c = g.generate_now(pos, &mut ());
        let deepslate = state("minecraft:deepslate");
        // The old blocks stay.
        assert_eq!(c.block(0, 10, 0), glass);
        assert_eq!(c.block(7, 30, 7), stone);
        assert_eq!(c.block(1, 0, 0), deepslate);
        assert_eq!(c.block(5, 0, 0), 0);
        // Below zero is new ground on a bedrock floor.
        assert_eq!(c.block(1, -64, 0), bedrock);
        assert!((-64..0).all(|y| c.block(5, y, 0) == 0));
        assert!((-50..-10).filter(|&y| c.block(8, y, 8) != 0).count() > 10);
        assert!(c.meta.blending_data.is_some());
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    // A fresh world folder with its storage.
    fn test_world(name: &str) -> (std::path::PathBuf, Arc<ChunkStorage>) {
        let world = std::env::temp_dir().join(format!("magnetite-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&world);
        let zlib = magnetite_anvil::Compression::Zlib;
        let storage = Arc::new(ChunkStorage::open(&world, zlib));
        (world, storage)
    }

    fn pipeline(storage: &Arc<ChunkStorage>) -> ChunkGen {
        let g = ChunkGen::new(Dimension::Overworld, 12345, 2).unwrap();
        g.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        g
    }

    // A chunk of stone up to y 60 with forest biomes.
    fn stone_block(pos: ChunkPos) -> Chunk {
        let forest = magnetite_world::biome_id("minecraft:forest");
        let mut c = Chunk::with_height(pos, forest, -64, 384);
        let stone = state("minecraft:stone");
        for y in -64..=60 {
            for z in 0..16 {
                for x in 0..16 {
                    c.set_block(x, y, z, stone);
                }
            }
        }
        c
    }

    fn differences(a: &Chunk, b: &Chunk) -> Vec<([i32; 3], u32)> {
        let mut out = Vec::new();
        for y in a.min_y()..=a.max_y() {
            for z in 0..16 {
                for x in 0..16 {
                    let s = b.block(x, y, z);
                    if a.block(x, y, z) != s {
                        let at = [a.pos.x * 16 + x as i32, y, a.pos.z * 16 + z as i32];
                        out.push((at, s));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn a_chunk_finished_beside_another_is_not_replaced_by_its_older_save() {
        let (world, storage) = test_world("older-save");
        // The first session saves the chunk with the writes of one neighbour but without its own decoration.
        let first = pipeline(&storage);
        wait_for(&first, &[ChunkPos::new(-2, 0)]);
        first.finish(&mut ());
        let beside = ChunkPos::new(1, 0);
        assert!(storage.exists(beside) && !first.decorated().contains(&beside));

        let idle = |g: &ChunkGen| {
            let start = Instant::now();
            while g.is_busy() {
                assert!(start.elapsed() < Duration::from_secs(120), "pipeline busy");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let blocks = |c: &Chunk| -> Vec<u32> {
            let all = c.sections.iter();
            all.flat_map(|s| (0..4096).map(|i| s.blocks.get(i)))
                .collect()
        };
        let g = pipeline(&storage);
        wait_for(&g, &[ChunkPos::new(0, 0)]);
        idle(&g);
        let made = blocks(&g.inner.state.lock().unlit[&beside]);
        let got = wait_for(&g, &[beside]);
        idle(&g);
        assert!(blocks(&got[&beside]) == made, "other blocks than made");
        {
            let s = g.inner.state.lock();
            assert!(!s.unlit.contains_key(&beside) && !s.terrain.contains_key(&beside));
        }
        g.finish(&mut ());
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn a_chunk_is_not_read_a_second_time_while_its_disk_check_runs() {
        let (world, storage) = test_world("read-once");
        let first = pipeline(&storage);
        wait_for(&first, &[ChunkPos::new(-2, 0)]);
        first.finish(&mut ());
        let (near, slow) = (ChunkPos::new(0, 0), ChunkPos::new(1, 0));
        assert!(first.decorated().contains(&near) && !first.decorated().contains(&slow));
        assert!(storage.exists(near) && storage.exists(slow));

        let g = pipeline(&storage);
        // The disk check of one chunk stays out while its decorated neighbour goes on.
        g.inner.state.lock().probing.insert(slow);
        g.request(near);
        let start = Instant::now();
        while !g.inner.state.lock().probed.contains(&near)
            || g.inner.jobs.load(Ordering::Relaxed) > 0
        {
            assert!(start.elapsed() < Duration::from_secs(120), "pipeline busy");
            std::thread::sleep(Duration::from_millis(5));
        }
        {
            let s = g.inner.state.lock();
            let read = s.terrain.contains_key(&slow) || s.decorated.contains(&slow);
            assert!(!read, "a second job read the chunk");
        }
        // The check comes back and the neighbour becomes final.
        {
            let mut s = g.inner.state.lock();
            s.probing.remove(&slow);
            s.touch(slow, 3);
            g.schedule(&mut s);
        }
        wait_for(&g, &[near]);
        g.finish(&mut ());
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn only_ores_land_in_complete_neighbours() {
        let (world, storage) = test_world("complete");
        let center = ChunkPos::new(0, 0);
        let around: Vec<ChunkPos> = square(center, 1).filter(|p| *p != center).collect();
        for p in &around {
            storage.save_chunk(magnetite_anvil::snapshot(&stone_block(*p), 0));
        }
        storage.flush();
        let g = pipeline(&storage);
        // The game holds one neighbour before the chunk in the middle is made.
        let held = around[0];
        let mut first = g.generate_now(held, &mut ());
        assert!(differences(&stone_block(held), &first).is_empty());
        first.unsaved = false;
        g.generate_now(center, &mut ());
        for (pos, ores) in g.take_ores() {
            assert_eq!(pos, held);
            land(&mut first, ores);
        }
        assert!(!first.unsaved, "an ore alone does not save the chunk");
        let name = |s: u32| magnetite_data::blocks::block_of_state(s).unwrap().name;
        let grown = ["leaves", "log", "grass", "fern", "water", "vine", "bush"];
        let mut landed = 0;
        let mut first = Some(first);
        for p in around {
            let c = first
                .take_if(|_| p == held)
                .unwrap_or_else(|| g.generate_now(p, &mut ()));
            for ([_, y, _], s) in differences(&stone_block(p), &c) {
                landed += 1;
                assert!(y <= 60, "only blocks in the ground change");
                let name = name(s);
                assert!(!grown.iter().any(|k| name.contains(k)), "{name} landed");
            }
            assert!(c.meta.post_processing.is_empty());
        }
        assert!(landed > 50, "only {landed} ore blocks landed");
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    // The saved form of a complete chunk as a version before block biomes left it.
    fn older_form(c: &Chunk) -> Compound {
        use magnetite_nbt::Tag;
        let mut tag = magnetite_anvil::Savable::to_nbt(&magnetite_anvil::snapshot(c, 0));
        tag.insert("DataVersion".into(), Tag::Int(4600));
        let status = tag.shift_remove("status").unwrap();
        tag.insert("Status".into(), status);
        let forest = magnetite_world::biome_id("minecraft:forest");
        if let Some(Tag::List(sections)) = tag.get_mut("sections") {
            for s in sections {
                if let Tag::Compound(s) = s {
                    let quarts = magnetite_anvil::biomes_tag(&[forest; 64]);
                    s.insert("biomes".into(), Tag::Compound(quarts));
                }
            }
        }
        tag
    }

    #[test]
    fn decoration_writes_into_complete_chunks_of_older_versions_before_the_game_gets_them() {
        let (world, storage) = test_world("older");
        let (pos, center) = (ChunkPos::new(0, 0), ChunkPos::new(1, 0));
        let mut old = stone_block(pos);
        let chest = state("minecraft:chest");
        old.set_block(8, 61, 8, chest);
        let mut be = magnetite_world::BlockEntity::new("minecraft:chest");
        be.data
            .insert("CustomName".into(), magnetite_nbt::Tag::from("mine"));
        old.set_block_entity(8, 61, 8, be);
        old.meta.inhabited_time = 77;
        storage.save_raw(pos, older_form(&old));
        storage.flush();
        let g = pipeline(&storage);
        let c = g.generate_now(pos, &mut ());
        // Everything around it was decorated first.
        assert!(square(pos, 1).all(|p| g.decorated().contains(&p)));
        let changed = differences(&old, &c);
        assert!(changed.len() > 50, "only {} writes landed", changed.len());
        assert!(g.take_ores().is_empty());
        // What the chunk held before stays.
        assert_eq!(c.block(8, 61, 8), chest);
        let be = c.block_entity(8, 61, 8).expect("the chest keeps its data");
        assert_eq!(
            be.data.get("CustomName"),
            Some(&magnetite_nbt::Tag::from("mine"))
        );
        assert_eq!(c.meta.inhabited_time, 77);
        assert!(!c.generated && c.unsaved && c.light.lit);
        assert!(g.decorated().contains(&center));
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn saved_chunks_with_decorated_neighbours_become_complete() {
        let (world, storage) = test_world("ready");
        let pos = ChunkPos::new(2, 2);
        for p in square(pos, 2) {
            let c = stone_block(p);
            let mut content = ProtoContent::default();
            if p == pos {
                let mut be = magnetite_nbt::Compound::new();
                for (k, v) in [("x", 35), ("y", 60), ("z", 36)] {
                    be.insert(k.into(), magnetite_nbt::Tag::Int(v));
                }
                be.insert("id".into(), magnetite_nbt::Tag::from("minecraft:chest"));
                content.put_block_entity(be);
                let mut cow = magnetite_nbt::Compound::new();
                cow.insert("id".into(), magnetite_nbt::Tag::from("minecraft:cow"));
                content.entities.push(cow);
                let water = magnetite_data::registries::FLUID.id("minecraft:water");
                content.schedule(true, [([36, 60, 36], water.unwrap_or(0), 0); 2]);
            }
            let mut states = full_terrain(&c).blocks.blocks.states;
            if p == pos {
                states[((60 + 64) * 16 + 4) * 16 + 3] = state("minecraft:chest");
            }
            let data = ProtoData {
                pos: p,
                decorated: true,
                min_y: -64,
                states,
                world_surface: vec![61; 256],
                ocean_floor: vec![61; 256],
                biomes: c.column_biomes(),
                noise_biomes: None,
                blending_data: None,
                post_processing: Vec::new(),
                retrogen: None,
                structures: Compound::new(),
                content,
            };
            storage.save_raw(p, write_proto(&data, 0));
        }
        storage.flush();
        let g = pipeline(&storage);
        // No decoration is left to run around the chunk.
        g.request(pos);
        let start = Instant::now();
        let c = loop {
            if let Some(c) = g.poll().pop() {
                break c;
            }
            let waited = start.elapsed() < Duration::from_secs(60);
            assert!(waited, "the saved chunk never became complete");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(g.decoration_jobs(), 0);
        assert!(c.block_entity(3, 60, 4).is_some());
        assert_eq!(g.take_entities(pos).len(), 1);
        assert_eq!(c.fluid_ticks.len(), 1, "the same tick waits once");
        assert_eq!(c.fluid_ticks[0].pos, [36, 60, 36]);
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn structure_chests_keep_their_loot_tables() {
        let (world, storage) = test_world("loot");
        // An ancient city of this seed reaches this chunk.
        let pos = ChunkPos::new(-16, -12);
        let tables = |c: &Chunk| {
            c.block_entities
                .values()
                .filter(|b| b.data.contains_key("LootTable"))
                .count()
        };
        let g = pipeline(&storage);
        let mut found = 0;
        for p in square(pos, 1) {
            found += tables(&g.generate_now(p, &mut ()));
        }
        assert!(found > 0, "no chest of the city has a loot table");
        g.finish(&mut ());
        drop(g);
        storage.close();
        let _ = std::fs::remove_dir_all(&world);
    }

    #[test]
    fn a_failed_job_ends_the_waits_with_its_message() {
        let failed = |f: &mut dyn FnMut()| {
            let panic = catch_unwind(AssertUnwindSafe(f)).expect_err("a panic");
            panic
                .downcast_ref::<String>()
                .cloned()
                .expect("a text message")
        };
        let g = ChunkGen::new(Dimension::Overworld, 12345, 1).unwrap();
        g.inner.jobs.fetch_add(1, Ordering::Relaxed);
        g.spawn_prio(ChunkPos::new(0, 0), 0.0, || panic!("no such provider"));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while g.inner.failure.get().is_none() && std::time::Instant::now() < end {
            std::thread::yield_now();
        }
        assert!(failed(&mut || drop(g.poll())).contains("no such provider"));
        // The message comes once so that the end of the server goes on.
        assert!(g.poll().is_empty());
        g.inner.state.lock().wanted.clear();
        assert!(!g.is_busy());
        let said = failed(&mut || drop(g.generate_now(ChunkPos::new(90, 0), &mut ())));
        assert!(said.contains("90 0"), "{said}");
    }
}
