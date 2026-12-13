// Chunk data in the vanilla saved format.

use crate::upgrade::{
    ALL_STATUSES, NOISE_BIOMES_VERSION, data_version, fix_status, is_old, namespaced, upgrade_chunk,
};
use magnetite_data::blocks::{self, BlockInfo};
use magnetite_data::registries::{BLOCK, FLUID};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{
    BiomeUpscaler, BlockEntity, Chunk, ChunkLight, ChunkPos, ColumnBiomes, Kind, Nibbles,
    PalettedContainer, ScheduledTick, Section, biome_index, local_key,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Data version written to every saved file.
pub const DATA_VERSION: i32 = magnetite_data::version::DATA_VERSION;

// Bits per heightmap entry for a build height, like vanilla.
fn height_bits(height: i32) -> usize {
    ceil_log2(height as usize + 1)
}

/// Why a saved chunk could not be read.
#[derive(Debug)]
pub struct ChunkError(pub String);

impl std::fmt::Display for ChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChunkError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ChunkError> {
    Err(ChunkError(msg.into()))
}

/// A copy of everything a chunk saves, turned into NBT on the IO thread.
pub struct ChunkSnapshot {
    pos: ChunkPos,
    game_time: i64,
    min_section: i32,
    sections: Vec<Section>,
    light: ChunkLight,
    block_entities: Vec<([i32; 3], BlockEntity)>,
    block_ticks: Vec<ScheduledTick>,
    fluid_ticks: Vec<ScheduledTick>,
    inhabited_time: i64,
    structures: Compound,
    plugin_values: Compound,
    blending_data: Option<Compound>,
    post_processing: Vec<[i32; 3]>,
    dim: u8,
}

/// Copies the saved parts of a chunk.
pub fn snapshot(chunk: &Chunk, game_time: i64) -> ChunkSnapshot {
    ChunkSnapshot {
        pos: chunk.pos,
        game_time,
        min_section: chunk.min_section(),
        sections: chunk.sections.clone(),
        light: chunk.light.clone(),
        block_entities: chunk
            .block_entities
            .iter()
            .map(|(&k, be)| (chunk.key_pos(k), be.clone()))
            .collect(),
        block_ticks: chunk.block_ticks.clone(),
        fluid_ticks: chunk.fluid_ticks.clone(),
        inhabited_time: chunk.meta.inhabited_time,
        structures: chunk.meta.structures.clone(),
        plugin_values: chunk.meta.plugin_values.clone(),
        blending_data: chunk.meta.blending_data.clone(),
        post_processing: chunk.meta.post_processing.clone(),
        dim: chunk.dim,
    }
}

/// Like snapshot, taking the chunk so nothing is copied.
pub fn snapshot_owned(chunk: Chunk, game_time: i64) -> ChunkSnapshot {
    let block_entities = chunk
        .block_entities
        .iter()
        .map(|(&k, be)| (chunk.key_pos(k), be.clone()))
        .collect();
    ChunkSnapshot {
        pos: chunk.pos,
        game_time,
        min_section: chunk.min_section(),
        sections: chunk.sections,
        light: chunk.light,
        block_entities,
        block_ticks: chunk.block_ticks,
        fluid_ticks: chunk.fluid_ticks,
        inhabited_time: chunk.meta.inhabited_time,
        structures: chunk.meta.structures,
        plugin_values: chunk.meta.plugin_values,
        blending_data: chunk.meta.blending_data,
        post_processing: chunk.meta.post_processing,
        dim: chunk.dim,
    }
}

impl ChunkSnapshot {
    /// Position of the chunk.
    pub fn pos(&self) -> ChunkPos {
        self.pos
    }
}

impl crate::Savable for ChunkSnapshot {
    fn to_nbt(&self) -> Compound {
        write_chunk(self)
    }
}

fn ceil_log2(n: usize) -> usize {
    if n <= 1 {
        0
    } else {
        (usize::BITS - (n - 1).leading_zeros()) as usize
    }
}

fn pack(values: &[u32], bits: usize) -> Vec<i64> {
    let per = 64 / bits;
    let mut out = vec![0i64; values.len().div_ceil(per)];
    for (i, &v) in values.iter().enumerate() {
        out[i / per] |= (v as i64) << ((i % per) * bits);
    }
    out
}

fn unpack(longs: &[i64], bits: usize, count: usize) -> Option<Vec<u32>> {
    let per = 64 / bits;
    if longs.len() < count.div_ceil(per) {
        return None;
    }
    let mask = (1u64 << bits) - 1;
    Some(
        (0..count)
            .map(|i| ((longs[i / per] as u64 >> ((i % per) * bits)) & mask) as u32)
            .collect(),
    )
}

// A default state is its block name alone, any other state has an id and properties.
fn state_tag(state: u32) -> Tag {
    let Some(b) = blocks::block_of_state(state) else {
        return Tag::from("minecraft:air");
    };
    if state == b.default_state {
        return Tag::from(b.name);
    }
    let mut tag = Compound::new();
    tag.insert("id".into(), Tag::from(b.name));
    if !b.properties.is_empty() {
        let mut props = Compound::new();
        let mut rest = state - b.first_state;
        let mut picks = vec![0usize; b.properties.len()];
        for (i, (_, vals)) in b.properties.iter().enumerate().rev() {
            let n = vals.len() as u32;
            picks[i] = (rest % n) as usize;
            rest /= n;
        }
        for (i, (name, vals)) in b.properties.iter().enumerate() {
            props.insert((*name).into(), Tag::from(vals[picks[i]]));
        }
        tag.insert("properties".into(), Tag::Compound(props));
    }
    Tag::Compound(tag)
}

fn state_from_tag(tag: &Tag, info: &mut HashMap<String, &'static BlockInfo>) -> u32 {
    let (name, props) = match tag {
        Tag::String(s) => (s.as_str(), None),
        Tag::Compound(c) => {
            let Some(name) = c.get("id").or_else(|| c.get("Name")).and_then(Tag::as_str) else {
                return 0;
            };
            let props = c.get("properties").or_else(|| c.get("Properties"));
            (name, props.and_then(Tag::as_compound))
        }
        _ => return 0,
    };
    let b = match info.get(name) {
        Some(b) => *b,
        None => match blocks::by_name(name) {
            Some(b) => {
                info.insert(name.to_owned(), b);
                b
            }
            None => {
                tracing::warn!("unknown block {name} in saved chunk, using air");
                return 0;
            }
        },
    };
    match props {
        Some(p) if !p.is_empty() => {
            let values: Vec<(&str, &str)> = p
                .iter()
                .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
                .collect();
            b.state_with(&values).unwrap_or(b.default_state)
        }
        _ => b.default_state,
    }
}

// Biomes are saved by key, so data pack biomes keep their place across restarts.
fn biome_name(id: u32) -> &'static str {
    magnetite_data::biomes::name_of(id).unwrap_or("minecraft:plains")
}

fn biome_id_of(name: &str) -> u32 {
    magnetite_data::biomes::id_of(name).unwrap_or_else(|| {
        tracing::warn!("unknown biome {name} in saved chunk, using plains");
        magnetite_world::biome_id("minecraft:plains")
    })
}

// Palette and packed indices of 4096 block states or biomes, or 64 noise biomes.
fn container_tag(values: &[u32], min_bits: usize, entry: impl Fn(u32) -> Tag) -> Compound {
    let mut palette: Vec<u32> = Vec::new();
    let mut at: HashMap<u32, u32> = HashMap::new();
    let idx: Vec<u32> = values
        .iter()
        .map(|&v| {
            *at.entry(v).or_insert_with(|| {
                palette.push(v);
                (palette.len() - 1) as u32
            })
        })
        .collect();
    let mut tag = Compound::new();
    tag.insert(
        "palette".into(),
        Tag::List(palette.iter().map(|&v| entry(v)).collect()),
    );
    if palette.len() > 1 {
        let bits = ceil_log2(palette.len()).max(min_bits);
        tag.insert("data".into(), Tag::LongArray(pack(&idx, bits)));
    }
    tag
}

// Values of a saved container, with the palette entries decoded by the caller.
fn read_container(
    tag: &Compound,
    count: usize,
    min_bits: usize,
    decode: &mut dyn FnMut(&Tag) -> u32,
) -> Result<Vec<u32>, ChunkError> {
    let Some(Tag::List(palette)) = tag.get("palette") else {
        return err("container without a palette");
    };
    let palette: Vec<u32> = palette.iter().map(decode).collect();
    if palette.is_empty() {
        return err("empty palette");
    }
    if palette.len() == 1 {
        return Ok(vec![palette[0]; count]);
    }
    let Some(Tag::LongArray(data)) = tag.get("data") else {
        return err("container without data");
    };
    let bits = ceil_log2(palette.len()).max(min_bits);
    let idx = unpack(data, bits, count).ok_or_else(|| ChunkError("short container data".into()))?;
    idx.into_iter()
        .map(|i| {
            palette
                .get(i as usize)
                .copied()
                .ok_or_else(|| ChunkError("palette index out of range".into()))
        })
        .collect()
}

/// Block state container tag of 4096 states in section order.
pub fn block_states_tag(states: &[u32]) -> Compound {
    container_tag(states, 4, state_tag)
}

/// Biome container tag of 4096 block biomes or 64 noise biomes in section order.
pub fn biomes_tag(biomes: &[u32]) -> Compound {
    container_tag(biomes, 1, |b| Tag::from(biome_name(b)))
}

fn section_values(c: &PalettedContainer, n: usize) -> Vec<u32> {
    (0..n).map(|i| c.get(i)).collect()
}

fn tick_tag(t: &ScheduledTick, now: i64, fluid: bool) -> Option<Tag> {
    let name = if fluid {
        FLUID.name(t.kind)?
    } else {
        BLOCK.name(t.kind)?
    };
    let mut c = Compound::new();
    c.insert("i".into(), Tag::from(name));
    c.insert("x".into(), Tag::Int(t.pos[0]));
    c.insert("y".into(), Tag::Int(t.pos[1]));
    c.insert("z".into(), Tag::Int(t.pos[2]));
    c.insert(
        "t".into(),
        Tag::Int((t.due - now).clamp(0, i32::MAX as i64) as i32),
    );
    c.insert("p".into(), Tag::Int(t.priority as i32));
    Some(Tag::Compound(c))
}

