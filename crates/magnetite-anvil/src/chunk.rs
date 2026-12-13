// Chunk data in the vanilla saved format.

use magnetite_data::blocks::{self, BlockInfo};
use magnetite_data::registries::{BLOCK, FLUID};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{
    BlockEntity, Chunk, ChunkLight, ChunkPos, Kind, Nibbles, PalettedContainer, ScheduledTick,
    Section, local_key,
};
use std::collections::HashMap;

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

// Palette and packed indices of 4096 block states or 64 biomes.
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

/// Biome container tag of 64 biome ids in section order.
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
    // Bits: surface, ocean floor, motion blocking, motion blocking without leaves.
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
    tag.insert("Status".into(), Tag::from("minecraft:full"));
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
                Tag::Compound(container_tag(&section_values(&sec.biomes, 64), 1, |b| {
                    Tag::from(biome_name(b))
                })),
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
        .map(|(pos, be)| {
            let mut c = Compound::new();
            c.insert("id".into(), Tag::from(be.kind.as_str()));
            c.insert("x".into(), Tag::Int(pos[0]));
            c.insert("y".into(), Tag::Int(pos[1]));
            c.insert("z".into(), Tag::Int(pos[2]));
            for (k, v) in &be.data {
                if !matches!(k.as_str(), "id" | "x" | "y" | "z") {
                    c.insert(k.clone(), v.clone());
                }
            }
            Tag::Compound(c)
        })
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
        Tag::List(vec![Tag::List(Vec::new()); (hi - lo) as usize]),
    );
    tag.insert("Heightmaps".into(), Tag::Compound(heightmaps(&s.sections)));
    let mut structures = s.structures.clone();
    structures
        .entry("starts".into())
        .or_insert_with(|| Tag::Compound(Compound::new()));
    structures
        .entry("References".into())
        .or_insert_with(|| Tag::Compound(Compound::new()));
    tag.insert("structures".into(), Tag::Compound(structures));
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
}

