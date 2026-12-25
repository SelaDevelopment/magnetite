// Structure generation for the same seed as vanilla.

pub mod beard;
pub mod column;
pub mod defs;
pub mod events;
pub mod geom;
pub mod jigsaw;
pub mod legacy;
pub mod level;
pub mod load;
pub mod ops;
pub mod place;
pub mod placement;
pub mod portal;
pub mod save;
pub mod special;
pub mod states;
pub mod template;

use crate::biome::Biome;
use crate::generator::{Dimension, HeightmapKind, WorldGenerator};
use crate::random::{Random, RandomSource, WorldgenRandom};
use defs::{BiomeSet, Defs, Kind, StructureDef};
pub use geom::{BoundingBox, Direction, Mirror, Pos, Rotation};
use magnetite_world::ChunkPos;
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// Extra data a piece keeps for placing blocks later.
#[derive(Clone)]
pub enum PieceData {
    /// Nothing extra.
    None,
    /// A jigsaw pool element piece.
    Pool(Arc<jigsaw::PoolPiece>),
    /// A plain template piece.
    Template(Arc<legacy::template_piece::TemplatePiece>),
    /// Data owned by a legacy piece module.
    Any(Arc<dyn Any + Send + Sync>),
    /// A piece that places its own blocks.
    Custom(Arc<dyn PiecePlacer>),
}

/// Places the blocks of a hand written piece.
pub trait PiecePlacer: Send + Sync + std::fmt::Debug {
    /// Places the piece into the level inside the chunk box.
    fn place(
        &self,
        piece: &Piece,
        level: &mut level::Level<'_, '_>,
        random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        reference: Pos,
    );

    /// Adds the saved fields of the piece in the vanilla format.
    fn save(&self, _piece: &Piece, _tag: &mut magnetite_nbt::Compound) -> bool {
        false
    }

    /// True once a placement left something for the next one.
    fn begun(&self) -> bool {
        false
    }
}

impl std::fmt::Debug for PieceData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PieceData::None => "None",
            PieceData::Pool(_) => "Pool",
            PieceData::Template(_) => "Template",
            PieceData::Any(_) => "Any",
            PieceData::Custom(_) => "Custom",
        })
    }
}

/// One piece of a structure.
#[derive(Debug, Clone)]
pub struct Piece {
    /// Piece type id such as jigsaw or mscorridor.
    pub kind: &'static str,
    /// Bounding box at generation time.
    pub bbox: BoundingBox,
    /// Orientation if any.
    pub orientation: Option<Direction>,
    /// Generation depth.
    pub gen_depth: i32,
    /// Extra data.
    pub data: PieceData,
}

impl Piece {
    /// Piece without extra data.
    pub fn new(kind: &'static str, bbox: BoundingBox) -> Piece {
        Piece {
            kind,
            bbox,
            orientation: None,
            gen_depth: 0,
            data: PieceData::None,
        }
    }

    /// Moves the piece.
    pub fn move_by(&mut self, dx: i32, dy: i32, dz: i32) {
        self.bbox.move_by(dx, dy, dz);
    }
}

/// Collects pieces.
#[derive(Default)]
pub struct PiecesBuilder {
    /// The pieces in order.
    pub pieces: Vec<Piece>,
}

impl PiecesBuilder {
    /// Adds a piece.
    pub fn add(&mut self, p: Piece) {
        self.pieces.push(p);
    }

    /// First piece that overlaps a box.
    pub fn find_collision(&self, b: &BoundingBox) -> Option<usize> {
        self.pieces.iter().position(|p| p.bbox.intersects(b))
    }

    /// Box around all pieces.
    pub fn bounding_box(&self) -> BoundingBox {
        let mut it = self.pieces.iter();
        let mut b = it.next().map_or(BoundingBox::of_pos((0, 0, 0)), |p| p.bbox);
        for p in it {
            b.encapsulate(&p.bbox);
        }
        b
    }

    /// Moves all pieces vertically.
    pub fn offset_vertically(&mut self, dy: i32) {
        for p in &mut self.pieces {
            p.move_by(0, dy, 0);
        }
    }

