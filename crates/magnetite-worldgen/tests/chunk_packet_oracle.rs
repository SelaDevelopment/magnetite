mod common;
use common::*;
use magnetite_protocol::packets::play::{ChunkBiomeData, LevelChunkWithLight};
use magnetite_protocol::types::ByteArray;
use magnetite_protocol::{Encode, Packet};
use magnetite_world::{Chunk, ChunkPos, Kind, PalettedContainer, Section};
use magnetite_worldgen::{Dimension, TerrainChunk, WorldGenerator};

// One chunk of the oracle file, what vanilla sends fresh, after a save and load, and with blocks placed on top.
struct Record {
    pos: ChunkPos,
    fresh: Vec<u8>,
    fresh_biomes: Vec<u8>,
    reloaded: Vec<u8>,
    reloaded_biomes: Vec<u8>,
    placed: Vec<[i32; 4]>,
    decorated: Vec<u8>,
    decorated_reloaded: Vec<u8>,
}

fn le_i32(b: &[u8], at: &mut usize) -> i32 {
    let v = i32::from_le_bytes(b[*at..*at + 4].try_into().unwrap());
    *at += 4;
    v
}

fn blob(b: &[u8], at: &mut usize) -> Vec<u8> {
    let n = le_i32(b, at) as usize;
    let v = b[*at..*at + n].to_vec();
    *at += n;
    v
}

// Reads the oracle file of a dimension and seed with its build height.
fn read_records(name: &str, seed: i64) -> Option<(i32, i32, Vec<Record>)> {
    let b = read_oracle_bytes(&format!("chunk_packet_{name}_{seed}.bin"))?;
    let mut at = 0;
    assert_eq!(le_i32(&b, &mut at), 2, "oracle format version");
    let (min_y, height, n) = (
        le_i32(&b, &mut at),
        le_i32(&b, &mut at),
        le_i32(&b, &mut at),
    );
    let records = (0..n)
        .map(|_| {
            let pos = ChunkPos::new(le_i32(&b, &mut at), le_i32(&b, &mut at));
            let fresh = blob(&b, &mut at);
            let fresh_biomes = blob(&b, &mut at);
            let reloaded = blob(&b, &mut at);
            let reloaded_biomes = blob(&b, &mut at);
            let placed = (0..le_i32(&b, &mut at))
                .map(|_| std::array::from_fn(|_| le_i32(&b, &mut at)))
                .collect();
            Record {
                pos,
                fresh,
                fresh_biomes,
                reloaded,
                reloaded_biomes,
                placed,
                decorated: blob(&b, &mut at),
                decorated_reloaded: blob(&b, &mut at),
            }
        })
        .collect();
    assert_eq!(at, b.len(), "trailing bytes in the oracle file");
    Some((min_y, height, records))
}

// The chunk data part of the chunk packet, heightmaps, sections and block entities.
fn chunk_data(c: &Chunk) -> Vec<u8> {
    let p = c.to_packet();
    let mut w = Vec::new();
    p.heightmaps.encode(&mut w);
    p.sections.encode(&mut w);
    p.block_entities.encode(&mut w);
    // The cached packet carries the same bytes after its id and the chunk position.
    let sent = c.packet_bytes();
    let mut id = Vec::new();
    magnetite_protocol::write_varint(&mut id, LevelChunkWithLight::ID);
    let at = id.len() + 8;
    assert_eq!(&sent[..id.len()], &id[..], "packet id");
    assert_bytes(
        &format!("cached packet of {:?}", c.pos),
        &sent[at..at + w.len()],
        &w,
    );
    w
}

// One chunk entry of the chunks biomes packet, every section biome container in order.
fn biome_data(c: &Chunk) -> Vec<u8> {
    let mut buf = Vec::new();
    c.sections.iter().for_each(|s| s.biomes.write(&mut buf));
    let mut w = Vec::new();
    ChunkBiomeData {
        x: c.pos.x,
        z: c.pos.z,
        buffer: ByteArray(buf),
    }
    .encode(&mut w);
    w
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or((a.len() != b.len()).then_some(a.len().min(b.len())))
}

fn varint(b: &[u8], at: &mut usize) -> i32 {
    let mut v = 0u32;
    for shift in (0..35).step_by(7) {
        let byte = b[*at];
        *at += 1;
        v |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            break;
        }
    }
    v as i32
}

// A paletted container read from the wire, its bits, palette and every value.
struct Container {
    bits: u8,
    palette: Vec<u32>,
    values: Vec<u32>,
}

