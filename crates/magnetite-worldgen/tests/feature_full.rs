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