    /// Moves the pieces below sea level.
    pub fn move_below_sea_level(
        &mut self,
        sea_level: i32,
        min_y: i32,
        r: &mut impl RandomSource,
        offset: i32,
    ) -> i32 {
        let max_y = sea_level - offset;
        let b = self.bounding_box();
        let mut y1 = b.y_span() + min_y + 1;
        if y1 < max_y {
            y1 += r.next_int_bound(max_y - y1);
        }
        let dy = y1 - b.max_y;
        self.offset_vertically(dy);
        dy
    }

    /// Moves the pieces into a height range.
    pub fn move_inside_heights(&mut self, r: &mut impl RandomSource, lowest: i32, highest: i32) {
        let b = self.bounding_box();
        let span = highest - lowest + 1 - b.y_span();
        let y0 = if span > 1 {
            lowest + r.next_int_bound(span)
        } else {
            lowest
        };
        self.offset_vertically(y0 - b.min_y);
    }
}

/// A generated structure start.
#[derive(Debug, Clone)]
pub struct StructureStart {
    /// Structure id.
    pub structure: String,
    /// Index into the shared definitions.
    pub index: usize,
    /// Chunk the start belongs to.
    pub chunk: ChunkPos,
    /// All pieces.
    pub pieces: Vec<Piece>,
    /// Bounding box including terrain adaptation.
    pub bbox: BoundingBox,
}

/// Closure that builds the pieces of a stub.
pub type BuildFn<'a> = Box<dyn FnOnce(&mut GenCtx<'a>, &mut PiecesBuilder) + 'a>;

/// A generation point found for a structure.
pub struct Stub<'a> {
    /// Position used for the biome check.
    pub pos: Pos,
    /// Builds the pieces once the biome check passed.
    pub build: BuildFn<'a>,
}

/// State handed to structure generation for one chunk.
pub struct GenCtx<'a> {
    /// The owning generator.
    pub sg: &'a StructureGenerator<'a>,
    /// Random seeded for the chunk.
    pub random: WorldgenRandom,
    pub chunk_x: i32,
    pub chunk_z: i32,
    /// Biomes the structure may start in.
    pub valid: Option<&'a BiomeSet>,
}

impl<'a> GenCtx<'a> {
    /// Lowest block x of the chunk.
    pub fn min_block_x(&self) -> i32 {
        self.chunk_x * 16
    }

    /// Lowest block z of the chunk.
    pub fn min_block_z(&self) -> i32 {
        self.chunk_z * 16
    }

    /// Middle block x of the chunk.
    pub fn middle_block_x(&self) -> i32 {
        self.chunk_x * 16 + 8
    }

    /// Middle block z of the chunk.
    pub fn middle_block_z(&self) -> i32 {
        self.chunk_z * 16 + 8
    }

    /// Lowest y of the dimension.
    pub fn min_y(&self) -> i32 {
        self.sg.generator().min_y()
    }

    /// Height of the dimension.
    pub fn height(&self) -> i32 {
        self.sg.generator().height()
    }

    /// Lowest y for height providers.
    pub fn gen_min_y(&self) -> i32 {
        self.min_y()
            .max(self.sg.generator().random_state().settings().min_y)
    }

    /// Height for height providers.
    pub fn gen_depth(&self) -> i32 {
        self.height()
            .min(self.sg.generator().random_state().settings().height)
    }

    /// Highest y of the dimension.
    pub fn max_y(&self) -> i32 {
        self.min_y() + self.height() - 1
    }

    /// Sea level of the dimension.
    pub fn sea_level(&self) -> i32 {
        self.sg.generator().random_state().settings().sea_level
    }

