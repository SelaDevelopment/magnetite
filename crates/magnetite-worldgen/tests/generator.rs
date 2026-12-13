use magnetite_world::ChunkPos;
use magnetite_worldgen::{Dimension, HeightmapKind, WorldGenerator};
use std::sync::Arc;

#[test]
fn chunk_matches_raw_blocks_and_biomes() {
    let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    let pos = ChunkPos::new(7, -3);
    let chunk = g.generate_noise(pos);
    let raw = g.noise_blocks(pos);
    let biomes = g.chunk_biomes(pos);
    for y in 0..raw.height {
        for z in 0..16 {
            for x in 0..16 {
                let want = raw.states[((y * 16 + z) * 16 + x) as usize];
                assert_eq!(chunk.block(x as usize, raw.min_y + y, z as usize), want);
            }
        }
    }
    let column = g.block_biomes(pos);
    for (s, c) in chunk.sections.iter().zip(&column.sections) {
        assert_eq!(&s.biomes, c);
    }
    for (i, b) in biomes.iter().enumerate() {
        let qy = i / 16;
        let (z, x) = ((i / 4) % 4, i % 4);
        assert_eq!(
            g.biome_at(pos.x * 4 + x as i32, qy as i32 - 16, pos.z * 4 + z as i32)
                .id,
            b.id
        );
    }
}

#[test]
fn generation_is_thread_safe_and_deterministic() {
    let g = Arc::new(WorldGenerator::new(Dimension::Overworld, 0).unwrap());
    let serial: Vec<Vec<u32>> = (0..4)
        .map(|i| g.noise_blocks(ChunkPos::new(i, 2 * i)).states)
        .collect();
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let g = g.clone();
            std::thread::spawn(move || g.noise_blocks(ChunkPos::new(i, 2 * i)).states)
        })
        .collect();
    for (h, s) in handles.into_iter().zip(serial) {
        assert!(h.join().unwrap() == s);
    }
}

#[test]
fn base_height_near_sea_level_at_origin() {
    let g = WorldGenerator::new(Dimension::Overworld, 0).unwrap();
    let h = g.base_height(3, 12, HeightmapKind::WorldSurfaceWg);
    assert!((-64..320).contains(&h));
    assert!(g.base_height(3, 12, HeightmapKind::OceanFloorWg) <= h);
}
