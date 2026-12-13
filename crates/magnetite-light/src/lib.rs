#![doc = "Vanilla sky and block light for Magnetite chunks, ported from the vanilla light engine."]

mod engine;
mod props;
mod region;
mod sources;

use engine::Engine;
use magnetite_world::{BitMask, Chunk, ChunkCell, ChunkLight, ChunkPos, Nibbles, Section};
use rayon::prelude::*;
use region::{Layer, Region, Slot};
use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasher;

/// Bits of the non empty block sections of a chunk, bottom first.
pub fn section_mask(sections: &[Section]) -> BitMask {
    let mut m = BitMask::EMPTY;
    for (i, s) in sections.iter().enumerate() {
        if !s.is_empty() {
            m.set(i);
        }
    }
    m
}

// Light sections that hold a layer given the or of the masks of a chunk and its eight neighbours.
fn layer_bits(neighbourhood_mask: BitMask, light_sections: usize) -> BitMask {
    let m = neighbourhood_mask << 1;
    (m | m << 1 | m >> 1) & BitMask::low(light_sections)
}

/// Lowest sky source per column for loaded blocks from min_y, in the raw vanilla form.
pub fn sky_sources(blocks: &[Section], min_y: i32) -> Vec<i32> {
    sources::fill(blocks, min_y)
}

// Fresh light with empty layers where vanilla keeps them and the sky sources filled.
fn fresh_light(blocks: &[Section], min_y: i32, neighbourhood_mask: BitMask) -> ChunkLight {
    let mut light = ChunkLight::new(min_y, blocks.len() as i32 * 16);
    for i in layer_bits(neighbourhood_mask, light.sections()).ones() {
        light.sky[i] = Some(Nibbles::Uniform(0));
        light.block[i] = Some(Nibbles::Uniform(0));
    }
    light.sources = sources::fill(blocks, min_y);
    light
}

// Queues sources of the chosen chunks and runs block light, then sky light, like vanilla.
fn propagate(region: &mut Region<'_>, lit: &[ChunkPos]) {
    let mut block = Engine::new(region, Layer::Block);
    for p in lit {
        block.block_sources(p.x, p.z);
    }
    block.run();
    let mut sky = Engine::new(region, Layer::Sky);
    for p in lit {
        sky.sky_sources(p.x, p.z);
    }
    sky.run();
}

/// Blocks around one chunk, enough to light it exactly.
pub struct Neighbourhood<'a> {
    /// The chunk to light.
    pub center: ChunkPos,
    /// Lowest block y of the world, every chunk shares the build height.
    pub min_y: i32,
    /// Block sections of the three by three square, rows from north to south, the center at index four.
    pub blocks: [Option<&'a [Section]>; 9],
    /// Non empty section masks of the five by five square in the same order, empty where unknown.
    pub masks: [BitMask; 25],
}

/// Final light of a chunk, as vanilla holds it once every neighbour is lit too.
pub fn light_chunk(n: &Neighbourhood<'_>) -> ChunkLight {
    let mut lights: Vec<Option<ChunkLight>> = (0..9)
        .map(|i| {
            let (dx, dz) = (i % 3 + 1, i / 3 + 1);
            let around = (0..9).fold(BitMask::EMPTY, |m, j| {
                m | n.masks[(dz + j / 3 - 1) * 5 + dx + j % 3 - 1]
            });
            n.blocks[i].map(|b| fresh_light(b, n.min_y, around))
        })
        .collect();
    let (cx, cz) = (n.center.x, n.center.z);
    let sections = n.blocks.iter().flatten().next().map_or(0, |b| b.len());
    let mut region = Region::new(ChunkPos::new(cx - 1, cz - 1), 3, n.min_y, sections);
    region.target = Some([cx * 16, cx * 16 + 15, cz * 16, cz * 16 + 15]);
    let mut lit = Vec::new();
    for (i, light) in lights.iter_mut().enumerate() {
        if let (Some(b), Some(l)) = (n.blocks[i], light.as_mut()) {
            region.put(i, Slot::new(b, l));
            lit.push(region.pos_of(i));
        }
    }
    propagate(&mut region, &lit);
    drop(region);
    lights.swap_remove(4).unwrap_or_default()
}