    /// First free height of a column.
    pub fn first_free_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        self.sg.generator().base_height(x, z, kind)
    }

    /// First occupied height of a column.
    pub fn first_occupied_height(&self, x: i32, z: i32, kind: HeightmapKind) -> i32 {
        self.first_free_height(x, z, kind) - 1
    }

    /// Biome at a block position.
    pub fn biome_at_block(&self, x: i32, y: i32, z: i32) -> Biome {
        self.sg.generator().biome_at(x >> 2, y >> 2, z >> 2)
    }

    /// True when the biome at a position is valid for the structure.
    pub fn is_valid_biome_at(&self, x: i32, y: i32, z: i32) -> bool {
        self.valid
            .is_none_or(|v| v.contains(&*self.biome_at_block(x, y, z).name))
    }

    /// True when a valid biome exists somewhere in a column.
    pub fn could_exist_in_column(&self, x: i32, z: i32, min_y: i32, max_y: i32) -> bool {
        let Some(valid) = self.valid else {
            return true;
        };
        let (qx, qz) = (x >> 2, z >> 2);
        (min_y >> 2..=max_y >> 2)
            .any(|qy| valid.contains(&*self.sg.generator().biome_at(qx, qy, qz).name))
    }

    /// True when a valid biome exists in the terrain column.
    pub fn could_exist_in_terrain_column(&self, x: i32, z: i32) -> bool {
        self.could_exist_in_column(x, z, self.min_y() - 1, self.max_y())
    }

    /// True when a valid biome could exist at the chunk center.
    pub fn could_exist_on_top_of_chunk_center(&self) -> bool {
        self.could_exist_in_terrain_column(self.middle_block_x(), self.middle_block_z())
    }

    fn corner_heights(&self, min_x: i32, size_x: i32, min_z: i32, size_z: i32) -> [i32; 4] {
        let k = HeightmapKind::WorldSurfaceWg;
        [
            self.first_occupied_height(min_x, min_z, k),
            self.first_occupied_height(min_x, min_z + size_z, k),
            self.first_occupied_height(min_x + size_x, min_z, k),
            self.first_occupied_height(min_x + size_x, min_z + size_z, k),
        ]
    }

    /// Mean of the four corner heights.
    pub fn mean_first_occupied_height(
        &self,
        min_x: i32,
        size_x: i32,
        min_z: i32,
        size_z: i32,
    ) -> i32 {
        let h = self.corner_heights(min_x, size_x, min_z, size_z);
        (h[0] + h[1] + h[2] + h[3]) / 4
    }

    /// Lowest of the four corner heights from the chunk corner.
    pub fn lowest_y(&self, size_x: i32, size_z: i32) -> i32 {
        self.lowest_y_at(self.min_block_x(), self.min_block_z(), size_x, size_z)
    }

    /// Lowest of the four corner heights.
    pub fn lowest_y_at(&self, min_x: i32, min_z: i32, size_x: i32, size_z: i32) -> i32 {
        let h = self.corner_heights(min_x, size_x, min_z, size_z);
        h[0].min(h[1]).min(h[2]).min(h[3])
    }

    /// Lowest y in a five by five box depending on the rotation.
    pub fn lowest_y_in_5x5(&self, x: i32, z: i32, rot: Rotation) -> Pos {
        let (mut ox, mut oz) = (5, 5);
        match rot {
            Rotation::Cw90 => ox = -5,
            Rotation::Cw180 => {
                ox = -5;
                oz = -5;
            }
            Rotation::Ccw90 => oz = -5,
            Rotation::None => {}
        }
        (x, self.lowest_y_at(x, z, ox, oz), z)
    }

    /// Stub on top of the chunk center without a biome pre check.
    pub fn on_top_of_chunk_center_unchecked(
        &self,
        kind: HeightmapKind,
        build: impl FnOnce(&mut GenCtx<'a>, &mut PiecesBuilder) + 'a,
    ) -> Option<Stub<'a>> {
        let (x, z) = (self.middle_block_x(), self.middle_block_z());
        let y = self.first_occupied_height(x, z, kind);
        Some(Stub {
            pos: (x, y, z),
            build: Box::new(build),
        })
    }

    /// Stub on top of the chunk center.
    pub fn on_top_of_chunk_center(
        &self,
        kind: HeightmapKind,
        build: impl FnOnce(&mut GenCtx<'a>, &mut PiecesBuilder) + 'a,
    ) -> Option<Stub<'a>> {
        if !self.could_exist_on_top_of_chunk_center() {
            return None;
        }
        self.on_top_of_chunk_center_unchecked(kind, build)
    }
}

impl StructureStart {
    // True when a piece keeps what its first placement chose.
    fn begun(&self) -> bool {
        self.pieces.iter().any(|p| match &p.data {
            PieceData::Custom(c) => c.begun(),
            PieceData::Template(t) => t.begun(),
            _ => false,
        })
    }

