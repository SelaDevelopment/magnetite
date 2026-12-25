#![doc = "Vanilla compatible region files, chunk data and background world IO for Magnetite."]

mod chunk;
pub mod files;
mod io;
mod lz4;
mod region;
mod storage;
mod upgrade;

pub use chunk::{
    BelowZero, BiomeUpgrade, BlendingInfo, ChunkError, ChunkSnapshot, DATA_VERSION, HeldOld,
    OldChunkData, ProtoContent, ProtoData, SavedStructures, Stage, below_zero_of, biomes_tag,
    blending_of, block_entity_from, block_entity_tag, block_states_tag, corner_biomes,
    is_blending_old, is_upgrading, noise_biomes_of, read_chunk, read_chunk_in, read_old,
    read_proto, saved_structures, set_blend_heights, snapshot, snapshot_owned, stage_of,
    write_proto,
};
pub use io::{IoWorker, Savable};
pub use region::{Compression, RegionFile};
pub use storage::{RegionStorage, set_sync_writes};
pub use upgrade::{DropListener, is_ancient, on_dropped, upgrade_chunk};

use magnetite_nbt::{Compound, Tag};
use magnetite_world::{ChunkPos, ColumnBiomes};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::{ErrorKind, Result};
use std::path::Path;
use std::sync::{Arc, OnceLock};

// Regions whose old chunk bits are kept.
const OLD_REGION_CACHE: usize = 1024;

// One bit per chunk of a region.
type Bits = [u64; 16];

// What the saved chunks of a region tell the generator about the chunks around them.
#[derive(Clone, Copy, Default)]
struct RegionScan {
    // Chunks an older version made before blending.
    old: Bits,
    // Chunks whose structure starts come from their save.
    structures: Bits,
    // The ones of those with a start.
    starts: Bits,
    // Chunks whose features step ran.
    decorated: Bits,
}

fn set_bit(bits: &mut Bits, i: usize) {
    bits[i >> 6] |= 1 << (i & 63);
}

fn has_bit(bits: &Bits, i: usize) -> bool {
    bits[i >> 6] >> (i & 63) & 1 != 0
}

// Place of a chunk in the bits of its region.
fn bit_of(x: i32, z: i32) -> usize {
    ((z & 31) * 32 + (x & 31)) as usize
}

type ScanCell = Arc<OnceLock<RegionScan>>;

/// Saved data of one dimension.
pub struct ChunkStorage {
    region: IoWorker,
    entities: IoWorker,
    // Copies of chunks nothing here can read.
    unread: RegionStorage,
    // Regions scanned for chunks of older versions and saved structures.
    scans: Mutex<HashMap<(i32, i32), ScanCell>>,
    // Block biomes of the chunks the game holds.
    loaded: Mutex<HashMap<ChunkPos, Arc<ColumnBiomes>>>,
    // Blocks of held chunks from before blending with the edit count they were copied at.
    held_old: Mutex<HashMap<ChunkPos, (u64, Arc<HeldOld>)>>,
}

impl ChunkStorage {
    /// Opens the region and entities folders of a dimension folder.
    pub fn open(dimension_dir: &Path, compression: Compression) -> Self {
        Self {
            region: IoWorker::new(
                RegionStorage::new(dimension_dir.join("region"), compression),
                "region",
            ),
            entities: IoWorker::new(
                RegionStorage::new(dimension_dir.join("entities"), compression),
                "entities",
            ),
            unread: RegionStorage::new(dimension_dir.join("unreadable_chunks"), compression),
            scans: Mutex::new(HashMap::new()),
            loaded: Mutex::new(HashMap::new()),
            held_old: Mutex::new(HashMap::new()),
        }
    }

    // The scan of a region.
    fn region_scan(&self, rx: i32, rz: i32) -> RegionScan {
        let cell = {
            let mut map = self.scans.lock();
            if map.len() >= OLD_REGION_CACHE && !map.contains_key(&(rx, rz)) {
                map.clear();
            }
            map.entry((rx, rz)).or_default().clone()
        };
        *cell.get_or_init(|| {
            let mut scan = RegionScan::default();
            for i in 0..1024 {
                let (x, z) = (rx * 32 + (i & 31), rz * 32 + (i >> 5));
                if !self.region.contains(x, z) {
                    continue;
                }
                let Ok(Some(tag)) = self.region.load(x, z) else {
                    continue;
                };
                let bit = bit_of(x, z);
                if is_blending_old(&tag) {
                    set_bit(&mut scan.old, bit);
                }
                if matches!(stage_of(&tag), Some(Stage::Full | Stage::Decorated)) {
                    set_bit(&mut scan.decorated, bit);
                }
                if let Some(s) = saved_structures(&tag) {
                    set_bit(&mut scan.structures, bit);
                    if s.rerun || s.has_starts() {
                        set_bit(&mut scan.starts, bit);
                    }
                }
            }
            scan
        })
    }