/// Lights loaded chunks the way vanilla does when all of them are initialized and the chosen ones are lit.
pub fn light_area(chunks: &mut [&mut Chunk], lit: &[ChunkPos]) {
    let Some(min_x) = chunks.iter().map(|c| c.pos.x).min() else {
        return;
    };
    let min_z = chunks.iter().map(|c| c.pos.z).min().unwrap_or(0);
    let max_x = chunks.iter().map(|c| c.pos.x).max().unwrap_or(0);
    let max_z = chunks.iter().map(|c| c.pos.z).max().unwrap_or(0);
    let masks: HashMap<ChunkPos, BitMask> = chunks
        .iter()
        .map(|c| (c.pos, section_mask(&c.sections)))
        .collect();
    let size = (max_x - min_x).max(max_z - min_z) + 1;
    let (min_y, sections) = (chunks[0].min_y(), chunks[0].sections.len());
    let mut region = Region::new(ChunkPos::new(min_x, min_z), size, min_y, sections);
    for c in chunks.iter_mut() {
        let around = (-1..=1)
            .flat_map(|dz| (-1..=1).map(move |dx| (dx, dz)))
            .fold(BitMask::EMPTY, |m, (dx, dz)| {
                m | masks
                    .get(&ChunkPos::new(c.pos.x + dx, c.pos.z + dz))
                    .copied()
                    .unwrap_or_default()
            });
        c.light = fresh_light(&c.sections, c.min_y(), around);
        c.clear_packet();
        let i = region.index(c.pos.x, c.pos.z).expect("inside the area");
        let Chunk {
            sections, light, ..
        } = &mut **c;
        region.put(i, Slot::new(sections, light));
    }
    propagate(&mut region, lit);
}

/// Loaded chunks the light engine may read and write.
pub trait ChunkStore {
    /// Pointer to a loaded chunk, used only while the store is borrowed mutably.
    fn chunk_ptr(&self, pos: ChunkPos) -> Option<*mut Chunk>;
}

impl<S: BuildHasher> ChunkStore for HashMap<ChunkPos, Box<ChunkCell>, S> {
    fn chunk_ptr(&self, pos: ChunkPos) -> Option<*mut Chunk> {
        self.get(&pos).map(|c| c.as_ptr())
    }
}

/// Light sections that changed in one chunk, as bits per light section from the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changed {
    /// Chunk.
    pub pos: ChunkPos,
    /// Changed sky sections.
    pub sky: BitMask,
    /// Changed block sections.
    pub block: BitMask,
}

// Lowest block y and section count of a loaded chunk. Safety, the caller holds the store mutably.
unsafe fn height_at<S: ChunkStore>(store: &S, pos: ChunkPos) -> (i32, usize) {
    match store.chunk_ptr(pos) {
        // Safe by the contract above.
        Some(p) => unsafe { ((*p).min_y(), (*p).sections.len()) },
        None => (
            magnetite_world::MIN_Y,
            (magnetite_world::HEIGHT >> 4) as usize,
        ),
    }
}

// A region over the loaded chunks around a center. Safety, the caller holds the store mutably.
unsafe fn store_region<'a, S: ChunkStore>(store: &'a S, center: ChunkPos) -> Region<'a> {
    let ptrs: [Option<*mut Chunk>; 9] = std::array::from_fn(|i| {
        let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
        store.chunk_ptr(ChunkPos::new(center.x + dx, center.z + dz))
    });
    let (min_y, sections) = match ptrs[4] {
        // Safe by the contract above.
        Some(p) => unsafe { ((*p).min_y(), (*p).sections.len()) },
        None => (
            magnetite_world::MIN_Y,
            (magnetite_world::HEIGHT >> 4) as usize,
        ),
    };
    let mut region = Region::new(
        ChunkPos::new(center.x - 1, center.z - 1),
        3,
        min_y,
        sections,
    );
    region.track = true;
    for (i, ptr) in ptrs.into_iter().enumerate() {
        if let Some(p) = ptr {
            // Safe by the contract above, positions are distinct so the borrows are disjoint.
            let chunk = unsafe { &mut *p };
            // A chunk of another build height never shares light with this one.
            if !chunk.light.lit || chunk.min_y() != min_y || chunk.sections.len() != sections {
                continue;
            }
            let Chunk {
                sections, light, ..
            } = chunk;
            region.put(i, Slot::new(sections, light));
        }
    }
    region
}