fn nibbles_tag(n: &Option<Nibbles>) -> Option<Tag> {
    let n = n.as_ref().filter(|n| !n.is_empty())?;
    Some(Tag::ByteArray(
        n.to_bytes().into_iter().map(|b| b as i8).collect(),
    ))
}

// The four heightmaps of a full chunk, as first free heights above the world bottom.
fn heightmaps(sections: &[Section]) -> Compound {
    let bits = height_bits(sections.len() as i32 * 16);
    use magnetite_data::blocks::is_solid;
    use magnetite_world::{has_fluid, is_air};
    let mut flags: HashMap<u32, u8> = HashMap::new();
    // The bits are surface, ocean floor, motion blocking and motion blocking without leaves.
    let mut classify = |st: u32| -> u8 {
        *flags.entry(st).or_insert_with(|| {
            if is_air(st) {
                return 0;
            }
            let motion = is_solid(st);
            let blocking = motion || has_fluid(st);
            let leaves = blocks::block_of_state(st).is_some_and(|b| b.name.ends_with("_leaves"));
            1 | (motion as u8) << 1 | (blocking as u8) << 2 | ((blocking && !leaves) as u8 * 8)
        })
    };
    let mut maps = [[0u32; 256]; 4];
    for (col, _) in (0..256).enumerate() {
        let (x, z) = (col & 15, col >> 4);
        let mut missing = 0b1111u8;
        'down: for (si, sec) in sections.iter().enumerate().rev() {
            if sec.is_empty() {
                continue;
            }
            for y in (0..16).rev() {
                let f = classify(sec.get(x, y, z));
                for (m, map) in maps.iter_mut().enumerate() {
                    if missing & (1 << m) != 0 && f & (1 << m) != 0 {
                        map[col] = (si * 16 + y + 1) as u32;
                        missing &= !(1 << m);
                    }
                }
                if missing == 0 {
                    break 'down;
                }
            }
        }
    }
    let mut out = Compound::new();
    for (name, m) in [
        "WORLD_SURFACE",
        "OCEAN_FLOOR",
        "MOTION_BLOCKING",
        "MOTION_BLOCKING_NO_LEAVES",
    ]
    .iter()
    .zip(&maps)
    {
        out.insert((*name).into(), Tag::LongArray(pack(m, bits)));
    }
    out
}

/// Key of the plugin data of a chunk, the same as on Paper.
const PLUGIN_VALUES: &str = "ChunkBukkitValues";

fn write_chunk(s: &ChunkSnapshot) -> Compound {
    let mut tag = Compound::new();
    if !s.plugin_values.is_empty() {
        tag.insert(PLUGIN_VALUES.into(), Tag::Compound(s.plugin_values.clone()));
    }
    tag.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
    tag.insert("xPos".into(), Tag::Int(s.pos.x));
    // Each dimension saves the sections of its own build height, like vanilla.
    let sky = magnetite_data::dims::type_of(s.dim).has_skylight;
    let lo = s.min_section;
    let hi = lo + s.sections.len() as i32;
    tag.insert("yPos".into(), Tag::Int(lo));
    tag.insert("zPos".into(), Tag::Int(s.pos.z));
    tag.insert("LastUpdate".into(), Tag::Long(s.game_time));
    tag.insert("InhabitedTime".into(), Tag::Long(s.inhabited_time));
    tag.insert("status".into(), Tag::from("minecraft:full"));
    if let Some(b) = &s.blending_data {
        tag.insert("blending_data".into(), Tag::Compound(b.clone()));
    }
    let mut sections = Vec::new();
    for li in 0..s.light.sections() {
        let y = li as i32 + lo - 1;
        let mut c = Compound::new();
        let bi = y - lo;
        if let Some(sec) = usize::try_from(bi).ok().and_then(|i| s.sections.get(i)) {
            c.insert(
                "block_states".into(),
                Tag::Compound(container_tag(
                    &section_values(&sec.blocks, 4096),
                    4,
                    state_tag,
                )),
            );
            c.insert(
                "biomes".into(),
                Tag::Compound(biomes_tag(&section_values(&sec.biomes, 4096))),
            );
        }
        if let Some(t) = nibbles_tag(&s.light.block[li]) {
            c.insert("BlockLight".into(), t);
        }
        if let Some(t) = nibbles_tag(&s.light.sky[li]).filter(|_| sky) {
            c.insert("SkyLight".into(), t);
        }
        if !c.is_empty() {
            c.insert("Y".into(), Tag::Byte(y as i8));
            sections.push(Tag::Compound(c));
        }
    }
    tag.insert("sections".into(), Tag::List(sections));
    if s.light.lit {
        tag.insert("isLightOn".into(), Tag::from(true));
    }
    let bes = s
        .block_entities
        .iter()
        .map(|(pos, be)| Tag::Compound(block_entity_tag(*pos, be)))
        .collect();
    tag.insert("block_entities".into(), Tag::List(bes));
    tag.insert(
        "block_ticks".into(),
        Tag::List(
            s.block_ticks
                .iter()
                .filter_map(|t| tick_tag(t, s.game_time, false))
                .collect(),
        ),
    );
    tag.insert(
        "fluid_ticks".into(),
        Tag::List(
            s.fluid_ticks
                .iter()
                .filter_map(|t| tick_tag(t, s.game_time, true))
                .collect(),
        ),
    );
    tag.insert(
        "PostProcessing".into(),
        post_processing_tag(&s.post_processing, lo, (hi - lo) as usize),
    );
    tag.insert("Heightmaps".into(), Tag::Compound(heightmaps(&s.sections)));
    tag.insert("structures".into(), structures_tag(&s.structures));
    tag
}

/// How far a saved chunk got in generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Terrain and carvers, not decorated yet.
    Terrain,
    /// Decorated, but neighbours may still write into it.
    Decorated,
    /// Complete.
    Full,
    /// Saved before the build height grew, the ground below zero still to generate.
    BelowZero,
}

/// What the vanilla retrogen still does for a chunk saved before the build height grew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BelowZero {
    /// Columns whose old floor had a hole, a set bit by z times sixteen plus x.
    pub missing_bedrock: Vec<u64>,
    /// True while the terrain below zero is not generated yet.
    pub needs_terrain: bool,
    /// True when decoration still runs while the chunk upgrades, so it writes only below zero.
    pub caps_writes: bool,
}

/// Below zero retrogen of a saved chunk, none for chunks without it.
pub fn below_zero_of(tag: &Compound) -> Option<BelowZero> {
    let tag = &*upgraded(tag, magnetite_data::dims::OVERWORLD);
    below_zero_in(tag)
}

fn below_zero_in(tag: &Compound) -> Option<BelowZero> {
    let r = tag.get("retrogen")?.as_compound()?;
    if r.get("has_below_zero_retrogen").and_then(Tag::as_i64) != Some(1) {
        return None;
    }
    let rerun: Vec<String> = match r.get("statuses_to_rerun") {
        Some(Tag::List(l)) => l.iter().filter_map(Tag::as_str).map(namespaced).collect(),
        _ => Vec::new(),
    };
    let status = status_rank(tag.get("status").and_then(Tag::as_str));
    let rank = |s: &str| {
        ALL_STATUSES
            .iter()
            .position(|a| *a == s)
            .unwrap_or(usize::MAX)
    };
    let pending = |s: &str| rerun.iter().any(|r| r == s) && status < rank(s);
    let missing_bedrock = match r.get("missing_bedrock") {
        Some(Tag::LongArray(l)) => l.iter().map(|&v| v as u64).collect(),
        Some(Tag::List(l)) => l.iter().filter_map(Tag::as_i64).map(|v| v as u64).collect(),
        _ => Vec::new(),
    };
    Some(BelowZero {
        missing_bedrock,
        needs_terrain: pending("minecraft:terrain"),
        caps_writes: pending("minecraft:features"),
    })
}

// The status and retrogen data of a saved chunk in the current layout, without reading the rest.
fn fixed_head(tag: &Compound) -> Cow<'_, Compound> {
    if data_version(tag) >= NOISE_BIOMES_VERSION {
        return Cow::Borrowed(tag);
    }
    let mut head = Compound::new();
    for k in ["Status", "below_zero_retrogen"] {
        if let Some(v) = tag.get(k) {
            head.insert(k.into(), v.clone());
        }
    }
    fix_status(&mut head, data_version(tag));
    Cow::Owned(head)
}

/// What a saved chunk holds for the structure starts step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedStructures {
    /// The saved starts and references.
    pub structures: Compound,
    /// True when the chunk still has to run the structure starts step.
    pub rerun: bool,
    /// True while the chunk upgrades, when only new starts below zero are kept.
    pub upgrading: bool,
}

// Data version that gave every structure variant its own id.
const CONFIGURED_STRUCTURES_VERSION: i32 = 2970;

impl SavedStructures {
    /// True when the chunk has a start of its own.
    pub fn has_starts(&self) -> bool {
        self.structures
            .get("starts")
            .and_then(Tag::as_compound)
            .is_some_and(|s| !s.is_empty())
    }
}

/// Reads the structure data a saved chunk brings, none when its starts come from the seed.
pub fn saved_structures(tag: &Compound) -> Option<SavedStructures> {
    if data_version(tag) < CONFIGURED_STRUCTURES_VERSION {
        return None;
    }
    let head = fixed_head(tag);
    let status = status_rank(head.get("status").and_then(Tag::as_str));
    let upgrading = is_upgrading(tag);
    let saved = SavedStructures {
        structures: tag
            .get("structures")
            .and_then(Tag::as_compound)
            .cloned()
            .unwrap_or_default(),
        rerun: status < status_rank(Some("structure_starts")),
        upgrading,
    };
    // An unfinished chunk without starts may come from a build that left them out.
    let complete = status == status_rank(Some("full")) || upgrading || is_blending_old(tag);
    (complete || saved.has_starts()).then_some(saved)
}

/// True while vanilla still runs steps again for a chunk of an older version, so it is no complete chunk yet.
pub fn is_upgrading(tag: &Compound) -> bool {
    fixed_head(tag)
        .get("retrogen")
        .and_then(Tag::as_compound)
        .is_some()
}

