mod common;
use common::*;
use magnetite_world::ChunkPos;
use magnetite_worldgen::feature::{skipped_count, skipped_report};
use magnetite_worldgen::{Dimension, NoiseBlocks, TerrainBlocks, TerrainChunk, WorldGenerator};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::Overworld => "overworld",
        Dimension::Nether => "nether",
        Dimension::End => "end",
    }
}

struct Cached {
    states: Vec<u32>,
    ws: Vec<i32>,
    of: Vec<i32>,
    biomes: Arc<magnetite_world::ColumnBiomes>,
    post: Vec<[i32; 3]>,
}

fn tile(
    g: &WorldGenerator,
    cache: &mut HashMap<(i32, i32), Cached>,
    x: i32,
    z: i32,
    adapt: bool,
) -> TerrainChunk {
    let c = cache.entry((x, z)).or_insert_with(|| {
        let t = g.terrain_chunk_with(ChunkPos::new(x, z), adapt);
        Cached {
            states: t.blocks.blocks.states,
            ws: t.blocks.world_surface_wg,
            of: t.blocks.ocean_floor_wg,
            biomes: t.biomes,
            post: t.post,
        }
    });
    TerrainChunk {
        blocks: TerrainBlocks {
            blocks: NoiseBlocks {
                min_y: g.dimension().min_y(),
                height: g.dimension().height(),
                states: c.states.clone(),
            },
            world_surface_wg: c.ws.clone(),
            ocean_floor_wg: c.of.clone(),
        },
        biomes: c.biomes.clone(),
        noise_biomes: None,
        post: c.post.clone(),
    }
}

// Post processing marks vanilla left in each chunk around each decorated center, by center.
type PostMarks = HashMap<(i32, i32), Vec<((i32, i32), Vec<[i32; 3]>)>>;

fn read_post(name: &str, seed: i64, suffix: &str) -> Option<PostMarks> {
    let bin = read_oracle_bytes(&format!("postproc_{name}_{seed}{suffix}.bin"))?;
    let int = |at: usize| i32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
    let mut out = HashMap::new();
    let mut at = 0usize;
    while at + 8 <= bin.len() {
        let center = (int(at), int(at + 4));
        at += 8;
        let mut chunks = Vec::new();
        for _ in 0..9 {
            let pos = (int(at), int(at + 4));
            let n = int(at + 8) as usize;
            at += 12;
            let marks = (0..n)
                .map(|k| {
                    let e = at + k * 10;
                    let y = i16::from_le_bytes(bin[e + 4..e + 6].try_into().unwrap()) as i32;
                    [int(e), y, int(e + 6)]
                })
                .collect();
            at += n * 10;
            chunks.push((pos, marks));
        }
        out.insert(center, chunks);
    }
    Some(out)
}

// Marks in the order vanilla runs them, section by section and in mark order inside each.
fn vanilla_order(marks: &[[i32; 3]]) -> Vec<[i32; 3]> {
    let mut v = marks.to_vec();
    v.sort_by_key(|m| m[1] >> 4);
    v
}

struct Totals {
    chunks: usize,
    exact: usize,
    complete: usize,
    complete_exact: usize,
    complete_bad: usize,
    mismatches: usize,
    ms: f64,
    post_checked: usize,
    post_bad: usize,
    post_complete_bad: usize,
}