    /// True when the eight chunks around a position were saved with their features.
    pub fn is_surrounded(&self, pos: ChunkPos) -> bool {
        (-1..=1).all(|dx| {
            (-1..=1).all(|dz| {
                let (x, z) = (pos.x + dx, pos.z + dz);
                has_bit(&self.region_scan(x >> 5, z >> 5).decorated, bit_of(x, z))
            })
        })
    }

    /// Structure data a saved chunk brings.
    pub fn saved_structures(&self, pos: ChunkPos) -> Option<SavedStructures> {
        if !self.exists(pos) {
            return None;
        }
        let scan = self.region_scan(pos.x >> 5, pos.z >> 5);
        let bit = bit_of(pos.x, pos.z);
        if !has_bit(&scan.structures, bit) {
            return None;
        }
        // Most chunks have no start.
        if !has_bit(&scan.starts, bit) {
            return Some(SavedStructures::default());
        }
        saved_structures(&self.load_raw(pos).ok()??)
    }

    /// True when a chunk in the square range around a position was saved by a version before blending.
    pub fn is_old_chunk_around(&self, pos: ChunkPos, range: i32) -> bool {
        let (x0, x1, z0, z1) = (pos.x - range, pos.x + range, pos.z - range, pos.z + range);
        for rx in x0 >> 5..=x1 >> 5 {
            for rz in z0 >> 5..=z1 >> 5 {
                let bits = self.region_scan(rx, rz).old;
                if bits.iter().all(|&b| b == 0) {
                    continue;
                }
                for x in x0.max(rx * 32)..=x1.min(rx * 32 + 31) {
                    for z in z0.max(rz * 32)..=z1.min(rz * 32 + 31) {
                        if has_bit(&bits, bit_of(x, z)) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Notes the block biomes of a chunk the game holds.
    pub fn set_loaded_biomes(&self, pos: ChunkPos, biomes: Option<ColumnBiomes>) {
        let mut map = self.loaded.lock();
        match biomes {
            Some(b) => {
                map.insert(pos, Arc::new(b));
            }
            None => {
                map.remove(&pos);
            }
        }
    }

    /// Block biomes of a chunk the game holds.
    pub fn loaded_biomes(&self, pos: ChunkPos) -> Option<Arc<ColumnBiomes>> {
        self.loaded.lock().get(&pos).cloned()
    }

    /// Notes the current blocks of a held chunk from before blending with its edit count.
    pub fn set_held_old(&self, pos: ChunkPos, held: Option<(u64, Arc<HeldOld>)>) {
        let mut map = self.held_old.lock();
        match held {
            Some(h) => {
                map.insert(pos, h);
            }
            None => {
                map.remove(&pos);
            }
        }
    }

    /// Blocks of a held chunk from before blending as the game last noted them.
    pub fn held_old(&self, pos: ChunkPos) -> Option<Arc<HeldOld>> {
        self.held_old.lock().get(&pos).map(|h| h.1.clone())
    }

    /// Held chunks from before blending with the edit count their blocks were noted at.
    pub fn held_old_list(&self) -> Vec<(ChunkPos, u64)> {
        self.held_old
            .lock()
            .iter()
            .map(|(p, h)| (*p, h.0))
            .collect()
    }

    /// Noise biomes vanilla reads from a neighbour when it upgrades biomes.
    pub fn neighbour_noise_biomes(
        &self,
        pos: ChunkPos,
        min_y: i32,
        height: i32,
    ) -> Option<Vec<u32>> {
        if let Some(b) = self.loaded_biomes(pos) {
            return Some(corner_biomes(&b, min_y, height));
        }
        if !self.exists(pos) {
            return None;
        }
        self.load_raw(pos)
            .ok()
            .flatten()
            .and_then(|t| noise_biomes_of(&t, min_y, height))
    }

    /// Queues a finished chunk.
    pub fn save_chunk(&self, snapshot: ChunkSnapshot) {
        let p = snapshot.pos();
        self.region.store(p.x, p.z, Arc::new(snapshot));
    }

    /// Queues saved NBT for a chunk.
    pub fn save_raw(&self, pos: ChunkPos, tag: Compound) {
        self.region.store(pos.x, pos.z, Arc::new(tag));
    }

    /// True if a chunk is saved.
    pub fn exists(&self, pos: ChunkPos) -> bool {
        self.region.contains(pos.x, pos.z)
    }

    /// Reads the saved NBT of a chunk.
    pub fn load_raw(&self, pos: ChunkPos) -> Result<Option<Compound>> {
        let read = self.region.load(pos.x, pos.z);
        match &read {
            Err(e) => self.protect(&self.region, "chunk", pos, e),
            Ok(None) => self.trust(pos),
            Ok(Some(_)) => {}
        }
        read
    }

    /// The game goes on with the saved chunk so its saves count again.
    pub fn trust(&self, pos: ChunkPos) {
        if !self.loaded.lock().contains_key(&pos) {
            self.region.release(pos.x, pos.z);
        }
    }

    // Keeps saved data that could not be read from being replaced.
    fn protect(&self, worker: &IoWorker, what: &str, pos: ChunkPos, e: &std::io::Error) {
        let (x, z) = (pos.x, pos.z);
        // What the game holds is newer than the file.
        if self.loaded.lock().contains_key(&pos) || !worker.hold(x, z) {
            return;
        }
        if files::is_damage(e) || e.kind() == ErrorKind::NotFound {
            let kept = self.unread.dir().join(format!("{what}.{x}.{z}.damaged"));
            let copied = worker
                .storage()
                .stored(x, z)
                .and_then(|bytes| files::replace(&kept, &bytes));
            if copied.is_ok() {
                worker.release(x, z);
                tracing::error!(
                    "the saved {what} {x} {z} is damaged, a copy is kept in {}: {e}",
                    kept.display()
                );
                return;
            }
        }
        tracing::error!(
            "the saved {what} {x} {z} could not be read and stays as it is, changes there are not saved until it loads again: {e}"
        );
    }

    /// Keeps a copy of a chunk nothing here can read. A new one may take its place.
    pub fn set_aside(&self, pos: ChunkPos, tag: &Compound) {
        let dir = self.unread.dir().display();
        let (x, z) = (pos.x, pos.z);
        self.trust(pos);
        if self.unread.contains(x, z) {
            return;
        }
        match self.unread.write(x, z, Some(tag)) {
            Ok(()) => tracing::warn!("the saved chunk {x} {z} is kept in {dir}"),
            Err(e) => tracing::error!("the saved chunk {x} {z} could not be kept in {dir}: {e}"),
        }
    }

    /// Queues the entities of a chunk.
    pub fn save_entities(&self, pos: ChunkPos, entities: Vec<Compound>) {
        if entities.is_empty() {
            self.entities.remove(pos.x, pos.z);
            return;
        }
        let mut tag = Compound::new();
        tag.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
        tag.insert("Position".into(), Tag::IntArray(vec![pos.x, pos.z]));
        tag.insert(
            "Entities".into(),
            Tag::List(entities.into_iter().map(Tag::Compound).collect()),
        );
        self.entities.store(pos.x, pos.z, Arc::new(tag));
    }

    /// Reads the saved entities of a chunk.
    pub fn load_entities(&self, pos: ChunkPos) -> Result<Vec<Compound>> {
        let read = self.entities.load(pos.x, pos.z);
        match &read {
            Err(e) => self.protect(&self.entities, "entities", pos, e),
            Ok(_) if !self.loaded.lock().contains_key(&pos) => {
                self.entities.release(pos.x, pos.z);
            }
            Ok(_) => {}
        }
        let Some(tag) = read? else {
            return Ok(Vec::new());
        };
        Ok(match tag.get("Entities") {
            Some(Tag::List(l)) => l.iter().filter_map(|t| t.as_compound().cloned()).collect(),
            _ => Vec::new(),
        })
    }

    /// Positions of every stored chunk.
    pub fn list_chunks(&self) -> Vec<ChunkPos> {
        self.region
            .storage()
            .list()
            .into_iter()
            .map(|(x, z)| ChunkPos::new(x, z))
            .collect()
    }

    /// Writes saved chunks waiting for the IO threads.
    pub fn pending(&self) -> usize {
        self.region.pending() + self.entities.pending()
    }

    /// Waits until everything queued is on disk.
    pub fn flush(&self) {
        self.region.flush();
        self.entities.flush();
    }

    /// Flushes and stops the IO threads.
    pub fn close(&self) {
        self.region.close();
        self.entities.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_world::Chunk;

    #[test]
    fn data_that_does_not_read_is_never_lost() {
        let dir = std::env::temp_dir().join(format!("magnetite-never-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pos = ChunkPos::new(3, 4);
        let tag = |v: i32| magnetite_nbt::compound! { "v" => v };
        let storage = ChunkStorage::open(&dir, Compression::None);
        storage.save_raw(pos, tag(1));
        storage.close();
        drop(storage);
        // Damaged bytes are copied and then replaced.
        let file = dir.join("region/r.0.0.mca");
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[2 * 4096 + 5..2 * 4096 + 9].fill(0xff);
        std::fs::write(&file, &bytes).unwrap();
        let storage = ChunkStorage::open(&dir, Compression::None);
        assert!(storage.load_raw(pos).is_err());
        let kept = std::fs::read(dir.join("unreadable_chunks/chunk.3.4.damaged")).unwrap();
        assert_eq!(kept, bytes[2 * 4096..]);
        storage.save_raw(pos, tag(2));
        storage.flush();
        assert_eq!(storage.load_raw(pos).unwrap(), Some(tag(2)));
        // A file that does not open keeps what it holds.
        std::fs::create_dir_all(dir.join("entities/r.0.0.mca")).unwrap();
        assert!(storage.load_entities(pos).is_err());
        storage.save_entities(pos, vec![tag(3)]);
        assert_eq!(storage.entities.pending(), 0);
        std::fs::remove_dir(dir.join("entities/r.0.0.mca")).unwrap();
        assert!(storage.load_entities(pos).is_ok());
        storage.save_entities(pos, vec![tag(3)]);
        assert_eq!(storage.load_entities(pos).unwrap(), vec![tag(3)]);
        // A chunk that turns out to be new or lost is saved again.
        for (x, lost) in [(1, false), (2, true)] {
            let pos = ChunkPos::new(x * 32, 0);
            let region = dir.join(format!("region/r.{x}.0.mca"));
            std::fs::create_dir_all(&region).unwrap();
            assert!(storage.load_raw(pos).is_err());
            storage.save_raw(pos, tag(4));
            assert_eq!(storage.region.pending(), 0);
            std::fs::remove_dir(&region).unwrap();
            if lost {
                storage.set_aside(pos, &tag(5));
            } else {
                assert_eq!(storage.load_raw(pos).unwrap(), None);
            }
            storage.save_raw(pos, tag(4));
            storage.flush();
            assert_eq!(storage.load_raw(pos).unwrap(), Some(tag(4)));
        }
        storage.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_chunks_count_around_a_position_and_held_biomes_come_first() {
        let dir = std::env::temp_dir().join(format!("magnetite-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = ChunkStorage::open(&dir, Compression::Zlib);
        let plains = magnetite_world::biome_id("minecraft:plains");
        let desert = magnetite_world::biome_id("minecraft:desert");
        let mut old = Chunk::new(ChunkPos::new(31, 5), plains);
        let mut b = Compound::new();
        b.insert("min_section".into(), Tag::Int(-4));
        b.insert("max_section".into(), Tag::Int(20));
        old.meta.blending_data = Some(b);
        storage.save_chunk(snapshot(&old, 0));
        storage.save_chunk(snapshot(&Chunk::new(ChunkPos::new(40, 5), plains), 0));
        assert!(storage.is_old_chunk_around(ChunkPos::new(34, 5), 3));
        assert!(!storage.is_old_chunk_around(ChunkPos::new(35, 5), 3));
        assert!(!storage.is_old_chunk_around(ChunkPos::new(40, 5), 7));
        let (min_y, height) = (magnetite_world::MIN_Y, magnetite_world::HEIGHT);
        let saved = storage.neighbour_noise_biomes(ChunkPos::new(31, 5), min_y, height);
        assert!(saved.is_some_and(|n| n.iter().all(|&b| b == plains)));
        let held = ColumnBiomes::uniform(min_y, height, desert);
        storage.set_loaded_biomes(ChunkPos::new(31, 5), Some(held));
        let lent = storage.neighbour_noise_biomes(ChunkPos::new(31, 5), min_y, height);
        assert!(lent.is_some_and(|n| n.iter().all(|&b| b == desert)));
        storage.set_loaded_biomes(ChunkPos::new(31, 5), None);
        assert!(
            storage
                .neighbour_noise_biomes(ChunkPos::new(0, 0), min_y, height)
                .is_none()
        );
        storage.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_chunks_are_kept_once_in_their_own_folder() {
        let dir = std::env::temp_dir().join(format!("magnetite-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = ChunkStorage::open(&dir, Compression::Zlib);
        let mut old = Compound::new();
        old.insert("DataVersion".into(), Tag::Int(2730));
        old.insert("Level".into(), Tag::Compound(Compound::new()));
        assert!(is_ancient(&old));
        assert!(!is_ancient(&Compound::new()));
        let pos = ChunkPos::new(-3, 40);
        storage.set_aside(pos, &old);
        storage.set_aside(pos, &Compound::new());
        storage.close();
        let kept = RegionStorage::new(dir.join("unreadable_chunks"), Compression::Zlib);
        assert_eq!(kept.read(-3, 40).expect("a region"), Some(old));
        assert!(!storage.exists(pos));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
