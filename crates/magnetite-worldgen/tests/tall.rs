// Generation in dimensions taller or shorter than the overworld, with the noise range like vanilla.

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
        // Like WorldGenerationContext the noise starts at the higher of both bottoms.
        assert!(col[..64].iter().all(|&s| s == 0), "air below the noise");
        assert_eq!(col[64], bedrock, "bedrock floor at y -64");
        assert!(col[448..].iter().all(|&s| s == 0), "air above the noise");
    }
    // Terrain matches the vanilla overworld in the shared range, while features may differ deeper.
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
fn deep_noise_settings_fill_down_to_the_new_bottom() {
    let deep = generator(overworld_noise(-128, 512), -128, 512);
    let c = deep.generate_full(ChunkPos::new(-4, 1));
    let (bedrock, air) = (state("minecraft:bedrock"), 0);
    let mut solid = 0;
    for x in 0..16 {
        for z in 0..16 {
            assert_eq!(c.block(x, -128, z), bedrock, "bedrock at the bottom");
            solid += (-127..-80).filter(|&y| c.block(x, y, z) != air).count();
        }
    }
    assert!(solid > 256 * 20, "stone below the overworld floor, {solid}");
}

#[test]
fn a_short_world_cuts_the_noise_to_its_build_height() {
    let low = generator(overworld_noise(-64, 384), 0, 256);
    let c = low.generate_full(ChunkPos::new(5, -2));
    assert_eq!((c.min_y(), c.height(), c.sections.len()), (0, 256, 16));
    let bedrock = state("minecraft:bedrock");
    let mut floor = 0;
    for x in 0..16 {
        for z in 0..16 {
            // Caves may open at the new bottom, the rest of it is bedrock.
            floor += usize::from(c.block(x, 0, z) == bedrock);
            assert_eq!(c.block(x, -1, z), 0);
        }
    }
    assert!(floor > 128, "bedrock floor at y 0, {floor}");
    let t = low.terrain_chunk(ChunkPos::new(5, -2));
    assert_eq!((t.blocks.blocks.min_y, t.blocks.blocks.height), (0, 256));
    assert_eq!(t.biomes.len(), 256 / 4 * 16);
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
