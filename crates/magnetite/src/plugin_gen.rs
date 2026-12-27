// Plugin chunk generators, biome providers and block populators.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::NOT_NOW;
use crate::structure_events::StructureWatch;
use crate::worlds::{Gen, WorldDef, saved_spawn};
use magnetite_anvil::{ProtoContent, block_entity_from, block_entity_tag};
use magnetite_chunkgen::{ChunkGen, Plan, Serve, Stages};
use magnetite_data::dims;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Decode, Encode};
use magnetite_world::{
    BlockEntity, ChunkPos, ColumnBiomes, FlatGenerator, Kind, PalettedContainer,
};
use magnetite_worldgen::biome::{BiomeSource, PluginBiomes, PluginSource};
use magnetite_worldgen::generator::{PluginHooks, WorldGenerator};
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use magnetite_worldgen::shape::GenTick;
use magnetite_worldgen::{Grown, HeightmapKind};
use parking_lot::Mutex;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// Flag bit of a world with a plugin chunk generator.
pub(crate) const GENERATOR: u32 = 1;
/// Flag bit of a world with a plugin biome provider.
pub(crate) const PROVIDER: u32 = 2;
/// Flag bit of a biome provider that reads the climate values.
pub(crate) const CLIMATE: u32 = 4;

// Operations of the generator upcall.
const UP_PLAN: i32 = 0;
const UP_TERRAIN: i32 = 1;
const UP_POPULATE: i32 = 2;
const UP_BIOMES: i32 = 3;
const UP_BIOME_LIST: i32 = 4;
const UP_BASE_HEIGHT: i32 = 5;
const UP_BIOME_AT: i32 = 6;
const UP_STRUCTURES: i32 = 7;
const UP_REGION_CALLS: i32 = 8;

// Plan bits of the plan upcall.
const PLAN_NOISE: i32 = 1;
const PLAN_MOBS: i32 = 16;
const PLAN_ALL: i32 = 31;

// Answer of the base height upcall when the plugin keeps the vanilla height.
const NO_HEIGHT: i32 = i32::MIN;

const FAILED: i32 = -4;

type GenFn = extern "C" fn(i32, i32, i32, i32, *mut u8, i32, *mut u8, i32) -> i32;

static UPCALL: AtomicUsize = AtomicUsize::new(0);

// World generators of plugin worlds by world id.
static GENERATORS: Mutex<Option<HashMap<u8, Arc<WorldGenerator>>>> = Mutex::new(None);

// A buffer pointer and its element count.
type Buf = (*mut u8, i32);

const NONE: Buf = (std::ptr::null_mut(), 0);

// Calls the Java generator upcall.
fn call(op: i32, world: u8, x: i32, z: i32, a: Buf, b: Buf) -> Option<i32> {
    let addr = UPCALL.load(Ordering::Acquire);
    if addr == 0 {
        return None;
    }
    // Safe because Java installs a global upcall stub with exactly this signature and keeps it.
    let f = unsafe { std::mem::transmute::<usize, GenFn>(addr) };
    Some(f(op, i32::from(world), x, z, a.0, a.1, b.0, b.1))
}

// True while a populator waits for the server thread.
static ASKED: AtomicBool = AtomicBool::new(false);

// The pipelines a server thread waits for. The last one is the innermost wait.
static AWAITED: Mutex<Vec<ChunkGen>> = Mutex::new(Vec::new());

// Longest work for populators in one main window.
const WINDOW: Duration = Duration::from_millis(5);

thread_local! {
    // True while this thread runs calls of populators.
    static HELPS: Cell<bool> = const { Cell::new(false) };
}

/// True while the server thread runs calls of populators.
pub(crate) fn helps() -> bool {
    HELPS.with(Cell::get)
}

/// Runs the calls populators wait for on the server thread.
pub(crate) fn help(game: &Game, longest: Duration) {
    if helps() || !ASKED.swap(false, Ordering::AcqRel) {
        return;
    }
    let micros = i32::try_from(longest.as_micros()).unwrap_or(i32::MAX);
    HELPS.with(|h| h.set(true));
    let left = crate::world_access::lend(game, || call(UP_REGION_CALLS, 0, micros, 0, NONE, NONE));
    HELPS.with(|h| h.set(false));
    if left == Some(1) {
        ASKED.store(true, Ordering::Release);
    }
}

/// Runs the calls of populators in the main window.
pub(crate) fn help_in_window(game: &Game) {
    help(game, WINDOW);
}

/// Lets the server thread run calls of populators while it waits for a pipeline.
pub(crate) struct Helper<'a> {
    game: &'a Game,
    awaited: &'a ChunkGen,
}

impl<'a> Helper<'a> {
    pub fn new(game: &'a Game, awaited: &'a ChunkGen) -> Self {
        AWAITED.lock().push(awaited.clone());
        Self { game, awaited }
    }
}

impl Serve for Helper<'_> {
    fn asked(&self) -> bool {
        !helps() && ASKED.load(Ordering::Acquire)
    }

    fn run(&mut self) {
        help(self.game, Duration::MAX);
    }
}

impl Drop for Helper<'_> {
    fn drop(&mut self) {
        // Servers in one process can end their waits in any order.
        let mut all = AWAITED.lock();
        let own = |cg: &ChunkGen| Arc::ptr_eq(cg.generator(), self.awaited.generator());
        if let Some(i) = all.iter().rposition(own) {
            all.remove(i);
        }
    }
}

// One bit per world id.
struct WorldBits([AtomicU64; 4]);

impl WorldBits {
    const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 4])
    }

    fn set(&self, dim: u8, on: bool) {
        let bit = 1u64 << (dim & 63);
        let word = &self.0[dim as usize >> 6];
        if on {
            word.fetch_or(bit, Ordering::Relaxed);
        } else {
            word.fetch_and(!bit, Ordering::Relaxed);
        }
    }

    fn any(&self) -> bool {
        self.0.iter().any(|w| w.load(Ordering::Relaxed) != 0)
    }

    fn get(&self, dim: u8) -> bool {
        self.0[dim as usize >> 6].load(Ordering::Relaxed) & (1 << (dim & 63)) != 0
    }
}

// Worlds with plugin flags.
static PLUGIN_WORLDS: WorldBits = WorldBits::new();
// Worlds whose Bukkit world has block populators.
static POPULATED: WorldBits = WorldBits::new();

fn mark(dim: u8, on: bool) {
    PLUGIN_WORLDS.set(dim, on);
}

/// True when a world generates through Java.
pub(crate) fn generates(dim: u8) -> bool {
    PLUGIN_WORLDS.get(dim) || POPULATED.get(dim)
}

/// True when some world has block populators.
pub(crate) fn populates() -> bool {
    POPULATED.any()
}

/// True when the plugin generator wants the first vanilla mobs.
pub(crate) fn generates_mobs(dim: u8, pos: ChunkPos) -> bool {
    match call(UP_PLAN, dim, pos.x, pos.z, NONE, NONE) {
        Some(bits) if bits >= 0 => bits & PLAN_MOBS != 0,
        _ => true,
    }
}

