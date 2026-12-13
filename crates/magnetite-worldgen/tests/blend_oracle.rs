// New chunks beside chunks of another seed that keep blending data, compared with vanilla.

mod common;

use magnetite_world::{ChunkPos, ColumnBiomes};
use magnetite_worldgen::blending::{BlendSource, Blender, BlendingData, OldChunk, Side};
use magnetite_worldgen::generator::TerrainInput;
use magnetite_worldgen::{Dimension, TerrainChunk, WorldGenerator};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;

fn is_old(x: i32, z: i32) -> bool {
    x <= -1 || z <= -2
}

struct Old<'a>(&'a TerrainChunk, bool);

impl OldChunk for Old<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        let i = y - MIN_Y;
        if !(0..HEIGHT).contains(&i) {
            return 0;
        }
        self.0.blocks.blocks.states[((i * 16 + z) * 16 + x) as usize]
    }

    fn world_surface_wg(&self, x: i32, z: i32) -> Option<i32> {
        Some(self.0.blocks.world_surface_wg[(z * 16 + x) as usize] - 1)
    }

    fn noise_biome(&self, qx: i32, qy: i32, qz: i32) -> Option<u32> {
        let noise = self.0.noise_biomes.as_ref().filter(|_| self.1)?;
        let ly = (qy - (MIN_Y >> 2)).clamp(0, (HEIGHT >> 2) - 1);
        Some(noise[((ly * 4 + (qz & 3)) * 4 + (qx & 3)) as usize])
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.biomes.get(x, y.clamp(MIN_Y, MIN_Y + HEIGHT - 1), z)
    }
}

// The old chunks and the blending data sampled from them, like the chunks of a world from an older version.
struct World {
    old: WorldGenerator,
    keep_noise: bool,
    terrain: RefCell<HashMap<ChunkPos, Arc<TerrainChunk>>>,
    data: RefCell<HashMap<ChunkPos, Arc<BlendingData>>>,
}

impl World {
    fn old_chunk(&self, p: ChunkPos) -> Arc<TerrainChunk> {
        if let Some(t) = self.terrain.borrow().get(&p) {
            return t.clone();
        }
        let t = Arc::new(self.old.terrain_chunk_with(p, false));
        self.terrain.borrow_mut().insert(p, t.clone());
        t
    }
}

impl BlendSource for World {
    fn old_around(&self, c: ChunkPos, range: i32) -> bool {
        (c.x - range..=c.x + range).any(|x| (c.z - range..=c.z + range).any(|z| is_old(x, z)))
    }

    fn blending_data(&self, p: ChunkPos) -> Option<Arc<BlendingData>> {
        if !is_old(p.x, p.z) {
            return None;
        }
        if let Some(d) = self.data.borrow().get(&p) {
            return Some(d.clone());
        }
        let mut new_sides = 0u8;
        for s in Side::ALL {
            let (dx, dz) = s.step();
            if !is_old(p.x + dx, p.z + dz) {
                new_sides |= s.bit();
            }
        }
        let t = self.old_chunk(p);
        let mut d = BlendingData::new(MIN_Y >> 4, (MIN_Y + HEIGHT) >> 4, None);
        d.calculate(&Old(&t, self.keep_noise), new_sides);
        let d = Arc::new(d);
        self.data.borrow_mut().insert(p, d.clone());
        Some(d)
    }

    fn old_sections(&self, p: ChunkPos) -> Option<(i32, i32)> {
        is_old(p.x, p.z).then_some((MIN_Y >> 4, (MIN_Y + HEIGHT) >> 4))
    }
}

fn shorts(b: &[u8], at: &mut usize, n: usize) -> Vec<u16> {
    let out = b[*at..*at + n * 2]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    *at += n * 2;
    out
}

