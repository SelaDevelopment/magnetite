#![doc = "Vanilla compatible region files, chunk data and background world IO for Magnetite."]

mod chunk;
mod io;
mod lz4;
mod region;
mod storage;

pub use chunk::{
    ChunkError, ChunkSnapshot, DATA_VERSION, ProtoContent, ProtoData, Stage, biomes_tag,
    block_states_tag, read_chunk, read_chunk_in, read_proto, snapshot, snapshot_owned, stage_of,
    write_proto,
};
pub use io::{IoWorker, Savable};
pub use region::{Compression, RegionFile};
pub use storage::{RegionStorage, set_sync_writes};

use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use std::io::Result;
use std::path::Path;
use std::sync::Arc;

/// Saved data of one dimension, chunks and entities in separate region folders like vanilla.
pub struct ChunkStorage {
    region: IoWorker,
    entities: IoWorker,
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
        }
    }

    /// Queues a finished chunk.
    pub fn save_chunk(&self, snapshot: ChunkSnapshot) {
        let p = snapshot.pos();
        self.region.store(p.x, p.z, Arc::new(snapshot));
    }

    /// Queues saved NBT for a chunk, used for chunks that are still generating.
    pub fn save_raw(&self, pos: ChunkPos, tag: Compound) {
        self.region.store(pos.x, pos.z, Arc::new(tag));
    }

    /// True if a chunk is saved, found without reading its data.
    pub fn exists(&self, pos: ChunkPos) -> bool {
        self.region.contains(pos.x, pos.z)
    }

    /// Reads the saved NBT of a chunk.
    pub fn load_raw(&self, pos: ChunkPos) -> Result<Option<Compound>> {
        self.region.load(pos.x, pos.z)
    }

    /// Queues the entities of a chunk, or removes the file entry for none.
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
        let Some(tag) = self.entities.load(pos.x, pos.z)? else {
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