fn check(dim: Dimension, seed: i64, suffix: &str, only: Option<(i32, i32)>) -> Option<Totals> {
    let name = dim_name(dim);
    let bin = read_oracle_bytes(&format!("features_{name}_{seed}{suffix}.bin"))?;
    let g = WorldGenerator::new(dim, seed).unwrap();
    let structs = suffix == "_s";
    let sg = magnetite_worldgen::structure::StructureGenerator::new(&g);
    let mut cache: HashMap<(i32, i32), Cached> = HashMap::new();
    let mut t = Totals {
        chunks: 0,
        exact: 0,
        complete: 0,
        complete_exact: 0,
        complete_bad: 0,
        mismatches: 0,
        ms: 0.0,
        post_checked: 0,
        post_bad: 0,
        post_complete_bad: 0,
    };
    let mut at = 0usize;
    let verbose = std::env::var("FEATURE_VERBOSE").is_ok();
    let post = read_post(name, seed, suffix);
    while at + 12 <= bin.len() {
        let cx = i32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
        let cz = i32::from_le_bytes(bin[at + 4..at + 8].try_into().unwrap());
        let n = u32::from_le_bytes(bin[at + 8..at + 12].try_into().unwrap()) as usize;
        let rec = &bin[at + 12..at + 12 + n * 12];
        at += 12 + n * 12;
        if only.is_some_and(|o| o != (cx, cz)) {
            continue;
        }
        let tiles: Vec<TerrainChunk> = (0..9)
            .map(|i| tile(&g, &mut cache, cx + (i % 3) - 1, cz + (i / 3) - 1, structs))
            .collect();
        let before: Vec<Vec<u32>> = tiles
            .iter()
            .map(|t| t.blocks.blocks.states.clone())
            .collect();
        let skipped0 = skipped_count();
        let start = Instant::now();
        let region = g
            .decorate(ChunkPos::new(cx, cz), tiles, structs.then_some(&sg))
            .unwrap();
        t.ms += start.elapsed().as_secs_f64() * 1000.0;
        let skipped = skipped_count() - skipped0;
        let min_y = dim.min_y();
        let h = dim.height() as usize;
        // Rust diff.
        let mut got: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
        for (i, b) in before.iter().enumerate() {
            let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
            let after = region.states(dx, dz);
            for k in 0..h * 256 {
                if after[k] != b[k] {
                    let (x, z, y) = ((k & 15) as i32, ((k >> 4) & 15) as i32, (k >> 8) as i32);
                    got.insert(
                        ((cx + dx) * 16 + x, min_y + y, (cz + dz) * 16 + z),
                        after[k],
                    );
                }
            }
        }
        let mut want: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
        for e in rec.chunks(12) {
            let x = i32::from_le_bytes(e[0..4].try_into().unwrap());
            let y = i16::from_le_bytes(e[4..6].try_into().unwrap()) as i32;
            let z = i32::from_le_bytes(e[6..10].try_into().unwrap());
            let s = u16::from_le_bytes(e[10..12].try_into().unwrap()) as u32;
            want.insert((x, y, z), s);
        }
        let mut bad = 0usize;
        let mut shown = 0;
        for (k, v) in &want {
            if got.get(k) != Some(v) {
                bad += 1;
                if verbose && shown < 4000 {
                    eprintln!("  want {k:?} {} got {:?}", v, got.get(k));
                    shown += 1;
                }
            }
        }
        for k in got.keys() {
            if !want.contains_key(k) {
                bad += 1;
                if verbose && shown < 8000 {
                    eprintln!("  extra {k:?} {}", got[k]);
                    shown += 1;
                }
            }
        }
        // The post processing lists of the nine chunks must match vanilla where the blocks do.
        if let Some(chunks) = post.as_ref().and_then(|p| p.get(&(cx, cz))) {
            for ((x, z), want) in chunks {
                let (dx, dz) = (x - cx, z - cz);
                let got = vanilla_order(region.post(dx, dz));
                if got != *want {
                    let mut a = got.clone();
                    let mut b = want.clone();
                    a.sort_unstable();
                    b.sort_unstable();
                    let kind = if a == b { "order" } else { "marks" };
                    eprintln!(
                        "  post {kind} differ in chunk {x} {z}: got {} want {}",
                        got.len(),
                        want.len()
                    );
                    if verbose {
                        let only_got: Vec<_> =
                            a.iter().filter(|m| !b.contains(m)).take(20).collect();
                        let only_want: Vec<_> =
                            b.iter().filter(|m| !a.contains(m)).take(20).collect();
                        eprintln!("    extra {only_got:?}");
                        eprintln!("    missing {only_want:?}");
                    }
                    t.post_bad += 1;
                    if bad == 0 && skipped == 0 {
                        t.post_complete_bad += 1;
                    }
                }
                t.post_checked += 1;
            }
        }
        t.chunks += 1;
        t.mismatches += bad;
        if bad == 0 {
            t.exact += 1;
        }
        if skipped == 0 {
            t.complete += 1;
            if bad == 0 {
                t.complete_exact += 1;
            } else {
                t.complete_bad += 1;
            }
        }
        eprintln!(
            "{name} {seed} chunk {cx} {cz}: {} changed want {} mismatches {bad} skipped {skipped}",
            got.len(),
            want.len()
        );
    }
    eprintln!(
        "{name} seed {seed}{suffix}: {} chunks, {} exact, {} complete ({} exact), {} mismatches, {:.1} ms per chunk, post lists {} checked {} differ",
        t.chunks,
        t.exact,
        t.complete,
        t.complete_exact,
        t.mismatches,
        t.ms / t.chunks.max(1) as f64,
        t.post_checked,
        t.post_bad
    );
    Some(t)
}