// True when every lit neighbour already holds both layers. Safety, the store is held mutably.
unsafe fn neighbours_have_layers<S: ChunkStore>(store: &S, chunk: &Chunk, mask: BitMask) -> bool {
    let need = layer_bits(mask, chunk.light.sections());
    (-1..=1)
        .flat_map(|dz| (-1..=1).map(move |dx| (dx, dz)))
        .filter(|&d| d != (0, 0))
        .all(|(dx, dz)| {
            let pos = ChunkPos::new(chunk.pos.x + dx, chunk.pos.z + dz);
            let Some(p) = store.chunk_ptr(pos) else {
                return true;
            };
            // Safe by the contract above.
            let c = unsafe { &*p };
            !c.light.lit
                || c.min_y() != chunk.min_y()
                || c.sections.len() != chunk.sections.len()
                || need
                    .ones()
                    .all(|i| c.light.sky[i].is_some() && c.light.block[i].is_some())
        })
}

// Takes the changed bits out of a region.
fn take_changed(region: &mut Region<'_>, out: &mut BTreeMap<ChunkPos, [BitMask; 2]>) {
    for i in 0..region.slots.len() {
        let pos = region.pos_of(i);
        if let Some(s) = &mut region.slots[i]
            && s.changed != [BitMask::EMPTY; 2]
        {
            let e = out.entry(pos).or_default();
            e[0] |= s.changed[0];
            e[1] |= s.changed[1];
            s.changed = [BitMask::EMPTY; 2];
        }
    }
}

// Drops cached packets of changed chunks and lists the changes.
fn finish<S: ChunkStore>(store: &mut S, changed: BTreeMap<ChunkPos, [BitMask; 2]>) -> Vec<Changed> {
    changed
        .into_iter()
        .map(|(pos, [sky, block])| {
            if let Some(p) = store.chunk_ptr(pos) {
                // Safe because the store is borrowed mutably and no region is alive.
                unsafe { &mut *p }.clear_packet();
            }
            Changed { pos, sky, block }
        })
        .collect()
}

/// A block already written, for light updates after the fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChange {
    /// World position.
    pub pos: [i32; 3],
    /// State before the write.
    pub old: u32,
    /// Whether the section held only air before the write.
    pub section_was_empty: bool,
}

/// Sets blocks with light updates, giving the old state per write and the changed light.
pub fn set_blocks<S: ChunkStore + Sync>(
    store: &mut S,
    writes: &[([i32; 3], u32)],
) -> (Vec<Option<u32>>, Vec<Changed>) {
    let mut olds = Vec::with_capacity(writes.len());
    let mut changes = Vec::with_capacity(writes.len());
    for &(pos, state) in writes {
        let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        let Some(p) = store.chunk_ptr(cpos) else {
            olds.push(None);
            continue;
        };
        // Safe because the store is borrowed mutably.
        let chunk = unsafe { &mut *p };
        let (x, z) = ((pos[0] & 15) as usize, (pos[2] & 15) as usize);
        let Some(si) = chunk.section_index(pos[1]) else {
            olds.push(None);
            continue;
        };
        let section_was_empty = chunk.sections[si].is_empty();
        let old = chunk.set_block(x, pos[1], z, state);
        olds.push(Some(old));
        if old != state {
            changes.push(BlockChange {
                pos,
                old,
                section_was_empty,
            });
        }
    }
    (olds, blocks_changed(store, &changes))
}

