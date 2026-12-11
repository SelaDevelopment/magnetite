use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::structure::StructureGenerator;
use magnetite_worldgen::{Dimension, WorldGenerator};
use std::time::Instant;

fn same(a: &Chunk, b: &Chunk) -> usize {
    let mut bad = 0;
    for y in -64..320 {
        for z in 0..16 {
            for x in 0..16 {
                if a.block(x, y, z) != b.block(x, y, z) {
                    bad += 1;
                }
            }
        }
    }
    bad
}

// A finished chunk has features and the call is safe from several threads.
#[test]
fn generate_full_is_repeatable_and_thread_safe() {
    let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    let positions = [
        ChunkPos::new(0, 0),
        ChunkPos::new(5, -3),
        ChunkPos::new(-7, 2),
        ChunkPos::new(9, 9),
    ];
    let start = Instant::now();
    let serial: Vec<Chunk> = positions.iter().map(|p| g.generate_full(*p)).collect();
    eprintln!(
        "generate_full serial {:.1} ms per chunk",
        start.elapsed().as_secs_f64() * 1000.0 / positions.len() as f64
    );
    let sg = StructureGenerator::new(&g);
    for p in positions {
        g.generate_full_with(p, Some(&sg));
    }
    let start = Instant::now();
    for p in positions {
        g.generate_full_with(p, Some(&sg));
    }
    eprintln!(
        "generate_full_with warm structures {:.1} ms per chunk",
        start.elapsed().as_secs_f64() * 1000.0 / positions.len() as f64
    );
    let none_start = Instant::now();
    for p in positions {
        g.generate_full_with(p, None);
    }
    eprintln!(
        "generate_full_with no structures {:.1} ms per chunk",
        none_start.elapsed().as_secs_f64() * 1000.0 / positions.len() as f64
    );
    let terrain = g.generate_terrain(positions[0]);
    assert!(
        same(&terrain, &serial[0]) > 0,
        "features must change the terrain"
    );
    let threaded: Vec<Chunk> = std::thread::scope(|s| {
        let hs: Vec<_> = positions
            .iter()
            .map(|p| s.spawn(|| g.generate_full(*p)))
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (a, b) in serial.iter().zip(&threaded) {
        assert_eq!(same(a, b), 0);
    }
}

// Packed terrain restores exactly and is much smaller.
#[test]
fn packed_terrain_round_trips() {
    let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    for p in [ChunkPos::new(0, 0), ChunkPos::new(-30, 11)] {
        let t = g.terrain_chunk(p);
        let packed = magnetite_worldgen::packed::PackedTerrain::pack(&t);
        let back = packed.unpack();
        assert_eq!(back.blocks.blocks.states, t.blocks.blocks.states);
        assert_eq!(back.blocks.world_surface_wg, t.blocks.world_surface_wg);
        assert_eq!(back.blocks.ocean_floor_wg, t.blocks.ocean_floor_wg);
        eprintln!(
            "terrain chunk {} bytes plain, {} bytes packed",
            t.blocks.blocks.states.len() * 4 + 2048,
            packed.heap_bytes()
        );
    }
}

// Structure block entities are exposed per chunk of the decorated region.
#[test]
fn decorated_region_has_structure_block_entities() {
    let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    let sg = StructureGenerator::new(&g);
    let center = ChunkPos::new(-16, -12);
    let region = g
        .decorate(center, g.neighbourhood_terrain(center), Some(&sg))
        .unwrap();
    let total: usize = (-1..=1)
        .flat_map(|dx| (-1..=1).map(move |dz| (dx, dz)))
        .map(|(dx, dz)| region.block_entities(dx, dz).len())
        .sum();
    assert!(total > 0, "an ancient city chunk has chests");
    for b in region.block_entities(0, 0) {
        assert_eq!(b.pos.0 >> 4, center.x);
        assert_eq!(b.pos.2 >> 4, center.z);
    }
}