    // Chunks the start reaches.
    fn chunks(&self) -> impl Iterator<Item = ChunkPos> {
        let b = self.bbox;
        let (x, z) = (b.min_x >> 4..=b.max_x >> 4, b.min_z >> 4..=b.max_z >> 4);
        x.flat_map(move |x| z.clone().map(move |z| ChunkPos::new(x, z)))
    }
}

/// Starts of one chunk.
#[derive(Default)]
pub(crate) struct StartSlot {
    pub claimed: std::sync::atomic::AtomicBool,
    pub list: OnceLock<Arc<Vec<Arc<StructureStart>>>>,
}

type StartCache = HashMap<(i32, i32), Arc<StartSlot>>;

/// Structure data of a saved chunk whose starts may differ from the ones this version makes.
pub struct SavedStarts {
    /// The saved structure data with its starts.
    pub structures: magnetite_nbt::Compound,
    /// True when the chunk still runs the structure starts step.
    pub rerun: bool,
    /// Lowest and highest y a start made again has to fit in.
    pub limit: Option<(i32, i32)>,
}

/// Looks up the saved structure data of a chunk.
pub type SavedStartsFn = dyn Fn(ChunkPos) -> Option<SavedStarts> + Send + Sync;

/// Structure generator for one world generator.
pub struct StructureGenerator<'a> {
    gen_: &'a WorldGenerator,
    seed: i64,
    shared: Arc<Shared>,
    starts: Arc<Starts>,
}

/// Per generator structure data shared by every structure generator of it.
pub struct Shared {
    possible: BiomeSet,
    active_sets: Vec<usize>,
    rings: OnceLock<Vec<ChunkPos>>,
    starts: Arc<Starts>,
    heights: Mutex<HashMap<(i32, i32), Arc<beard::TerrainCell>>>,
}

/// Made starts by chunk.
#[derive(Default)]
pub struct Starts {
    cache: Mutex<StartCache>,
    saved: Mutex<Option<Arc<SavedStartsFn>>>,
    // What plugins said about a start by chunk and structure.
    answers: Mutex<HashMap<(i32, i32, usize), bool>>,
}

