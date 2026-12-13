// The vanilla comparison files the oracle tests read, made by the dump tools of the Java oracle.

use crate::{gradle, oracle_tool, root, roundtrip};
use anyhow::{Context, Result, anyhow, bail};
use std::fs;
use std::path::Path;
use std::time::Instant;

// The world seeds of the shared test list.
const SEEDS: [i64; 3] = [0, 12345, -7242911342975122821];

// Chunks the terrain dump covers, the other dumps pick their own.
const TERRAIN_CHUNKS: [(&str, &str); 3] = [
    ("overworld", include_str!("fixtures/chunks_overworld.txt")),
    ("nether", include_str!("fixtures/chunks_nether.txt")),
    ("end", include_str!("fixtures/chunks_end.txt")),
];

// The upgrade of old chunks runs a vanilla world that ends its process, so it gets its own, with a rough cost in seconds.
const RETRO: ([&str; 3], u32) = (["RetroDump", "12345", "999"], 30);

const LIGHT_CHUNKS: &str = "0,0;-140,28;-16,16;-24,-14;-26,48;20,32;34,40;4,-4";

// Biomes the forced desert well is tried in.
const WELL_BIOMES: &str = "desert,badlands,beach,plains,savanna,snowy_plains";

// Every overworld biome, one chunk of each is decorated.
const BIOMES: [&str; 57] = [
    "plains",
    "sunflower_plains",
    "snowy_plains",
    "ice_spikes",
    "desert",
    "swamp",
    "mangrove_swamp",
    "forest",
    "flower_forest",
    "birch_forest",
    "dark_forest",
    "pale_garden",
    "dappled_forest",
    "old_growth_birch_forest",
    "old_growth_pine_taiga",
    "old_growth_spruce_taiga",
    "taiga",
    "snowy_taiga",
    "savanna",
    "savanna_plateau",
    "windswept_hills",
    "windswept_gravelly_hills",
    "windswept_forest",
    "windswept_savanna",
    "jungle",
    "sparse_jungle",
    "bamboo_jungle",
    "badlands",
    "eroded_badlands",
    "wooded_badlands",
    "meadow",
    "cherry_grove",
    "grove",
    "snowy_slopes",
    "frozen_peaks",
    "jagged_peaks",
    "stony_peaks",
    "river",
    "frozen_river",
    "beach",
    "snowy_beach",
    "stony_shore",
    "warm_ocean",
    "lukewarm_ocean",
    "deep_lukewarm_ocean",
    "ocean",
    "deep_ocean",
    "cold_ocean",
    "deep_cold_ocean",
    "frozen_ocean",
    "deep_frozen_ocean",
    "mushroom_fields",
    "dripstone_caves",
    "lush_caves",
    "deep_dark",
    "sulfur_caves",
    "ice_caves",
];

// Overworld structures whose chunks are decorated with structures on.
const STRUCTURES: [&str; 29] = [
    "village_plains",
    "village_desert",
    "village_savanna",
    "village_snowy",
    "village_taiga",
    "pillager_outpost",
    "mineshaft",
    "mineshaft_mesa",
    "desert_pyramid",
    "jungle_pyramid",
    "swamp_hut",
    "igloo",
    "shipwreck",
    "shipwreck_beached",
    "ocean_ruin_cold",
    "ocean_ruin_warm",
    "ruined_portal",
    "ruined_portal_desert",
    "ruined_portal_jungle",
    "ruined_portal_swamp",
    "ruined_portal_mountain",
    "ruined_portal_ocean",
    "buried_treasure",
    "monument",
    "stronghold",
    "ancient_city",
    "trail_ruins",
    "trial_chambers",
    "mansion",
];

// Adds one dump with a rough cost in seconds, which only spreads the dumps over the processes.
fn add(list: &mut Vec<(u32, String)>, cost: u32, dump: String) {
    list.push((cost, dump));
}

// Every dump with the arguments that make the files the tests name.
fn dumps() -> Vec<(u32, String)> {
    let mut l = Vec::new();
    for tool in ["DensityDump", "NoiseDump", "RandomDump", "LootDump"] {
        add(&mut l, 2, tool.into());
    }
    for seed in SEEDS {
        for dim in ["overworld", "nether", "end"] {
            add(&mut l, 2, format!("TerrainDump {dim} {seed}"));
            add(&mut l, 3, format!("SurfaceDump {dim} {seed}"));
            add(&mut l, 2, format!("StructureDump {dim} {seed} 32"));
            add(&mut l, 4, format!("StructureDump {dim} {seed} 128"));
        }
    }
    features(&mut l);
    placements(&mut l);
    add(&mut l, 20, "BlendDump 12345 999".into());
    add(&mut l, 20, "BlendDump 12345 999 noise".into());
    for world in ["overworld 12345", "overworld 0", "nether 12345"] {
        add(&mut l, 5, format!("ChunkPacketDump {world}"));
    }
    add(&mut l, 30, format!("LightDump 12345 {LIGHT_CHUNKS}"));
    let caves = "LightDump 12345 biomes:minecraft:ice_caves";
    add(&mut l, 8, caves.into());
    l
}

