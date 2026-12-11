// Light in worlds taller or shorter than the overworld matches a full relight after edits.

use magnetite_data::blocks::default_state;
use magnetite_light::{Neighbourhood, light_area, light_chunk, section_mask, set_blocks};
use magnetite_world::{Chunk, ChunkCell, ChunkPos};
use std::collections::HashMap;

fn state(name: &str) -> u32 {
    default_state(name).unwrap()
}

// Terrain with a floor at the bottom, a roof near the top and a cave between.
fn terrain(p: ChunkPos, min_y: i32, height: i32) -> Chunk {
    let max_y = min_y + height - 1;
    let mut c = Chunk::with_height(p, 0, min_y, height);
    let stone = state("minecraft:stone");
    for x in 0..16 {
        for z in 0..16 {
            for y in min_y..min_y + 6 {
                c.set_block(x, y, z, stone);
            }
            c.set_block(x, max_y - 20, z, stone);
            if (x + z) % 5 != 0 {
                c.set_block(x, min_y + 40, z, stone);
            }
        }
    }
    c
}

fn around(c: ChunkPos, r: i32) -> Vec<ChunkPos> {
    (-r..=r)
        .flat_map(|dz| (-r..=r).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
        .collect()
}

// Vanilla light of the center chunk with the five by five square initialized and the center square lit.
fn relight(blocks: &HashMap<ChunkPos, Chunk>) -> Chunk {
    let mut copies: Vec<Chunk> = around(ChunkPos::new(0, 0), 2)
        .into_iter()
        .map(|p| {
            let c = &blocks[&p];
            let mut copy = Chunk::with_height(p, 0, c.min_y(), c.height());
            copy.sections = c.sections.clone();
            copy
        })
        .collect();
    let mut refs: Vec<&mut Chunk> = copies.iter_mut().collect();
    light_area(&mut refs, &around(ChunkPos::new(0, 0), 1));
    copies.swap_remove(12)
}

fn assert_same(got: &Chunk, want: &Chunk, label: &str) {
    assert_eq!(got.light.sections(), want.light.sections());
    let (lo, hi) = (got.min_y() - 16, got.max_y() + 16);
    // Very tall worlds are checked near both ends and in steps between.
    let ys: Vec<i32> = if hi - lo <= 600 {
        (lo..=hi).collect()
    } else {
        (lo..lo + 80)
            .chain((lo + 80..hi - 80).step_by(37))
            .chain(hi - 80..=hi)
            .collect()
    };
    for y in ys {
        for z in 0..16 {
            for x in 0..16 {
                let (a, b) = (got.light.sky_at(x, y, z), want.light.sky_at(x, y, z));
                assert_eq!(a, b, "{label} sky at {x} {y} {z}");
                let (a, b) = (got.light.block_at(x, y, z), want.light.block_at(x, y, z));
                assert_eq!(a, b, "{label} block at {x} {y} {z}");
            }
        }
    }
}

fn check(min_y: i32, height: i32) {
    let max_y = min_y + height - 1;
    let label = format!("{min_y} {height}");
    let center = ChunkPos::new(0, 0);
    let mut chunks: Vec<Chunk> = around(center, 2)
        .into_iter()
        .map(|p| terrain(p, min_y, height))
        .collect();
    let lit = around(center, 2);
    let mut refs: Vec<&mut Chunk> = chunks.iter_mut().collect();
    light_area(&mut refs, &lit);
    let mut store: HashMap<ChunkPos, Box<ChunkCell>> = chunks
        .into_iter()
        .map(|c| (c.pos, Box::new(ChunkCell::new(c))))
        .collect();
    // Edits at both limits of the build height and in empty sections between them.
    let (glow, stone) = (state("minecraft:glowstone"), state("minecraft:stone"));
    let rounds: Vec<Vec<([i32; 3], u32)>> = vec![
        vec![
            ([3, min_y, 3], glow),
            ([9, max_y, 9], glow),
            ([5, max_y - 20, 5], 0),
        ],
        vec![
            ([7, (min_y + max_y) / 2, 7], stone),
            ([2, min_y + 40, 2], 0),
        ],
        vec![
            ([9, max_y, 9], 0),
            ([1, min_y + 2, 14], 0),
            ([15, max_y - 1, 0], glow),
        ],
    ];
    for (i, writes) in rounds.iter().enumerate() {
        let (olds, _) = set_blocks(&mut store, writes);
        assert!(
            olds.iter().all(Option::is_some),
            "{label} writes inside the height"
        );
        let blocks: HashMap<ChunkPos, Chunk> = around(center, 2)
            .into_iter()
            .map(|p| (p, blocks_of(&mut store, p)))
            .collect();
        let want = relight(&blocks);
        let got = store.get_mut(&center).unwrap().inner_mut();
        assert_same(got, &want, &format!("{label} round {i}"));
    }
    // Writes past either end go nowhere.
    let outside = [([1, min_y - 1, 1], stone), ([1, max_y + 1, 1], stone)];
    let (olds, changed) = set_blocks(&mut store, &outside);
    assert_eq!(olds, vec![None, None]);
    assert!(changed.is_empty());
    // The chunk job lights a chunk from its neighbourhood alone like the whole area.
    let center_blocks: Vec<Chunk> = around(center, 2)
        .into_iter()
        .map(|p| blocks_of(&mut store, p))
        .collect();
    let n = Neighbourhood {
        center,
        min_y,
        blocks: std::array::from_fn(|i| {
            let (dx, dz) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
            Some(
                center_blocks[((dz + 2) * 5 + dx + 2) as usize]
                    .sections
                    .as_slice(),
            )
        }),
        masks: std::array::from_fn(|i| section_mask(&center_blocks[i].sections)),
    };
    let job = light_chunk(&n);
    let mut with_job = Chunk::with_height(center, 0, min_y, height);
    with_job.sections = center_blocks[12].sections.clone();
    with_job.light = job;
    let map: HashMap<ChunkPos, Chunk> = center_blocks.into_iter().map(|c| (c.pos, c)).collect();
    assert_same(&with_job, &relight(&map), &format!("{label} job"));
}

fn blocks_of(store: &mut HashMap<ChunkPos, Box<ChunkCell>>, p: ChunkPos) -> Chunk {
    let c = store.get_mut(&p).unwrap().inner_mut();
    let mut copy = Chunk::with_height(p, 0, c.min_y(), c.height());
    copy.sections = c.sections.clone();
    copy
}

#[test]
fn tall_worlds_relight_like_a_full_relight() {
    check(-128, 512);
}

#[test]
fn short_worlds_relight_like_a_full_relight() {
    check(0, 256);
}

#[test]
fn the_tallest_world_lights_every_section() {
    check(-2032, 4064);
}