impl Starts {
    /// Drops the starts that no chunk in work can reach.
    pub fn trim(
        &self,
        work: impl IntoIterator<Item = ChunkPos>,
        placed: impl Fn(ChunkPos) -> bool,
    ) {
        let cells: HashSet<(i32, i32)> = work.into_iter().map(|p| (p.x >> 3, p.z >> 3)).collect();
        let near = |x: i32, z: i32| {
            (-1..=1).any(|dx| (-1..=1).any(|dz| cells.contains(&((x >> 3) + dx, (z >> 3) + dz))))
        };
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|&(x, z), slot| {
                let Some(list) = slot.list.get() else {
                    return true;
                };
                near(x, z) || list.iter().any(|s| s.begun() && !s.chunks().all(&placed))
            });
    }

    /// Number of chunks whose starts are kept.
    pub fn kept(&self) -> usize {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl Shared {
    /// Builds the shared data for the biomes a generator can produce.
    pub fn new(gen_: &WorldGenerator) -> Self {
        let possible = possible_biomes(gen_);
        let defs = Defs::get();
        let on = gen_.structures();
        let active_sets = defs
            .sets
            .iter()
            .enumerate()
            .filter(|(_, s)| on && gen_.flat().is_none_or(|f| f.allows(&s.id)))
            .filter(|(_, s)| {
                s.structures.iter().any(|(i, _)| {
                    defs.structures[*i]
                        .biomes
                        .iter()
                        .any(|b| possible.contains(b))
                })
            })
            .map(|(i, _)| i)
            .collect();
        Self {
            possible,
            active_sets,
            rings: OnceLock::new(),
            starts: Default::default(),
            heights: Mutex::new(HashMap::new()),
        }
    }
}

/// Biome names a generator can produce.
fn possible_biomes(gen_: &WorldGenerator) -> BiomeSet {
    gen_.biome_source()
        .possible_biome_ids()
        .into_iter()
        .filter_map(magnetite_data::biomes::name_of)
        .map(defs::norm)
        .collect()
}

impl<'a> StructureGenerator<'a> {
    /// Creates the structure generator of a world generator.
    pub fn new(gen_: &'a WorldGenerator) -> Self {
        let shared = gen_.structure_shared();
        Self {
            seed: gen_.random_state().seed(),
            gen_,
            starts: shared.starts.clone(),
            shared,
        }
    }

    /// Makes one for a world that keeps its own starts.
    pub fn with_starts(gen_: &'a WorldGenerator, starts: &Arc<Starts>) -> Self {
        Self {
            starts: starts.clone(),
            ..Self::new(gen_)
        }
    }

    /// The world generator.
    pub fn generator(&self) -> &'a WorldGenerator {
        self.gen_
    }

    pub fn dimension(&self) -> Dimension {
        self.gen_.dimension()
    }

    /// The world seed.
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Indexes of the structure sets usable in this dimension.
    pub fn active_sets(&self) -> &[usize] {
        &self.shared.active_sets
    }

    /// Shared structure definitions.
    pub fn defs(&self) -> &'static Defs {
        Defs::get()
    }

    /// Ring positions of concentric ring placements.
    pub fn ring_positions(&self) -> &[ChunkPos] {
        self.shared
            .rings
            .get_or_init(|| placement::ring_positions(self))
    }

    /// True when the chunk is a structure chunk of a set.
    pub fn is_structure_chunk(&self, set: usize, cx: i32, cz: i32) -> bool {
        placement::is_structure_chunk(self, set, cx, cz)
    }

    /// Assembles a jigsaw pool at a fixed position like the place jigsaw command.
    pub fn jigsaw_at(
        &self,
        pool: &str,
        target: &str,
        depth: i32,
        pos: Pos,
        seed: i64,
    ) -> Option<StructureStart> {
        let params = defs::JigsawParams {
            start_pool: pool.to_owned(),
            start_jigsaw: Some(target.to_owned()),
            size: depth,
            start_height: defs::HeightProvider::Constant(defs::Anchor::Absolute(pos.1)),
            use_expansion_hack: false,
            project: None,
            max_h: 128,
            max_v: 128,
            aliases: Vec::new(),
            pad_bottom: 0,
            pad_top: 0,
            apply_waterlogging: true,
        };
        let (cx, cz) = (pos.0 >> 4, pos.2 >> 4);
        let mut ctx = GenCtx {
            sg: self,
            random: new_chunk_random(seed, cx, cz),
            chunk_x: cx,
            chunk_z: cz,
            valid: None,
        };
        let stub = jigsaw::add_pieces(&mut ctx, &params, pos, jigsaw::AliasLookup::default())?;
        let mut builder = PiecesBuilder::default();
        (stub.build)(&mut ctx, &mut builder);
        if builder.pieces.is_empty() {
            return None;
        }
        let bbox = builder.bounding_box();
        Some(StructureStart {
            structure: "minecraft:jigsaw".into(),
            index: 0,
            chunk: ChunkPos::new(cx, cz),
            pieces: builder.pieces,
            bbox,
        })
    }

    /// Generates the start of one structure at a chunk.
    pub fn generate_start(&self, structure: usize, cx: i32, cz: i32) -> Option<StructureStart> {
        self.generate_start_in(structure, cx, cz, true)
    }

    /// Generates a structure start.
    pub fn generate_start_in(
        &self,
        structure: usize,
        cx: i32,
        cz: i32,
        check_biome: bool,
    ) -> Option<StructureStart> {
        let def = &self.defs().structures[structure];
        let mut ctx = GenCtx {
            sg: self,
            random: new_chunk_random(self.seed, cx, cz),
            chunk_x: cx,
            chunk_z: cz,
            valid: check_biome.then_some(&def.biomes),
        };
        let stub = find_generation_point(&mut ctx, def)?;
        if !ctx.is_valid_biome_at(stub.pos.0, stub.pos.1, stub.pos.2) {
            return None;
        }
        let mut builder = PiecesBuilder::default();
        (stub.build)(&mut ctx, &mut builder);
        if builder.pieces.is_empty() {
            return None;
        }
        let mut bbox = builder.bounding_box();
        if def.adaptation != defs::Adaptation::None {
            bbox = bbox.inflated_by(12);
        }
        Some(StructureStart {
            structure: def.id.clone(),
            index: structure,
            chunk: ChunkPos::new(cx, cz),
            pieces: builder.pieces,
            bbox,
        })
    }

    /// All structure starts located in a chunk.
    pub fn starts_in_chunk(&self, pos: ChunkPos) -> Vec<StructureStart> {
        self.starts_without(pos, &|_| false)
    }

    // Starts of the sets a chunk does not skip.
    fn starts_without(
        &self,
        pos: ChunkPos,
        skip: &dyn Fn(&defs::StructureSetDef) -> bool,
    ) -> Vec<StructureStart> {
        let (cx, cz) = (pos.x, pos.z);
        let defs = self.defs();
        let mut out = Vec::new();
        // A plugin generator is asked once per chunk.
        let mut allowed = None;
        for &si in &self.shared.active_sets {
            if skip(&defs.sets[si]) || !self.is_structure_chunk(si, cx, cz) {
                continue;
            }
            if !*allowed.get_or_insert_with(|| self.gen_.plugin_allows_structures(pos)) {
                break;
            }
            let set = &defs.sets[si];
            if set.structures.len() == 1 {
                if let Some(s) = self.generate_start(set.structures[0].0, cx, cz) {
                    out.extend(self.told(s));
                }
                continue;
            }
            let mut options: Vec<(usize, i32)> = set.structures.clone();
            let mut total: i32 = options.iter().map(|o| o.1).sum();
            let mut r = new_chunk_random(self.seed, cx, cz);
            while !options.is_empty() {
                let mut choice = r.next_int_bound(total);
                let mut index = 0;
                for o in &options {
                    choice -= o.1;
                    if choice < 0 {
                        break;
                    }
                    index += 1;
                }
                let selected = options[index];
                if let Some(s) = self.generate_start(selected.0, cx, cz) {
                    out.extend(self.told(s));
                    break;
                }
                options.remove(index);
                total -= selected.1;
            }
        }
        out
    }

    // A fresh start unless a plugin refuses it.
    fn told(&self, start: StructureStart) -> Option<StructureStart> {
        let Some(events) = self.gen_.structure_events() else {
            return Some(start);
        };
        let key = (start.chunk.x, start.chunk.z, start.index);
        let answers = || {
            self.starts
                .answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
        };
        let known = answers().get(&key).copied();
        let stays = known.unwrap_or_else(|| {
            let stays = events.starts(&start);
            answers().insert(key, stays);
            stays
        });
        stays.then_some(start)
    }

    // The cache of made starts.
    pub(crate) fn cached_lists(&self) -> std::sync::MutexGuard<'_, StartCache> {
        self.starts.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts of a chunk.
    pub fn cached_starts(&self, pos: ChunkPos) -> Arc<Vec<Arc<StructureStart>>> {
        let slot = self
            .cached_lists()
            .entry((pos.x, pos.z))
            .or_default()
            .clone();
        slot.claimed
            .store(true, std::sync::atomic::Ordering::Relaxed);
        slot.list.get_or_init(|| self.make_starts(pos)).clone()
    }

    /// Reads the starts of older saved chunks through a lookup from now on.
    pub fn set_saved_starts(&self, lookup: Arc<SavedStartsFn>) {
        *self.starts.saved.lock().unwrap_or_else(|e| e.into_inner()) = Some(lookup);
        self.cached_lists().clear();
    }

    /// Drops the shared starts that no chunk in work can reach.
    pub fn trim_shared(&self, work: impl IntoIterator<Item = ChunkPos>) {
        self.shared.starts.trim(work, |_| false);
    }

    pub(crate) fn make_starts(&self, pos: ChunkPos) -> Arc<Vec<Arc<StructureStart>>> {
        let lookup = self
            .starts
            .saved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let list = match lookup.and_then(|f| f(pos)) {
            Some(saved) => self.saved_starts(pos, &saved),
            None => self.starts_in_chunk(pos),
        };
        Arc::new(list.into_iter().map(Arc::new).collect())
    }

    // Starts of a saved chunk.
    fn saved_starts(&self, pos: ChunkPos, saved: &SavedStarts) -> Vec<StructureStart> {
        let mut list = load::starts_from_nbt(self, &saved.structures);
        if !saved.rerun {
            return list;
        }
        // A set with a saved start makes no new one.
        let has: Vec<usize> = list.iter().map(|s| s.index).collect();
        let mut fresh = self.starts_without(pos, &|set| {
            set.structures.iter().any(|s| has.contains(&s.0))
        });
        if let Some((lo, hi)) = saved.limit {
            fresh.retain(|s| s.bbox.min_y >= lo && s.bbox.max_y <= hi);
        }
        list.extend(fresh);
        list
    }

    /// Finds the nearest start of the named structures that the check accepts.
    pub fn locate(
        &self,
        names: &[String],
        origin: [i32; 3],
        radius: i32,
        mut accept: impl FnMut(&str, i32, i32) -> bool,
    ) -> Option<([i32; 3], String)> {
        let mut accept = |name: usize, x, z| accept(&names[name], x, z);
        let (place, name) = placement::locate(self, names, origin, radius, &mut accept)?;
        Some((place, names[name].clone()))
    }

    // True when a biome of this world allows the structure.
    pub(crate) fn fits_biomes(&self, structure: usize) -> bool {
        let biomes = &self.defs().structures[structure].biomes;
        biomes.iter().any(|b| self.shared.possible.contains(b))
    }

    // True when a structure of a set starts in a chunk.
    pub(crate) fn has_start(&self, set: usize, structure: usize, x: i32, z: i32) -> bool {
        self.is_structure_chunk(set, x, z)
            && self.may_start(structure, x, z)
            && self
                .cached_starts(ChunkPos::new(x, z))
                .iter()
                .any(|s| s.index == structure)
    }

    // True when the terrain of a chunk lets a structure start.
    fn may_start(&self, structure: usize, cx: i32, cz: i32) -> bool {
        let def = &self.defs().structures[structure];
        let mut ctx = GenCtx {
            sg: self,
            random: new_chunk_random(self.seed, cx, cz),
            chunk_x: cx,
            chunk_z: cz,
            valid: Some(&def.biomes),
        };
        find_generation_point(&mut ctx, def)
            .is_some_and(|s| ctx.is_valid_biome_at(s.pos.0, s.pos.1, s.pos.2))
    }
}