fn features(l: &mut Vec<(u32, String)>) {
    let (biomes, structures) = (BIOMES.join(","), STRUCTURES.join(","));
    for seed in SEEDS {
        let world = format!("FeatureDump overworld {seed}");
        add(l, 15, world.clone());
        add(l, 5, format!("{world} force:desert_well:{WELL_BIOMES}"));
        add(l, 35, format!("{world} biomes:{biomes}"));
        add(l, 45, format!("{world} structs:{structures}:100:1"));
    }
    let nether = "fortress,bastion_remnant,nether_fossil,ruined_portal_nether";
    for seed in SEEDS.into_iter().chain([1, 2, 4]) {
        add(l, 6, format!("FeatureDump nether {seed}"));
        add(l, 2, format!("FeatureDump end {seed}"));
        // Seed four is only compared without structures.
        if seed != 4 {
            let world = format!("FeatureDump nether {seed}");
            add(l, 7, format!("{world} structs:{nether}:96:6"));
            let world = format!("FeatureDump end {seed}");
            add(l, 4, format!("{world} structs:end_city:128:8"));
        }
    }
}

fn placements(l: &mut Vec<(u32, String)>) {
    let mut place = |cost, args: String| add(l, cost, format!("StructurePlaceDump {args}"));
    for seed in SEEDS {
        place(16, format!("overworld {seed} 96"));
        place(5, format!("nether {seed} 96"));
        place(3, format!("end {seed} 96"));
        place(5, format!("overworld {seed} 96 stronghold"));
        for structure in [
            "mineshaft",
            "mineshaft_mesa",
            "desert_pyramid",
            "jungle_pyramid",
            "swamp_hut",
        ] {
            place(14, format!("overworld {seed} 192 {structure}"));
        }
    }
    place(14, "overworld 0 96 monument".into());
    place(14, "overworld 777 192 mineshaft".into());
    for seed in [1, 2, 4] {
        place(16, format!("overworld {seed} 192 mansion"));
    }
    place(5, "nether 0 96 fortress".into());
    place(5, "nether 12345 96 fortress".into());
    place(5, "nether 12345 96 ruined_portal_nether".into());
}

// Spreads the dumps over processes of about equal length, the longest ones first and the first one shorter.
fn lanes(jobs: usize) -> Vec<Vec<String>> {
    let mut all = dumps();
    all.sort_by_key(|d| std::cmp::Reverse(d.0));
    let mut lanes = vec![(0, Vec::new()); jobs.max(1)];
    lanes[0].0 = RETRO.1;
    for (cost, dump) in all {
        if let Some(lane) = lanes.iter_mut().min_by_key(|l| l.0) {
            lane.0 += cost;
            lane.1.push(dump);
        }
    }
    lanes.into_iter().map(|l| l.1).collect()
}

// Runs the dumps listed in a file in one process, which deletes the file once all of them ran.
fn run_lane(index: usize, file: &Path) -> Result<()> {
    oracle_tool(&["BatchDump", file.to_str().context("a path in UTF-8")?])?;
    if file.exists() {
        bail!(
            "a dump process stopped before the end of {}",
            file.display()
        );
    }
    if index == 0 {
        oracle_tool(&RETRO.0)?;
    }
    Ok(())
}

/// Writes every comparison file into generated/oracle.
pub fn write(jobs: usize) -> Result<()> {
    let start = Instant::now();
    let generated = root().join("generated");
    let worldgen = generated.join("oracle/worldgen");
    fs::create_dir_all(&worldgen)?;
    for (dim, chunks) in TERRAIN_CHUNKS {
        fs::write(worldgen.join(format!("chunks_{dim}.txt")), chunks)?;
    }
    gradle(":magnetite-oracle:installDist")?;
    let lists = generated.join("fixtures");
    fs::create_dir_all(&lists)?;
    let mut files = Vec::new();
    for (i, lane) in lanes(jobs).into_iter().enumerate() {
        let file = lists.join(format!("dumps_{i}.txt"));
        fs::write(&file, lane.join("\n"))?;
        files.push(file);
    }
    std::thread::scope(|s| {
        let running: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, f)| s.spawn(move || run_lane(i, f)))
            .collect();
        // Every process ends before the first failure is told.
        let done: Vec<Result<()>> = running
            .into_iter()
            .map(|r| r.join().unwrap_or_else(|_| Err(anyhow!("a dump stopped"))))
            .collect();
        done.into_iter().collect::<Result<()>>()
    })?;
    fs::remove_dir_all(&lists)?;
    gradle(":magnetite-oracle:run")?;
    roundtrip("main")?;
    eprintln!("wrote the fixtures in {} s", start.elapsed().as_secs());
    Ok(())
}