/// Updates light for blocks that were already written, giving the changed light.
pub fn blocks_changed<S: ChunkStore + Sync>(
    store: &mut S,
    changes: &[BlockChange],
) -> Vec<Changed> {
    // Checks and the first emptiness of touched sections, per chunk.
    type Work = (Vec<[i32; 3]>, BTreeMap<usize, bool>);
    let mut work: BTreeMap<ChunkPos, Work> = BTreeMap::new();
    for c in changes {
        let pos = c.pos;
        let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        let Some(p) = store.chunk_ptr(cpos) else {
            continue;
        };
        // Safe because the store is borrowed mutably.
        let chunk = unsafe { &mut *p };
        let Some(si) = chunk.section_index(pos[1]).filter(|_| chunk.light.lit) else {
            continue;
        };
        let (x, z) = ((pos[0] & 15) as usize, (pos[2] & 15) as usize);
        let state = chunk.block(x, pos[1], z);
        let w = work.entry(cpos).or_default();
        w.1.entry(si).or_insert(c.section_was_empty);
        if props::differs(c.old, state) {
            if chunk.light.sources.len() == 256 {
                let min_y = chunk.min_y();
                let Chunk {
                    sections, light, ..
                } = chunk;
                sources::update(&mut light.sources, sections, min_y, x, pos[1], z);
            }
            w.0.push(pos);
        }
    }
    // Sections that gained or lost all blocks, and the masks lost sections need, before any region exists.
    let mut jobs: Vec<Relight> = Vec::with_capacity(work.len());
    let mut masks: HashMap<ChunkPos, BitMask> = HashMap::new();
    for (cpos, (checks, first_empty)) in work {
        let (mut gained, mut lost) = (Vec::new(), Vec::new());
        if let Some(p) = store.chunk_ptr(cpos) {
            // Safe because the store is borrowed mutably and no region is alive.
            let chunk = unsafe { &mut *p };
            let bottom = chunk.min_section();
            for (&si, &was) in &first_empty {
                match (was, chunk.sections[si].is_empty()) {
                    (true, false) => gained.push(si as i32 + bottom),
                    (false, true) => lost.push(si as i32 + bottom),
                    _ => {}
                }
            }
            if !checks.is_empty() || !gained.is_empty() || !lost.is_empty() {
                chunk.light.edited = true;
            }
        }
        if !lost.is_empty() {
            for p in (-2..=2)
                .flat_map(|dz| (-2..=2).map(move |dx| ChunkPos::new(cpos.x + dx, cpos.z + dz)))
            {
                if let std::collections::hash_map::Entry::Vacant(e) = masks.entry(p)
                    && let Some(c) = store.chunk_ptr(p)
                {
                    // Safe because the store is borrowed mutably and no region is alive.
                    e.insert(section_mask(&unsafe { &*c }.sections));
                }
            }
        }
        jobs.push(Relight {
            pos: cpos,
            checks,
            gained,
            lost,
        });
    }
    // A chunk waits for earlier chunks with overlapping regions, so disjoint ones run in parallel.
    let mut wave_of: HashMap<ChunkPos, usize> = HashMap::new();
    let mut waves: Vec<Vec<Relight>> = Vec::new();
    for job in jobs {
        let c = job.pos;
        let mut wave = 0;
        for dz in -2..=2 {
            for dx in -2..=2 {
                if let Some(&w) = wave_of.get(&ChunkPos::new(c.x + dx, c.z + dz)) {
                    wave = wave.max(w + 1);
                }
            }
        }
        wave_of.insert(c, wave);
        if waves.len() <= wave {
            waves.resize_with(wave + 1, Vec::new);
        }
        waves[wave].push(job);
    }
    let mut changed = BTreeMap::new();
    let shared: &S = store;
    for wave in waves {
        // Safe because the regions of one wave are disjoint and the store is borrowed mutably.
        let parts: Vec<BTreeMap<ChunkPos, [BitMask; 2]>> = if wave.len() > 1 {
            wave.par_iter()
                .map(|j| unsafe { relight(shared, j, &masks) })
                .collect()
        } else {
            wave.iter()
                .map(|j| unsafe { relight(shared, j, &masks) })
                .collect()
        };
        for part in parts {
            for (pos, [sky, block]) in part {
                let e: &mut [BitMask; 2] = changed.entry(pos).or_default();
                e[0] |= sky;
                e[1] |= block;
            }
        }
    }
    finish(store, changed)
}

// Light work of one chunk with block changes.
struct Relight {
    pos: ChunkPos,
    checks: Vec<[i32; 3]>,
    gained: Vec<i32>,
    lost: Vec<i32>,
}