/// Status of a saved chunk, none when it is too early to use.
pub fn stage_of(tag: &Compound) -> Option<Stage> {
    Some(
        match tag
            .get("Status")?
            .as_str()?
            .trim_start_matches("minecraft:")
        {
            "full" => Stage::Full,
            "features" | "initialize_light" | "light" | "spawn" => Stage::Decorated,
            "terrain" | "carvers" => Stage::Terrain,
            _ => return None,
        },
    )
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

/// Reads a full chunk of the overworld. Position and game time come from the caller.
pub fn read_chunk(tag: &Compound, pos: ChunkPos, game_time: i64) -> Result<Chunk, ChunkError> {
    read_chunk_in(tag, pos, game_time, magnetite_data::dims::OVERWORLD)
}

/// Reads a full chunk of a dimension over its build height like vanilla, dropping outside sections.
pub fn read_chunk_in(
    tag: &Compound,
    pos: ChunkPos,
    game_time: i64,
    dim: u8,
) -> Result<Chunk, ChunkError> {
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
            let biomes = match c.get("biomes").and_then(Tag::as_compound) {
                Some(t) => {
                    let v =
                        read_container(t, 64, 1, &mut |e| e.as_str().map_or(plains, biome_id_of))?;
                    PalettedContainer::from_values(Kind::Biomes, &v)
                }
                None => PalettedContainer::single(Kind::Biomes, plains),
            };
            chunk.sections[bi as usize] = Section::from_parts(blocks, biomes);
        }
        if (0..count + 2).contains(&li) {
            chunk.light.block[li as usize] = nibbles_from(c.get("BlockLight"));
            chunk.light.sky[li as usize] = nibbles_from(c.get("SkyLight"));
        }
    }
    if tag.get("isLightOn").and_then(Tag::as_i64) == Some(1) {
        chunk.light.sources = magnetite_light::sky_sources(&chunk.sections, chunk.min_y());
        chunk.light.lit = true;
    } else {
        chunk.light = ChunkLight::new(chunk.min_y(), chunk.height());
    }
    if let Some(Tag::List(bes)) = tag.get("block_entities") {
        for c in bes.iter().filter_map(Tag::as_compound) {
            if let Some(([x, y, z], be)) = block_entity_from(c, pos) {
                chunk.block_entities.insert(local_key(x, y, z), be);
            }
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
    chunk.unsaved = false;
    Ok(chunk)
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

/// What structures and features put into a chunk beside blocks, kept until the chunk is complete.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProtoContent {
    /// Block entities with their id and position.
    pub block_entities: Vec<Compound>,
    /// Entities that spawn with the complete chunk.
    pub entities: Vec<Compound>,
}

impl ProtoContent {
    fn of(tag: &Compound) -> Self {
        let maps = |key: &str| match tag.get(key) {
            Some(Tag::List(l)) => l.iter().filter_map(Tag::as_compound).cloned().collect(),
            _ => Vec::new(),
        };
        ProtoContent {
            block_entities: maps("block_entities"),
            entities: maps("entities"),
        }
    }

    /// True when the chunk holds nothing beside its blocks.
    pub fn is_empty(&self) -> bool {
        self.block_entities.is_empty() && self.entities.is_empty()
    }

    /// Adds a block entity in its saved form, in place of the one at its position.
    pub fn put_block_entity(&mut self, be: Compound) {
        let at = |c: &Compound| ["x", "y", "z"].map(|k| c.get(k).and_then(Tag::as_i64));
        match self.block_entities.iter_mut().find(|b| at(b) == at(&be)) {
            Some(old) => *old = be,
            None => self.block_entities.push(be),
        }
    }

    /// Moves the content into the complete chunk and returns the entities to spawn with it.
    pub fn fill(self, chunk: &mut Chunk) -> Vec<Compound> {
        let pos = chunk.pos;
        for c in &self.block_entities {
            let Some(([x, y, z], be)) = block_entity_from(c, pos) else {
                continue;
            };
            // A block a later feature replaced takes its block entity along, like vanilla.
            let state = chunk.block((x & 15) as usize, y, (z & 15) as usize);
            if magnetite_data::block_data::block_entity(state) == Some(be.kind.as_str()) {
                chunk.block_entities.insert(local_key(x, y, z), be);
            }
        }
        self.entities
    }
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
    /// Biome ids by quart y, then z, then x.
    pub biomes: Vec<u32>,
    /// Block entities and entities placed so far.
    pub content: ProtoContent,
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
    tag.insert("InhabitedTime".into(), Tag::Long(0));
    let status = if p.decorated {
        "minecraft:features"
    } else {
        "minecraft:terrain"
    };
    tag.insert("Status".into(), Tag::from(status));
    let sections = (0..p.states.len() / 4096)
        .map(|i| {
            let mut c = Compound::new();
            c.insert(
                "block_states".into(),
                Tag::Compound(block_states_tag(&p.states[i * 4096..(i + 1) * 4096])),
            );
            c.insert(
                "biomes".into(),
                Tag::Compound(biomes_tag(&p.biomes[i * 64..(i + 1) * 64])),
            );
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
    let maps = |l: &[Compound]| Tag::List(l.iter().cloned().map(Tag::Compound).collect());
    tag.insert("block_entities".into(), maps(&p.content.block_entities));
    tag.insert("entities".into(), maps(&p.content.entities));
    for k in ["block_ticks", "fluid_ticks"] {
        tag.insert(k.into(), Tag::List(Vec::new()));
    }
    let mut st = Compound::new();
    st.insert("starts".into(), Tag::Compound(Compound::new()));
    st.insert("References".into(), Tag::Compound(Compound::new()));
    tag.insert("structures".into(), Tag::Compound(st));
    tag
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

/// Reads a chunk that is not complete over a build height from min_y. It needs a full set of sections.
pub fn read_proto(
    tag: &Compound,
    pos: ChunkPos,
    min_y: i32,
    height: i32,
) -> Result<ProtoData, ChunkError> {
    let stage = stage_of(tag).ok_or_else(|| ChunkError("status too early".into()))?;
    let Some(Tag::List(sections)) = tag.get("sections") else {
        return err("chunk without sections");
    };
    let plains = magnetite_world::biome_id("minecraft:plains");
    let mut info = HashMap::new();
    let count = (height >> 4) as usize;
    let mut states = vec![0u32; count * 4096];
    let mut biomes = vec![plains; count * 64];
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
        if let Some(t) = c.get("biomes").and_then(Tag::as_compound) {
            let v = read_container(t, 64, 1, &mut |e| e.as_str().map_or(plains, biome_id_of))?;
            biomes[bi * 64..(bi + 1) * 64].copy_from_slice(&v);
        }
    }
    if seen != count {
        return err("proto chunk misses sections");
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
        decorated: stage == Stage::Decorated,
        min_y,
        states,
        world_surface: surface.or(ds).unwrap_or_default(),
        ocean_floor: floor.or(df).unwrap_or_default(),
        biomes,
        content: ProtoContent::of(tag),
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
        assert_eq!(back.sections[5].biomes.get(0), c.sections[5].biomes.get(0));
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
        let named = |id: &str, at: [i32; 3]| {
            let mut c = Compound::new();
            c.insert("id".into(), Tag::from(id));
            for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
                c.insert(k.into(), Tag::Int(v));
            }
            c
        };
        let mut held = ProtoContent::default();
        held.put_block_entity(named("minecraft:barrel", [36, 60, 36]));
        held.put_block_entity(named("minecraft:chest", [36, 60, 36]));
        held.entities.push(named("minecraft:pig", [33, 60, 33]));
        assert_eq!(held.block_entities.len(), 1, "one block entity a position");
        let p = ProtoData {
            pos,
            decorated: true,
            min_y: MIN_Y,
            states,
            world_surface: (0..256).map(|i| 60 + i % 9).collect(),
            ocean_floor: (0..256).map(|i| 50 + i % 5).collect(),
            biomes: (0..SECTIONS_OW as u32 * 64)
                .map(|i| magnetite_world::biome_id("minecraft:plains") + (i % 3))
                .collect(),
            content: held.clone(),
        };
        let tag = write_proto(&p, 5);
        assert_eq!(stage_of(&tag), Some(Stage::Decorated));
        let back = read_proto(&tag, pos, MIN_Y, HEIGHT).unwrap();
        assert!(back.decorated);
        assert_eq!(back.states, p.states);
        assert_eq!(back.biomes, p.biomes);
        assert_eq!(back.world_surface, p.world_surface);
        assert_eq!(back.ocean_floor, p.ocean_floor);
        assert_eq!(back.content, held);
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
            biomes: vec![id; SECTIONS_OW * 64],
            content: Default::default(),
        };
        p.biomes[5] = magnetite_world::biome_id("minecraft:plains");
        let back = read_proto(&write_proto(&p, 0), c.pos, MIN_Y, HEIGHT).unwrap();
        assert_eq!(back.biomes, p.biomes);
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
            let back = read_chunk_in(&tag, pos, 10, dim).unwrap();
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
                biomes: vec![0; n * 64],
                content: Default::default(),
            };
            let back = read_proto(&write_proto(&p, 0), pos, min_y, height).unwrap();
            assert_eq!(back.states, p.states);
            assert_eq!(back.world_surface, p.world_surface);
            assert_eq!(back.ocean_floor, p.ocean_floor);
            assert!(read_proto(&write_proto(&p, 0), pos, min_y, height + 16).is_err());
        }
    }
}
