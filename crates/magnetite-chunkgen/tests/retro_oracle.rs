// Saves of older versions upgraded chunk by chunk, compared with the vanilla fixers and generation steps.

use magnetite_anvil::{BiomeUpgrade, ChunkStorage, Compression, ProtoData, read_proto, stage_of};
use magnetite_chunkgen::ChunkGen;
use magnetite_data::dims;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{Chunk, ChunkPos, ScheduledTick};
use magnetite_worldgen::Dimension;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

const SEED: i64 = 12345;
const OLD_SEED: i64 = 999;
const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../generated/oracle/worldgen")
        .join(format!("retro_{SEED}_{OLD_SEED}"))
}

// The middle chunk of a case, none without the vanilla data.
fn case(name: &str) -> Option<ChunkPos> {
    let Ok(list) = std::fs::read_to_string(fixture().join("cases.txt")) else {
        magnetite_data::skip_test("the retrogen saves are missing, run cargo xtask fixtures");
        return None;
    };
    let line = list.lines().find(|l| l.split(' ').next() == Some(name));
    let mut at = line.expect("case is listed").split(' ').skip(1);
    let mut next = || at.next().unwrap().parse().unwrap();
    Some(ChunkPos::new(next(), next()))
}

// The chunks around the middle as the pipeline delivers them, with the ores that landed later.
fn deliver(cg: &ChunkGen, middle: ChunkPos) -> HashMap<ChunkPos, Chunk> {
    let want =
        (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| ChunkPos::new(middle.x + dx, middle.z + dz)));
    cg.request_all(want);
    let start = Instant::now();
    let mut got = HashMap::new();
    while got.len() < 9 {
        got.extend(cg.poll().into_iter().map(|c| (c.pos, c)));
        assert!(
            start.elapsed() < Duration::from_secs(300),
            "pipeline stalled"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    for (pos, ores) in cg.take_ores() {
        let Some(c) = got.get_mut(&pos) else { continue };
        for ([x, y, z], state) in ores {
            c.land_block((x & 15) as usize, y, (z & 15) as usize, state);
        }
    }
    got
}

fn int(c: &Compound, key: &str) -> i32 {
    c.get(key).and_then(Tag::as_i64).unwrap_or(0) as i32
}

fn text(c: &Compound, key: &str) -> String {
    let s = c.get(key).and_then(Tag::as_str).unwrap_or_default();
    s.trim_start_matches("minecraft:").to_owned()
}

// Position, registry id and delay of every tick.
fn ticks(list: &[ScheduledTick]) -> BTreeSet<([i32; 3], u32, i64)> {
    list.iter().map(|t| (t.pos, t.kind, t.due)).collect()
}

// Structure starts with their piece count, then the chunks every reference points to.
type Structures = (BTreeSet<(String, usize)>, BTreeSet<(String, i64)>);

fn structures(tag: &Compound) -> Structures {
    let map = |key: &str| tag.get(key).and_then(Tag::as_compound);
    let starts = map("starts")
        .into_iter()
        .flatten()
        .map(|(id, s)| {
            let pieces = match s.as_compound().and_then(|s| s.get("Children")) {
                Some(Tag::List(l)) => l.len(),
                _ => 0,
            };
            (id.to_string(), pieces)
        })
        .collect();
    let references = map("References")
        .into_iter()
        .flatten()
        .flat_map(|(id, l)| match l {
            Tag::LongArray(l) => l.iter().map(|&at| (id.to_string(), at)).collect(),
            _ => Vec::new(),
        })
        .collect();
    (starts, references)
}

fn blocks_of(got: &Chunk, want: &ProtoData) -> Vec<String> {
    let mut out = Vec::new();
    let mut biomes = 0;
    let own = got.column_biomes();
    for y in 0..HEIGHT {
        for z in 0..16usize {
            for x in 0..16usize {
                let i = (y as usize * 16 + z) * 16 + x;
                let (a, b) = (got.block(x, MIN_Y + y, z), want.states[i]);
                if a != b {
                    out.push(format!("{x} {} {z} is {a} not {b}", MIN_Y + y));
                }
                let at = (x as i32, MIN_Y + y, z as i32);
                biomes += u32::from(own.get(at.0, at.1, at.2) != want.biomes.get(at.0, at.1, at.2));
            }
        }
    }
    let mut lines = Vec::new();
    if !out.is_empty() {
        let first = out.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        lines.push(format!("{} blocks, {first}", out.len()));
    }
    if biomes > 0 {
        lines.push(format!("{biomes} biomes"));
    }
    lines
}

fn differ<T: Ord + std::fmt::Debug>(
    what: &str,
    got: BTreeSet<T>,
    want: BTreeSet<T>,
) -> Option<String> {
    let extra: Vec<&T> = got.difference(&want).take(8).collect();
    let missing: Vec<&T> = want.difference(&got).take(8).collect();
    (got != want).then(|| format!("{what} extra {extra:?} missing {missing:?}"))
}

// Everything but the blocks of the chunk the case is about.
fn content_of(got: &Chunk, entities: &[Compound], want: &ProtoData) -> Vec<String> {
    let place = |c: &Compound| ["x", "y", "z"].map(|k| int(c, k));
    let holders: BTreeSet<([i32; 3], String)> = got
        .block_entities
        .iter()
        .map(|(key, b)| (got.key_pos(*key), b.kind.clone()))
        .map(|(at, kind)| (at, kind.trim_start_matches("minecraft:").to_owned()))
        .collect();
    let wanted: BTreeSet<([i32; 3], String)> = want
        .content
        .block_entities
        .iter()
        .map(|c| (place(c), text(c, "id")))
        .collect();
    let of = |list: &[Compound]| -> BTreeSet<String> {
        list.iter()
            .map(|c| format!("{} {:?}", text(c, "id"), c.get("Pos")))
            .collect()
    };
    let marks = |list: &[[i32; 3]]| -> BTreeSet<[i32; 3]> { list.iter().copied().collect() };
    let (starts, references) = structures(&got.meta.structures);
    let (old_starts, old_references) = structures(&want.structures);
    [
        differ("block entities", holders, wanted),
        differ("entities", of(entities), of(&want.content.entities)),
        differ(
            "block ticks",
            ticks(&got.block_ticks),
            ticks(&want.content.block_ticks),
        ),
        differ(
            "fluid ticks",
            ticks(&got.fluid_ticks),
            ticks(&want.content.fluid_ticks),
        ),
        differ(
            "post processing",
            marks(&got.meta.post_processing),
            marks(&want.post_processing),
        ),
        differ("structure starts", starts, old_starts),
        differ("structure references", references, old_references),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn compare(name: &str) {
    let Some(middle) = case(name) else { return };
    let from = fixture().join(name);
    let dir = std::env::temp_dir().join(format!("magnetite-retro-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("region")).unwrap();
    for f in std::fs::read_dir(from.join("region")).unwrap() {
        let f = f.unwrap();
        std::fs::copy(f.path(), dir.join("region").join(f.file_name())).unwrap();
    }
    let storage = Arc::new(ChunkStorage::open(&dir, Compression::Zlib));
    let cg = ChunkGen::new(Dimension::Overworld, SEED, 2).unwrap();
    cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
    let got = deliver(&cg, middle);
    let after = ChunkStorage::open(&from.join("after"), Compression::Zlib);
    let mut failures = Vec::new();
    for (pos, chunk) in &got {
        let tag = after
            .load_raw(*pos)
            .unwrap()
            .expect("vanilla saved the chunk");
        let up = BiomeUpgrade::alone(0);
        let want = read_proto(&tag, (*pos, dims::OVERWORLD), MIN_Y, HEIGHT, &up).unwrap();
        let mut lines = blocks_of(chunk, &want);
        if *pos == middle {
            lines.extend(content_of(chunk, &cg.take_entities(*pos), &want));
        }
        let at = format!(
            "{} {} {:?}",
            pos.x - middle.x,
            pos.z - middle.z,
            stage_of(&tag)
        );
        failures.extend(lines.into_iter().map(|l| format!("{at} {l}")));
    }
    after.close();
    cg.finish();
    storage.close();
    let _ = std::fs::remove_dir_all(&dir);
    failures.sort();
    let jobs = cg.decoration_jobs();
    assert!(
        failures.is_empty(),
        "{name} after {jobs} decorations\n{}",
        failures.join("\n")
    );
    assert_eq!(jobs, usize::from(name != "biomes_only"));
}

#[test]
fn a_tall_chunk_beside_new_and_complete_chunks_upgrades_like_vanilla() {
    compare("tall_edge");
}

#[test]
fn a_tall_chunk_with_a_buried_start_upgrades_like_vanilla() {
    compare("tall_inside");
}

#[test]
fn a_new_chunk_beside_upgraded_chunks_generates_like_vanilla() {
    compare("fresh_edge");
}

#[test]
fn a_full_chunk_without_block_biomes_upgrades_like_vanilla() {
    compare("biomes_only");
}
