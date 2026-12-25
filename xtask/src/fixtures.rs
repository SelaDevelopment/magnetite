// The vanilla comparison files the oracle tests read.

use crate::{gradle, oracle_tool, root, roundtrip};
use anyhow::{Context, Result, anyhow, bail};
use std::fs;
use std::path::Path;
use std::time::Instant;

// The world seeds of the shared test list.
const SEEDS: [i64; 3] = [0, 12345, -7242911342975122821];

// The upgrade of old chunks runs a vanilla world that ends its process.
const RETRO: ([&str; 3], u32) = (["RetroDump", "12345", "999"], 30);

const LIGHT_CHUNKS: &str = "0,0;-140,28;-16,16;-24,-14;-26,48;20,32;34,40;4,-4";

// Adds one dump with a rough cost in seconds.
fn add(list: &mut Vec<(u32, String)>, cost: u32, dump: String) {
    list.push((cost, dump));
}

// Every dump with the arguments that make the files the tests name.
fn dumps() -> Vec<(u32, String)> {
    let mut l = Vec::new();
    for tool in ["LootDump", "PathDump"] {
        add(&mut l, 2, tool.into());
    }
    for seed in SEEDS {
        add(&mut l, 2, format!("StructureDump overworld {seed} 32"));
    }
    for seed in SEEDS.into_iter().chain([1, 2, 4]) {
        let world = format!("FeatureDump end {seed}");
        add(&mut l, 2, world.clone());
        // Seed four is only compared without structures.
        if seed != 4 {
            add(&mut l, 4, format!("{world} structs:end_city:128:8"));
        }
    }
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

// Spreads the dumps over processes of about equal length.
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

// Runs the dumps listed in a file in one process.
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
