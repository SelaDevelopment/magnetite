mod common;
use common::*;
use magnetite_world::ChunkPos;
use magnetite_worldgen::{Dimension, TerrainStage, WorldGenerator};

fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::Overworld => "overworld",
        Dimension::Nether => "nether",
        Dimension::End => "end",
    }
}

struct Totals {
    chunks: usize,
    blocks: usize,
    block_mismatches: usize,
    height_mismatches: usize,
}

fn check(dim: Dimension, seed: i64, kind: &str, stage: TerrainStage) -> Option<Totals> {
    let name = dim_name(dim);
    let bin = read_oracle_bytes(&format!("{kind}_{name}_{seed}.bin"))?;
    let g = WorldGenerator::new(dim, seed).unwrap();
    let h = dim.height() as usize;
    let rec = 8 + h * 512 + 1024;
    assert_eq!(bin.len() % rec, 0, "record size {name} {seed}");
    let mut t = Totals {
        chunks: 0,
        blocks: 0,
        block_mismatches: 0,
        height_mismatches: 0,
    };
    for r in bin.chunks(rec) {
        let cx = i32::from_le_bytes(r[0..4].try_into().unwrap());
        let cz = i32::from_le_bytes(r[4..8].try_into().unwrap());
        let got = g.generate_terrain_blocks_with(ChunkPos::new(cx, cz), stage, false);
        assert_eq!(got.blocks.states.len(), h * 256);
        let mut chunk_bad = 0;
        for (i, c) in r[8..8 + h * 512].chunks(2).enumerate() {
            let want = u16::from_le_bytes([c[0], c[1]]) as u32;
            if got.blocks.states[i] != want {
                if chunk_bad < 3 {
                    let y = i / 256 + dim.min_y() as usize;
                    let z = (i / 16) % 16;
                    let x = i % 16;
                    eprintln!(
                        "{kind} {name} {seed} chunk {cx} {cz} at {x} {y} {z} want {want} got {}",
                        got.blocks.states[i]
                    );
                }
                chunk_bad += 1;
            }
        }
        t.block_mismatches += chunk_bad;
        let hm = &r[8 + h * 512..];
        for (i, c) in hm.chunks(2).enumerate() {
            let want = i16::from_le_bytes([c[0], c[1]]) as i32;
            let have = if i < 256 {
                got.world_surface_wg[i]
            } else {
                got.ocean_floor_wg[i - 256]
            };
            if want != have {
                if t.height_mismatches < 5 {
                    eprintln!(
                        "{kind} {name} {seed} chunk {cx} {cz} heightmap {i} want {want} got {have}"
                    );
                }
                t.height_mismatches += 1;
            }
        }
        t.blocks += h * 256;
        t.chunks += 1;
    }
    eprintln!(
        "{kind} {name} seed {seed}: {} chunks, {} blocks, {} block mismatches, {} heightmap mismatches",
        t.chunks, t.blocks, t.block_mismatches, t.height_mismatches
    );
    Some(t)
}

fn run(dim: Dimension) {
    let mut bad = 0;
    for s in SEEDS {
        for (kind, stage) in [
            ("surface", TerrainStage::Surface),
            ("carved", TerrainStage::Carvers),
        ] {
            if let Some(t) = check(dim, s, kind, stage) {
                bad += t.block_mismatches + t.height_mismatches;
            }
        }
    }
    assert_eq!(bad, 0, "mismatches against vanilla");
}

#[test]
fn overworld_terrain_matches_vanilla() {
    run(Dimension::Overworld);
}

#[test]
fn nether_terrain_matches_vanilla() {
    run(Dimension::Nether);
}

#[test]
fn end_terrain_matches_vanilla() {
    run(Dimension::End);
}