/// Gives a new world definition its plugin flags and notes the world.
pub(crate) fn adopt(def: &mut WorldDef, flags: u32) {
    wrap(&mut def.generator, flags);
    mark(def.id, matches!(def.generator, Gen::Plugin { .. }));
}

/// Puts plugin flags around a generator.
pub(crate) fn wrap(generator: &mut Gen, flags: u32) {
    if flags == 0 {
        return;
    }
    let base = match std::mem::replace(generator, Gen::Debug) {
        Gen::Plugin { base, .. } => base,
        other => Box::new(other),
    };
    *generator = Gen::Plugin { base, flags };
}

// Keeps a state id inside the block state table.
fn valid_state(s: u32) -> u32 {
    if s < magnetite_data::blocks::STATE_COUNT {
        s
    } else {
        0
    }
}

fn biome_count() -> u32 {
    magnetite_world::biome_count() as u32
}

fn plains() -> u32 {
    magnetite_data::network::registry("minecraft:worldgen/biome")
        .and_then(|r| r.id_of("minecraft:plains"))
        .unwrap_or(0)
}

/// The square a populator on this thread works on.
#[derive(Clone, Copy)]
struct Square {
    world: u8,
    center: ChunkPos,
    states: *mut Vec<u32>,
    biomes: *mut Arc<ColumnBiomes>,
    content: *mut ProtoContent,
}

impl Square {
    // Slot of a chunk in the square.
    fn slot(&self, c: ChunkPos) -> Option<usize> {
        let (dx, dz) = (c.x - self.center.x + 1, c.z - self.center.z + 1);
        ((0..3).contains(&dx) && (0..3).contains(&dz)).then_some((dz * 3 + dx) as usize)
    }
}

thread_local! {
    static SQUARE: Cell<Option<Square>> = const { Cell::new(None) };
    // Ticks the populator on this thread asked for so far.
    static TICKS: RefCell<Vec<GenTick>> = const { RefCell::new(Vec::new()) };
    // Block biomes of the chunk whose terrain steps this worker runs in Java.
    static COLUMN: Cell<Option<(u8, *mut ColumnBiomes)>> = const { Cell::new(None) };
    // Plan bits of the chunk whose terrain this worker builds.
    static PLAN_BITS: Cell<Option<(u8, ChunkPos, i32)>> = const { Cell::new(None) };
}

/// The vanilla generator a plugin generator runs around.
enum Base {
    /// Vanilla noise terrain.
    Noise,
    /// Superflat layers from the lowest y.
    Flat(Vec<u32>),
    /// The debug world.
    Debug,
}

/// The Java stages of a world.
struct JavaStages {
    world: u8,
    /// Terrain and decoration stay vanilla.
    vanilla: bool,
    base: Base,
}

// Trees of populators, vanilla biome lookups and structure events use the generator.
fn note(world: u8, generator: &Arc<WorldGenerator>) {
    generator.set_structure_events(Arc::new(StructureWatch { world }));
    let old = GENERATORS
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(world, generator.clone());
    if let Some(old) = old.filter(|old| !Arc::ptr_eq(old, generator)) {
        magnetite_chunkgen::forget_generator(&old);
    }
}

/// Lets go of the generator of a world that goes away.
pub(crate) fn forget(world: u8) {
    let old = GENERATORS.lock().as_mut().and_then(|m| m.remove(&world));
    if let Some(old) = old {
        magnetite_chunkgen::forget_generator(&old);
    }
}

// The generator of a world.
fn of_world(world: u8) -> Option<Arc<WorldGenerator>> {
    GENERATORS.lock().as_ref()?.get(&world).cloned()
}

/// Populator stages of a vanilla world.
pub(crate) fn populate_only(world: u8, generator: &Arc<WorldGenerator>) -> Arc<dyn Stages> {
    note(world, generator);
    Arc::new(JavaStages {
        world,
        vanilla: true,
        base: Base::Noise,
    })
}

impl Stages for JavaStages {
    fn plan(&self, pos: ChunkPos) -> Plan {
        if self.vanilla {
            return Plan::VANILLA;
        }
        let bits = match call(UP_PLAN, self.world, pos.x, pos.z, NONE, NONE) {
            Some(bits) if bits >= 0 => bits,
            _ => PLAN_ALL,
        };
        PLAN_BITS.with(|p| p.set(Some((self.world, pos, bits))));
        let decorations = bits & 8 != 0;
        match self.base {
            Base::Noise => Plan {
                noise: bits & PLAN_NOISE != 0,
                surface: bits & 2 != 0,
                carvers: bits & 4 != 0,
                decorations,
            },
            // Superflat has no surface or caves. A debug world has no terrain of its own.
            Base::Flat(_) | Base::Debug => Plan {
                noise: false,
                surface: false,
                carvers: false,
                decorations,
            },
        }
    }

    fn terrain(
        &self,
        pos: ChunkPos,
        steps: u32,
        min_y: i32,
        states: &mut [u32],
        biomes: &mut ColumnBiomes,
    ) {
        if let Base::Flat(layers) = &self.base
            && steps & magnetite_worldgen::generator::steps::NOISE != 0
            && PLAN_BITS
                .with(Cell::get)
                .is_some_and(|(w, p, bits)| w == self.world && p == pos && bits & PLAN_NOISE != 0)
        {
            for (y, &s) in layers.iter().enumerate() {
                if let Some(layer) = states.get_mut(y * 256..(y + 1) * 256) {
                    layer.fill(s);
                }
            }
        }
        let height = (states.len() / 256) as i32;
        let mut meta = [steps as i32, min_y, height];
        // Java reads and writes the block biomes through the generator host call while it runs.
        COLUMN.with(|c| c.set(Some((self.world, std::ptr::from_mut(biomes)))));
        call(
            UP_TERRAIN,
            self.world,
            pos.x,
            pos.z,
            (states.as_mut_ptr().cast(), states.len() as i32),
            (meta.as_mut_ptr().cast(), meta.len() as i32),
        );
        COLUMN.with(|c| c.set(None));
        for s in states.iter_mut() {
            *s = valid_state(*s);
        }
    }

    fn populate(
        &self,
        center: ChunkPos,
        min_y: i32,
        states: &mut [Vec<u32>],
        biomes: &mut [Arc<ColumnBiomes>],
        content: &mut [ProtoContent],
    ) -> Grown {
        if self.vanilla && !POPULATED.get(self.world) {
            return Grown::default();
        }
        let Some(len) = states.first().map(Vec::len) else {
            return Grown::default();
        };
        let nine = states.len() == 9 && biomes.len() == 9 && content.len() == 9;
        if !nine || states.iter().any(|s| s.len() != len) {
            return Grown::default();
        }
        let height = (len / 256) as i32;
        if biomes
            .iter()
            .any(|b| b.min_y != min_y || b.height() != height)
        {
            return Grown::default();
        }
        let mut pointers: Vec<i64> = states.iter_mut().map(|s| s.as_mut_ptr() as i64).collect();
        let mut meta = [min_y, height];
        // Populators read and write block biomes through the generator host call while they run.
        let square = Square {
            world: self.world,
            center,
            states: states.as_mut_ptr(),
            biomes: biomes.as_mut_ptr(),
            content: content.as_mut_ptr(),
        };
        SQUARE.with(|s| s.set(Some(square)));
        let r = call(
            UP_POPULATE,
            self.world,
            center.x,
            center.z,
            (pointers.as_mut_ptr().cast(), pointers.len() as i32),
            (meta.as_mut_ptr().cast(), meta.len() as i32),
        );
        SQUARE.with(|s| s.set(None));
        // A populator may only ask for ticks.
        let ticks = TICKS.take();
        let mask = r.map_or(0, |m| if m > 0 { m as u32 & 0x1ff } else { 0 });
        for i in (0..9).filter(|i| mask & (1 << i) != 0) {
            for v in states[i].iter_mut() {
                *v = valid_state(*v);
            }
        }
        Grown {
            changed: mask,
            ticks,
            ..Default::default()
        }
    }

    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
        if self.vanilla {
            return None;
        }
        java_base_height(self.world, x, z, kind)
    }

    fn populate_only(&self) -> bool {
        self.vanilla
    }
}