thread_local! {
    // Queue memory reused from chunk to chunk on each thread.
    static QUEUES: std::cell::RefCell<engine::Queues> = Default::default();
}

// Runs the checks of one chunk in its region. Safety, no other thread touches the region.
unsafe fn relight<S: ChunkStore>(
    store: &S,
    job: &Relight,
    masks: &HashMap<ChunkPos, BitMask>,
) -> BTreeMap<ChunkPos, [BitMask; 2]> {
    let cpos = job.pos;
    // Safe by the contract above.
    let mut region = unsafe { store_region(store, cpos) };
    for &sy in &job.gained {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for layer in [Layer::Block, Layer::Sky] {
                        region.create_layer(layer, cpos.x + dx, sy + dy, cpos.z + dz);
                    }
                }
            }
        }
    }
    let mut queues = QUEUES.with(|q| std::mem::take(&mut *q.borrow_mut()));
    for layer in [Layer::Block, Layer::Sky] {
        let mut e = Engine::with_queues(&mut region, layer, queues);
        for p in &job.checks {
            e.check((p[0], p[1], p[2]));
        }
        e.run();
        queues = e.into_queues();
    }
    QUEUES.with(|q| *q.borrow_mut() = queues);
    // Like vanilla, layers without any blocks around them go once propagation is done.
    let bottom = region.min_y >> 4;
    let has_blocks_around = |cx: i32, sy: i32, cz: i32| {
        (-1..=1).any(|dz| {
            (-1..=1).any(|dx| {
                let m = masks
                    .get(&ChunkPos::new(cx + dx, cz + dz))
                    .copied()
                    .unwrap_or_default();
                (sy - 1..=sy + 1).any(|y| usize::try_from(y - bottom).is_ok_and(|b| m.get(b)))
            })
        })
    };
    for &sy in &job.lost {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let (cx, y, cz) = (cpos.x + dx, sy + dy, cpos.z + dz);
                    if !has_blocks_around(cx, y, cz) {
                        region.remove_layers(cx, y, cz);
                    }
                }
            }
        }
    }
    let mut changed = BTreeMap::new();
    take_changed(&mut region, &mut changed);
    changed
}

const FACES: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

/// Blocks a generator gives every chunk, like a flat world, with their light made once.
pub struct Uniform {
    blocks: Vec<Section>,
    min_y: i32,
    mask: BitMask,
    light: std::sync::OnceLock<ChunkLight>,
}

impl Uniform {
    /// The blocks of every chunk the generator makes, the lowest section at min_y.
    pub fn new(blocks: Vec<Section>, min_y: i32) -> Self {
        Self {
            mask: section_mask(&blocks),
            blocks,
            min_y,
            light: std::sync::OnceLock::new(),
        }
    }

    /// Light of a chunk with these blocks in every chunk around it.
    pub fn light(&self) -> &ChunkLight {
        self.light.get_or_init(|| {
            light_chunk(&Neighbourhood {
                center: ChunkPos::new(0, 0),
                min_y: self.min_y,
                blocks: [Some(self.blocks.as_slice()); 9],
                masks: [self.mask; 25],
            })
        })
    }

    // True when the sections hold these blocks in the same storage.
    fn same(&self, sections: &[Section]) -> bool {
        sections.len() == self.blocks.len()
            && sections
                .iter()
                .zip(&self.blocks)
                .all(|(a, b)| a.blocks == b.blocks)
    }
}