// Retrogen data of a chunk that has its biomes again, none when no step is left to skip or rerun.
fn retrogen_after_biomes(tag: &Compound) -> Option<Compound> {
    let r = tag.get("retrogen")?.as_compound()?;
    if below_zero_in(tag).is_some() {
        return Some(r.clone());
    }
    if !skips_spawn(r) {
        return None;
    }
    // The light is made again here, so vanilla has to make it too when it reads this chunk.
    let mut r = r.clone();
    let rerun = ["minecraft:initialize_light", "minecraft:light"].map(Tag::from);
    r.insert("statuses_to_rerun".into(), Tag::List(rerun.to_vec()));
    Some(r)
}

// True when the target status of retrogen data is past the spawn step.
fn skips_spawn(retrogen: &Compound) -> bool {
    status_rank(retrogen.get("target_status").and_then(Tag::as_str)) >= status_rank(Some("spawn"))
}

impl ProtoData {
    /// True when the first animals of the chunk were made long ago, so the spawn step skips it.
    pub fn spawned(&self) -> bool {
        self.retrogen.is_some()
    }
}

/// Status of a saved chunk, none when it is too early to use. Chunks that rebuild their biomes count at their target.
pub fn stage_of(tag: &Compound) -> Option<Stage> {
    let head = fixed_head(tag);
    let tag = &*head;
    match below_zero_in(tag) {
        Some(b) if b.needs_terrain => return Some(Stage::BelowZero),
        Some(b) if b.caps_writes => return Some(Stage::Terrain),
        _ => {}
    }
    let mut status = tag
        .get("status")?
        .as_str()?
        .trim_start_matches("minecraft:");
    if status == "noise_biomes" {
        status = tag
            .get("retrogen")?
            .as_compound()?
            .get("target_status")?
            .as_str()?
            .trim_start_matches("minecraft:");
    }
    Some(match status {
        "full" => Stage::Full,
        "features" | "initialize_light" | "light" | "spawn" => Stage::Decorated,
        "terrain" => Stage::Terrain,
        _ => return None,
    })
}

/// Noise biomes and the zoom seed that turn chunks saved before block biomes into block biomes.
pub struct BiomeUpgrade<'a> {
    /// Biome zoom seed of the world.
    pub zoom_seed: i64,
    /// Noise biomes of another chunk by quart y, then z, then x over the build height, none to repeat the nearest edge.
    pub neighbour: &'a dyn Fn(ChunkPos) -> Option<Vec<u32>>,
}

fn no_neighbour(_: ChunkPos) -> Option<Vec<u32>> {
    None
}

impl BiomeUpgrade<'static> {
    /// Upscaling that repeats the edge of the chunk itself where neighbours would be read.
    pub fn alone(zoom_seed: i64) -> Self {
        Self {
            zoom_seed,
            neighbour: &no_neighbour,
        }
    }
}

// Block biomes from the noise biomes of a chunk and its neighbours, like the vanilla biomes step.
fn upscale(pos: ChunkPos, min_y: i32, height: i32, own: &[u32], up: &BiomeUpgrade) -> ColumnBiomes {
    let quarts = (height >> 2).max(1);
    let (min_qx, min_qz) = (pos.x * 4, pos.z * 4);
    let mut cache: HashMap<(i32, i32), Option<Vec<u32>>> = HashMap::new();
    let scaler = BiomeUpscaler::new(pos.x, pos.z, min_y, height, up.zoom_seed, |qx, qy, qz| {
        let ly = (qy - (min_y >> 2)).clamp(0, quarts - 1);
        let at = (qx >> 2, qz >> 2);
        let other = if at == (pos.x, pos.z) {
            None
        } else {
            cache
                .entry(at)
                .or_insert_with(|| {
                    (up.neighbour)(ChunkPos::new(at.0, at.1)).filter(|v| v.len() == own.len())
                })
                .as_deref()
        };
        let (ids, qx, qz) = match other {
            Some(ids) => (ids, qx, qz),
            None => (
                own,
                qx.clamp(min_qx, min_qx + 3),
                qz.clamp(min_qz, min_qz + 3),
            ),
        };
        ids[((ly * 4 + (qz & 3)) * 4 + (qx & 3)) as usize]
    });
    scaler.column()
}

// The saved chunk in the current layout, fixed on a copy when it is older.
fn upgraded(tag: &Compound, dim: u8) -> Cow<'_, Compound> {
    if !is_old(tag) {
        return Cow::Borrowed(tag);
    }
    let mut t = tag.clone();
    upgrade_chunk(&mut t, dim == magnetite_data::dims::OVERWORLD);
    Cow::Owned(t)
}

/// Noise biomes of a saved chunk by quart y, then z, then x over a build height, none before it has biomes.
pub fn noise_biomes_of(tag: &Compound, min_y: i32, height: i32) -> Option<Vec<u32>> {
    let old = data_version(tag) < NOISE_BIOMES_VERSION;
    let status = tag
        .get(if old { "Status" } else { "status" })?
        .as_str()?
        .trim_start_matches("minecraft:");
    if matches!(
        status,
        "empty" | "structure_starts" | "structure_references"
    ) {
        return None;
    }
    let Some(Tag::List(sections)) = tag.get("sections") else {
        return None;
    };
    let plains = magnetite_world::biome_id("minecraft:plains");
    let count = (height >> 4).max(0) as usize;
    let mut out = vec![plains; count * 64];
    let mut any = false;
    for s in sections {
        let Some(c) = s.as_compound() else { continue };
        let bi = c.get("Y").and_then(Tag::as_i64).unwrap_or(i64::MIN) as i32 - (min_y >> 4);
        if !(0..count as i32).contains(&bi) {
            continue;
        }
        let at = bi as usize * 64;
        let decode = &mut |e: &Tag| e.as_str().map_or(plains, biome_id_of);
        if let Some(t) = c
            .get(if old { "biomes" } else { "noise_biomes" })
            .and_then(Tag::as_compound)
        {
            let v = read_container(t, 64, 1, decode).ok()?;
            out[at..at + 64].copy_from_slice(&v);
            any = true;
        } else if let Some(t) = c.get("biomes").and_then(Tag::as_compound).filter(|_| !old) {
            let v = read_container(t, 4096, 1, decode).ok()?;
            for (i, q) in out[at..at + 64].iter_mut().enumerate() {
                *q = v[biome_index(i % 4 * 4, i / 16 * 4, i / 4 % 4 * 4)];
            }
            any = true;
        }
    }
    any.then_some(out)
}

/// Noise biomes at the quart corners of block biomes, which vanilla reads from chunks past decoration.
pub fn corner_biomes(biomes: &ColumnBiomes, min_y: i32, height: i32) -> Vec<u32> {
    let quarts = (height >> 2).max(0) as usize;
    let max_y = min_y + height - 1;
    (0..quarts * 16)
        .map(|i| {
            let (qx, qz, qy) = (i as i32 & 3, (i as i32 >> 2) & 3, i as i32 >> 4);
            biomes.get(qx * 4, (min_y + qy * 4).min(max_y), qz * 4)
        })
        .collect()
}

/// The blending data a saved chunk keeps after the fixers.
#[derive(Debug, Clone, PartialEq)]
pub struct BlendingInfo {
    /// Lowest section of the old generation.
    pub min_section: i32,
    /// One past the highest section of the old generation.
    pub max_section: i32,
    /// Saved heights of the sixteen edge columns.
    pub heights: Option<Vec<f32>>,
    /// True once the chunk reached the noise biomes status, counting the target of its retrogen.
    pub has_noise_biomes: bool,
}

fn status_rank(s: Option<&str>) -> usize {
    let s = namespaced(s.unwrap_or("empty"));
    ALL_STATUSES.iter().position(|a| *a == s).unwrap_or(0)
}

fn blending_in(tag: &Compound) -> Option<BlendingInfo> {
    let b = tag.get("blending_data")?.as_compound()?;
    let status = status_rank(tag.get("status").and_then(Tag::as_str));
    let target = status_rank(
        tag.get("retrogen")
            .and_then(Tag::as_compound)
            .and_then(|r| r.get("target_status"))
            .and_then(Tag::as_str),
    );
    let noise = ALL_STATUSES
        .iter()
        .position(|a| *a == "minecraft:noise_biomes")
        .unwrap_or(3);
    blending_info(b, status.max(target) >= noise)
}

fn blending_info(b: &Compound, has_noise_biomes: bool) -> Option<BlendingInfo> {
    let int = |k: &str| b.get(k).and_then(Tag::as_i64).map(|v| v as i32);
    let heights = match b.get("heights") {
        Some(Tag::List(l)) => Some(
            l.iter()
                .map(|t| match t {
                    Tag::Float(f) => *f,
                    Tag::Double(d) => *d as f32,
                    _ => f32::MAX,
                })
                .collect::<Vec<f32>>(),
        ),
        _ => None,
    };
    Some(BlendingInfo {
        min_section: int("min_section")?,
        max_section: int("max_section")?,
        heights: heights.filter(|h| h.len() == 16),
        has_noise_biomes,
    })
}

/// What blending samples from a complete old chunk the game holds, copied from its blocks as they are now.
pub struct HeldOld {
    /// The blending data of the chunk.
    pub blending: BlendingInfo,
    min_y: i32,
    height: i32,
    // The sixteen border columns at quart corners, which are all that blending reads, each from bottom to top.
    states: Vec<u32>,
}

impl HeldOld {
    /// Copies the border columns of a chunk, none for a chunk without blending data.
    pub fn of(chunk: &Chunk) -> Option<Self> {
        let blending = blending_info(chunk.meta.blending_data.as_ref()?, true)?;
        let (min_y, height) = (chunk.min_y(), chunk.sections.len() as i32 * 16);
        let mut states = vec![0u32; 16 * height as usize];
        for z in [0, 4, 8, 12, 15] {
            for x in [0, 4, 8, 12, 15] {
                let Some(c) = Self::column(x, z) else {
                    continue;
                };
                let out = &mut states[c * height as usize..][..height as usize];
                for (section, out) in chunk.sections.iter().zip(out.chunks_exact_mut(16)) {
                    if section.is_empty() {
                        continue;
                    }
                    for (y, s) in out.iter_mut().enumerate() {
                        *s = section.get(x as usize, y, z as usize);
                    }
                }
            }
        }
        Some(Self {
            blending,
            min_y,
            height,
            states,
        })
    }