// Asks the plugin generator for the base height of a column.
fn java_base_height(world: u8, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
    let k = match kind {
        HeightmapKind::WorldSurfaceWg => 0,
        HeightmapKind::OceanFloorWg => 1,
    };
    let r = call(UP_BASE_HEIGHT, world, x, z, (std::ptr::null_mut(), k), NONE)?;
    (r != NO_HEIGHT).then_some(r)
}

/// Plugin answers the vanilla generator asks first.
struct JavaHooks {
    world: u8,
}

impl PluginHooks for JavaHooks {
    fn base_height(&self, x: i32, z: i32, kind: HeightmapKind) -> Option<i32> {
        java_base_height(self.world, x, z, kind)
    }

    fn structures(&self, pos: ChunkPos) -> bool {
        call(UP_STRUCTURES, self.world, pos.x, pos.z, NONE, NONE).is_none_or(|r| r != 0)
    }
}

/// The Java side of a plugin biome provider.
struct JavaBiomes {
    world: u8,
    climate: bool,
}

impl PluginBiomes for JavaBiomes {
    fn wants_climate(&self) -> bool {
        self.climate
    }

    fn biome(&self, qx: i32, qy: i32, qz: i32, climate: Option<[f32; 6]>) -> u32 {
        let mut q = [qx, qy, qz];
        let mut c = climate.unwrap_or_default();
        let n = if climate.is_some() { 6 } else { 0 };
        match call(
            UP_BIOME_AT,
            self.world,
            qx,
            qz,
            (c.as_mut_ptr().cast(), n),
            (q.as_mut_ptr().cast(), 3),
        ) {
            Some(id) if id >= 0 && (id as u32) < biome_count() => id as u32,
            _ => plains(),
        }
    }

    fn chunk(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        min_qy: i32,
        quarts_y: i32,
        climate: Option<&[[f32; 6]]>,
    ) -> Vec<u32> {
        let n = (quarts_y.max(0) * 16) as usize;
        let mut out = vec![0i32; n + 2];
        out[0] = min_qy;
        out[1] = quarts_y;
        let mut flat: Vec<f32> = climate
            .map(|c| c.iter().flatten().copied().collect())
            .unwrap_or_default();
        let r = call(
            UP_BIOMES,
            self.world,
            chunk_x,
            chunk_z,
            (flat.as_mut_ptr().cast(), flat.len() as i32),
            (out.as_mut_ptr().cast(), out.len() as i32),
        );
        let fallback = plains();
        if r != Some(0) {
            return vec![fallback; n];
        }
        let count = biome_count();
        out[2..]
            .iter()
            .map(|&id| {
                if id >= 0 && (id as u32) < count {
                    id as u32
                } else {
                    fallback
                }
            })
            .collect()
    }

    fn possible(&self) -> Vec<u32> {
        let mut out = vec![0i32; 256];
        for _ in 0..2 {
            let cap = out.len() as i32;
            let Some(n) = call(
                UP_BIOME_LIST,
                self.world,
                0,
                0,
                NONE,
                (out.as_mut_ptr().cast(), cap),
            ) else {
                break;
            };
            if n < 0 {
                break;
            }
            if n <= cap {
                let count = biome_count();
                let mut list: Vec<u32> = Vec::new();
                for &id in &out[..n as usize] {
                    if id >= 0 && (id as u32) < count && !list.contains(&(id as u32)) {
                        list.push(id as u32);
                    }
                }
                return list;
            }
            out = vec![0i32; n as usize];
        }
        vec![plains()]
    }
}

/// Chunk sources of a world with plugin flags.
pub(crate) fn build(
    def: &WorldDef,
    base: &Gen,
    flags: u32,
    threads: usize,
) -> Result<(Option<ChunkGen>, FlatGenerator), String> {
    let (min_y, max_y) = dims::y_range(def.id);
    let env_noise = || match Gen::vanilla(def.env.stem()) {
        Gen::Noise { settings, .. } => Ok(settings),
        _ => Err("no vanilla generator for the environment".to_owned()),
    };
    let fixed = |biome: &str| serde_json::json!({ "type": "minecraft:fixed", "biome": biome });
    let mut flat = None;
    let (settings, biomes, stage_base, structures) = match base {
        Gen::Noise { settings, biomes } => (
            settings.clone(),
            biomes.clone(),
            Base::Noise,
            def.structures,
        ),
        // A debug world ignores a biome provider without a generator.
        Gen::Debug if flags & GENERATOR == 0 => {
            tracing::warn!(
                "{} has a plugin biome provider on a DEBUG world, which keeps its vanilla biomes",
                def.name
            );
            let plain = WorldDef {
                generator: base.clone(),
                ..def.clone()
            };
            return crate::worldgen::build(&plain, threads);
        }
        Gen::Flat(f) => {
            let mut s = crate::worldgen::flat_settings(f, max_y - min_y + 1)?;
            // A plugin generator places structures the way noise worlds do.
            if flags & GENERATOR != 0 {
                s.sets = None;
                s.seeded_rings = true;
            }
            let base = Base::Flat(s.layers.clone());
            flat = Some(s);
            (
                def.generator.to_json(),
                fixed(&f.biome),
                base,
                def.structures,
            )
        }
        Gen::Debug => (
            env_noise()?,
            fixed("minecraft:plains"),
            Base::Debug,
            def.structures,
        ),
        Gen::Plugin { base, .. } => return build(def, base, flags, threads),
    };
    let kind = match stage_base {
        Base::Noise => "noise",
        Base::Flat(_) => "flat",
        Base::Debug => "debug",
    };
    let key = format!(
        "plugin/{}/{}/{}/{structures}/{flags}/{kind}/{settings}/{biomes}",
        def.id, def.key, def.seed
    );
    let world = def.id;
    let generator = magnetite_chunkgen::cached_generator(&key, || {
        let mut source = BiomeSource::from_json(&biomes)?;
        if flags & PROVIDER != 0 {
            source = BiomeSource::Plugin(PluginSource {
                provider: Arc::new(JavaBiomes {
                    world,
                    climate: flags & CLIMATE != 0,
                }),
                vanilla: Box::new(source),
            });
        }
        let flavor = crate::worldgen::flavor(def);
        let range = (min_y, max_y - min_y + 1);
        let mut g = if let Some(flat) = flat {
            WorldGenerator::superflat(flavor, def.seed, source, range, flat)?
        } else {
            let s = match &settings {
                serde_json::Value::String(name) => NoiseGeneratorSettings::load(name)?,
                inline => NoiseGeneratorSettings::from_json(&def.key, inline)?,
            };
            WorldGenerator::custom(flavor, def.seed, s, source, range)?
        };
        g.set_structures(structures);
        Ok(g)
    })?;
    if flags & GENERATOR != 0 {
        generator.set_plugin_hooks(Arc::new(JavaHooks { world }));
    }
    note(world, &generator);
    let stage_base = match (stage_base, generator.flat_layers()) {
        (Base::Flat(_), Some(layers)) => Base::Flat(layers.to_vec()),
        (base, _) => base,
    };
    // A provider alone keeps vanilla stages.
    let vanilla = flags & GENERATOR == 0 && !matches!(stage_base, Base::Debug);
    let stages: Arc<dyn Stages> = Arc::new(JavaStages {
        world,
        vanilla,
        base: stage_base,
    });
    let cg = ChunkGen::with_stages(generator, threads, world, stages)?;
    Ok((Some(cg), FlatGenerator::default()))
}