fn only() -> Option<(i32, i32)> {
    let v = std::env::var("FEATURE_CHUNK").ok()?;
    let (a, b) = v.split_once(',')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

// Suffixes of the files the fixtures task makes, with _t for one chunk of each biome and _s for chunks of structures.
fn variants(dim: Dimension, seed: i64) -> &'static [&'static str] {
    match dim {
        Dimension::Overworld if SEEDS.contains(&seed) => &["", "_t", "_s"],
        Dimension::Overworld => &[],
        _ if seed == 4 => &[""],
        _ => &["", "_s"],
    }
}

fn run(dim: Dimension) {
    let filter: Option<i64> = std::env::var("FEATURE_SEED")
        .ok()
        .and_then(|s| s.parse().ok());
    for seed in SEEDS.into_iter().chain([1, 2, 4]) {
        if filter.is_some_and(|f| f != seed) {
            continue;
        }
        for suffix in variants(dim, seed) {
            if let Some(t) = check(dim, seed, suffix, only()) {
                assert_eq!(
                    t.complete_bad, 0,
                    "chunks without skipped features must match"
                );
                assert_eq!(
                    t.post_complete_bad, 0,
                    "post processing lists of matching chunks must match"
                );
            }
        }
    }
    eprintln!("skipped feature types {:?}", skipped_report());
}

#[test]
fn overworld_features() {
    run(Dimension::Overworld);
}

#[test]
fn nether_features() {
    run(Dimension::Nether);
}

#[test]
fn end_features() {
    run(Dimension::End);
}

// Template features have no frequent placement, so one is forced per chunk.
#[test]
fn forced_desert_well() {
    for seed in SEEDS {
        let Some(bin) = read_oracle_bytes(&format!("features_overworld_{seed}_f.bin")) else {
            continue;
        };
        let g = WorldGenerator::new(Dimension::Overworld, seed).unwrap();
        let mut cache: HashMap<(i32, i32), Cached> = HashMap::new();
        let mut at = 0usize;
        while at + 12 <= bin.len() {
            let cx = i32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
            let cz = i32::from_le_bytes(bin[at + 4..at + 8].try_into().unwrap());
            let n = u32::from_le_bytes(bin[at + 8..at + 12].try_into().unwrap()) as usize;
            let rec = &bin[at + 12..at + 12 + n * 12];
            at += 12 + n * 12;
            let tiles: Vec<TerrainChunk> = (0..9)
                .map(|i| tile(&g, &mut cache, cx + (i % 3) - 1, cz + (i / 3) - 1, false))
                .collect();
            let before: Vec<Vec<u32>> = tiles
                .iter()
                .map(|t| t.blocks.blocks.states.clone())
                .collect();
            let region = g
                .decorate_forced(ChunkPos::new(cx, cz), tiles, "desert_well")
                .unwrap();
            let mut got: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
            for (i, b) in before.iter().enumerate() {
                let (dx, dz) = ((i % 3) as i32 - 1, (i / 3) as i32 - 1);
                let after = region.states(dx, dz);
                for k in 0..b.len() {
                    if after[k] != b[k] {
                        got.insert(
                            (
                                ((cx + dx) * 16) + (k & 15) as i32,
                                -64 + (k >> 8) as i32,
                                ((cz + dz) * 16) + ((k >> 4) & 15) as i32,
                            ),
                            after[k],
                        );
                    }
                }
            }
            let mut want: BTreeMap<(i32, i32, i32), u32> = BTreeMap::new();
            for e in rec.chunks(12) {
                let x = i32::from_le_bytes(e[0..4].try_into().unwrap());
                let y = i16::from_le_bytes(e[4..6].try_into().unwrap()) as i32;
                let z = i32::from_le_bytes(e[6..10].try_into().unwrap());
                want.insert((x, y, z), u16::from_le_bytes([e[10], e[11]]) as u32);
            }
            eprintln!(
                "forced desert_well {seed} chunk {cx} {cz}: changed {} want {}",
                got.len(),
                want.len()
            );
            assert_eq!(got, want);
        }
    }
}
