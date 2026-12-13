// Background chunk generation in vanilla status order, final once its 3x3 square is decorated.

use magnetite_anvil::{
    ChunkStorage, ProtoContent, ProtoData, Stage, read_chunk_in, read_proto, stage_of, write_proto,
};
use magnetite_light::{Neighbourhood, light_chunk, section_mask};
use magnetite_nbt::Compound;
use magnetite_world::{BitMask, Chunk, ChunkPos, Section, is_air};
use magnetite_worldgen::packed::PackedTerrain;
use magnetite_worldgen::structure::StructureGenerator;
use magnetite_worldgen::{
    Dimension, HeightmapKind, NoiseBlocks, TerrainBlocks, TerrainChunk, WorldGenerator,
};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

// Cheap hash for chunk positions, the scheduler looks up many of them while holding the lock.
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
    // Disk checks of wanted chunks, running and finished.
    probing: Set<ChunkPos>,
    probed: Set<ChunkPos>,
    // Chunks that are complete on disk, so they count as decorated.
    disk_full: Set<ChunkPos>,
    // Final blocks read from disk only to light a neighbour.
    disk_blocks: Set<ChunkPos>,
    loading_blocks: Set<ChunkPos>,
    // Saved entities of chunks that were read from disk.
    entities: Map<ChunkPos, Vec<Compound>>,
    // What decorations put into chunks that are not complete, beside their blocks.
    content: Map<ChunkPos, ProtoContent>,
    // Generation frontier chunks that changed since they were saved.
    dirty: Set<ChunkPos>,
}

impl State {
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
    // Complete chunk, with its entities when asked for.
    Full(Option<Box<Chunk>>, Vec<Compound>),
    // Generation state, with the decorated flag, the section mask and the content.
    Proto(PackedTerrain, bool, BitMask, ProtoContent),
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

/// Plugin generation around the vanilla stages like a Paper chunk generator, called concurrently.
pub trait Stages: Send + Sync {
    /// The vanilla stages to keep for a chunk.
    fn plan(&self, pos: ChunkPos) -> Plan;
    /// Runs plugin terrain steps on the states from min_y and the stored biomes.
    fn terrain(
        &self,
        pos: ChunkPos,
        steps: u32,
        min_y: i32,
        states: &mut [u32],
        biomes: &mut Vec<u32>,
    );
    /// Runs block populators for a center chunk over its 3x3 square, returning one bit per chunk.
    fn populate(
        &self,
        center: ChunkPos,
        min_y: i32,
        states: &mut [Vec<u32>],
        biomes: &mut [Arc<Vec<u32>>],
    ) -> u32;
    /// The first free y of a column before decoration, none to keep the vanilla height.
    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32>;
    /// True when terrain and decoration stay vanilla and only populate and finish run.
    fn populate_only(&self) -> bool {
        false
    }
    /// Gives a newly final chunk its block entities and returns the entities to spawn with it.
    fn finish(&self, _chunk: &mut Chunk) -> Vec<Compound> {
        Vec::new()
    }
}

struct Inner {
    generator: &'static WorldGenerator,
    // Plugin stages of a plugin world.
    stages: Option<Arc<dyn Stages>>,
    // Dimension id the finished chunks belong to.
    dim: u8,
    structures: StructureGenerator<'static>,
    pool: rayon::ThreadPool,
    state: Mutex<State>,
    done: Condvar,
    jobs: AtomicUsize,
    decorations: AtomicUsize,
    storage: OnceLock<Storage>,
    // Jobs waiting for a free worker, the one nearest to a player runs first.
    queue: Mutex<Queue>,
    running: AtomicUsize,
    workers: usize,
    seq: AtomicU64,
    focus: Mutex<Vec<Focus>>,
    // Bumped whenever the focus list changes.
    focus_gen: AtomicU64,
}

// How long queued priorities may lag behind moving players.
const REFRESH: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Default)]
struct Queue {
    heap: std::collections::BinaryHeap<Queued>,
    index: FocusIndex,
    // Focus generation the index was built from, and when.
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
    // The heap pops the greatest, so a lower priority and an earlier arrival compare greater.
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

// Lower is sooner, chunks ahead of the player count as nearer than chunks behind.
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

// Player focus bucketed by area, so a priority only looks at players nearby.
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