/// Sub operations of the generator host call.
mod sub {
    pub const INSTALL: i32 = 0;
    pub const SPAWN: i32 = 1;
    pub const ATTACH: i32 = 2;
    pub const VANILLA_BIOME: i32 = 3;
    pub const LOAD: i32 = 4;
    pub const POPULATORS: i32 = 5;
    pub const REGION_READ: i32 = 6;
    pub const REGION_WRITE: i32 = 7;
    pub const TREE: i32 = 8;
    pub const BIOMES_READ: i32 = 9;
    pub const BIOMES_WRITE: i32 = 10;
    pub const SCHEDULE: i32 = 11;
    pub const ASK: i32 = 12;
}

/// Writes the block biomes of sections as runs in block order from the lowest.
pub(crate) fn write_biome_runs<'a>(
    w: &mut WireWriter,
    sections: impl Iterator<Item = &'a PalettedContainer>,
) {
    let runs = biome_runs(sections);
    w.int(runs.len() as i32);
    for (n, b) in runs {
        w.int(n).int(b as i32);
    }
}

/// The block biomes of sections as runs of one biome in block order from the lowest.
pub(crate) fn biome_runs<'a>(
    sections: impl Iterator<Item = &'a PalettedContainer>,
) -> Vec<(i32, u32)> {
    let mut runs: Vec<(i32, u32)> = Vec::new();
    let mut push = |n: i32, b: u32| match runs.last_mut() {
        Some(last) if last.1 == b => last.0 += n,
        _ => runs.push((n, b)),
    };
    for s in sections {
        match s.palette() {
            Some(&[one]) => push(4096, one),
            _ => (0..4096).for_each(|i| push(1, s.get(i))),
        }
    }
    runs
}

// Reads biome runs over a whole column into its sections.
fn read_biome_runs(r: &mut WireReader<'_>, column: &mut ColumnBiomes) -> Result<(), i32> {
    let total = column.sections.len() * 4096;
    let count = biome_count();
    let mut values = Vec::with_capacity(total);
    for _ in 0..r.int().ok_or(-1)? {
        let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
        let b = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
        if b >= count || values.len() + n > total {
            return Err(-1);
        }
        values.extend(std::iter::repeat_n(b, n));
    }
    if values.len() != total {
        return Err(-1);
    }
    for (section, v) in column.sections.iter_mut().zip(values.chunks(4096)) {
        if v.iter().enumerate().any(|(i, &b)| section.get(i) != b) {
            *section = PalettedContainer::from_values(Kind::Biomes, v);
        }
    }
    Ok(())
}

// Runs a closure on the block biomes Rust lent to the Java call on this thread.
fn lent_biomes<R>(
    dim: u8,
    slot: i32,
    f: impl FnOnce(&mut ColumnBiomes) -> Result<R, i32>,
) -> Result<R, i32> {
    if let Some((world, column)) = COLUMN.with(Cell::get) {
        if world != dim || slot != 0 {
            return Err(-1);
        }
        // Safe because the terrain call lent this column to this thread and waits for Java.
        return f(unsafe { &mut *column });
    }
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let i = usize::try_from(slot).ok().filter(|&i| i < 9).ok_or(-1)?;
    // Safe because the populate call lent these columns to this thread and waits for Java.
    let biomes = unsafe { std::slice::from_raw_parts_mut(sq.biomes, 9) };
    f(Arc::make_mut(&mut biomes[i]))
}

fn read_compound(r: &mut WireReader<'_>) -> Result<Compound, i32> {
    let mut b = r.bytes().ok_or(-1)?;
    match magnetite_nbt::read_network(&mut b) {
        Ok(Some(Tag::Compound(c))) => Ok(c),
        Ok(None) => Ok(Compound::new()),
        _ => Err(-1),
    }
}

fn write_compound(w: &mut WireWriter, c: &Compound) {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(c.clone())));
    w.bytes(&bytes);
}

fn chunk_list(r: &mut WireReader<'_>) -> Result<Vec<ChunkPos>, i32> {
    let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    let mut out = Vec::with_capacity(n.min(9));
    for _ in 0..n {
        out.push(ChunkPos::new(r.int().ok_or(-1)?, r.int().ok_or(-1)?));
    }
    Ok(out)
}

// Runs a closure on what a chunk of the square lent to the Java call on this thread holds.
fn lent_content<R>(
    dim: u8,
    chunk: ChunkPos,
    f: impl FnOnce(&mut ProtoContent) -> R,
) -> Result<R, i32> {
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let i = sq.slot(chunk).ok_or(-1)?;
    // Safe because the populate call lent the contents to this thread and waits for Java.
    let content = unsafe { std::slice::from_raw_parts_mut(sq.content, 9) };
    Ok(f(&mut content[i]))
}

// Block entities as x. Entities as saved data.
pub(crate) fn write_content(w: &mut WireWriter, content: &ProtoContent, chunk: ChunkPos) {
    let bes: Vec<([i32; 3], BlockEntity)> = content
        .block_entities
        .iter()
        .filter_map(|c| block_entity_from(c, chunk))
        .collect();
    w.int(bes.len() as i32);
    for ([x, y, z], be) in &bes {
        w.int(*x).int(*y).int(*z).str(&be.kind);
        write_compound(w, &be.data);
        match magnetite_block::redstone::container::container_size(&be.kind) {
            Some(size) => {
                w.int(size as i32);
                for s in magnetite_block::redstone::container::read_items(be, size) {
                    let mut bytes = Vec::new();
                    if !s.is_empty() {
                        s.encode(&mut bytes);
                    }
                    w.bytes(&bytes);
                }
            }
            None => {
                w.int(-1);
            }
        }
    }
    w.int(content.entities.len() as i32);
    for c in &content.entities {
        write_compound(w, c);
    }
}

