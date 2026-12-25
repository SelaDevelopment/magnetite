// A world taller than the overworld delivers lit chunks of its height and reloads saved ones.

use magnetite_anvil::{ChunkStorage, Compression, snapshot};
use magnetite_chunkgen::{ChunkGen, cached_generator};
use magnetite_data::dims;
use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::biome::{BiomeSource, ParameterList};
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use magnetite_worldgen::{Dimension, WorldGenerator};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

fn deliver(cg: &ChunkGen, want: &[ChunkPos]) -> HashMap<ChunkPos, Chunk> {
    cg.request_all(want.iter().copied());
    let start = Instant::now();
    let mut got = HashMap::new();
    while got.len() < want.len() {
        for c in cg.poll() {
            got.insert(c.pos, c);
        }
        assert!(
            start.elapsed() < Duration::from_secs(600),
            "pipeline stalled"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    got
}

// A dimension of a type with its own build height and a generator for it.
fn tall_world() -> (u8, Arc<WorldGenerator>) {
    let mut json = dims::type_of(dims::OVERWORLD).json.clone();
    json["min_y"] = (-128).into();
    json["height"] = 512.into();
    json["logical_height"] = 512.into();
    let ty = dims::add_type("chunkgen_test:deep_type", json, Vec::new());
    let id = dims::register("chunkgen_test:deep", ty.key).unwrap();
    let g = cached_generator("chunkgen_test:deep", || {
        let source = BiomeSource::MultiNoise(ParameterList::preset("overworld")?);
        let settings = NoiseGeneratorSettings::load("overworld")?;
        WorldGenerator::custom(Dimension::Overworld, 99, settings, source, (-128, 512))
    })
    .unwrap();
    (id, g)
}

#[test]
fn tall_worlds_generate_light_save_and_load_over_their_height() {
    let (dim, g) = tall_world();
    let dir = std::env::temp_dir().join(format!("magnetite-tall-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let want: Vec<ChunkPos> = (-1..=1)
        .flat_map(|z| (-1..=1).map(move |x| ChunkPos::new(x, z)))
        .collect();
    let bedrock = magnetite_data::blocks::default_state("minecraft:bedrock").unwrap();
    let first = {
        let storage = Arc::new(ChunkStorage::open(&dir, Compression::Zlib));
        let cg = ChunkGen::with_generator(g.clone(), 2, dim).unwrap();
        cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        let got = deliver(&cg, &want);
        for c in got.values() {
            assert_eq!((c.min_y(), c.height(), c.dim), (-128, 512, dim));
            assert_eq!(c.light.sections(), 34);
            assert!(c.light.lit && c.light.sources.len() == 256);
            assert_eq!(c.block(4, -64, 4), bedrock);
            assert_eq!(c.block(4, -100, 4), 0);
            // Open sky reaches the extra light section above the top.
            assert_eq!(c.light.sky_at(4, 384, 4), 15);
            storage.save_chunk(snapshot(c, 0));
            cg.release(c);
        }
        cg.finish(&mut ());
        storage.close();
        got
    };
    // A second session reads the saved chunks back over the same height.
    let storage = Arc::new(ChunkStorage::open(&dir, Compression::Zlib));
    let cg = ChunkGen::with_generator(g, 2, dim).unwrap();
    cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
    let again = deliver(&cg, &want);
    for (p, c) in &again {
        let old = &first[p];
        assert_eq!((c.min_y(), c.sections.len()), (-128, 32));
        for y in [-128, -64, -63, 0, 100, 383] {
            assert_eq!(c.block(9, y, 9), old.block(9, y, 9), "{p:?} at {y}");
        }
        assert_eq!(c.light.block_at(9, 20, 9), old.light.block_at(9, 20, 9));
    }
    // Neighbours were saved as generation state or finished chunks waiting for light.
    let ring = deliver(&cg, &[ChunkPos::new(2, 0), ChunkPos::new(-2, 1)]);
    for c in ring.values() {
        assert_eq!((c.min_y(), c.sections.len()), (-128, 32), "{:?}", c.pos);
        assert_eq!(c.light.sections(), 34);
        assert_eq!(c.block(4, -64, 4), bedrock);
    }
    cg.finish(&mut ());
    storage.close();
    let _ = std::fs::remove_dir_all(&dir);
}
