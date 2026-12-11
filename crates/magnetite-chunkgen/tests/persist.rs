// A restart mid generation must not decorate any chunk twice or skip one.

use magnetite_anvil::{ChunkStorage, Compression, snapshot};
use magnetite_chunkgen::ChunkGen;
use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::Dimension;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

const SEED: i64 = 424242;

fn deliver(cg: &ChunkGen, want: &[ChunkPos]) -> HashMap<ChunkPos, Chunk> {
    for &p in want {
        cg.request(p);
    }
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

fn count(chunk: &Chunk, state: u32) -> usize {
    chunk
        .sections
        .iter()
        .map(|s| (0..4096).filter(|&i| s.blocks.get(i) == state).count())
        .sum()
}

#[test]
fn restart_in_the_middle_of_generation_decorates_each_chunk_once() {
    let dir = std::env::temp_dir().join(format!("magnetite-persist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let far = [ChunkPos::new(2, 0), ChunkPos::new(0, 2)];

    // First session generates around the origin and saves like the game does.
    let first = {
        let storage = Arc::new(ChunkStorage::open(&dir, Compression::Zlib));
        let cg = ChunkGen::new(Dimension::Overworld, SEED, 4).unwrap();
        cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        let got = deliver(&cg, &[ChunkPos::new(0, 0)]);
        for c in got.values() {
            storage.save_chunk(snapshot(c, 0));
            cg.release(c);
        }
        cg.finish();
        storage.close();
        (cg.decorated(), cg.decoration_jobs())
    };
    let on_disk = {
        let storage = ChunkStorage::open(&dir, Compression::Zlib);
        let n = storage.list_chunks().len();
        storage.close();
        n
    };
    assert!(on_disk > 9, "frontier saved, {on_disk} chunks on disk");

    // Second session continues from the saved state.
    let (resumed, resumed_jobs, resumed_chunks) = {
        let storage = Arc::new(ChunkStorage::open(&dir, Compression::Zlib));
        let cg = ChunkGen::new(Dimension::Overworld, SEED, 4).unwrap();
        cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
        let got = deliver(&cg, &far);
        cg.finish();
        storage.close();
        (cg.decorated(), cg.decoration_jobs(), got)
    };

    // A fresh generator makes the same chunks in one go.
    let (straight, straight_jobs, straight_chunks) = {
        let cg = ChunkGen::new(Dimension::Overworld, SEED, 4).unwrap();
        let got = deliver(&cg, &far);
        (cg.decorated(), cg.decoration_jobs(), got)
    };

    println!(
        "first session decorated {}, second ran {} more, a straight run decorates {}",
        first.1, resumed_jobs, straight_jobs
    );
    assert_eq!(
        first.0.len(),
        first.1,
        "first session decorates each chunk once"
    );
    let needed = straight.iter().filter(|p| !first.0.contains(p)).count();
    assert_eq!(
        resumed_jobs, needed,
        "exactly the chunks not decorated before are decorated now"
    );
    for p in &straight {
        assert!(
            first.0.contains(p) || resumed.contains(p),
            "{p:?} was never decorated"
        );
    }
    // Trees and ore make roughly the same amount of blocks either way.
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap();
    for p in far {
        let (a, b) = (
            count(&resumed_chunks[&p], stone),
            count(&straight_chunks[&p], stone),
        );
        assert!(
            a.abs_diff(b) * 20 < b,
            "{p:?} has {a} stone blocks, a straight run {b}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// Writes Nether chunks around a fortress for vanilla to load, into MAGNETITE_NETHER_INTO.
#[test]
fn nether_chunks_for_vanilla() {
    let Ok(into) = std::env::var("MAGNETITE_NETHER_INTO") else {
        println!("MAGNETITE_NETHER_INTO is not set, skipping");
        return;
    };
    let storage = Arc::new(ChunkStorage::open(
        std::path::Path::new(&into),
        Compression::Zlib,
    ));
    let cg = ChunkGen::new(Dimension::Nether, 12345, 4).unwrap();
    cg.set_storage(storage.clone(), Arc::new(AtomicI64::new(0)));
    let want: Vec<ChunkPos> = (6..=8)
        .flat_map(|x| (41..=43).map(move |z| ChunkPos::new(x, z)))
        .collect();
    let got = deliver(&cg, &want);
    for mut c in got.into_values() {
        c.dim = 1;
        storage.save_chunk(snapshot(&c, 0));
        cg.release(&c);
    }
    cg.finish();
    storage.close();
}