// Reads the block entities and entities Java left in a chunk.
pub(crate) fn read_content(
    r: &mut WireReader<'_>,
    chunk: ChunkPos,
) -> Result<(Vec<Compound>, Vec<Compound>), i32> {
    let (mut block_entities, mut entities) = (Vec::new(), Vec::new());
    for _ in 0..r.int().ok_or(-1)? {
        let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        let kind = r.str().ok_or(-1)?.to_owned();
        let mut be = BlockEntity {
            kind,
            data: read_compound(r)?,
        };
        let slots = r.int().ok_or(-1)?;
        if slots >= 0 {
            let mut items = Vec::with_capacity(slots as usize);
            for _ in 0..slots {
                let mut b = r.bytes().ok_or(-1)?;
                items.push(if b.is_empty() {
                    ItemStack::empty()
                } else {
                    ItemStack::decode(&mut b).map_err(|_| -1)?
                });
            }
            magnetite_block::redstone::container::write_items(&mut be, &items);
        }
        if (pos[0] >> 4, pos[2] >> 4) == (chunk.x, chunk.z) {
            block_entities.push(block_entity_tag(pos, &be));
        }
    }
    for _ in 0..r.int().ok_or(-1)? {
        let mut tag = read_compound(r)?;
        resolve_equipment(&mut tag);
        entities.push(tag);
    }
    Ok((block_entities, entities))
}

// Java sends equipment it set as item codec bytes.
fn resolve_equipment(tag: &mut Compound) {
    if let Some(Tag::List(riders)) = tag.get_mut("Passengers") {
        for rider in riders {
            if let Tag::Compound(rider) = rider {
                resolve_equipment(rider);
            }
        }
    }
    let Some(Tag::Compound(eq)) = tag.get_mut("equipment") else {
        return;
    };
    for (_, v) in eq.iter_mut() {
        let Tag::Compound(item) = v else {
            continue;
        };
        let Some(Tag::ByteArray(b)) = item.get("magnetite:item") else {
            continue;
        };
        let bytes: Vec<u8> = b.iter().map(|x| *x as u8).collect();
        if let Ok(stack) = ItemStack::decode(&mut bytes.as_slice()) {
            *v = Tag::Compound(magnetite_entity::item_to_nbt(&stack));
        }
    }
}

/// The generator host call.
pub(crate) fn host_op(
    host: &GameHost,
    world: i32,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    match r.int().ok_or(-1)? {
        sub::INSTALL => {
            let addr = usize::try_from(r.long().ok_or(-1)?).map_err(|_| -1)?;
            if addr == 0 {
                return Err(-1);
            }
            UPCALL.store(addr, Ordering::Release);
        }
        sub::SPAWN => {
            let dim = host.world_dim(world).ok_or(-1)?;
            let fixed = if r.int().ok_or(-1)? != 0 {
                let p = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                Some((p, r.float().ok_or(-1)?))
            } else {
                None
            };
            let (p, yaw) = crate::world_access::game_mut(|g| g.plugin_world_spawn(dim, fixed))
                .ok_or(NOT_NOW)??;
            w.int(p[0]).int(p[1]).int(p[2]).int(yaw.to_bits() as i32);
        }
        sub::ATTACH => {
            let dim = host.world_dim(world).ok_or(-1)?;
            let flags = r.int().ok_or(-1)? as u32;
            let needs =
                crate::world_access::game_mut(|g| g.plugin_attach(dim, flags)).ok_or(NOT_NOW)??;
            w.int(i32::from(needs));
        }
        sub::VANILLA_BIOME => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let g = of_world(dim).ok_or(NOT_NOW)?;
            let (qx, qy, qz) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?);
            w.int(g.vanilla_biome_at(qx, qy, qz).id as i32);
        }
        sub::LOAD => {
            // Block reads of plugin worlds load their chunks here.
            let dim = host.world_dim(world).ok_or(-1)?;
            let chunks = chunk_list(r)?;
            if !crate::world_access::load_chunks(dim, &chunks) {
                return Err(NOT_NOW);
            }
        }
        sub::POPULATORS => {
            // Java reports when the populator list of a world becomes empty or not.
            let dim = u8::try_from(world).map_err(|_| -1)?;
            POPULATED.set(dim, r.int().ok_or(-1)? != 0);
        }
        sub::REGION_READ => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let chunks = chunk_list(r)?;
            for c in chunks {
                lent_content(dim, c, |content| write_content(w, content, c))?;
            }
        }
        sub::REGION_WRITE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let n = r.int().ok_or(-1)?;
            for _ in 0..n {
                let c = ChunkPos::new(r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                let left = read_content(r, c)?;
                lent_content(dim, c, |content| {
                    (content.block_entities, content.entities) = left;
                })?;
            }
        }
        sub::TREE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let origin = (r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?);
            let feature = r.str().ok_or(-1)?.to_owned();
            let seed = r.long().ok_or(-1)?;
            // A captured tree comes back as changed blocks and leaves the square as it was.
            if r.int().unwrap_or(0) != 0 {
                let (changes, grown) = grow_captured(dim, origin, &feature, seed)?;
                w.int(changes.len() as i32);
                for (p, s) in changes {
                    w.int(p[0]).int(p[1]).int(p[2]).int(s as i32);
                }
                write_grown(w, grown);
                return Ok(());
            }
            let grown = grow(dim, origin, &feature, seed)?;
            w.int(grown.changed as i32);
            write_grown(w, grown);
        }
        sub::ASK => {
            // A populator queued a call for the server thread.
            ASKED.store(true, Ordering::Release);
            let awaited = AWAITED.lock().last().cloned();
            if let Some(cg) = awaited {
                cg.nudge();
            }
        }
        sub::SCHEDULE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            SQUARE
                .with(Cell::get)
                .filter(|s| s.world == dim)
                .ok_or(NOT_NOW)?;
            let fluid = r.int().ok_or(-1)? != 0;
            let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
            let state = valid_state(r.int().ok_or(-1)? as u32);
            let tick = if fluid {
                GenTick::fluid(pos, state)
            } else {
                Some(GenTick::block(pos, state))
            };
            TICKS.with_borrow_mut(|all| all.extend(tick));
        }
        sub::BIOMES_READ => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let slot = r.int().ok_or(-1)?;
            lent_biomes(dim, slot, |c| {
                w.int(c.min_y).int(c.height());
                write_biome_runs(w, c.sections.iter());
                Ok(())
            })?;
        }
        sub::BIOMES_WRITE => {
            let dim = u8::try_from(world).map_err(|_| -1)?;
            let slot = r.int().ok_or(-1)?;
            lent_biomes(dim, slot, |c| read_biome_runs(r, c))?;
        }
        _ => return Err(-1),
    }
    Ok(())
}

// Sends the block entities and entities that came with a grown feature.
fn write_grown(w: &mut WireWriter, grown: Grown) {
    let mut held: BTreeMap<(i32, i32), ProtoContent> = BTreeMap::new();
    for b in grown.block_entities {
        let at = held.entry((b.pos.0 >> 4, b.pos.2 >> 4)).or_default();
        at.put_block_entity(b.nbt);
    }
    for e in grown.entities {
        let at = held.entry((e.pos.0 >> 4, e.pos.2 >> 4)).or_default();
        at.entities.push(e.to_nbt());
    }
    w.int(held.len() as i32);
    for ((x, z), content) in held {
        w.int(x).int(z);
        write_content(w, &content, ChunkPos::new(x, z));
    }
}