fn read_container(b: &[u8], at: &mut usize) -> Container {
    let bits = b[*at];
    *at += 1;
    let global = bits > 8;
    let palette: Vec<u32> = match bits {
        0 => vec![varint(b, at) as u32],
        _ if global => Vec::new(),
        _ => {
            let n = varint(b, at) as usize;
            (0..n).map(|_| varint(b, at) as u32).collect()
        }
    };
    if bits == 0 {
        return Container {
            bits,
            values: vec![palette[0]; 4096],
            palette,
        };
    }
    let per = 64 / bits as usize;
    let longs = 4096usize.div_ceil(per);
    let data: Vec<u64> = (0..longs)
        .map(|i| u64::from_be_bytes(b[*at + i * 8..*at + i * 8 + 8].try_into().unwrap()))
        .collect();
    *at += longs * 8;
    let mask = (1u64 << bits) - 1;
    let values = (0..4096)
        .map(|i| {
            let raw = ((data[i / per] >> ((i % per) * bits as usize)) & mask) as u32;
            if global { raw } else { palette[raw as usize] }
        })
        .collect();
    Container {
        bits,
        palette,
        values,
    }
}

// Byte ranges of the chunk data part, heightmaps, then per section its header, blocks and biomes.
struct Layout {
    heightmaps: std::ops::Range<usize>,
    sections: Vec<[std::ops::Range<usize>; 3]>,
    rest: std::ops::Range<usize>,
}

fn layout(b: &[u8], sections: usize) -> Layout {
    let mut at = 0;
    let n = varint(b, &mut at);
    for _ in 0..n {
        varint(b, &mut at);
        let longs = varint(b, &mut at) as usize;
        at += longs * 8;
    }
    let heightmaps = 0..at;
    let len = varint(b, &mut at) as usize;
    let end = at + len;
    let mut out = Vec::with_capacity(sections);
    for _ in 0..sections {
        let head = at..at + 4;
        at += 4;
        let start = at;
        read_container(b, &mut at);
        let blocks = start..at;
        let start = at;
        read_container(b, &mut at);
        out.push([head, blocks, start..at]);
    }
    assert_eq!(at, end, "section buffer length");
    Layout {
        heightmaps,
        sections: out,
        rest: end..b.len(),
    }
}

// A terrain chunk written in index order like generate_terrain, or column by column from the top like the vanilla fill.
fn chunk_from(pos: ChunkPos, t: &TerrainChunk, min_y: i32, height: i32, columns: bool) -> Chunk {
    let mut c = Chunk::with_height(pos, 0, min_y, height);
    for (s, b) in c.sections.iter_mut().zip(&t.biomes.sections) {
        s.biomes = b.clone();
    }
    let b = &t.blocks.blocks;
    let mut order: Vec<usize> = (0..b.states.len()).collect();
    if columns {
        order.sort_by_key(|&i| (i & 15, (i >> 4) & 15, usize::MAX - (i >> 8)));
    }
    for i in order {
        let st = b.states[i];
        if st != 0 {
            c.set_block(i & 15, b.min_y + (i >> 8) as i32, (i >> 4) & 15, st);
        }
    }
    c
}

// Fails with the first differing byte unless both byte strings match.
fn assert_bytes(what: &str, got: &[u8], want: &[u8]) {
    assert!(
        got == want,
        "{what} differs at byte {:?} of {}",
        first_diff(got, want),
        want.len()
    );
}

// The same chunk after a save and load, each container rebuilt from its values like the region loader.
fn reloaded(c: &Chunk, min_y: i32, height: i32) -> Chunk {
    let mut out = Chunk::with_height(c.pos, 0, min_y, height);
    for (dst, src) in out.sections.iter_mut().zip(&c.sections) {
        let values = |p: &PalettedContainer| (0..4096).map(|i| p.get(i)).collect::<Vec<u32>>();
        *dst = Section::from_parts(
            PalettedContainer::from_values(Kind::Blocks, &values(&src.blocks)),
            PalettedContainer::from_values(Kind::Biomes, &values(&src.biomes)),
        );
    }
    out
}

#[derive(Default)]
struct Totals {
    height: i32,
    chunks: usize,
    sections: usize,
    bytes_equal: usize,
    palette_order: usize,
    palette_size: usize,
}

// Compares fresh chunk data, every byte except the block palette order that depends on the write order.
fn compare_fresh(tag: &str, got: &[u8], want: &[u8], min_y: i32, t: &mut Totals) {
    if got == want {
        t.bytes_equal += 1;
        return;
    }
    eprintln!(
        "{tag} chunk data first differs at byte {:?} of {}",
        first_diff(got, want),
        want.len()
    );
    let n = (t.height / 16) as usize;
    let (lg, lw) = (layout(got, n), layout(want, n));
    assert!(
        got[lg.heightmaps.clone()] == want[lw.heightmaps.clone()],
        "{tag} heightmaps differ at byte {:?}",
        first_diff(&got[lg.heightmaps.clone()], &want[lw.heightmaps.clone()])
    );
    for (i, (sg, sw)) in lg.sections.iter().zip(&lw.sections).enumerate() {
        let y = min_y / 16 + i as i32;
        assert_eq!(
            got[sg[0].clone()],
            want[sw[0].clone()],
            "{tag} section {y} block and fluid counts"
        );
        assert!(
            got[sg[2].clone()] == want[sw[2].clone()],
            "{tag} section {y} biome container differs at byte {:?}",
            first_diff(&got[sg[2].clone()], &want[sw[2].clone()])
        );
        if got[sg[1].clone()] != want[sw[1].clone()] {
            let (mut ag, mut aw) = (sg[1].start, sw[1].start);
            let cg = read_container(got, &mut ag);
            let cw = read_container(want, &mut aw);
            assert!(cg.values == cw.values, "{tag} section {y} block states");
            let mut pg = cg.palette.clone();
            let mut pw = cw.palette.clone();
            pg.sort_unstable();
            pw.sort_unstable();
            if cg.bits == cw.bits && pg == pw {
                t.palette_order += 1;
            } else {
                t.palette_size += 1;
            }
        }
    }
    assert_eq!(
        got[lg.rest.clone()],
        want[lw.rest.clone()],
        "{tag} block entities"
    );
}