    // Same value as priority over every player, searching rings of cells outward.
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
            // Players in cells further out are at least this far away, and a score is never below the distance.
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
    // Terrain that decoration did not touch, so it needs no new save.
    Same(PackedTerrain),
    Final(Box<Chunk>, Arc<Vec<Section>>, BitMask, Vec<Compound>),
}

// Keeps the block entities and entities a decoration placed until their chunks are complete.
fn keep_content(s: &mut State, center: ChunkPos, region: &magnetite_worldgen::DecoratedRegion) {
    for p in square(center, 1) {
        let (dx, dz) = (p.x - center.x, p.z - center.z);
        let placed = region.block_entities(dx, dz);
        let spawned = region.entities(dx, dz);
        if placed.is_empty() && spawned.is_empty() {
            continue;
        }
        let content = s.content.entry(p).or_default();
        for b in placed {
            content.put_block_entity(b.nbt.clone());
        }
        content.entities.extend(spawned.iter().map(|e| e.to_nbt()));
        s.dirty.insert(p);
    }
}

// Saved structure data of a chunk, the references of every start that reaches it.
fn structure_references(sg: &StructureGenerator<'_>, pos: ChunkPos) -> Compound {
    use magnetite_nbt::Tag;
    let mut refs: std::collections::BTreeMap<String, Vec<i64>> = Default::default();
    for s in sg.starts_reaching(pos) {
        let id = if s.structure.contains(':') {
            s.structure.clone()
        } else {
            format!("minecraft:{}", s.structure)
        };
        let packed = (s.chunk.x as u32 as u64 | (s.chunk.z as u32 as u64) << 32) as i64;
        refs.entry(id).or_default().push(packed);
    }
    // Starts that begin in this chunk, left out when a piece has no saved form.
    let mut starts = Compound::new();
    for s in sg.cached_starts(pos).iter() {
        // A fresh start was never found by a search for unexplored structures, like vanilla.
        if let Some(t) = magnetite_worldgen::structure::save::start_to_nbt(s, 0) {
            let id = if s.structure.contains(':') {
                s.structure.clone()
            } else {
                format!("minecraft:{}", s.structure)
            };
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

/// A generator kept for the whole process by key, since it holds large caches shared per world.
pub fn cached_generator(
    key: &str,
    make: impl FnOnce() -> Result<WorldGenerator, String>,
) -> Result<&'static WorldGenerator, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static WorldGenerator>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(g) = cache.lock().get(key) {
        return Ok(g);
    }
    let g: &'static WorldGenerator = Box::leak(Box::new(make()?));
    Ok(*cache.lock().entry(key.to_owned()).or_insert(g))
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
        generator: &'static WorldGenerator,
        threads: usize,
        dim: u8,
    ) -> Result<Self, String> {
        Self::build(generator, threads, dim, None)
    }

    /// Pipeline of a plugin world, whose stages run around the vanilla ones of the generator.
    pub fn with_stages(
        generator: &'static WorldGenerator,
        threads: usize,
        dim: u8,
        stages: Arc<dyn Stages>,
    ) -> Result<Self, String> {
        Self::build(generator, threads, dim, Some(stages))
    }

    fn build(
        generator: &'static WorldGenerator,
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
                structures: StructureGenerator::new(generator),
                pool,
                state: Mutex::new(State::default()),
                done: Condvar::new(),
                jobs: AtomicUsize::new(0),
                decorations: AtomicUsize::new(0),
                storage: OnceLock::new(),
                queue: Mutex::new(Queue::default()),
                running: AtomicUsize::new(0),
                workers: threads.max(1),
                seq: AtomicU64::new(0),
                focus: Mutex::new(Vec::new()),
                focus_gen: AtomicU64::new(0),
            }),
        };
        // One time work such as the stronghold rings would otherwise delay the first chunk.
        let warm = me.inner.clone();
        std::thread::Builder::new()
            .name("worldgen-prewarm".into())
            .spawn(move || {
                let _ = warm.structures.starts_reaching(ChunkPos::new(0, 0));
                let _ = warm.generator.feature_order();
            })
            .map_err(|e| e.to_string())?;
        Ok(me)
    }

    /// Tells the pipeline where players stand as x, z and yaw degrees, so nearby chunks come first.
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

    // Rebuilds the focus index and queued priorities when players moved, at most once per refresh.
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

    // Queues a job and starts it when a worker is free, nearest chunks first.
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
                (next.job)();
                me.inner.running.fetch_sub(1, Ordering::Relaxed);
                me.pump();
            });
        }
    }

    /// The underlying generator.
    pub fn generator(&self) -> &'static WorldGenerator {
        self.inner.generator
    }

    /// Sea level of the dimension.
    pub fn sea_level(&self) -> i32 {
        self.inner.generator.random_state().settings().sea_level
    }

    /// Feet position on dry land near the origin, measured on the finished chunk.
    pub fn spawn_point(&self) -> [f64; 3] {
        let [x, y, z] = self.find_spawn();
        let chunk = self.generate_now(ChunkPos::new(x >> 4, z >> 4));
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let g = self.inner.generator;
        let top = g.min_y() + g.height() - 1;
        // Plugin terrain may sit at any height, so the whole column counts there.
        let low = if self
            .inner
            .stages
            .as_ref()
            .is_some_and(|s| !s.populate_only())
        {
            g.min_y()
        } else {
            y - 8
        };
        // Stand on the highest block with a collision shape, so plants do not count.
        let feet = (low..=top)
            .rev()
            .find(|&yy| {
                !magnetite_data::blocks::collision_boxes(chunk.block(lx, yy, lz)).is_empty()
            })
            .map_or(y, |yy| yy + 1);
        self.store(chunk);
        [x as f64 + 0.5, feet as f64, z as f64 + 0.5]
    }

    /// A dry column near the origin and its terrain height.
    pub fn find_spawn(&self) -> [i32; 3] {
        let g = self.inner.generator;
        let sea = self.sea_level();
        // A plugin generator may give its own base height, like Paper asks it first.
        let height = |x: i32, z: i32, kind: HeightmapKind| {
            self.inner
                .stages
                .as_ref()
                .and_then(|s| s.base_height(x, z, kind))
                .unwrap_or_else(|| g.base_height(x, z, kind))
        };
        for ring in 0..16 {
            for c in square(ChunkPos::new(0, 0), ring) {
                if (c.x.abs().max(c.z.abs())) != ring {
                    continue;
                }
                let (x, z) = (c.x * 16 + 8, c.z * 16 + 8);
                let top = height(x, z, HeightmapKind::WorldSurfaceWg);
                let floor = height(x, z, HeightmapKind::OceanFloorWg);
                if top == floor && top > sea {
                    return [x, top, z];
                }
            }
        }
        [
            8,
            height(8, 8, HeightmapKind::WorldSurfaceWg).max(sea + 1),
            8,
        ]
    }

    /// Asks for a finished chunk, which poll returns later.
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

    /// Finished chunks since the last call.
    pub fn poll(&self) -> Vec<Chunk> {
        self.poll_up_to(usize::MAX)
    }

    /// At most this many finished chunks, those nearest the players first. The rest wait for the next call.
    pub fn poll_up_to(&self, max: usize) -> Vec<Chunk> {
        let focus = (max < usize::MAX).then(|| self.inner.focus.lock().clone());
        let mut s = self.inner.state.lock();
        // Walk the smaller side, usually the finished chunks.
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
        out
    }

    /// Where chunks and generation state are saved, with the game time that tick delays count from.
    pub fn set_storage(&self, chunks: Arc<ChunkStorage>, time: Arc<AtomicI64>) {
        let _ = self.inner.storage.set(Storage { chunks, time });
    }

    /// Saved entities of a chunk that poll just delivered, taken once.
    pub fn take_entities(&self, pos: ChunkPos) -> Vec<Compound> {
        self.inner
            .state
            .lock()
            .entities
            .remove(&pos)
            .unwrap_or_default()
    }

    /// Tells the pipeline the game unloaded a chunk after saving it, so a later request loads it again.
    pub fn release(&self, chunk: &Chunk) {
        let mut s = self.inner.state.lock();
        s.delivered.remove(&chunk.pos);
        s.probed.remove(&chunk.pos);
        // Neighbours still waiting for light see the blocks as the game left them.
        if let Some(b) = s.blocks.get_mut(&chunk.pos) {
            *b = Arc::new(chunk.sections.clone());
        }
    }

    /// Takes back a chunk so a later request delivers it again, used for the spawn chunk.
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
    pub fn generate_now(&self, pos: ChunkPos) -> Chunk {
        let mut s = self.inner.state.lock();
        s.delivered.remove(&pos);
        s.wanted.insert(pos);
        s.pending.insert(pos);
        self.schedule(&mut s);
        loop {
            if let Some(c) = s.finals.remove(&pos) {
                s.wanted.remove(&pos);
                s.delivered.insert(pos);
                return c;
            }
            self.inner.done.wait(&mut s);
        }
    }

    /// Drops requests and spare terrain outside the area still needed.
    pub fn prune(&self, keep: impl Fn(ChunkPos) -> bool) {
        let mut s = self.inner.state.lock();
        s.wanted.retain(|p| keep(*p));
        s.pending.retain(|p| keep(*p));
        // Terrain that no decoration touched yet can be made again later without changes.
        let decorated = std::mem::take(&mut s.decorated);
        let dirty = std::mem::take(&mut s.dirty);
        let persisted = self.inner.storage.get().is_some();
        // With saving on, state that reached the disk is read back when needed.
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
        s.entities.retain(|p, _| keep(*p));
        let s = &mut *s;
        s.content.retain(|p, _| s.terrain.contains_key(p));
    }

    /// Queues the generation state that changed since the last save, without waiting for it.
    pub fn save_frontier(&self) {
        let Some(st) = self.inner.storage.get() else {
            return;
        };
        let jobs: Vec<(ChunkPos, PackedTerrain, bool, ProtoContent)> = {
            let mut s = self.inner.state.lock();
            let dirty: Vec<ChunkPos> = s.dirty.iter().copied().collect();
            let mut out = Vec::new();
            for p in dirty {
                // A chunk lent to a running decoration stays dirty for the next save.
                if let Some(Slot::Ready(t)) = s.terrain.get(&p) {
                    let content = s.content.get(&p).cloned().unwrap_or_default();
                    out.push((p, t.clone(), s.decorated.contains(&p), content));
                    s.dirty.remove(&p);
                } else if !matches!(s.terrain.get(&p), Some(Slot::Busy)) {
                    s.dirty.remove(&p);
                }
            }
            out
        };
        for (pos, packed, decorated, content) in jobs {
            let chunks = st.chunks.clone();
            let time = st.time.clone();
            self.inner.jobs.fetch_add(1, Ordering::Relaxed);
            let me = self.clone();
            self.inner.pool.spawn(move || {
                let t = packed.unpack();
                let data = ProtoData {
                    pos,
                    decorated,
                    min_y: t.blocks.blocks.min_y,
                    states: t.blocks.blocks.states,
                    world_surface: t.blocks.world_surface_wg,
                    ocean_floor: t.blocks.ocean_floor_wg,
                    biomes: t.biomes.as_ref().clone(),
                    content,
                };
                chunks.save_raw(pos, write_proto(&data, time.load(Ordering::Relaxed)));
                me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
                me.inner.done.notify_all();
            });
        }
    }

    /// Stops generating, waits for running jobs and saves every piece of generation state.
    pub fn finish(&self) {
        let Some(st) = self.inner.storage.get() else {
            return;
        };
        {
            let mut s = self.inner.state.lock();
            s.wanted.clear();
            s.pending.clear();
            while self.inner.jobs.load(Ordering::Relaxed) > 0 {
                self.inner
                    .done
                    .wait_for(&mut s, std::time::Duration::from_millis(50));
            }
        }
        self.save_frontier();
        {
            let mut s = self.inner.state.lock();
            while self.inner.jobs.load(Ordering::Relaxed) > 0 {
                self.inner
                    .done
                    .wait_for(&mut s, std::time::Duration::from_millis(50));
            }
            // Finished chunks nobody took still hold generation work, so they are saved too.
            let time = st.time.load(Ordering::Relaxed);
            let dim = self.inner.dim;
            let s = &mut *s;
            for c in s.finals.values_mut().chain(s.unlit.values_mut()) {
                c.dim = dim;
                st.chunks.save_chunk(magnetite_anvil::snapshot(c, time));
            }
        }
        st.chunks.flush();
    }

    /// Chunks decorated so far, including those loaded as decorated from disk.
    pub fn decorated(&self) -> HashSet<ChunkPos> {
        self.inner.state.lock().decorated.iter().copied().collect()
    }

    /// Decoration jobs this pipeline ran, not counting chunks that were already decorated on disk.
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

    // Starts every job whose inputs became ready, with the lock held and only near changes.
    fn schedule(&self, s: &mut State) {
        let storage = self.inner.storage.get();
        let pending = std::mem::take(&mut s.pending);
        for w in pending {
            if !s.wanted.contains(&w) || s.finals.contains_key(&w) {
                continue;
            }
            // A saved chunk is read before anything is generated for it.
            if storage.is_some() && !s.probed.contains(&w) {
                if s.probing.insert(w) {
                    self.spawn_probe(w);
                }
                continue;
            }
            // Light needs the eight neighbours final, so their squares are decorated too.
            for center in square(w, 2) {
                if s.decorated.contains(&center) || s.decorating.contains(&center) {
                    continue;
                }
                // Saved state tells whether the chunk was decorated, so it is read before its neighbours.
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

    // Reads what the disk holds for a chunk, on a worker thread.
    fn read_disk(&self, pos: ChunkPos, want_chunk: bool) -> Disk {
        let Some(st) = self.inner.storage.get() else {
            return Disk::Nothing;
        };
        let tag = match st.chunks.load_raw(pos) {
            Ok(Some(t)) => t,
            Ok(None) => return Disk::Nothing,
            Err(e) => {
                tracing::warn!(
                    "chunk {} {} unreadable, generating it again: {e}",
                    pos.x,
                    pos.z
                );
                return Disk::Nothing;
            }
        };
        match stage_of(&tag) {
            Some(Stage::Full) if !want_chunk => Disk::Full(None, Vec::new()),
            Some(Stage::Full) => {
                match read_chunk_in(&tag, pos, st.time.load(Ordering::Relaxed), self.inner.dim) {
                    Ok(chunk) => {
                        let ents = st.chunks.load_entities(pos).unwrap_or_default();
                        Disk::Full(Some(Box::new(chunk)), ents)
                    }
                    Err(e) => {
                        tracing::warn!(
                            "chunk {} {} is corrupt, generating it again: {e}",
                            pos.x,
                            pos.z
                        );
                        Disk::Nothing
                    }
                }
            }
            Some(stage) => match read_proto(
                &tag,
                pos,
                self.inner.generator.min_y(),
                self.inner.generator.height(),
            ) {
                Ok(p) => {
                    let mask = states_mask(&p.states);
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
                    };
                    let decorated = stage == Stage::Decorated;
                    Disk::Proto(PackedTerrain::pack(&t), decorated, mask, p.content)
                }
                Err(e) => {
                    tracing::warn!(
                        "chunk {} {} is corrupt, generating it again: {e}",
                        pos.x,
                        pos.z
                    );
                    Disk::Nothing
                }
            },
            None => Disk::Nothing,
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
                    if let Some(chunk) = chunk {
                        s.entities.insert(pos, ents);
                        s.finals.insert(pos, *chunk);
                    }
                }
                Disk::Proto(t, decorated, mask, content) => {
                    if let std::collections::hash_map::Entry::Vacant(e) = s.terrain.entry(pos) {
                        e.insert(Slot::Ready(t));
                        s.masks.insert(pos, mask);
                        if !content.is_empty() {
                            s.content.insert(pos, content);
                        }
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
            // A lit chunk unblocks no other job, poll picks it up.
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            me.inner.done.notify_all();
        });
    }

    // Terrain for a chunk, read from disk when saved. A complete chunk is only noted as decorated.
    fn spawn_terrain(&self, pos: ChunkPos, need_terrain: bool) {
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(pos, 0.0, move || {
            let mut saved = None;
            match me.read_disk(pos, false) {
                Disk::Full(..) => {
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
                }
                Disk::Proto(t, decorated, mask, content) => {
                    saved = Some((t, decorated, mask, content));
                }
                Disk::Nothing => {}
            }
            let (t, decorated, mask, content) = saved.unwrap_or_else(|| {
                let t = me.terrain(pos);
                let mask = states_mask(&t.blocks.blocks.states);
                let r = (
                    PackedTerrain::pack(&t),
                    false,
                    mask,
                    ProtoContent::default(),
                );
                magnetite_worldgen::pool::recycle(t.blocks.blocks.states);
                r
            });
            let mut s = me.inner.state.lock();
            s.masks.insert(pos, mask);
            if !content.is_empty() {
                s.content.insert(pos, content);
            }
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

    // Terrain of a new chunk, with the plugin steps in a plugin world.
    fn terrain(&self, pos: ChunkPos) -> TerrainChunk {
        let g = self.inner.generator;
        let Some(stages) = self.inner.stages.as_ref().filter(|s| !s.populate_only()) else {
            return g.terrain_chunk(pos);
        };
        let plan = stages.plan(pos);
        let stage_plan = magnetite_worldgen::generator::StagePlan {
            noise: plan.noise,
            surface: plan.surface,
            carvers: plan.carvers,
        };
        let min_y = g.min_y();
        g.terrain_chunk_hooked(pos, stage_plan, &mut |steps, states, biomes| {
            stages.terrain(pos, steps, min_y, states, biomes)
        })
    }

    // Decorates a center chunk, with the plugin plan and block populators in a plugin world.
    fn decorate(
        &self,
        center: ChunkPos,
        nine: Vec<TerrainChunk>,
    ) -> Result<magnetite_worldgen::DecoratedRegion, String> {
        let g = self.inner.generator;
        let Some(stages) = &self.inner.stages else {
            return g.decorate(center, nine, Some(&self.inner.structures));
        };
        let mut region = if stages.populate_only() || stages.plan(center).decorations {
            g.decorate(center, nine, Some(&self.inner.structures))?
        } else {
            g.undecorated(center, nine)?
        };
        let (states, biomes) = region.tiles_mut();
        let changed = stages.populate(center, g.min_y(), states, biomes);
        region.mark_changed(changed);
        Ok(region)
    }

    fn spawn_decoration(&self, center: ChunkPos, nine: Vec<PackedTerrain>) {
        self.inner.decorations.fetch_add(1, Ordering::Relaxed);
        let me = self.clone();
        self.inner.jobs.fetch_add(1, Ordering::Relaxed);
        self.spawn_prio(center, 3.0, move || {
            let g = me.inner.generator;
            let mut originals: Vec<Option<PackedTerrain>> = nine.into_iter().map(Some).collect();
            let nine: Vec<TerrainChunk> = originals
                .iter()
                .flatten()
                .map(PackedTerrain::unpack)
                .collect();
            // Heightmaps and biomes are fixed after the terrain stage, so keep them for write back.
            let kept: Vec<_> = nine
                .iter()
                .map(|t| {
                    (
                        t.blocks.world_surface_wg.clone(),
                        t.blocks.ocean_floor_wg.clone(),
                        t.biomes.clone(),
                        t.blocks.blocks.min_y,
                        t.blocks.blocks.height,
                    )
                })
                .collect();
            let mut region = me.decorate(center, nine);
            // Plugin populators may change biomes, which then go back with the terrain.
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
            let masks: Vec<Option<BitMask>> = square(center, 1)
                .map(|p| {
                    let (dx, dz) = (p.x - center.x, p.z - center.z);
                    region
                        .as_ref()
                        .ok()
                        .filter(|r| r.changed(dx, dz))
                        .map(|r| states_mask(r.states(dx, dz)))
                })
                .collect();
            // Lent chunks stay busy until written back, so no other job changes which are final.
            let (finals, mut held): (Vec<bool>, Vec<ProtoContent>) = {
                let mut s = me.inner.state.lock();
                s.decorating.remove(&center);
                s.decorated.insert(center);
                if let Ok(r) = &region {
                    keep_content(&mut s, center, r);
                }
                square(center, 1)
                    .map(|p| {
                        let complete = square(p, 1).all(|c| s.decorated.contains(&c));
                        let content = complete.then(|| s.content.remove(&p)).flatten();
                        (complete, content.unwrap_or_default())
                    })
                    .unzip()
            };
            // Packing and chunk building run outside the lock.
            let backs: Vec<WriteBack> = square(center, 1)
                .zip(kept)
                .enumerate()
                .map(|(i, (pos, (ws, of, biomes, min_y, height)))| {
                    let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
                    if finals[i] {
                        let mut chunk = match &mut region {
                            Ok(r) => r.take_chunk(g, dx, dz),
                            Err(_) => g.generate_terrain(pos),
                        };
                        chunk.meta.structures = structure_references(&me.inner.structures, pos);
                        chunk.dim = me.inner.dim;
                        let mut entities = std::mem::take(&mut held[i]).fill(&mut chunk);
                        if let Some(st) = &me.inner.stages {
                            entities.extend(st.finish(&mut chunk));
                        }
                        let blocks = Arc::new(chunk.sections.clone());
                        let mask = section_mask(&chunk.sections);
                        WriteBack::Final(Box::new(chunk), blocks, mask, entities)
                    } else if i != 4
                        && originals[i].is_some()
                        && region.as_ref().is_ok_and(|r| !r.changed(dx, dz))
                    {
                        WriteBack::Same(originals[i].take().expect("checked above"))
                    } else {
                        let states = match &region {
                            Ok(r) => r.states(dx, dz).to_vec(),
                            Err(_) => Vec::new(),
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
                        };
                        WriteBack::Terrain(PackedTerrain::pack(&tc))
                    }
                })
                .collect();
            let mut s = me.inner.state.lock();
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
                    WriteBack::Final(mut chunk, blocks, mask, entities) => {
                        if !entities.is_empty() {
                            s.entities.insert(pos, entities);
                        }
                        s.terrain.remove(&pos);
                        s.dirty.remove(&pos);
                        s.masks.insert(pos, mask);
                        s.blocks.insert(pos, blocks);
                        // Finished chunks replace the saved generation state once they are saved.
                        chunk.unsaved = true;
                        s.unlit.insert(pos, *chunk);
                    }
                }
            }
            me.inner.jobs.fetch_sub(1, Ordering::Relaxed);
            // The square changed terrain, decoration and final blocks that wanted chunks up to four away read.
            s.touch(center, 4);
            me.schedule(&mut s);
            me.inner.done.notify_all();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn focus_changes_generation_order() {
        // One worker, the far chunk is requested first but the player stands next to the other.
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
        // The center has all neighbour writes, so it is a full vanilla chunk.
        let c = &got[&center];
        let solid = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, z)))
            .filter(|&(x, z)| c.block(x, 40, z) != 0)
            .count();
        assert!(solid > 0, "terrain present");
        assert_eq!(g.stats().wanted, 0);
    }

    #[test]
    fn spawn_is_dry_land() {
        let g = ChunkGen::new(Dimension::Overworld, 0, 2).unwrap();
        let [x, y, z] = g.spawn_point();
        assert!(y > g.sea_level() as f64, "spawn {x} {y} {z}");
        let pos = ChunkPos::new((x as i32) >> 4, (z as i32) >> 4);
        // The spawn chunk was handed back, so a request delivers it.
        g.request(pos);
        let c = g
            .poll()
            .into_iter()
            .find(|c| c.pos == pos)
            .expect("stored spawn chunk");
        let (lx, lz) = ((x as i32 & 15) as usize, (z as i32 & 15) as usize);
        let below = c.block(lx, y as i32 - 1, lz);
        assert!(
            !magnetite_data::blocks::collision_boxes(below).is_empty(),
            "solid ground"
        );
        assert!(magnetite_data::blocks::collision_boxes(c.block(lx, y as i32, lz)).is_empty());
    }

    use magnetite_worldgen::generator::steps;
    use std::sync::Mutex as StdMutex;

    fn state(name: &str) -> u32 {
        magnetite_data::blocks::default_state(name).unwrap()
    }

    fn stage_generator(seed: i64) -> &'static WorldGenerator {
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

    // A flat plugin world, no vanilla stage, a glowstone pillar from its populator.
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

        fn terrain(&self, pos: ChunkPos, s: u32, _: i32, states: &mut [u32], _: &mut Vec<u32>) {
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
            _: &mut [Arc<Vec<u32>>],
        ) -> u32 {
            self.populated.fetch_add(1, Ordering::Relaxed);
            states[4][(10 * 16 + 8) * 16 + 8] = state("minecraft:glowstone");
            1 << 4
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
        // Without vanilla stages in between, every chunk takes all steps in one call.
        assert!(
            stages
                .calls
                .lock()
                .unwrap()
                .iter()
                .all(|&(_, s)| s == steps::NOISE | steps::SURFACE | steps::CAVES)
        );
        assert!(stages.populated.load(Ordering::Relaxed) >= 9);
        // The spawn stands on the populator block, found by searching the whole plugin column.
        assert_eq!(g.spawn_point()[1], -53.0);
    }

    // Keeps vanilla noise and surface, then lays glass on top in the later steps.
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

        fn terrain(&self, _: ChunkPos, s: u32, min_y: i32, states: &mut [u32], _: &mut Vec<u32>) {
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
            _: &mut [Arc<Vec<u32>>],
        ) -> u32 {
            0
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
        // Noise runs before the vanilla surface, the later steps share one call.
        assert!(calls.contains(&steps::NOISE));
        assert!(calls.contains(&(steps::SURFACE | steps::CAVES)));
        assert!(!calls.contains(&(steps::NOISE | steps::SURFACE | steps::CAVES)));
        assert!(stages.saw_noise.load(Ordering::Relaxed) > 0);
    }

    // Vanilla terrain with a populator that sets a biome and a block, plus a finish step.
    #[derive(Default)]
    struct PopulateOnly {
        populated: AtomicUsize,
        finished: AtomicUsize,
    }

    impl Stages for PopulateOnly {
        fn plan(&self, _: ChunkPos) -> Plan {
            panic!("a populate only world never asks for a plan")
        }

        fn terrain(&self, _: ChunkPos, _: u32, _: i32, _: &mut [u32], _: &mut Vec<u32>) {
            panic!("a populate only world keeps vanilla terrain")
        }

        fn populate(
            &self,
            _: ChunkPos,
            _: i32,
            states: &mut [Vec<u32>],
            biomes: &mut [Arc<Vec<u32>>],
        ) -> u32 {
            self.populated.fetch_add(1, Ordering::Relaxed);
            let top = states[4].len() / 256 - 1;
            states[4][top * 256 + 5 * 16 + 5] = state("minecraft:gold_block");
            let desert = magnetite_world::biome_id("minecraft:desert");
            Arc::make_mut(&mut biomes[1]).fill(desert);
            (1 << 4) | (1 << 1)
        }

        fn base_height(&self, _: i32, _: i32, _: HeightmapKind) -> Option<i32> {
            None
        }

        fn populate_only(&self) -> bool {
            true
        }

        fn finish(&self, chunk: &mut Chunk) -> Vec<Compound> {
            self.finished.fetch_add(1, Ordering::Relaxed);
            let mut pig = Compound::new();
            pig.insert(
                "id".into(),
                magnetite_nbt::Tag::String("minecraft:pig".into()),
            );
            chunk.unsaved = true;
            vec![pig]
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
        // Every center in the square wrote its north neighbour desert, which covers this chunk.
        let desert = magnetite_world::biome_id("minecraft:desert");
        assert!(c.sections.iter().all(|s| s.biomes.get(0) == desert));
        assert_eq!(g.take_entities(center).len(), 1);
        assert!(stages.populated.load(Ordering::Relaxed) >= 9);
        assert!(stages.finished.load(Ordering::Relaxed) >= 1);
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
        g.finish();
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
}