// The blocks a feature changed.
type ChangedBlocks = Vec<([i32; 3], u32)>;

// Grows a configured feature on a copy of the square and returns the changed blocks with the rest.
fn grow_captured(
    dim: u8,
    origin: (i32, i32, i32),
    feature: &str,
    seed: i64,
) -> Result<(ChangedBlocks, Grown), i32> {
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let g = of_world(dim).ok_or(NOT_NOW)?;
    // Safe because the populate call lent these slices to this thread and waits for Java.
    let (states, biomes) = unsafe {
        (
            std::slice::from_raw_parts(sq.states, 9),
            std::slice::from_raw_parts(sq.biomes.cast_const(), 9),
        )
    };
    let mut copy: Vec<Vec<u32>> = states.to_vec();
    let grown = g
        .place_feature_in(sq.center, &mut copy, biomes, feature, origin, seed)
        .ok_or(-1)?;
    let min_y = g.min_y().max(g.random_state().settings().min_y);
    let mut out = Vec::new();
    for (i, (before, after)) in states.iter().zip(&copy).enumerate() {
        let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
        let (bx, bz) = ((sq.center.x + dx) * 16, (sq.center.z + dz) * 16);
        for (k, (a, b)) in before.iter().zip(after).enumerate() {
            if a != b {
                let k = k as i32;
                out.push(([bx + (k & 15), min_y + k / 256, bz + ((k >> 4) & 15)], *b));
            }
        }
    }
    Ok((out, grown))
}

// Grows a configured feature into the square the populator on this thread works on.
fn grow(dim: u8, origin: (i32, i32, i32), feature: &str, seed: i64) -> Result<Grown, i32> {
    let sq = SQUARE
        .with(Cell::get)
        .filter(|s| s.world == dim)
        .ok_or(NOT_NOW)?;
    let g = of_world(dim).ok_or(NOT_NOW)?;
    // Safe because the populate call lent these slices to this thread and waits for Java.
    let (states, biomes) = unsafe {
        (
            std::slice::from_raw_parts_mut(sq.states, 9),
            std::slice::from_raw_parts(sq.biomes.cast_const(), 9),
        )
    };
    let mut grown = g
        .place_feature_in(sq.center, states, biomes, feature, origin, seed)
        .ok_or(-1)?;
    TICKS.with_borrow_mut(|all| all.append(&mut grown.ticks));
    Ok(grown)
}

impl Game {
    /// Sets the spawn of a new plugin generator world.
    pub(crate) fn plugin_world_spawn(
        &mut self,
        dim: u8,
        fixed: Option<([i32; 3], f32)>,
    ) -> Result<([i32; 3], f32), i32> {
        if dim == dims::OVERWORLD {
            let (p, yaw) = match fixed {
                Some(s) => s,
                None => self.with_dim(dim, |g| g.find_world_spawn()).ok_or(FAILED)?,
            };
            self.world.spawn = p;
            self.world.spawn_rot = [yaw, 0.0];
            self.spawn = [
                f64::from(p[0]) + 0.5,
                f64::from(p[1]),
                f64::from(p[2]) + 0.5,
            ];
            self.store.save_level(&self.world);
            return Ok((p, yaw));
        }
        match fixed {
            Some(s) => {
                // Loaded like any world a plugin just created.
                self.with_dim(dim, |_| ()).ok_or(FAILED)?;
                let d = self.worlds.get_mut(dim).ok_or(-1)?;
                d.spawn = Some(s);
                self.worlds.generation += 1;
                self.save_world_data();
                self.publish_worlds();
                Ok(s)
            }
            None => {
                if !self.ensure_spawn(dim) {
                    return Err(FAILED);
                }
                self.worlds.get(dim).and_then(|d| d.spawn).ok_or(FAILED)
            }
        }
    }

    /// Gives an existing world a plugin generator. True when it still needs its first spawn.
    pub(crate) fn plugin_attach(&mut self, dim: u8, flags: u32) -> Result<bool, i32> {
        let d = self.worlds.get_mut(dim).ok_or(-1)?;
        wrap(&mut d.generator, flags);
        mark(dim, true);
        let key = d.key.clone();
        let has_spawn = d.spawn.is_some();
        self.worlds.generation += 1;
        let needs = if dim == dims::OVERWORLD {
            !self.store.existed
        } else {
            !has_spawn && saved_spawn(&self.store.root, &self.store.files, &key).is_none()
        };
        if self.dims.active == dim || dim == dims::OVERWORLD {
            self.with_dim(dim, |g| g.rebuild_sources());
        } else if self.loaded_dims().contains(&dim) {
            // The world loads again with the new generator.
            let before = self.dims.active;
            self.unload_dim(dim);
            self.enter(before);
        }
        self.publish_worlds();
        tracing::info!("{} generates with a plugin generator", dims::key_of(dim));
        Ok(needs)
    }