// Where light finds chunks that are not loaded.
enum Missing<'a, F> {
    Make(&'a F),
    Uniform(&'a Uniform),
}

/// Lights new chunks and repairs borders with edited chunks, giving changes in older chunks.
pub fn chunks_added<S: ChunkStore, F>(store: &mut S, added: &[ChunkPos], make: F) -> Vec<Changed>
where
    F: Fn(ChunkPos) -> Option<Chunk> + Sync,
{
    added_with(store, added, Missing::Make(&make))
}

/// Like chunks_added for a world whose missing chunks hold uniform blocks and so uniform light.
pub fn chunks_added_uniform<S: ChunkStore>(
    store: &mut S,
    added: &[ChunkPos],
    uniform: &Uniform,
) -> Vec<Changed> {
    added_with::<S, fn(ChunkPos) -> Option<Chunk>>(store, added, Missing::Uniform(uniform))
}

fn added_with<S: ChunkStore, F>(
    store: &mut S,
    added: &[ChunkPos],
    missing: Missing<'_, F>,
) -> Vec<Changed>
where
    F: Fn(ChunkPos) -> Option<Chunk> + Sync,
{
    // Safe because the store is borrowed mutably and each pointer is read once here.
    let unlit: Vec<ChunkPos> = added
        .iter()
        .copied()
        .filter(|&p| {
            store
                .chunk_ptr(p)
                .is_some_and(|c| !unsafe { &*c }.light.lit)
        })
        .collect();
    if !unlit.is_empty() {
        light_unlit(store, &unlit, missing);
    }
    let mut changed = BTreeMap::new();
    // Like vanilla, blocks of a new chunk give loaded neighbours the layers they lack.
    let mut grown = std::collections::HashSet::new();
    for &a in added {
        let Some(pa) = store.chunk_ptr(a) else {
            continue;
        };
        // Safe because the store is borrowed mutably and no region is alive.
        let (mask, bottom) = unsafe { (section_mask(&(*pa).sections), (*pa).min_section()) };
        // Safe for the same reason.
        if unsafe { neighbours_have_layers(store, &*pa, mask) } {
            continue;
        }
        // Safe for the same reason.
        let mut region = unsafe { store_region(store, a) };
        let count = |r: &Region<'_>| -> usize {
            r.slots
                .iter()
                .flatten()
                .map(|s| s.sky.iter().flatten().count())
                .sum()
        };
        let before = count(&region);
        for si in mask.ones() {
            let sy = si as i32 + bottom;
            for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
                for dy in -1..=1 {
                    if (dx, dz) != (0, 0) {
                        region.create_layer(Layer::Block, a.x + dx, sy + dy, a.z + dz);
                        region.create_layer(Layer::Sky, a.x + dx, sy + dy, a.z + dz);
                    }
                }
            }
        }
        if count(&region) != before {
            grown.insert(a);
            take_changed(&mut region, &mut changed);
        }
    }
    let mut done = std::collections::HashSet::new();
    for &a in added {
        let Some(pa) = store.chunk_ptr(a) else {
            continue;
        };
        for (dx, dz) in FACES {
            let b = ChunkPos::new(a.x + dx, a.z + dz);
            let Some(pb) = store.chunk_ptr(b) else {
                continue;
            };
            // Safe because the store is borrowed mutably and no region is alive.
            let edited = unsafe { (*pa).light.edited || (*pb).light.edited } || grown.contains(&a);
            if edited && done.insert((a.min(b), a.max(b))) {
                // Safe for the same reason.
                let mut region = unsafe { store_region(store, a) };
                reconcile(&mut region, a, b);
                take_changed(&mut region, &mut changed);
            }
        }
    }
    let mut out = finish(store, changed);
    out.retain(|c| !added.contains(&c.pos));
    out
}

// What light needs to know about one chunk near an unlit one.
struct Near<'a> {
    blocks: &'a [Section],
    // Index of the section mask, kept apart so the map stays small.
    mask: u32,
    // Holds the uniform blocks, or is missing and counts as them.
    same: bool,
    // Has the section mask of the uniform blocks.
    same_mask: bool,
}

