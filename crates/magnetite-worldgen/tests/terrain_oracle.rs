mod common;
use common::*;
use magnetite_world::ChunkPos;
use magnetite_worldgen::{Dimension, HeightmapKind, WorldGenerator};

fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::Overworld => "overworld",
        Dimension::Nether => "nether",
        Dimension::End => "end",
    }
}

fn check(dim: Dimension, seed: i64) -> Option<(usize, usize, usize)> {
    let name = dim_name(dim);
    let bin = read_oracle_bytes(&format!("terrain_{name}_{seed}.bin"))?;
    let biomes = read_oracle(&format!("biomes_{name}_{seed}.txt"))?;
    let heights = read_oracle(&format!("heights_{name}_{seed}.txt"))?;
    let gen_ = WorldGenerator::new(dim, seed).unwrap();
    let h = gen_.random_state().settings().height as usize;
    let rec = 8 + h * 512;
    assert_eq!(bin.len() % rec, 0);
    let mut chunks = 0;
    let mut blocks = 0usize;
    // biomes first in the same order as the oracle
    let mut lines = biomes.lines();
    let _head = lines.next().unwrap();
    let n: usize = lines
        .next()
        .unwrap()
        .strip_prefix("names ")
        .unwrap()
        .parse()
        .unwrap();
    let names: Vec<String> = (0..n).map(|_| lines.next().unwrap().to_owned()).collect();
    let mut biome_count = 0usize;
    let mut biome_set = std::collections::BTreeSet::new();
    while let Some(l) = lines.next() {
        let t: Vec<&str> = l.split(' ').collect();
        assert_eq!(t[0], "chunk");
        let pos = ChunkPos::new(t[1].parse().unwrap(), t[2].parse().unwrap());
        let idx: Vec<usize> = lines
            .next()
            .unwrap()
            .split(' ')
            .map(|v| v.parse().unwrap())
            .collect();
        let got = gen_.chunk_biomes(pos);
        assert_eq!(got.len(), idx.len());
        for (i, b) in got.iter().enumerate() {
            assert_eq!(
                &*b.name, names[idx[i]],
                "biome {name} {seed} chunk {pos:?} index {i}"
            );
            biome_set.insert(b.name.to_string());
        }
        biome_count += got.len();
    }
    for r in bin.chunks(rec) {
        let cx = i32::from_le_bytes(r[0..4].try_into().unwrap());
        let cz = i32::from_le_bytes(r[4..8].try_into().unwrap());
        let nb = gen_.noise_blocks(ChunkPos::new(cx, cz));
        for (i, c) in r[8..].chunks(2).enumerate() {
            let want = u16::from_le_bytes([c[0], c[1]]) as u32;
            assert_eq!(
                nb.states[i], want,
                "{name} {seed} chunk {cx} {cz} index {i}"
            );
        }
        blocks += nb.states.len();
        chunks += 1;
    }
    let mut hcount = 0;
    for l in heights.lines() {
        let t: Vec<i32> = l.split(' ').map(|v| v.parse().unwrap()).collect();
        assert_eq!(
            gen_.base_height(t[0], t[1], HeightmapKind::WorldSurfaceWg),
            t[2],
            "ws {l}"
        );
        assert_eq!(
            gen_.base_height(t[0], t[1], HeightmapKind::OceanFloorWg),
            t[3],
            "of {l}"
        );
        hcount += 1;
    }
    eprintln!(
        "{name} seed {seed}: {chunks} chunks, {blocks} blocks, {biome_count} biome cells ({} distinct), {hcount} height columns all match",
        biome_set.len()
    );
    Some((chunks, blocks, biome_count))
}

#[test]
fn overworld_matches_vanilla() {
    for s in SEEDS {
        check(Dimension::Overworld, s);
    }
}

#[test]
fn nether_matches_vanilla() {
    for s in SEEDS {
        check(Dimension::Nether, s);
    }
}

#[test]
fn end_matches_vanilla() {
    for s in SEEDS {
        check(Dimension::End, s);
    }
}