    // Number of a border column at a quart corner, none for every other column.
    fn column(x: i32, z: i32) -> Option<usize> {
        if !magnetite_world::is_border_sample(x as usize, z as usize) {
            return None;
        }
        let quart = |v: i32| (v as usize).div_ceil(4);
        Some(match (x, z) {
            (_, 0) => quart(x),
            (_, 15) => 5 + quart(x),
            (0, _) => 9 + quart(z),
            _ => 12 + quart(z),
        })
    }

    /// Block at a border column and a world y, air everywhere else.
    pub fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let i = y - self.min_y;
        match Self::column(x, z) {
            Some(c) if (0..self.height).contains(&i) => {
                self.states[c * self.height as usize + i as usize]
            }
            _ => 0,
        }
    }
}

/// Keeps the heights blending found in saved blending data like vanilla, true when they changed.
pub fn set_blend_heights(blending: &mut Compound, heights: &[f32]) -> bool {
    let list = Tag::List(heights.iter().map(|&h| Tag::Float(h)).collect());
    if blending.get("heights") == Some(&list) {
        return false;
    }
    blending.insert("heights".into(), list);
    true
}

/// Blending data of a saved chunk of a dimension, read after the fixers, none for chunks without it.
pub fn blending_of(tag: &Compound, dim: u8) -> Option<BlendingInfo> {
    blending_in(&upgraded(tag, dim))
}

/// What terrain blending samples from a saved chunk that keeps blending data.
pub struct OldChunkData {
    /// The saved blending data.
    pub blending: BlendingInfo,
    /// Block states by y, then z, then x over the build height.
    pub states: Vec<u32>,
    /// Noise biomes by quart y, then z, then x while the chunk still waits before its biomes, like a vanilla proto chunk.
    pub noise_biomes: Option<Vec<u32>>,
    /// Block biomes over the build height.
    pub biomes: ColumnBiomes,
    /// First free y of the saved generation surface heightmap, z then x, kept by chunks before they are full.
    pub world_surface_wg: Option<Vec<i32>>,
}

/// Reads a saved chunk with blending data over a build height, after the fixers.
pub fn read_old(tag: &Compound, dim: u8, min_y: i32, height: i32) -> Option<OldChunkData> {
    let tag = &*upgraded(tag, dim);
    let blending = blending_in(tag)?;
    let full = tag
        .get("status")
        .and_then(Tag::as_str)
        .is_some_and(|s| namespaced(s) == "minecraft:full");
    let plains = magnetite_world::biome_id("minecraft:plains");
    let count = (height >> 4).max(0) as usize;
    let mut states = vec![0u32; count * 4096];
    let mut biomes = ColumnBiomes::uniform(min_y, height, plains);
    let mut noise: Option<Vec<u32>> = None;
    let mut info = HashMap::new();
    if let Some(Tag::List(sections)) = tag.get("sections") {
        for s in sections {
            let Some(c) = s.as_compound() else { continue };
            let bi = c.get("Y").and_then(Tag::as_i64).unwrap_or(i64::MIN) as i32 - (min_y >> 4);
            if !(0..count as i32).contains(&bi) {
                continue;
            }
            let bi = bi as usize;
            if let Some(t) = c.get("block_states").and_then(Tag::as_compound) {
                let v = read_container(t, 4096, 4, &mut |e| state_from_tag(e, &mut info)).ok()?;
                states[bi * 4096..(bi + 1) * 4096].copy_from_slice(&v);
            }
            let decode = &mut |e: &Tag| e.as_str().map_or(plains, biome_id_of);
            if let Some(t) = c.get("biomes").and_then(Tag::as_compound) {
                let v = read_container(t, 4096, 1, decode).ok()?;
                biomes.sections[bi] = PalettedContainer::from_values(Kind::Biomes, &v);
            }
            if !full && let Some(t) = c.get("noise_biomes").and_then(Tag::as_compound) {
                let v = read_container(t, 64, 1, decode).ok()?;
                noise.get_or_insert_with(|| vec![plains; count * 64])[bi * 64..(bi + 1) * 64]
                    .copy_from_slice(&v);
            }
        }
    }
    let world_surface_wg = (!full)
        .then(|| {
            match tag
                .get("Heightmaps")
                .and_then(Tag::as_compound)
                .and_then(|h| h.get("WORLD_SURFACE_WG"))
            {
                Some(Tag::LongArray(l)) => unpack(l, height_bits(height), 256)
                    .map(|v| v.into_iter().map(|y| y as i32 + min_y).collect()),
                _ => None,
            }
        })
        .flatten();
    Some(OldChunkData {
        blending,
        states,
        noise_biomes: noise,
        biomes,
        world_surface_wg,
    })
}

/// True when vanilla counts a saved chunk as generated by an older version, for the blending check around new chunks.
pub fn is_blending_old(tag: &Compound) -> bool {
    data_version(tag) < crate::upgrade::BLENDING_VERSION
        || tag
            .get("blending_data")
            .and_then(Tag::as_compound)
            .is_some()
}

/// Saved form of a block entity at a position.
pub fn block_entity_tag(pos: [i32; 3], be: &BlockEntity) -> Compound {
    let mut c = Compound::new();
    c.insert("id".into(), Tag::from(be.kind.as_str()));
    for (k, v) in ["x", "y", "z"].into_iter().zip(pos) {
        c.insert(k.into(), Tag::Int(v));
    }
    for (k, v) in &be.data {
        if !matches!(k.as_str(), "id" | "x" | "y" | "z") {
            c.insert(k.clone(), v.clone());
        }
    }
    c
}

/// Position and data of a block entity in its saved form, none when it is not in the chunk.
pub fn block_entity_from(c: &Compound, pos: ChunkPos) -> Option<([i32; 3], BlockEntity)> {
    let int = |k: &str| c.get(k).and_then(Tag::as_i64).map(|v| v as i32);
    let at = [int("x")?, int("y")?, int("z")?];
    if (at[0] >> 4, at[2] >> 4) != (pos.x, pos.z) {
        return None;
    }
    let mut be = BlockEntity::new(c.get("id").and_then(Tag::as_str)?);
    for (k, v) in c {
        if !matches!(k.as_str(), "id" | "x" | "y" | "z" | "keepPacked") {
            be.data.insert(k.clone(), v.clone());
        }
    }
    Some((at, be))
}

fn ticks_from(tag: Option<&Tag>, now: i64, fluid: bool, pos: ChunkPos) -> Vec<ScheduledTick> {
    let Some(Tag::List(list)) = tag else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in list {
        let Some(c) = t.as_compound() else { continue };
        let int = |k: &str| c.get(k).and_then(Tag::as_i64).unwrap_or(0);
        let Some(name) = c.get("i").and_then(Tag::as_str) else {
            continue;
        };
        let reg = if fluid { &FLUID } else { &BLOCK };
        let Some(kind) = reg.id(name) else { continue };
        let at = [int("x") as i32, int("y") as i32, int("z") as i32];
        if (at[0] >> 4, at[2] >> 4) != (pos.x, pos.z) {
            continue;
        }
        out.push(ScheduledTick {
            pos: at,
            kind,
            due: now + int("t"),
            priority: int("p").clamp(-3, 3) as i8,
            sub: out.len() as i64,
        });
    }
    out
}

fn nibbles_from(t: Option<&Tag>) -> Option<Nibbles> {
    let Tag::ByteArray(b) = t? else { return None };
    if b.len() != 2048 {
        return None;
    }
    let mut data = Box::new([0u8; 2048]);
    for (d, s) in data.iter_mut().zip(b) {
        *d = *s as u8;
    }
    Some(match data[0] {
        v if data.iter().all(|&x| x == v) && v % 17 == 0 => Nibbles::Uniform(v / 17),
        _ => Nibbles::Data(data),
    })
}

/// Reads a full chunk of the overworld, old biomes upscaled without neighbours. Position and game time come from the caller.
pub fn read_chunk(tag: &Compound, pos: ChunkPos, game_time: i64) -> Result<Chunk, ChunkError> {
    read_chunk_in(
        tag,
        pos,
        game_time,
        magnetite_data::dims::OVERWORLD,
        &BiomeUpgrade::alone(0),
    )
}

