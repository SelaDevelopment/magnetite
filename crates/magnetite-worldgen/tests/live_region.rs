// Features placed over loaded chunks match features placed over a copy of them.

use magnetite_data::blocks::default_state;
use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::feature::{Pos, Region, configured};
use magnetite_worldgen::random::{Random, WorldgenRandom};
use magnetite_worldgen::{Dimension, NoiseBlocks, TerrainBlocks};
use std::sync::Arc;

const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;

type Block = ([i32; 3], u32);

fn column(cell: usize) -> (usize, i32, usize) {
    (cell & 15, MIN_Y + (cell >> 8) as i32, cell >> 4 & 15)
}

// Rolling ground with a pond, a cave and a small roof.
fn ground(top: &str, x: i32, y: i32, z: i32) -> u32 {
    let state = |name: &str| default_state(name).unwrap_or_else(|| panic!("{name}"));
    let surface = 64 + (x.rem_euclid(9) - 4).abs() / 2 + (z.rem_euclid(7) - 3).abs() / 2;
    let pond = (4..9).contains(&x) && (4..9).contains(&z);
    match y {
        90 if (0..6).contains(&x) => state("oak_leaves"),
        40..=48 if (-6..6).contains(&z) => 0,
        _ if pond && y == surface => state("water"),
        _ if y < surface - 3 => state("stone"),
        _ if y < surface => state("dirt"),
        _ if y == surface => state(top),
        _ => 0,
    }
}

struct World {
    chunks: Vec<Chunk>,
    states: Vec<Vec<u32>>,
    tops: Vec<Vec<i32>>,
}

impl World {
    fn new(top: &str) -> Self {
        let biome = magnetite_data::biomes::id_of("minecraft:plains").expect("plains");
        let mut world = World {
            chunks: Vec::new(),
            states: Vec::new(),
            tops: Vec::new(),
        };
        for i in 0..9 {
            let at = ChunkPos::new(i % 3 - 1, i / 3 - 1);
            let mut chunk = Chunk::with_height(at, biome, MIN_Y, HEIGHT);
            let mut states = vec![0; HEIGHT as usize * 256];
            let mut tops = vec![MIN_Y; 256];
            for (cell, state) in states.iter_mut().enumerate() {
                let (x, y, z) = column(cell);
                *state = ground(top, at.x * 16 + x as i32, y, at.z * 16 + z as i32);
                if *state != 0 {
                    chunk.set_block(x, y, z, *state);
                    tops[cell & 255] = y + 1;
                }
            }
            world.chunks.push(chunk);
            world.states.push(states);
            world.tops.push(tops);
        }
        world
    }

    fn live(&self) -> Region<'_> {
        Region::live(0, 0, 63, std::array::from_fn(|i| &self.chunks[i]))
    }

    fn copy(&self) -> Region<'static> {
        let tiles = self.chunks.iter().zip(&self.states).zip(&self.tops);
        let tiles = tiles.map(|((chunk, states), tops)| {
            let terrain = TerrainBlocks {
                blocks: NoiseBlocks {
                    min_y: MIN_Y,
                    height: HEIGHT,
                    states: states.clone(),
                },
                world_surface_wg: tops.clone(),
                ocean_floor_wg: tops.clone(),
            };
            (terrain, Arc::new(chunk.column_biomes()))
        });
        Region::new(0, 0, 63, tiles.collect())
    }

    // The blocks a copy differs in.
    fn changes(&self, copy: Region<'_>) -> Vec<Block> {
        let (after, _) = copy.into_parts();
        let mut out = Vec::new();
        for (i, (new, old)) in after.iter().zip(&self.states).enumerate() {
            let at = self.chunks[i].pos;
            for layer in 0..HEIGHT as usize {
                let cells = layer * 256..(layer + 1) * 256;
                if new[cells.clone()] == old[cells.clone()] {
                    continue;
                }
                for cell in cells.filter(|&c| new[c] != old[c]) {
                    let (x, y, z) = column(cell);
                    let at = [at.x * 16 + x as i32, y, at.z * 16 + z as i32];
                    out.push((at, new[cell]));
                }
            }
        }
        out
    }
}

fn place(region: &mut Region<'_>, feature: &str, origin: Pos) -> bool {
    region.configure(5, Dimension::Overworld, Random::new(false, 11));
    let mut rng = WorldgenRandom::new(Random::new(false, 17));
    configured(feature).place(region, &mut rng, origin)
}

#[test]
fn features_over_loaded_chunks_match_features_over_a_copy() {
    let mut placed = 0;
    for top in ["grass_block", "moss_block", "crimson_nylium"] {
        let world = World::new(top);
        for file in magnetite_data::files::list("worldgen/feature/") {
            let name = file.trim_start_matches("worldgen/feature/");
            let name = name.trim_end_matches(".json");
            for (x, z) in [(1, 2), (14, 13)] {
                let y = (60..70).rev().find(|&y| ground(top, x, y, z) != 0);
                let y = y.expect("ground") + 1;
                let origin = Pos { x, y, z };
                let (mut live, mut copy) = (world.live(), world.copy());
                let done = place(&mut live, name, origin);
                assert_eq!(done, place(&mut copy, name, origin), "{name}");
                let ticks = [live.take_ticks(), copy.take_ticks()].map(|t| format!("{t:?}"));
                assert_eq!(ticks[0], ticks[1], "{name}");
                let made = live.take_written();
                placed += usize::from(!made.is_empty());
                assert!(made == world.changes(copy), "{name} on {top} at {origin:?}");
            }
        }
    }
    assert!(placed > 200, "only {placed} features placed something");
}