fn compare_with_vanilla(seed: i64, old_seed: i64, keep_noise: bool) {
    let suffix = if keep_noise { "_noise" } else { "" };
    let name = format!("blend_{seed}_{old_seed}{suffix}");
    let (Some(bin), Some(names)) = (
        common::read_oracle_bytes(&format!("{name}.bin")),
        common::read_oracle(&format!("{name}_names.txt")),
    ) else {
        return;
    };
    let ids: Vec<u32> = names.lines().map(magnetite_world::biome_id).collect();
    let g = WorldGenerator::new(Dimension::Overworld, seed).unwrap();
    let world = World {
        old: WorldGenerator::new(Dimension::Overworld, old_seed).unwrap(),
        keep_noise,
        terrain: RefCell::default(),
        data: RefCell::default(),
    };
    let mut noise: HashMap<ChunkPos, Arc<Vec<u32>>> = HashMap::new();
    let mut noise_of = |p: ChunkPos, world: &World| -> Arc<Vec<u32>> {
        if is_old(p.x, p.z) {
            let t = world.old_chunk(p);
            if keep_noise && let Some(n) = &t.noise_biomes {
                return n.clone();
            }
            let quarts = (HEIGHT >> 2) as usize;
            let v = (0..quarts * 16)
                .map(|i| {
                    let (qx, qz, qy) = (i as i32 & 3, (i as i32 >> 2) & 3, i as i32 >> 4);
                    t.biomes.get(qx * 4, MIN_Y + qy * 4, qz * 4)
                })
                .collect();
            return Arc::new(v);
        }
        noise
            .entry(p)
            .or_insert_with(|| {
                let b = Blender::of(p, world);
                g.blended_noise_biomes(p, b.as_deref())
            })
            .clone()
    };
    let quarts = (HEIGHT / 4 * 16) as usize;
    let blocks = (HEIGHT * 256) as usize;
    let mut at = 0;
    let mut failures = Vec::new();
    let mut changed = 0;
    while at < bin.len() {
        let x = i32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
        let z = i32::from_le_bytes(bin[at + 4..at + 8].try_into().unwrap());
        at += 8;
        let want_noise = shorts(&bin, &mut at, quarts);
        let want_states = shorts(&bin, &mut at, blocks);
        let want_biomes = shorts(&bin, &mut at, blocks);
        let pos = ChunkPos::new(x, z);
        let own = noise_of(pos, &world);
        let bad_noise = (0..quarts)
            .filter(|&i| own[i] != ids[want_noise[i] as usize])
            .count();
        let biomes: Arc<ColumnBiomes> = g.block_biomes_with(pos, &mut |p| noise_of(p, &world));
        let mut bad_biomes = 0;
        for y in 0..HEIGHT {
            for lz in 0..16 {
                for lx in 0..16 {
                    let i = ((y * 16 + lz) * 16 + lx) as usize;
                    if biomes.get(lx, MIN_Y + y, lz) != ids[want_biomes[i] as usize] {
                        bad_biomes += 1;
                    }
                }
            }
        }
        let input = TerrainInput {
            biomes,
            noise_biomes: own,
            blender: Blender::of(pos, &world),
        };
        let t = g.terrain_chunk_from(pos, None, input);
        let states = &t.blocks.blocks.states;
        let plain = g.terrain_chunk_with(pos, false);
        changed += (0..blocks)
            .filter(|&i| plain.blocks.blocks.states[i] != states[i])
            .count();
        let bad_states: Vec<usize> = (0..blocks)
            .filter(|&i| states[i] != want_states[i] as u32)
            .collect();
        if bad_noise + bad_biomes + bad_states.len() > 0 {
            let first = bad_states.first().map(|&i| {
                (
                    (i & 15) as i32,
                    MIN_Y + (i >> 8) as i32,
                    ((i >> 4) & 15) as i32,
                    states[i],
                    want_states[i],
                )
            });
            failures.push(format!(
                "chunk {x} {z} noise biomes {bad_noise} block biomes {bad_biomes} states {} first {first:?}",
                bad_states.len()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    eprintln!("blending changed {changed} blocks");
    assert!(changed > 1000, "blending barely changed the terrain");
}

#[test]
fn new_chunks_blend_into_old_chunks_like_vanilla() {
    compare_with_vanilla(12345, 999, false);
}

#[test]
fn new_chunks_blend_into_old_chunks_with_noise_biomes_like_vanilla() {
    compare_with_vanilla(12345, 999, true);
}
