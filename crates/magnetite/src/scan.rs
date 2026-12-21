// Read only passes over entities on the worker threads.

use crate::game::GameEntity;
use magnetite_entity::Store;
use magnetite_lattice::ChunkMap;
use magnetite_world::ChunkPos;
use rayon::prelude::*;

/// The entities and chunks of the active world.
#[derive(Clone, Copy)]
pub(crate) struct World<'a> {
    entities: &'a Store<GameEntity>,
    chunks: &'a ChunkMap,
}

impl<'a> World<'a> {
    /// Only for the tick thread between stages.
    pub fn new(entities: &'a Store<GameEntity>, chunks: &'a ChunkMap) -> Self {
        Self { entities, chunks }
    }

    /// Block state at a position.
    pub fn state(&self, p: [i32; 3]) -> u32 {
        match self.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4)) {
            // Safe because nothing writes chunks while a scan runs.
            Some(c) => unsafe { c.get() }.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize),
            None => 0,
        }
    }

    /// True when the chunk is loaded.
    pub fn chunk_loaded(&self, p: ChunkPos) -> bool {
        self.chunks.contains_key(&p)
    }

    /// An entity by id.
    pub fn entity(&self, id: i32) -> Option<&'a GameEntity> {
        // Safe because nothing writes entities while a scan runs.
        unsafe { self.entities.get_shared(id) }
    }

    /// The entity store.
    pub fn entities(&self) -> &'a Store<GameEntity> {
        self.entities
    }
}

/// True for an entity that did not tick and so feels nothing.
pub(crate) fn rests(e: &GameEntity, now: u64) -> bool {
    !e.is_player() && e.last_tick != now
}

/// Runs f for every id on the workers and keeps what it found in id order.
pub(crate) fn each<T: Send>(
    pool: &rayon::ThreadPool,
    ids: &[i32],
    f: impl Fn(i32) -> Option<T> + Sync,
) -> Vec<T> {
    pool.install(|| {
        ids.par_iter()
            .with_min_len(64)
            .filter_map(|&id| f(id))
            .collect()
    })
}