fn new_chunk_random(seed: i64, cx: i32, cz: i32) -> WorldgenRandom {
    let mut r = WorldgenRandom::new(Random::new(true, 0));
    r.set_large_feature_seed(seed, cx, cz);
    r
}

fn find_generation_point<'a>(ctx: &mut GenCtx<'a>, def: &'a StructureDef) -> Option<Stub<'a>> {
    match &def.kind {
        Kind::Jigsaw(p) => jigsaw::find(ctx, p),
        Kind::DesertPyramid => legacy::scattered::desert_pyramid(ctx),
        Kind::JungleTemple => legacy::scattered::jungle_temple(ctx),
        Kind::SwampHut => legacy::scattered::swamp_hut(ctx),
        Kind::Igloo => legacy::scattered::igloo(ctx),
        Kind::BuriedTreasure => legacy::scattered::buried_treasure(ctx),
        Kind::Shipwreck { beached } => legacy::shipwreck::find(ctx, *beached),
        Kind::OceanRuin {
            warm,
            cluster,
            large,
        } => legacy::ocean_ruin::find(ctx, *warm, *cluster, *large),
        Kind::RuinedPortal(setups) => legacy::ruined_portal::find(ctx, setups),
        Kind::NetherFossil(h) => legacy::nether_fossil::find(ctx, h),
        Kind::EndCity => legacy::end_city::find(ctx),
        Kind::Mineshaft { mesa } => legacy::mineshaft::find(ctx, *mesa),
        Kind::Fortress => legacy::fortress::find(ctx),
        Kind::Stronghold => legacy::stronghold::find(ctx),
        Kind::Monument => legacy::monument::find(ctx),
        Kind::Mansion => legacy::mansion::find(ctx),
    }
}
