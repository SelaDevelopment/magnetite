// Superflat worlds keep their structures, lakes and features.

use magnetite_data::blocks::default_state;
use magnetite_world::ChunkPos;
use magnetite_worldgen::biome::{Biome, BiomeSource};
use magnetite_worldgen::flat::FlatSettings;
use magnetite_worldgen::generator::{Dimension, HeightmapKind, WorldGenerator};
use magnetite_worldgen::structure::{StructureGenerator, placement};

fn state(name: &str) -> u32 {
    default_state(name).expect("block")
}

fn plains(layers: &[&str]) -> FlatSettings {
    FlatSettings {
        layers: layers.iter().map(|n| state(n)).collect(),
        biome: magnetite_world::biome_id("minecraft:plains"),
        sets: Some(Vec::new()),
        ..Default::default()
    }
}

const CLASSIC: &[&str] = &["bedrock", "dirt", "dirt", "grass_block"];

fn world(seed: i64, flat: FlatSettings) -> WorldGenerator {
    let source = BiomeSource::Fixed(Biome::named("minecraft:plains"));
    WorldGenerator::superflat(Dimension::Overworld, seed, source, (-64, 384), flat)
        .expect("generator")
}

fn only(sets: &[&str]) -> Option<Vec<String>> {
    Some(sets.iter().map(|s| (*s).to_owned()).collect())
}

#[test]
fn bare_layers_are_told_apart_from_worlds_with_more() {
    let bare = plains(CLASSIC);
    assert!(bare.only_layers(true));
    let lakes = FlatSettings {
        lakes: true,
        ..bare.clone()
    };
    assert!(!lakes.only_layers(false));
    let all = FlatSettings {
        sets: None,
        ..bare.clone()
    };
    assert!(!all.only_layers(true) && all.only_layers(false));
    // Cities of the end never fit plains.
    let wrong = FlatSettings {
        sets: only(&["end_cities"]),
        ..bare.clone()
    };
    assert!(wrong.only_layers(true));
    let empty = FlatSettings {
        layers: vec![0; 4],
        features: true,
        ..bare
    };
    assert!(empty.only_layers(true), "an empty world grows nothing");
}

#[test]
fn villages_stand_on_the_layers_and_rings_ignore_the_seed() {
    let flat = FlatSettings {
        sets: only(&["minecraft:villages", "strongholds"]),
        ..plains(CLASSIC)
    };
    let (a, b) = (world(1, flat.clone()), world(99, flat));
    assert_eq!(a.base_height(5, 5, HeightmapKind::WorldSurfaceWg), -60);
    let sg = StructureGenerator::new(&a);
    let defs = sg.defs();
    let sets: Vec<&str> = sg
        .active_sets()
        .iter()
        .map(|&i| defs.sets[i].id.as_str())
        .collect();
    assert_eq!(sets, ["minecraft:strongholds", "minecraft:villages"]);
    assert!(!sg.ring_positions().is_empty());
    let other = StructureGenerator::new(&b);
    assert_eq!(sg.ring_positions(), other.ring_positions());

    let wanted = ["minecraft:village_plains".to_owned()];
    let (at, _) = placement::locate(&sg, &wanted, [0, 0, 0], 20, &mut |_, _, _| true)
        .expect("a village nearby");
    let pos = ChunkPos::new(at[0] >> 4, at[2] >> 4);
    let chunk = a.generate_full(pos);
    let built = (0..256).filter(|c| {
        let (x, z) = (c & 15, c >> 4);
        (-61..-40).any(|y| {
            let s = chunk.block(x, y, z);
            s != 0 && s != state("grass_block")
        })
    });
    assert!(built.count() > 0, "the village has blocks on the ground");
}

#[test]
fn thin_layers_come_after_the_decoration() {
    let layers = ["bedrock", "dirt", "snow", "stone", "short_grass"];
    let g = world(3, plains(&layers));
    let terrain = g.generate_terrain(ChunkPos::new(0, 0));
    assert_eq!(terrain.block(4, -62, 4), 0, "the snow waits");
    assert_eq!(g.base_height(4, 4, HeightmapKind::WorldSurfaceWg), -60);
    let full = g.generate_full(ChunkPos::new(0, 0));
    for (i, name) in (0..).zip(layers) {
        assert_eq!(full.block(4, -64 + i, 9), state(name), "{name}");
    }
}

#[test]
fn features_of_the_biome_and_lakes_need_their_switch() {
    let grown = |flat: FlatSettings| {
        let g = world(7, flat);
        let sum = |i| {
            let chunk = g.generate_full(ChunkPos::new(i, 0));
            let cells = (0..256).filter(|c| chunk.block(c & 15, -60, c >> 4) != 0);
            cells.count()
        };
        (0..6).map(sum).sum::<usize>()
    };
    let bare = plains(CLASSIC);
    assert_eq!(grown(bare.clone()), 0);
    let features = FlatSettings {
        features: true,
        ..bare.clone()
    };
    assert!(grown(features) > 0, "grass and flowers grow");
    let order = |flat: FlatSettings| {
        let g = world(7, flat);
        let steps = &g.feature_order().expect("order").steps;
        steps.iter().map(|s| s.features.len()).sum::<usize>()
    };
    assert_eq!(order(bare.clone()), 0);
    let lakes = FlatSettings {
        lakes: true,
        ..bare
    };
    assert_eq!(order(lakes), 2);
}
