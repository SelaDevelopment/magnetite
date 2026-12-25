// Generation in dimensions taller or shorter than the overworld.

use magnetite_world::ChunkPos;
use magnetite_worldgen::biome::BiomeSource;
use magnetite_worldgen::settings::NoiseGeneratorSettings;
use magnetite_worldgen::{Dimension, WorldGenerator};
use serde_json::json;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap()
}

fn overworld_noise(min_y: i32, height: i32) -> NoiseGeneratorSettings {
    let mut v = magnetite_data::files::data_json("worldgen/noise_settings/overworld.json").unwrap();
    v["noise"]["min_y"] = json!(min_y);
    v["noise"]["height"] = json!(height);
    NoiseGeneratorSettings::from_json("tall_test:noise", &v).unwrap()
}

fn generator(settings: NoiseGeneratorSettings, min_y: i32, height: i32) -> WorldGenerator {
    let source = BiomeSource::from_json(
        &json!({"type": "minecraft:multi_noise", "preset": "minecraft:overworld"}),
    )
    .unwrap();
    WorldGenerator::custom(
        Dimension::Overworld,
        12345,
        settings,
        source,
        (min_y, height),
    )
    .unwrap()
}

// Blocks of a column from the bottom up.
fn column(c: &magnetite_world::Chunk, x: usize, z: usize) -> Vec<u32> {
    (c.min_y()..=c.max_y()).map(|y| c.block(x, y, z)).collect()
}

#[test]
fn a_tall_world_with_overworld_noise_keeps_terrain_in_the_noise_range() {
    let deep = generator(overworld_noise(-64, 384), -128, 512);
    let c = deep.generate_full(ChunkPos::new(2, 3));
    assert_eq!((c.min_y(), c.height(), c.sections.len()), (-128, 512, 32));
    let bedrock = state("minecraft:bedrock");
    for (x, z) in [(0, 0), (7, 9), (15, 15)] {
        let col = column(&c, x, z);
        // The noise starts at the higher of both bottoms.
        assert!(col[..64].iter().all(|&s| s == 0), "air below the noise");
        assert_eq!(col[64], bedrock, "bedrock floor at y -64");
        assert!(col[448..].iter().all(|&s| s == 0), "air above the noise");
    }
    // Terrain matches the vanilla overworld in the shared range.
    let ow = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    let (t, v) = (
        deep.generate_terrain(ChunkPos::new(2, 3)),
        ow.generate_terrain(ChunkPos::new(2, 3)),
    );
    for x in 0..16 {
        for z in 0..16 {
            assert_eq!(column(&t, x, z)[64..448], column(&v, x, z)[..]);
        }
    }
}

#[test]
fn noise_settings_outside_vanilla_limits_are_refused() {
    let mut v = magnetite_data::files::data_json("worldgen/noise_settings/overworld.json").unwrap();
    v["noise"]["min_y"] = json!(-72);
    assert!(NoiseGeneratorSettings::from_json("tall_test:bad", &v).is_err());
    v["noise"]["min_y"] = json!(1024);
    v["noise"]["height"] = json!(1024);
    assert!(NoiseGeneratorSettings::from_json("tall_test:bad", &v).is_err());
}