/// Reads a full chunk of a dimension over its build height like vanilla, dropping outside sections.
pub fn read_chunk_in(
    tag: &Compound,
    pos: ChunkPos,
    game_time: i64,
    dim: u8,
    upgrade: &BiomeUpgrade,
) -> Result<Chunk, ChunkError> {
    let was_old = is_old(tag);
    let tag = &*upgraded(tag, dim);
    let at = |k: &str| tag.get(k).and_then(Tag::as_i64);
    if let (Some(x), Some(z)) = (at("xPos"), at("zPos"))
        && (x as i32, z as i32) != (pos.x, pos.z)
    {
        return err(format!("chunk at {} {} holds {x} {z}", pos.x, pos.z));
    }
    let plains = magnetite_world::biome_id("minecraft:plains");
    let mut chunk = Chunk::for_dim(pos, plains, dim);
    let (lo, count) = (chunk.min_section(), chunk.sections.len() as i32);
    let mut info = HashMap::new();
    let Some(Tag::List(sections)) = tag.get("sections") else {
        return err("chunk without sections");
    };
    let mut noise: Option<Vec<u32>> = None;
    let mut block_biomes = false;
    for s in sections {
        let Some(c) = s.as_compound() else { continue };
        let y = c.get("Y").and_then(Tag::as_i64).unwrap_or(i64::MIN) as i32;
        let bi = y - lo;
        let li = bi + 1;
        if (0..count).contains(&bi) {
            let blocks = match c.get("block_states").and_then(Tag::as_compound) {
                Some(t) => {
                    let v = read_container(t, 4096, 4, &mut |e| state_from_tag(e, &mut info))?;
                    PalettedContainer::from_values(Kind::Blocks, &v)
                }
                None => PalettedContainer::single(Kind::Blocks, 0),
            };
            let decode = &mut |e: &Tag| e.as_str().map_or(plains, biome_id_of);
            let biomes = match c.get("biomes").and_then(Tag::as_compound) {
                Some(t) => {
                    block_biomes = true;
                    let v = read_container(t, 4096, 1, decode)?;
                    PalettedContainer::from_values(Kind::Biomes, &v)
                }
                None => PalettedContainer::single(Kind::Biomes, plains),
            };
            if let Some(t) = c.get("noise_biomes").and_then(Tag::as_compound) {
                let v = read_container(t, 64, 1, decode)?;
                let at = bi as usize * 64;
                noise.get_or_insert_with(|| vec![plains; count as usize * 64])[at..at + 64]
                    .copy_from_slice(&v);
            }
            chunk.sections[bi as usize] = Section::from_parts(blocks, biomes);
        }
        if (0..count + 2).contains(&li) {
            chunk.light.block[li as usize] = nibbles_from(c.get("BlockLight"));
            chunk.light.sky[li as usize] = nibbles_from(c.get("SkyLight"));
        }
    }
    // Chunks saved before block biomes rebuild them from their noise biomes like the vanilla retrogen.
    if let Some(noise) = noise.filter(|_| !block_biomes) {
        let column = upscale(pos, chunk.min_y(), chunk.height(), &noise, upgrade);
        for (s, b) in chunk.sections.iter_mut().zip(column.sections) {
            s.biomes = b;
        }
    }
    if tag.get("isLightOn").and_then(Tag::as_i64) == Some(1) {
        chunk.light.sources = magnetite_light::sky_sources(&chunk.sections, chunk.min_y());
        chunk.light.lit = true;
    } else {
        chunk.light = ChunkLight::new(chunk.min_y(), chunk.height());
    }
    if let Some(Tag::List(bes)) = tag.get("block_entities") {
        for ([x, y, z], be) in bes
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|c| block_entity_from(c, pos))
        {
            chunk.block_entities.insert(local_key(x, y, z), be);
        }
    }
    chunk.block_ticks = ticks_from(tag.get("block_ticks"), game_time, false, pos);
    chunk.fluid_ticks = ticks_from(tag.get("fluid_ticks"), game_time, true, pos);
    chunk.meta.inhabited_time = at("InhabitedTime").unwrap_or(0);
    if let Some(s) = tag.get("structures").and_then(Tag::as_compound) {
        chunk.meta.structures = s.clone();
    }
    if let Some(v) = tag.get(PLUGIN_VALUES).and_then(Tag::as_compound) {
        chunk.meta.plugin_values = v.clone();
    }
    chunk.meta.blending_data = tag.get("blending_data").and_then(Tag::as_compound).cloned();
    chunk.meta.post_processing = post_processing_of(tag, pos, chunk.min_y() >> 4);
    // An upgraded chunk saves again so it is read in the current layout from then on.
    chunk.unsaved = was_old;
    Ok(chunk)
}

/// What a chunk in generation holds beside its terrain, kept in the saved form until the chunk is complete.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProtoContent {
    /// Block entities with their id and position.
    pub block_entities: Vec<Compound>,
    /// Entities that spawn with the complete chunk.
    pub entities: Vec<Compound>,
    /// Scheduled block ticks, due after their delay.
    pub block_ticks: Vec<ScheduledTick>,
    /// Scheduled fluid ticks, due after their delay.
    pub fluid_ticks: Vec<ScheduledTick>,
    /// Ticks players spent near the chunk.
    pub inhabited_time: i64,
    /// Values plugins stored on the chunk.
    pub plugin_values: Compound,
}

// The lists of a saved chunk that ProtoContent keeps.
const CONTENT_LISTS: [&str; 4] = ["block_entities", "entities", "block_ticks", "fluid_ticks"];

