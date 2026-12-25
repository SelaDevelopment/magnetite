use magnetite_world::ChunkPos;
use magnetite_worldgen::{Dimension, WorldGenerator};
use std::sync::Arc;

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