fn check(dim: Dimension, name: &str, seed: i64) -> Option<Totals> {
    let (min_y, height, records) = read_records(name, seed)?;
    assert_eq!(
        (min_y, height),
        (dim.min_y(), dim.height()),
        "{name} height"
    );
    let g = WorldGenerator::new(dim, seed).unwrap();
    let n = (height / 16) as usize;
    let mut t = Totals {
        height,
        ..Totals::default()
    };
    for r in &records {
        let pos = r.pos;
        let tag = format!("{name} {seed} chunk {} {}", pos.x, pos.z);
        let mut chunk = g.generate_terrain(pos);
        // Vanilla ran without structures, so a chunk that a structure reshaped is rebuilt without it.
        let plain = g.terrain_chunk_with(pos, false);
        let b = &plain.blocks.blocks;
        let adapted = (0..b.states.len()).any(|i| {
            let (x, z, y) = (i & 15, (i >> 4) & 15, (i >> 8) as i32 + b.min_y);
            chunk.block(x, y, z) != b.states[i]
        });
        if adapted {
            eprintln!("{tag} has structure terrain adaptation, comparing it without");
            chunk = chunk_from(pos, &plain, min_y, height, false);
        }
        // The same terrain written column by column from the top, the order the vanilla terrain fill uses.
        let mut columns = chunk_from(pos, &plain, min_y, height, true);

        // Chunk biome data, the chunks biomes packet entry.
        assert_bytes(
            &format!("{tag} fresh biome data"),
            &biome_data(&chunk),
            &r.fresh_biomes,
        );

        // Fresh chunk data, every byte except the block palette order that comes from the write order.
        compare_fresh(
            &format!("{tag} fresh"),
            &chunk_data(&chunk),
            &r.fresh,
            min_y,
            &mut t,
        );
        assert_bytes(
            &format!("{tag} fresh column order chunk data"),
            &chunk_data(&columns),
            &r.fresh,
        );

        // After a save and load both sides pack their containers in index order, so every byte matches.
        let re = reloaded(&chunk, min_y, height);
        assert_bytes(
            &format!("{tag} reloaded chunk data"),
            &chunk_data(&re),
            &r.reloaded,
        );
        assert_bytes(
            &format!("{tag} reloaded biome data"),
            &biome_data(&re),
            &r.reloaded_biomes,
        );

        // Blocks placed over the terrain part the three client heightmaps the way features do.
        for &[x, y, z, state] in &r.placed {
            let (x, z) = ((x & 15) as usize, (z & 15) as usize);
            chunk.set_block(x, y, z, state as u32);
            columns.set_block(x, y, z, state as u32);
        }
        compare_fresh(
            &format!("{tag} decorated"),
            &chunk_data(&chunk),
            &r.decorated,
            min_y,
            &mut t,
        );
        assert_bytes(
            &format!("{tag} decorated column order chunk data"),
            &chunk_data(&columns),
            &r.decorated,
        );
        assert_bytes(
            &format!("{tag} decorated reloaded chunk data"),
            &chunk_data(&reloaded(&chunk, min_y, height)),
            &r.decorated_reloaded,
        );
        t.chunks += 1;
        t.sections += n;
    }
    eprintln!(
        "{name} {seed} chunks {} sections {} byte equal {} block palette order only {} block palette size {}",
        t.chunks, t.sections, t.bytes_equal, t.palette_order, t.palette_size
    );
    Some(t)
}

#[test]
fn overworld_12345_chunk_packets_match_vanilla() {
    if let Some(t) = check(Dimension::Overworld, "overworld", 12345) {
        assert!(t.chunks > 0);
    }
}

#[test]
fn overworld_0_chunk_packets_match_vanilla() {
    if let Some(t) = check(Dimension::Overworld, "overworld", 0) {
        assert!(t.chunks > 0);
    }
}

#[test]
fn nether_chunk_packets_match_vanilla() {
    if let Some(t) = check(Dimension::Nether, "nether", 12345) {
        assert!(t.chunks > 0);
    }
}