impl ProtoContent {
    fn of(tag: &Compound, pos: ChunkPos) -> Self {
        let list = |key: &str| match tag.get(key) {
            Some(Tag::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        let maps = |key: &str| {
            list(key)
                .into_iter()
                .filter_map(|t| match t {
                    Tag::Compound(c) => Some(c),
                    _ => None,
                })
                .collect()
        };
        ProtoContent {
            block_entities: maps("block_entities"),
            entities: maps("entities"),
            block_ticks: ticks_from(tag.get("block_ticks"), 0, false, pos),
            fluid_ticks: ticks_from(tag.get("fluid_ticks"), 0, true, pos),
            inhabited_time: tag.get("InhabitedTime").and_then(Tag::as_i64).unwrap_or(0),
            plugin_values: tag
                .get(PLUGIN_VALUES)
                .and_then(Tag::as_compound)
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn write(&self, tag: &mut Compound) {
        let maps = |l: &[Compound]| l.iter().cloned().map(Tag::Compound).collect();
        let ticks =
            |l: &[ScheduledTick], fluid| l.iter().filter_map(|t| tick_tag(t, 0, fluid)).collect();
        let lists = [
            maps(&self.block_entities),
            maps(&self.entities),
            ticks(&self.block_ticks, false),
            ticks(&self.fluid_ticks, true),
        ];
        for (key, list) in CONTENT_LISTS.into_iter().zip(lists) {
            tag.insert(key.into(), Tag::List(list));
        }
        tag.insert("InhabitedTime".into(), Tag::Long(self.inhabited_time));
        if !self.plugin_values.is_empty() {
            tag.insert(
                PLUGIN_VALUES.into(),
                Tag::Compound(self.plugin_values.clone()),
            );
        }
    }

    /// True when the chunk holds nothing beside its terrain.
    pub fn is_empty(&self) -> bool {
        *self == ProtoContent::default()
    }

    /// Adds a block entity in its saved form, in place of the one at its position.
    pub fn put_block_entity(&mut self, be: Compound) {
        let at = |c: &Compound| ["x", "y", "z"].map(|k| c.get(k).and_then(Tag::as_i64));
        match self.block_entities.iter_mut().find(|b| at(b) == at(&be)) {
            Some(old) => *old = be,
            None => self.block_entities.push(be),
        }
    }

    /// Adds ticks that are due at once by position, registry id and priority, each one once like vanilla.
    pub fn schedule(&mut self, fluid: bool, ticks: impl IntoIterator<Item = ([i32; 3], u32, i8)>) {
        let list = if fluid {
            &mut self.fluid_ticks
        } else {
            &mut self.block_ticks
        };
        let mut seen: HashSet<([i32; 3], u32)> = list.iter().map(|t| (t.pos, t.kind)).collect();
        for (pos, kind, priority) in ticks {
            if seen.insert((pos, kind)) {
                list.push(ScheduledTick {
                    pos,
                    kind,
                    due: 0,
                    priority,
                    sub: list.len() as i64,
                });
            }
        }
    }

    /// Moves the content into the complete chunk and returns the entities to spawn with it.
    pub fn fill(self, chunk: &mut Chunk, game_time: i64) -> Vec<Compound> {
        let pos = chunk.pos;
        for c in &self.block_entities {
            let Some(([x, y, z], be)) = block_entity_from(c, pos) else {
                continue;
            };
            // A block a later feature replaced takes its block entity along, like vanilla.
            let state = chunk.block((x & 15) as usize, y, (z & 15) as usize);
            let fits = magnetite_data::block_data::block_entity(state)
                .is_some_and(|kind| namespaced(kind) == namespaced(&be.kind));
            if fits {
                chunk.block_entities.insert(local_key(x, y, z), be);
            }
        }
        default_block_entities(chunk);
        let started = |mut l: Vec<ScheduledTick>| {
            l.iter_mut().for_each(|t| t.due += game_time);
            l
        };
        chunk.block_ticks = started(self.block_ticks);
        chunk.fluid_ticks = started(self.fluid_ticks);
        chunk.meta.inhabited_time = self.inhabited_time;
        chunk.meta.plugin_values = self.plugin_values;
        self.entities
    }
}

// Blocks with a block entity that nothing gave data get an empty one, like vanilla.
fn default_block_entities(chunk: &mut Chunk) {
    let holds = |s: u32| magnetite_data::block_data::block_entity(s).is_some();
    let mut found: Vec<(u32, &'static str)> = Vec::new();
    for (i, section) in chunk.sections.iter().enumerate() {
        let bottom = chunk.min_y() + i as i32 * 16;
        // A large palette may list states the section lost, so each cell is asked.
        if section.is_empty() || !section.blocks.maybe_has(holds) {
            continue;
        }
        section.blocks.for_each_where(holds, |at, state| {
            let (x, y, z) = (at & 15, at >> 8, (at >> 4) & 15);
            let key = local_key(x as i32, bottom + y as i32, z as i32);
            if let Some(kind) = magnetite_data::block_data::block_entity(state)
                && !chunk.block_entities.contains_key(&key)
            {
                found.push((key, kind));
            }
        });
    }
    let found = found
        .into_iter()
        .map(|(key, kind)| (key, BlockEntity::new(kind)));
    chunk.block_entities.extend(found);
}

/// Generation state of a chunk that is not complete, in flat arrays over the whole height.
pub struct ProtoData {
    /// Position.
    pub pos: ChunkPos,
    /// True once the chunk itself was decorated.
    pub decorated: bool,
    /// Lowest generated y.
    pub min_y: i32,
    /// Block states by y, then z, then x.
    pub states: Vec<u32>,
    /// First free y per column of the world surface heightmap, z then x.
    pub world_surface: Vec<i32>,
    /// First free y per column of the ocean floor heightmap, z then x.
    pub ocean_floor: Vec<i32>,
    /// Block biomes over the build height.
    pub biomes: ColumnBiomes,
    /// Noise biomes by quart y, then z, then x, kept until decoration like vanilla.
    pub noise_biomes: Option<Vec<u32>>,
    /// Section range of old terrain that vanilla blends new chunks against.
    pub blending_data: Option<Compound>,
    /// Blocks vanilla updates once the chunk starts ticking.
    pub post_processing: Vec<[i32; 3]>,
    /// Retrogen data of a chunk that still upgrades, saved as it was read.
    pub retrogen: Option<Compound>,
    /// Structure starts and references.
    pub structures: Compound,
    /// Block entities, entities and ticks.
    pub content: ProtoContent,
}

/// Saved form of block positions to post process, one list of packed offsets per section.
fn post_processing_tag(list: &[[i32; 3]], min_section: i32, count: usize) -> Tag {
    let mut out = vec![Vec::new(); count];
    for &[x, y, z] in list {
        let si = (y >> 4) - min_section;
        if let Some(l) = usize::try_from(si).ok().and_then(|i| out.get_mut(i)) {
            l.push(Tag::Short(
                ((x & 15) | (y & 15) << 4 | (z & 15) << 8) as i16,
            ));
        }
    }
    Tag::List(out.into_iter().map(Tag::List).collect())
}

/// Block positions a saved chunk marked for post processing, section by section.
fn post_processing_of(tag: &Compound, pos: ChunkPos, min_section: i32) -> Vec<[i32; 3]> {
    let Some(Tag::List(lists)) = tag.get("PostProcessing") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, l) in lists.iter().enumerate() {
        let Tag::List(l) = l else { continue };
        let sy = min_section + i as i32;
        for t in l {
            let Some(v) = t.as_i64() else { continue };
            let v = v as i32;
            out.push([
                pos.x * 16 + (v & 15),
                sy * 16 + (v >> 4 & 15),
                pos.z * 16 + (v >> 8 & 15),
            ]);
        }
    }
    out
}

fn heightmap_tag(h: &[i32], min_y: i32, height: i32) -> Tag {
    let v: Vec<u32> = h
        .iter()
        .map(|&y| (y - min_y).clamp(0, height) as u32)
        .collect();
    Tag::LongArray(pack(&v, height_bits(height)))
}

/// Saved form of a chunk that still takes part in generation.
pub fn write_proto(p: &ProtoData, game_time: i64) -> Compound {
    let mut tag = Compound::new();
    tag.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
    tag.insert("xPos".into(), Tag::Int(p.pos.x));
    tag.insert("yPos".into(), Tag::Int(p.min_y >> 4));
    tag.insert("zPos".into(), Tag::Int(p.pos.z));
    tag.insert("LastUpdate".into(), Tag::Long(game_time));
    let status = if p.decorated {
        "minecraft:features"
    } else {
        "minecraft:terrain"
    };
    tag.insert("status".into(), Tag::from(status));
    let sections = (0..p.states.len() / 4096)
        .map(|i| {
            let mut c = Compound::new();
            c.insert(
                "block_states".into(),
                Tag::Compound(block_states_tag(&p.states[i * 4096..(i + 1) * 4096])),
            );
            if let Some(b) = p.biomes.sections.get(i) {
                c.insert(
                    "biomes".into(),
                    Tag::Compound(biomes_tag(&section_values(b, 4096))),
                );
            }
            if let Some(n) = p
                .noise_biomes
                .as_ref()
                .and_then(|n| n.get(i * 64..(i + 1) * 64))
            {
                c.insert("noise_biomes".into(), Tag::Compound(biomes_tag(n)));
            }
            c.insert("Y".into(), Tag::Byte(((p.min_y >> 4) + i as i32) as i8));
            Tag::Compound(c)
        })
        .collect();
    tag.insert("sections".into(), Tag::List(sections));
    let mut hm = Compound::new();
    let height = (p.states.len() / 256) as i32;
    hm.insert(
        "WORLD_SURFACE_WG".into(),
        heightmap_tag(&p.world_surface, p.min_y, height),
    );
    hm.insert(
        "OCEAN_FLOOR_WG".into(),
        heightmap_tag(&p.ocean_floor, p.min_y, height),
    );
    tag.insert("Heightmaps".into(), Tag::Compound(hm));
    p.content.write(&mut tag);
    if let Some(b) = &p.blending_data {
        tag.insert("blending_data".into(), Tag::Compound(b.clone()));
    }
    if let Some(r) = &p.retrogen {
        tag.insert("retrogen".into(), Tag::Compound(r.clone()));
    }
    tag.insert(
        "PostProcessing".into(),
        post_processing_tag(&p.post_processing, p.min_y >> 4, p.states.len() / 4096),
    );
    tag.insert("structures".into(), structures_tag(&p.structures));
    tag
}

// Saved structure data, with both maps present like vanilla.
fn structures_tag(structures: &Compound) -> Tag {
    let mut st = structures.clone();
    for k in ["starts", "References"] {
        st.entry(k.into())
            .or_insert_with(|| Tag::Compound(Compound::new()));
    }
    Tag::Compound(st)
}

// First free y per column above the highest block, and above the highest block that stops motion.
fn derive_heightmaps(states: &[u32], min_y: i32) -> (Vec<i32>, Vec<i32>) {
    let mut surface = vec![min_y; 256];
    let mut floor = vec![min_y; 256];
    for (i, &st) in states.iter().enumerate() {
        if magnetite_world::is_air(st) {
            continue;
        }
        let col = i & 255;
        let y = min_y + (i >> 8) as i32 + 1;
        surface[col] = surface[col].max(y);
        if !magnetite_data::blocks::collision_boxes(st).is_empty() {
            floor[col] = floor[col].max(y);
        }
    }
    (surface, floor)
}

/// Reads a chunk of a dimension that is not complete over a build height from min_y. It needs a full set of sections.
pub fn read_proto(
    tag: &Compound,
    (pos, dim): (ChunkPos, u8),
    min_y: i32,
    height: i32,
    upgrade: &BiomeUpgrade,
) -> Result<ProtoData, ChunkError> {
    let tag = &*upgraded(tag, dim);
    let stage = stage_of(tag).ok_or_else(|| ChunkError("status too early".into()))?;
    let Some(Tag::List(sections)) = tag.get("sections") else {
        return err("chunk without sections");
    };
    let plains = magnetite_world::biome_id("minecraft:plains");
    let mut info = HashMap::new();
    let count = (height >> 4) as usize;
    let mut states = vec![0u32; count * 4096];
    let mut biomes = ColumnBiomes::uniform(min_y, height, plains);
    let mut noise: Option<Vec<u32>> = None;
    let mut block_biomes = false;
    let mut seen = 0;
    for s in sections {
        let Some(c) = s.as_compound() else { continue };
        let bi = c.get("Y").and_then(Tag::as_i64).unwrap_or(i64::MIN) as i32 - (min_y >> 4);
        if !(0..count as i32).contains(&bi) {
            continue;
        }
        let bi = bi as usize;
        if let Some(t) = c.get("block_states").and_then(Tag::as_compound) {
            let v = read_container(t, 4096, 4, &mut |e| state_from_tag(e, &mut info))?;
            states[bi * 4096..(bi + 1) * 4096].copy_from_slice(&v);
            seen += 1;
        }
        let decode = &mut |e: &Tag| e.as_str().map_or(plains, biome_id_of);
        if let Some(t) = c.get("biomes").and_then(Tag::as_compound) {
            let v = read_container(t, 4096, 1, decode)?;
            biomes.sections[bi] = PalettedContainer::from_values(Kind::Biomes, &v);
            block_biomes = true;
        }
        if let Some(t) = c.get("noise_biomes").and_then(Tag::as_compound) {
            let v = read_container(t, 64, 1, decode)?;
            noise.get_or_insert_with(|| vec![plains; count * 64])[bi * 64..(bi + 1) * 64]
                .copy_from_slice(&v);
        }
    }
    // Sections below zero of a chunk saved before the build height grew may be missing, they are air.
    if seen != count && !matches!(stage, Stage::BelowZero | Stage::Full) {
        return err("proto chunk misses sections");
    }
    if let Some(n) = noise
        .as_ref()
        .filter(|_| !block_biomes && stage != Stage::BelowZero)
    {
        biomes = upscale(pos, min_y, height, n, upgrade);
    }
    let hm = tag.get("Heightmaps").and_then(Tag::as_compound);
    let read_hm = |key: &str| -> Result<Option<Vec<i32>>, ChunkError> {
        match hm.and_then(|h| h.get(key)) {
            Some(Tag::LongArray(l)) => Ok(Some(
                unpack(l, height_bits(height), 256)
                    .ok_or_else(|| ChunkError("short heightmap".into()))?
                    .into_iter()
                    .map(|v| v as i32 + min_y)
                    .collect(),
            )),
            _ => Ok(None),
        }
    };
    let (surface, floor) = (read_hm("WORLD_SURFACE_WG")?, read_hm("OCEAN_FLOOR_WG")?);
    // Chunks saved by vanilla at later statuses hold the final heightmaps only.
    let derived = if surface.is_none() || floor.is_none() {
        Some(derive_heightmaps(&states, min_y))
    } else {
        None
    };
    let (ds, df) = derived.unzip();
    Ok(ProtoData {
        pos,
        decorated: matches!(stage, Stage::Decorated | Stage::Full),
        min_y,
        states,
        world_surface: surface.or(ds).unwrap_or_default(),
        ocean_floor: floor.or(df).unwrap_or_default(),
        biomes,
        noise_biomes: noise.filter(|_| matches!(stage, Stage::Terrain | Stage::BelowZero)),
        blending_data: tag.get("blending_data").and_then(Tag::as_compound).cloned(),
        retrogen: retrogen_after_biomes(tag),
        post_processing: post_processing_of(tag, pos, min_y >> 4),
        structures: tag
            .get("structures")
            .and_then(Tag::as_compound)
            .cloned()
            .unwrap_or_default(),
        content: ProtoContent::of(tag, pos),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::blocks::default_state;
    use magnetite_world::{HEIGHT, MIN_Y};

    const SECTIONS_OW: usize = (HEIGHT / 16) as usize;

    fn sample() -> Chunk {
        let mut c = Chunk::new(
            ChunkPos::new(-3, 7),
            magnetite_world::biome_id("minecraft:desert"),
        );
        let stone = default_state("minecraft:stone").unwrap();
        let oak = blocks::by_name("minecraft:oak_stairs").unwrap();
        let stairs = oak
            .state_with(&[("facing", "west"), ("half", "top")])
            .unwrap();
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, -64, z, stone);
                c.set_block(x, 70, z, stone);
            }
        }
        c.set_block(3, 71, 4, stairs);
        let plains = magnetite_world::biome_id("minecraft:plains");
        c.sections[5].biomes.set(biome_index(3, 7, 9), plains);
        // Many distinct states make a section go global.
        for (i, st) in (0..300u32).enumerate() {
            c.set_block(i % 16, 100 + (i / 256) as i32, (i / 16) % 16, st);
        }
        let mut be = BlockEntity::new("minecraft:chest");
        be.data.insert("Lock".into(), Tag::from("key"));
        c.set_block_entity(-45, 71, 116, be);
        c.block_ticks.push(ScheduledTick {
            pos: [-45, 71, 116],
            kind: BLOCK.id("minecraft:stone").unwrap(),
            due: 1050,
            priority: -1,
            sub: 0,
        });
        c.fluid_ticks.push(ScheduledTick {
            pos: [-46, 5, 112],
            kind: FLUID.id("minecraft:water").unwrap(),
            due: 1005,
            priority: 0,
            sub: 0,
        });
        c.light.lit = true;
        let mut n = Nibbles::Uniform(0);
        n.set(77, 9);
        c.light.sky[3] = Some(n);
        c.light.block[10] = Some(Nibbles::Uniform(15));
        c.meta.inhabited_time = 99;
        c.meta
            .plugin_values
            .insert("plugin:mark".into(), Tag::from("hi"));
        c
    }

    #[test]
    fn chunk_roundtrip() {
        let c = sample();
        let tag = write_chunk(&snapshot(&c, 1000));
        assert_eq!(stage_of(&tag), Some(Stage::Full));
        let back = read_chunk(&tag, c.pos, 1000).unwrap();
        for y in [-64, 70, 71, 100, 101, 5] {
            for x in 0..16 {
                for z in 0..16 {
                    assert_eq!(back.block(x, y, z), c.block(x, y, z), "{x} {y} {z}");
                }
            }
        }
        for s in [3, 5] {
            assert_eq!(back.sections[s].biomes, c.sections[s].biomes);
        }
        assert_ne!(
            back.sections[5].biomes.get(biome_index(3, 7, 9)),
            back.sections[5].biomes.get(0)
        );
        assert_eq!(back.block_entities.len(), 1);
        assert_eq!(
            back.block_entity(-45 & 15, 71, 116 & 15)
                .unwrap()
                .data
                .get("Lock"),
            Some(&Tag::from("key"))
        );
        assert_eq!(back.block_ticks[0].due, 1050);
        assert_eq!(back.block_ticks[0].priority, -1);
        assert_eq!(back.fluid_ticks[0].due, 1005);
        assert!(back.light.lit && back.light.sources.len() == 256);
        assert_eq!(back.light.sky[3].as_ref().unwrap().get(77), 9);
        assert_eq!(back.light.block[10], Some(Nibbles::Uniform(15)));
        assert!(back.light.sky[4].is_none());
        assert_eq!(back.meta.inhabited_time, 99);
        assert_eq!(
            back.meta.plugin_values.get("plugin:mark"),
            Some(&Tag::from("hi"))
        );
        assert!(!back.unsaved);
        // The compound survives the file encoding too.
        let mut bytes = Vec::new();
        magnetite_nbt::write_named(&mut bytes, "", &tag);
        let (_, again) = magnetite_nbt::read_named(&mut bytes.as_slice()).unwrap();
        assert_eq!(again, tag);
    }

    #[test]
    fn proto_roundtrip() {
        let pos = ChunkPos::new(2, 2);
        let mut states = vec![0u32; SECTIONS_OW * 4096];
        let stone = default_state("minecraft:stone").unwrap();
        for (i, s) in states.iter_mut().enumerate() {
            if i % 7 == 0 {
                *s = stone;
            }
        }
        let plains = magnetite_world::biome_id("minecraft:plains");
        let quarts: Vec<u32> = (0..SECTIONS_OW as u32 * 64)
            .map(|i| plains + (i % 3))
            .collect();
        let mut p = ProtoData {
            pos,
            decorated: true,
            min_y: MIN_Y,
            states,
            world_surface: (0..256).map(|i| 60 + i % 9).collect(),
            ocean_floor: (0..256).map(|i| 50 + i % 5).collect(),
            biomes: ColumnBiomes::from_quarts(MIN_Y, &quarts),
            noise_biomes: None,
            blending_data: None,
            post_processing: Vec::new(),
            retrogen: None,
            structures: Compound::new(),
            content: ProtoContent::default(),
        };
        p.biomes.set(1, 2, 3, plains + 4);
        let tag = write_proto(&p, 5);
        assert_eq!(stage_of(&tag), Some(Stage::Decorated));
        let back = read_proto(&tag, (pos, 0), MIN_Y, HEIGHT, &BiomeUpgrade::alone(0)).unwrap();
        assert!(back.decorated);
        assert_eq!(back.states, p.states);
        assert_eq!(back.biomes, p.biomes);
        assert_eq!(back.noise_biomes, None);
        assert_eq!(back.world_surface, p.world_surface);
        assert_eq!(back.ocean_floor, p.ocean_floor);
        // Terrain keeps its noise biomes until decoration.
        p.decorated = false;
        p.noise_biomes = Some(quarts.clone());
        let tag = write_proto(&p, 5);
        assert_eq!(tag.get("status"), Some(&Tag::from("minecraft:terrain")));
        let back = read_proto(&tag, (pos, 0), MIN_Y, HEIGHT, &BiomeUpgrade::alone(0)).unwrap();
        assert_eq!(back.biomes, p.biomes);
        assert_eq!(back.noise_biomes, Some(quarts.clone()));
        assert_eq!(noise_biomes_of(&tag, MIN_Y, HEIGHT), Some(quarts));
    }

    // A chunk as an older version saved it, with noise biomes in the section biomes.
    fn old_chunk(status: &str, quarts: &[u32], dim_sections: usize, min_section: i32) -> Compound {
        let mut tag = Compound::new();
        tag.insert("DataVersion".into(), Tag::Int(4700));
        tag.insert("Status".into(), Tag::from(status));
        let sections = (0..dim_sections)
            .map(|i| {
                let mut c = Compound::new();
                c.insert(
                    "block_states".into(),
                    Tag::Compound(block_states_tag(&[0; 4096])),
                );
                c.insert(
                    "biomes".into(),
                    Tag::Compound(biomes_tag(&quarts[i * 64..(i + 1) * 64])),
                );
                c.insert("Y".into(), Tag::Byte((min_section + i as i32) as i8));
                Tag::Compound(c)
            })
            .collect();
        tag.insert("sections".into(), Tag::List(sections));
        let mut tick = Compound::new();
        tick.insert("i".into(), Tag::from("minecraft:flowing_lava"));
        for (k, v) in [("x", 16), ("y", 3), ("z", 16), ("t", 2), ("p", 0)] {
            tick.insert(k.into(), Tag::Int(v));
        }
        tag.insert("fluid_ticks".into(), Tag::List(vec![Tag::Compound(tick)]));
        tag
    }

    #[test]
    fn old_chunks_upscale_their_noise_biomes() {
        let pos = ChunkPos::new(1, 1);
        let plains = magnetite_world::biome_id("minecraft:plains");
        let desert = magnetite_world::biome_id("minecraft:desert");
        let quarts: Vec<u32> = (0..SECTIONS_OW * 64)
            .map(|i| if i % 5 == 0 { desert } else { plains })
            .collect();
        let tag = old_chunk("minecraft:full", &quarts, SECTIONS_OW, MIN_Y >> 4);
        assert_eq!(stage_of(&tag), Some(Stage::Full));
        assert_eq!(noise_biomes_of(&tag, MIN_Y, HEIGHT), Some(quarts.clone()));
        let neighbour = |_: ChunkPos| Some(vec![desert; SECTIONS_OW * 64]);
        let up = BiomeUpgrade {
            zoom_seed: 77,
            neighbour: &neighbour,
        };
        let back = read_chunk_in(&tag, pos, 0, magnetite_data::dims::OVERWORLD, &up).unwrap();
        assert!(back.unsaved);
        assert_eq!(back.fluid_ticks.len(), 1);
        assert_eq!(
            back.meta
                .blending_data
                .as_ref()
                .and_then(|b| b.get("min_section")),
            Some(&Tag::Int(-4))
        );
        let quart_of = |qx: i32, qy: i32, qz: i32| {
            if (qx >> 2, qz >> 2) == (1, 1) {
                quarts[(((qy - (MIN_Y >> 2)).clamp(0, HEIGHT / 4 - 1) * 4 + (qz & 3)) * 4
                    + (qx & 3)) as usize]
            } else {
                desert
            }
        };
        let want = BiomeUpscaler::new(1, 1, MIN_Y, HEIGHT, 77, quart_of).column();
        for (s, w) in back.sections.iter().zip(&want.sections) {
            assert_eq!(&s.biomes, w);
        }
        // The upgraded chunk saves with block biomes and reads back the same.
        let again = read_chunk_in(&write_chunk(&snapshot(&back, 0)), pos, 0, 0, &up).unwrap();
        assert!(!again.unsaved);
        for (a, b) in again.sections.iter().zip(&back.sections) {
            assert_eq!(
                section_values(&a.biomes, 4096),
                section_values(&b.biomes, 4096)
            );
        }
        assert!(again.meta.blending_data.is_some());
        // Old generation state rebuilds its biomes the same way.
        let tag = old_chunk("minecraft:terrain", &quarts, SECTIONS_OW, MIN_Y >> 4);
        assert_eq!(stage_of(&tag), Some(Stage::Terrain));
        let mut tag = tag;
        tag.insert("Heightmaps".into(), Tag::Compound(Compound::new()));
        let p = read_proto(&tag, (pos, 0), MIN_Y, HEIGHT, &up).unwrap();
        assert_eq!(p.biomes, want);
        assert_eq!(p.noise_biomes, Some(quarts));
        let early = old_chunk(
            "minecraft:biomes",
            &[plains; SECTIONS_OW * 64],
            SECTIONS_OW,
            MIN_Y >> 4,
        );
        assert_eq!(stage_of(&early), None);
    }

    #[test]
    fn data_pack_biomes_save_by_key() {
        let id = magnetite_data::biomes::add("anvil_test:glade", Default::default(), Vec::new());
        let c = Chunk::new(ChunkPos::new(1, 1), id);
        let tag = write_chunk(&snapshot(&c, 0));
        let sections = match tag.get("sections") {
            Some(Tag::List(l)) => l.clone(),
            _ => panic!("sections"),
        };
        let palette = sections[0]
            .as_compound()
            .and_then(|c| c.get("biomes")?.as_compound()?.get("palette").cloned());
        assert_eq!(
            palette,
            Some(Tag::List(vec![Tag::from("anvil_test:glade")]))
        );
        let back = read_chunk(&tag, c.pos, 0).unwrap();
        assert_eq!(back.sections[3].biomes.get(10), id);
        let mut p = ProtoData {
            pos: c.pos,
            decorated: false,
            min_y: MIN_Y,
            states: vec![0; SECTIONS_OW * 4096],
            world_surface: vec![0; 256],
            ocean_floor: vec![0; 256],
            biomes: ColumnBiomes::uniform(MIN_Y, HEIGHT, id),
            noise_biomes: Some(vec![id; SECTIONS_OW * 64]),
            blending_data: None,
            post_processing: Vec::new(),
            retrogen: None,
            structures: Compound::new(),
            content: ProtoContent::default(),
        };
        p.biomes
            .set(5, 0, 0, magnetite_world::biome_id("minecraft:plains"));
        let up = BiomeUpgrade::alone(0);
        let back = read_proto(&write_proto(&p, 0), (c.pos, 0), MIN_Y, HEIGHT, &up).unwrap();
        assert_eq!(back.biomes, p.biomes);
        assert_eq!(back.noise_biomes, p.noise_biomes);
    }

    // A dimension with its own build height, registered once per key.
    fn dim_of(key: &str, min_y: i32, height: i32) -> u8 {
        use magnetite_data::dims;
        let mut json = dims::type_of(dims::OVERWORLD).json.clone();
        json["min_y"] = min_y.into();
        json["height"] = height.into();
        json["logical_height"] = height.into();
        let ty = dims::add_type(key, json, Vec::new());
        dims::register(key, ty.key).unwrap()
    }

    #[test]
    fn chunks_save_and_load_over_their_own_build_height() {
        let stone = default_state("minecraft:stone").unwrap();
        for (key, min_y, height) in [("anvil_test:deep", -128, 512), ("anvil_test:low", 0, 256)] {
            let dim = dim_of(key, min_y, height);
            let (max_y, n) = (min_y + height - 1, (height / 16) as usize);
            let pos = ChunkPos::new(5, -6);
            let mut c = Chunk::for_dim(pos, 0, dim);
            c.set_block(0, min_y, 0, stone);
            c.set_block(15, max_y, 15, stone);
            c.set_block_entity(3, max_y, 4, BlockEntity::new("minecraft:chest"));
            c.light.lit = true;
            c.light.block[0] = Some(Nibbles::Uniform(3));
            c.light.sky[n + 1] = Some(Nibbles::Uniform(15));
            let tag = write_chunk(&snapshot(&c, 10));
            assert_eq!(tag.get("yPos"), Some(&Tag::Int(min_y >> 4)));
            let Some(Tag::List(sections)) = tag.get("sections") else {
                panic!("sections");
            };
            let ys: Vec<i64> = sections
                .iter()
                .filter_map(|s| s.as_compound()?.get("Y")?.as_i64())
                .collect();
            assert_eq!(ys.first(), Some(&i64::from((min_y >> 4) - 1)));
            assert_eq!(ys.last(), Some(&i64::from((max_y >> 4) + 1)));
            let Some(Tag::List(post)) = tag.get("PostProcessing") else {
                panic!("post processing");
            };
            assert_eq!(post.len(), n);
            let hm = tag.get("Heightmaps").and_then(Tag::as_compound).unwrap();
            let Some(Tag::LongArray(ws)) = hm.get("WORLD_SURFACE") else {
                panic!("heightmap");
            };
            let bits = ceil_log2(height as usize + 1);
            assert_eq!(ws.len(), 256usize.div_ceil(64 / bits));
            assert_eq!(unpack(ws, bits, 256).unwrap()[255], height as u32);
            let back = read_chunk_in(&tag, pos, 10, dim, &BiomeUpgrade::alone(0)).unwrap();
            assert_eq!(
                (back.min_y(), back.sections.len(), back.dim),
                (min_y, n, dim)
            );
            assert_eq!(
                (back.block(0, min_y, 0), back.block(15, max_y, 15)),
                (stone, stone)
            );
            assert!(back.block_entity(3, max_y, 4).is_some());
            assert_eq!(back.light.block[0], Some(Nibbles::Uniform(3)));
            assert_eq!(back.light.sky[n + 1], Some(Nibbles::Uniform(15)));
            assert!(back.light.lit && back.light.sources.len() == 256);
            // The overworld reads only the sections inside its own height.
            let ow = read_chunk(&tag, pos, 10).unwrap();
            assert_eq!(ow.sections.len(), SECTIONS_OW);
            assert_eq!(
                ow.block(0, min_y, 0),
                if min_y >= MIN_Y { stone } else { 0 }
            );
            // Generation state keeps the height too.
            let mut states = vec![0u32; n * 4096];
            states[0] = stone;
            states[n * 4096 - 1] = stone;
            let p = ProtoData {
                pos,
                decorated: false,
                min_y,
                states,
                world_surface: vec![max_y + 1; 256],
                ocean_floor: vec![min_y + 1; 256],
                biomes: ColumnBiomes::uniform(min_y, height, 0),
                noise_biomes: None,
                blending_data: None,
                post_processing: Vec::new(),
                retrogen: None,
                structures: Compound::new(),
                content: ProtoContent::default(),
            };
            let up = BiomeUpgrade::alone(0);
            let back = read_proto(&write_proto(&p, 0), (pos, dim), min_y, height, &up).unwrap();
            assert_eq!(back.states, p.states);
            assert_eq!(back.world_surface, p.world_surface);
            assert_eq!(back.ocean_floor, p.ocean_floor);
            assert_eq!(back.biomes, p.biomes);
            assert!(read_proto(&write_proto(&p, 0), (pos, dim), min_y, height + 16, &up).is_err());
        }
    }

    #[test]
    fn blending_post_processing_and_retrogen_survive_saves() {
        let mut c = sample();
        let mut b = Compound::new();
        b.insert("min_section".into(), Tag::Int(-4));
        b.insert("max_section".into(), Tag::Int(20));
        c.meta.blending_data = Some(b.clone());
        c.meta.post_processing = vec![[-45, -60, 116], [-35, 71, 127]];
        let tag = write_chunk(&snapshot(&c, 0));
        let back = read_chunk_in(&tag, c.pos, 0, 0, &BiomeUpgrade::alone(0)).unwrap();
        assert_eq!(back.meta.post_processing, c.meta.post_processing);
        assert_eq!(
            blending_of(&tag, 0).map(|i| (i.min_section, i.max_section)),
            Some((-4, 20))
        );
        assert!(is_blending_old(&tag));
        let mut retro = Compound::new();
        retro.insert("target_status".into(), Tag::from("minecraft:spawn"));
        retro.insert("has_below_zero_retrogen".into(), Tag::Byte(1));
        retro.insert(
            "statuses_to_rerun".into(),
            Tag::List(vec![
                Tag::from("minecraft:terrain"),
                Tag::from("minecraft:features"),
            ]),
        );
        retro.insert("missing_bedrock".into(), Tag::LongArray(vec![3]));
        let p = ProtoData {
            pos: c.pos,
            decorated: false,
            min_y: MIN_Y,
            states: vec![0; SECTIONS_OW * 4096],
            world_surface: vec![MIN_Y; 256],
            ocean_floor: vec![MIN_Y; 256],
            biomes: ColumnBiomes::uniform(MIN_Y, HEIGHT, 0),
            noise_biomes: Some(vec![0; SECTIONS_OW * 64]),
            blending_data: Some(b),
            post_processing: vec![[-48, 3, 112]],
            retrogen: Some(retro),
            structures: Compound::new(),
            content: ProtoContent::default(),
        };
        let tag = write_proto(&p, 0);
        // Terrain below zero is done once the chunk is saved at the terrain status, decoration still waits.
        assert_eq!(stage_of(&tag), Some(Stage::Terrain));
        let below = below_zero_of(&tag).unwrap();
        assert!(!below.needs_terrain && below.caps_writes);
        assert_eq!(below.missing_bedrock, vec![3]);
        let back = read_proto(&tag, (c.pos, 0), MIN_Y, HEIGHT, &BiomeUpgrade::alone(0)).unwrap();
        assert_eq!(back.post_processing, p.post_processing);
        assert_eq!(back.blending_data, p.blending_data);
        assert_eq!(back.retrogen, p.retrogen);
        assert_eq!(back.noise_biomes, p.noise_biomes);
    }

    #[test]
    fn neighbours_lend_noise_biomes_once_they_have_them() {
        let plains = magnetite_world::biome_id("minecraft:plains");
        let desert = magnetite_world::biome_id("minecraft:desert");
        let mut biomes = ColumnBiomes::uniform(MIN_Y, HEIGHT, plains);
        biomes.sections[0].set(biome_index(4, 0, 8), desert);
        let corners = corner_biomes(&biomes, MIN_Y, HEIGHT);
        assert_eq!(corners.len(), SECTIONS_OW * 64);
        assert_eq!(corners[2 * 4 + 1], desert);
        assert_eq!(corners[1], plains);
        let p = ProtoData {
            pos: ChunkPos::new(0, 0),
            decorated: false,
            min_y: MIN_Y,
            states: vec![0; SECTIONS_OW * 4096],
            world_surface: vec![MIN_Y; 256],
            ocean_floor: vec![MIN_Y; 256],
            biomes,
            noise_biomes: Some(vec![desert; SECTIONS_OW * 64]),
            blending_data: None,
            post_processing: Vec::new(),
            retrogen: None,
            structures: Compound::new(),
            content: ProtoContent::default(),
        };
        let mut tag = write_proto(&p, 0);
        tag.insert("status".into(), Tag::from("minecraft:biomes"));
        assert_eq!(noise_biomes_of(&tag, MIN_Y, HEIGHT), p.noise_biomes);
    }
}