    // Makes the chunk sources of the active world again from its definition.
    fn rebuild_sources(&mut self) {
        let Some(def) = self.worlds.get(self.dims.active).cloned() else {
            return;
        };
        let all = crate::worldgen::threads(&self.config);
        let threads = if def.id == dims::OVERWORLD {
            all
        } else {
            (all / 2).max(1)
        };
        match crate::worldgen::build(&def, threads) {
            Ok((cg, flat)) => {
                if let Some(cg) = &cg {
                    cg.set_storage(self.store.chunks.clone(), self.store.time.clone());
                }
                let atlas = cg.as_ref().map(|cg| crate::atlas::Atlas {
                    generator: cg.generator().clone(),
                    saved: self.store.chunks.clone(),
                });
                let mut maps = self.maps.lock();
                maps.atlas.remove(&def.id);
                maps.atlas.extend(atlas.map(|a| (def.id, a)));
                drop(maps);
                self.chunkgen = cg;
                self.generator = flat;
            }
            Err(e) => tracing::error!("cannot start the generator of {}: {e}", def.key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;
    use crate::host_ops::op;
    use crate::plugin_spawn::flag;
    use magnetite_jvm::Host;
    use magnetite_world::Chunk;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};

    #[test]
    fn plugin_flags_wrap_the_vanilla_generator_once() {
        let mut g = Gen::flat_default();
        wrap(&mut g, 0);
        assert_eq!(g, Gen::flat_default());
        wrap(&mut g, GENERATOR);
        wrap(&mut g, GENERATOR | PROVIDER);
        assert_eq!(
            g,
            Gen::Plugin {
                base: Box::new(Gen::flat_default()),
                flags: GENERATOR | PROVIDER
            }
        );
        // Saved like the base.
        assert_eq!(g.to_json(), Gen::flat_default().to_json());
        assert_eq!(g.world_type(), "FLAT");
    }

    #[test]
    fn calls_without_java_keep_vanilla() {
        // Tests never install the upcall.
        let stages = JavaStages {
            world: 200,
            vanilla: false,
            base: Base::Noise,
        };
        assert_eq!(stages.plan(ChunkPos::new(0, 0)), Plan::VANILLA);
        assert_eq!(
            stages.base_height(0, 0, HeightmapKind::WorldSurfaceWg),
            None
        );
        assert!(JavaHooks { world: 200 }.structures(ChunkPos::new(3, 4)));
        let biomes = JavaBiomes {
            world: 200,
            climate: false,
        };
        assert_eq!(biomes.possible(), vec![plains()]);
        assert_eq!(biomes.chunk(0, 0, -16, 2, None), vec![plains(); 32]);
    }

    #[test]
    fn flat_and_debug_bases_turn_vanilla_terrain_off() {
        let state = |n| magnetite_data::blocks::default_state(n).unwrap();
        let (bedrock, dirt) = (state("minecraft:bedrock"), state("minecraft:dirt"));
        let layers = vec![bedrock, dirt, dirt];
        let flat = JavaStages {
            world: 201,
            vanilla: false,
            base: Base::Flat(layers),
        };
        let off = Plan {
            noise: false,
            surface: false,
            carvers: false,
            decorations: true,
        };
        assert_eq!(flat.plan(ChunkPos::new(1, 1)), off);
        // Without Java the plan keeps every stage.
        let mut states = vec![0u32; 384 * 256];
        let mut biomes = ColumnBiomes::uniform(-64, 384, 0);
        flat.terrain(ChunkPos::new(1, 1), 1, -64, &mut states, &mut biomes);
        assert_eq!(states[0], bedrock);
        assert_eq!(
            states[2 * 256 + 17],
            magnetite_data::blocks::default_state("minecraft:dirt").unwrap()
        );
        assert_eq!(states[3 * 256], 0);
        // Another chunk on this worker without its own plan keeps the states.
        let mut other = vec![0u32; 384 * 256];
        flat.terrain(ChunkPos::new(2, 1), 1, -64, &mut other, &mut biomes);
        assert_eq!(other[0], 0);
        let debug = JavaStages {
            world: 202,
            vanilla: false,
            base: Base::Debug,
        };
        assert_eq!(debug.plan(ChunkPos::new(0, 0)), off);
    }

    #[test]
    fn block_biomes_reach_java_as_runs_and_come_back_per_block() {
        let desert = magnetite_world::biome_id("minecraft:desert");
        let mut column = ColumnBiomes::uniform(-64, 384, plains());
        column.set(3, 70, 5, desert);
        let mut w = WireWriter::new();
        write_biome_runs(&mut w, column.sections.iter());
        let bytes = w.finish();
        assert_eq!(
            WireReader::new(&bytes).int(),
            Some(3),
            "plains, one desert block, plains"
        );

        // Java writes the column back with one more block changed.
        let mut runs = WireWriter::new();
        let at = (70 + 64) * 256 + 5 * 16 + 3;
        runs.int(4)
            .int(at)
            .int(plains() as i32)
            .int(2)
            .int(desert as i32);
        runs.int(1)
            .int(plains() as i32)
            .int(384 * 256 - at - 3)
            .int(plains() as i32);
        let runs = runs.finish();
        let mut lent = ColumnBiomes::uniform(-64, 384, plains());
        COLUMN.with(|c| c.set(Some((204, std::ptr::from_mut(&mut lent)))));
        assert_eq!(lent_biomes(205, 0, |_| Ok(())), Err(-1), "another world");
        assert_eq!(
            lent_biomes(204, 1, |_| Ok(())),
            Err(-1),
            "a terrain call has one chunk"
        );
        let done = lent_biomes(204, 0, |c| read_biome_runs(&mut WireReader::new(&runs), c));
        COLUMN.with(|c| c.set(None));
        assert_eq!(done, Ok(()));
        assert_eq!(lent.get(3, 70, 5), desert);
        assert_eq!(lent.get(4, 70, 5), desert);
        assert_eq!(lent.get(5, 70, 5), plains());
        assert_eq!(lent.get(3, 71, 5), plains());
        assert!(lent.sections[0].palette().is_some_and(|p| p.len() == 1));

        // Runs that do not cover the column or name an unknown biome change nothing.
        let mut short = WireWriter::new();
        short.int(1).int(256).int(desert as i32);
        let short = short.finish();
        let mut keep = ColumnBiomes::uniform(-64, 384, plains());
        assert_eq!(
            read_biome_runs(&mut WireReader::new(&short), &mut keep),
            Err(-1)
        );
        let mut bad = WireWriter::new();
        bad.int(1).int(384 * 256).int(biome_count() as i32);
        let bad = bad.finish();
        assert_eq!(
            read_biome_runs(&mut WireReader::new(&bad), &mut keep),
            Err(-1)
        );
        assert_eq!(keep.get(0, 0, 0), plains());
        assert_eq!(
            lent_biomes(204, 0, |_| Ok(())),
            Err(NOT_NOW),
            "nothing is lent"
        );
    }

    #[test]
    fn populators_only_run_on_marked_worlds_and_change_what_chunks_hold() {
        let stages = JavaStages {
            world: 203,
            vanilla: true,
            base: Base::Noise,
        };
        assert!(stages.populate_only());
        let mut states: Vec<Vec<u32>> = vec![vec![0; 16 * 256]; 9];
        let mut biomes: Vec<Arc<ColumnBiomes>> = (0..9)
            .map(|_| Arc::new(ColumnBiomes::uniform(0, 16, 0)))
            .collect();
        let mut content = vec![ProtoContent::default(); 9];
        let center = ChunkPos::new(1, -1);
        let grown = stages.populate(center, 0, &mut states, &mut biomes, &mut content);
        assert_eq!(grown, Grown::default());
        let c = ChunkPos::new(2, -1);
        assert_eq!(
            lent_content(203, c, |_| ()),
            Err(NOT_NOW),
            "nothing is lent"
        );

        // Generation left a chest with loot in the chunk east of the center.
        let loot = |table: &str| {
            let mut be = BlockEntity::new("minecraft:chest");
            be.data
                .insert("LootTable".into(), Tag::String(table.into()));
            be
        };
        let made = loot("minecraft:chests/igloo_chest");
        content[5].put_block_entity(block_entity_tag([37, 70, -10], &made));
        SQUARE.with(|s| {
            s.set(Some(Square {
                world: 203,
                center,
                states: states.as_mut_ptr(),
                biomes: biomes.as_mut_ptr(),
                content: content.as_mut_ptr(),
            }))
        });
        let mut w = WireWriter::new();
        lent_content(203, c, |held| write_content(&mut w, held, c)).unwrap();
        assert_eq!(
            lent_content(203, ChunkPos::new(3, -1), |_| ()),
            Err(-1),
            "outside of the square"
        );
        SQUARE.with(|s| s.set(None));
        let seen = w.finish();
        let (bes, ents) = read_content(&mut WireReader::new(&seen), c).unwrap();
        let (at, be) = block_entity_from(&bes[0], c).unwrap();
        assert_eq!((at, bes.len(), ents.len()), ([37, 70, -10], 1, 0));
        assert_eq!(be.data.get("LootTable"), made.data.get("LootTable"));

        // A populator added another chest with loot and a diamond.
        let mut pig = Compound::new();
        pig.insert("id".into(), Tag::String("minecraft:pig".into()));
        let rider = |hand: Tag| {
            let mut worn = Compound::new();
            worn.insert("mainhand".into(), hand);
            let mut tag = Compound::new();
            tag.insert("id".into(), Tag::String("minecraft:zombie".into()));
            tag.insert("equipment".into(), Tag::Compound(worn));
            Tag::List(vec![Tag::Compound(tag)])
        };
        let sword = magnetite_inventory::stack::make("minecraft:iron_sword", 1);
        let mut coded = Vec::new();
        sword.encode(&mut coded);
        let mut item = Compound::new();
        let coded = coded.iter().map(|b| *b as i8).collect();
        item.insert("magnetite:item".into(), Tag::ByteArray(coded));
        pig.insert("Passengers".into(), rider(Tag::Compound(item)));
        let mut w = WireWriter::new();
        w.int(1).int(35).int(70).int(-12).str("minecraft:chest");
        write_compound(&mut w, &loot("minecraft:chests/simple_dungeon").data);
        w.int(27);
        let mut gem = Vec::new();
        magnetite_inventory::stack::make("minecraft:diamond", 3).encode(&mut gem);
        w.bytes(&gem);
        for _ in 1..27 {
            w.bytes(&[]);
        }
        w.int(1);
        write_compound(&mut w, &pig);
        let bytes = w.finish();
        let mut held = ProtoContent::default();
        (held.block_entities, held.entities) =
            read_content(&mut WireReader::new(&bytes), c).unwrap();

        let chest = magnetite_data::blocks::default_state("minecraft:chest").unwrap();
        let mut chunk = Chunk::new(c, 0);
        chunk.set_block(3, 70, 4, chest);
        chunk.set_block(5, 71, 6, chest);
        let held_item = Tag::Compound(magnetite_entity::item_to_nbt(&sword));
        pig.insert("Passengers".into(), rider(held_item));
        assert_eq!(held.fill(&mut chunk, 0), vec![pig]);
        let given = chunk.block_entity(3, 70, 4).expect("the given chest");
        assert_eq!(given.kind, "minecraft:chest");
        assert!(given.data.get("LootTable").is_some());
        let slots = magnetite_block::redstone::container::read_items(given, 27);
        assert_eq!(slots[0].count, 3);
        let plain = chunk.block_entity(5, 71, 6).expect("a default chest");
        assert!(plain.data.get("LootTable").is_none());

        POPULATED.set(203, true);
        assert!(generates(203));
        POPULATED.set(203, false);
        assert!(!generates(203));
    }

    // Workers that wait for the server thread in the test below.
    static WAITING: Mutex<Vec<Sender<Option<bool>>>> = Mutex::new(Vec::new());
    static SERVER: OnceLock<Arc<GameHost>> = OnceLock::new();
    static ANSWERS: Mutex<Vec<Option<bool>>> = Mutex::new(Vec::new());

    const FAR: ChunkPos = ChunkPos { x: 60, z: 60 };

    fn ask_server(input: WireWriter, op: i32) -> Option<Vec<u8>> {
        SERVER.get()?.call(op, 0, &input.finish()).ok()
    }

    // Makes a pig from saved data and drops it again. True when no world ever had it.
    fn hidden_pig() -> Option<bool> {
        let listed = || {
            let all = ask_server(WireWriter::new(), op::MOB_LIST)?;
            WireReader::new(&all).int()
        };
        let before = listed()?;
        let mut w = WireWriter::new();
        w.str("minecraft:pig").double(8.0).double(70.0).double(8.0);
        w.bytes(&[]).str("DEFAULT").int(flag::KEPT | flag::SAVED);
        w.double(0.0).double(0.0);
        let id = WireReader::new(&ask_server(w, op::MOB_SPAWN)?).int()?;
        let mut w = WireWriter::new();
        w.int(id).int(1);
        let saved = ask_server(w, op::MOB_DATA)?;
        let kind = WireReader::new(&saved).str()? == "minecraft:pig";
        let same = listed()? == before;
        // The chunk that waits for this call does not load meanwhile.
        crate::world_access::load_chunks(0, &[FAR]);
        let mut w = WireWriter::new();
        w.int(crate::plugin_server::sub::KEPT).int(1).int(id);
        ask_server(w, op::SERVER)?;
        Some(kind && same)
    }

    extern "C" fn java(
        op: i32,
        _: i32,
        _: i32,
        _: i32,
        _: *mut u8,
        _: i32,
        _: *mut u8,
        _: i32,
    ) -> i32 {
        match op {
            UP_POPULATE => {
                let (send, answer) = channel();
                WAITING.lock().push(send);
                let mut w = WireWriter::new();
                w.int(sub::ASK);
                ask_server(w, op::GENERATOR);
                let got = answer.recv_timeout(Duration::from_secs(20)).ok().flatten();
                ANSWERS.lock().push(got);
                0
            }
            UP_REGION_CALLS => {
                for worker in std::mem::take(&mut *WAITING.lock()) {
                    let _ = worker.send(hidden_pig());
                }
                0
            }
            _ => -1,
        }
    }

    #[test]
    fn populators_reach_the_server_thread_while_it_waits_for_their_chunk() {
        // The upcall belongs to the whole process.
        if !crate::game::test_server::own_jvm_process(
            module_path!(),
            "populators_reach_the_server_thread_while_it_waits_for_their_chunk",
        ) {
            return;
        }
        let mut s = TestServer::new("region-calls");
        assert!(SERVER.set(s.game.host.clone()).is_ok());
        UPCALL.store(java as GenFn as usize, Ordering::Release);
        POPULATED.set(210, true);
        let stages = Arc::new(JavaStages {
            world: 210,
            vanilla: true,
            base: Base::Noise,
        });
        let generator = magnetite_chunkgen::cached_generator("region-calls", || {
            WorldGenerator::new(magnetite_worldgen::Dimension::Overworld, 5)
        })
        .unwrap();
        s.game.chunkgen = Some(ChunkGen::with_stages(generator, 2, 0, stages).unwrap());
        s.game.ensure_chunk(FAR);
        assert!(s.game.chunks.contains_key(&FAR));
        let answers = std::mem::take(&mut *ANSWERS.lock());
        assert!(answers.len() >= 9, "every chunk around it was populated");
        assert!(answers.iter().all(|a| *a == Some(true)), "{answers:?}");
        assert!(!crate::world_access::in_main_window());

        // Ticks answer the workers of chunks that load in the background.
        s.game
            .chunkgen
            .as_ref()
            .unwrap()
            .request(ChunkPos::new(90, 90));
        let start = std::time::Instant::now();
        while s.game.chunkgen.as_ref().unwrap().is_busy() && start.elapsed().as_secs() < 60 {
            help_in_window(&s.game);
            s.game.chunkgen.as_ref().unwrap().poll();
        }
        let answers = std::mem::take(&mut *ANSWERS.lock());
        assert!(answers.len() >= 9);
        assert!(answers.iter().all(|a| *a == Some(true)), "{answers:?}");
        let ops = s.game.host.ops.lock();
        assert!(ops.kept.is_empty() && ops.pending.is_empty());
    }
}