// Lights chunks in parallel, each from its neighbourhood.
fn light_unlit<S: ChunkStore, F>(store: &mut S, unlit: &[ChunkPos], missing: Missing<'_, F>)
where
    F: Fn(ChunkPos) -> Option<Chunk> + Sync,
{
    let mut wanted: Vec<ChunkPos> = unlit
        .iter()
        .flat_map(|c| {
            (-2..=2).flat_map(move |dz| (-2..=2).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
        })
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    // Safe because the store is borrowed mutably and no region is alive.
    let min_y = unsafe { height_at(store, unlit[0]) }.0;
    let (uniform, extra): (Option<&Uniform>, HashMap<ChunkPos, Chunk>) = match missing {
        Missing::Make(make) => {
            let absent: Vec<ChunkPos> = wanted
                .iter()
                .copied()
                .filter(|&p| store.chunk_ptr(p).is_none())
                .collect();
            let extra = absent
                .par_iter()
                .filter_map(|&p| make(p).map(|c| (p, c)))
                .collect();
            (None, extra)
        }
        Missing::Uniform(u) => {
            u.light();
            (Some(u), HashMap::new())
        }
    };
    let results: Vec<(ChunkPos, ChunkLight)> = {
        // Safe because the store is borrowed mutably and these shared borrows end before any write.
        let loaded: Vec<(ChunkPos, &[Section])> = wanted
            .iter()
            .filter_map(|&p| {
                store
                    .chunk_ptr(p)
                    .map(|c| (p, unsafe { &*c }.sections.as_slice()))
                    .or_else(|| extra.get(&p).map(|c| (p, c.sections.as_slice())))
                    .or_else(|| uniform.map(|u| (p, u.blocks.as_slice())))
            })
            .collect();
        let found: Vec<(&[Section], BitMask, bool)> = loaded
            .par_iter()
            .map(|&(_, blocks)| {
                let same = uniform.is_some_and(|u| {
                    std::ptr::eq(blocks.as_ptr(), u.blocks.as_ptr()) || u.same(blocks)
                });
                let mask = match uniform {
                    Some(u) if same => u.mask,
                    _ => section_mask(blocks),
                };
                (blocks, mask, same)
            })
            .collect();
        let masks: Vec<BitMask> = found.iter().map(|f| f.1).collect();
        let near: HashMap<ChunkPos, Near<'_>> = loaded
            .iter()
            .zip(&found)
            .enumerate()
            .map(|(i, (&(p, _), &(blocks, mask, same)))| {
                let same_mask = uniform.is_some_and(|u| u.mask == mask);
                (
                    p,
                    Near {
                        blocks,
                        mask: i as u32,
                        same,
                        same_mask,
                    },
                )
            })
            .collect();
        unlit
            .par_iter()
            .map(|&c| {
                let at = |dx: i32, dz: i32| near.get(&ChunkPos::new(c.x + dx, c.z + dz));
                if let Some(u) = uniform
                    && (0..9).all(|i| at(i % 3 - 1, i / 3 - 1).is_some_and(|n| n.same))
                    && (0..25).all(|i| at(i % 5 - 2, i / 5 - 2).is_some_and(|n| n.same_mask))
                {
                    return (c, u.light().clone());
                }
                let n = Neighbourhood {
                    center: c,
                    min_y,
                    blocks: std::array::from_fn(|i| {
                        at(i as i32 % 3 - 1, i as i32 / 3 - 1).map(|n| n.blocks)
                    }),
                    masks: std::array::from_fn(|i| {
                        at(i as i32 % 5 - 2, i as i32 / 5 - 2)
                            .map_or(BitMask::EMPTY, |n| masks[n.mask as usize])
                    }),
                };
                (c, light_chunk(&n))
            })
            .collect()
    };
    for (pos, light) in results {
        if let Some(p) = store.chunk_ptr(pos) {
            // Safe because the store is borrowed mutably and the shared borrows ended.
            let chunk = unsafe { &mut *p };
            chunk.light = light;
            chunk.clear_packet();
        }
    }
}

// Checks every block on both sides of the border between two face neighbours.
fn reconcile(region: &mut Region<'_>, a: ChunkPos, b: ChunkPos) {
    let ys = region.min_light * 16..(region.min_light + region.light_count) * 16;
    let mut nodes = Vec::with_capacity(2 * 16 * ys.len());
    for (c, o) in [(a, b), (b, a)] {
        let (dx, dz) = (o.x - c.x, o.z - c.z);
        for i in 0..16 {
            let (x, z) = match (dx, dz) {
                (1, _) => (15, i),
                (-1, _) => (0, i),
                (_, 1) => (i, 15),
                _ => (i, 0),
            };
            for y in ys.clone() {
                nodes.push((c.x * 16 + x, y, c.z * 16 + z));
            }
        }
    }
    for layer in [Layer::Block, Layer::Sky] {
        let mut e = Engine::new(region, layer);
        for &n in &nodes {
            e.check(n);
        }
        e.run();
    }
}
