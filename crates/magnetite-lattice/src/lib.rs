pub mod pool;
mod priority;
mod tile;

pub use pool::Pool;
pub use priority::{lower_thread, raise_tick_thread};
pub use tile::{HALO, TILE_CHUNKS, TilePos};

use magnetite_world::{Chunk, ChunkCell, ChunkPos};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// All loaded chunks of a world.
pub type ChunkMap = HashMap<ChunkPos, Box<ChunkCell>, ChunkBuild>;

/// Builds the hasher of chunk maps.
pub type ChunkBuild = std::hash::BuildHasherDefault<ChunkHasher>;

/// A fast hash of chunk positions.
#[derive(Default, Clone, Copy)]
pub struct ChunkHasher(u64);

impl ChunkHasher {
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for ChunkHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.add(u64::from(b));
        }
    }

    fn write_i32(&mut self, v: i32) {
        self.add(u64::from(v as u32));
    }
}

/// Returned when a tile touches a chunk outside its lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfLease(pub ChunkPos);

/// Work deferred to the commit phase with access to the whole world.
pub type Escape = Box<dyn FnOnce(&mut ChunkMap) + Send>;

/// Read only view of the chunks a lease covers.
#[derive(Clone, Copy)]
pub struct LeaseChunks<'a> {
    tile: TilePos,
    chunks: &'a ChunkMap,
}

impl<'a> LeaseChunks<'a> {
    /// The tile this lease belongs to.
    pub fn tile(&self) -> TilePos {
        self.tile
    }

    /// True if the chunk is inside the lease.
    pub fn covers(&self, pos: ChunkPos) -> bool {
        self.tile.lease_covers(pos)
    }

    /// # Safety
    pub unsafe fn chunk(&self, pos: ChunkPos) -> Result<Option<&'a Chunk>, OutOfLease> {
        // Shared chunk inside the lease.
        if !self.tile.lease_covers(pos) {
            return Err(OutOfLease(pos));
        }
        Ok(self.chunks.get(&pos).map(|c| unsafe { c.get() }))
    }
}

/// Exclusive access to one tile plus its halo during a color pass.
pub struct TileLease<'a> {
    tile: TilePos,
    chunks: &'a ChunkMap,
    escapes: Vec<Escape>,
}

impl<'a> TileLease<'a> {
    /// The tile this lease belongs to.
    pub fn tile(&self) -> TilePos {
        self.tile
    }

    /// True if the chunk is inside tile or halo.
    pub fn covers(&self, pos: ChunkPos) -> bool {
        self.tile.lease_covers(pos)
    }

    /// A read only view to hand to code that runs while this lease waits.
    pub fn view(&self) -> LeaseChunks<'a> {
        LeaseChunks {
            tile: self.tile,
            chunks: self.chunks,
        }
    }

    /// Shared chunk inside the lease.
    pub fn chunk(&self, pos: ChunkPos) -> Result<Option<&Chunk>, OutOfLease> {
        if !self.covers(pos) {
            return Err(OutOfLease(pos));
        }
        // Safe because only this lease may touch the chunk during the pass and this borrow is shared.
        Ok(self.chunks.get(&pos).map(|c| unsafe { c.get() }))
    }

    /// Mutable chunk inside the lease.
    pub fn chunk_mut(&mut self, pos: ChunkPos) -> Result<Option<&mut Chunk>, OutOfLease> {
        if !self.covers(pos) {
            return Err(OutOfLease(pos));
        }
        // Safe because same color leases never overlap and the map is frozen during the pass.
        Ok(self.chunks.get(&pos).map(|c| unsafe { c.get_mut() }))
    }

    /// Two distinct chunks at once.
    pub fn chunk_pair_mut(
        &mut self,
        a: ChunkPos,
        b: ChunkPos,
    ) -> Result<Option<(&mut Chunk, &mut Chunk)>, OutOfLease> {
        assert_ne!(a, b);
        for p in [a, b] {
            if !self.covers(p) {
                return Err(OutOfLease(p));
            }
        }
        match (self.chunks.get(&a), self.chunks.get(&b)) {
            // Safe because both cells are distinct and inside this lease.
            (Some(x), Some(y)) => Ok(Some(unsafe { (x.get_mut(), y.get_mut()) })),
            _ => Ok(None),
        }
    }

    /// Loaded chunks owned by the tile.
    pub fn own_chunks(&self) -> Vec<ChunkPos> {
        self.tile
            .chunks()
            .filter(|p| self.chunks.contains_key(p))
            .collect()
    }

    /// Chunks of the tile with every chunk around them loaded. Only they may tick.
    pub fn ready_chunks(&self) -> Vec<ChunkPos> {
        const SIDE: i32 = TILE_CHUNKS + 2;
        let first = ChunkPos::new(self.tile.x * TILE_CHUNKS - 1, self.tile.z * TILE_CHUNKS - 1);
        let mut loaded = 0u64;
        for i in 0..SIDE * SIDE {
            let at = ChunkPos::new(first.x + i / SIDE, first.z + i % SIDE);
            loaded |= u64::from(self.chunks.contains_key(&at)) << i;
        }
        // The nine chunks of a square with its corner at the lowest bit.
        let square = 0b111 | 0b111 << SIDE | 0b111 << (2 * SIDE);
        self.tile
            .chunks()
            .filter(|p| {
                let corner = (p.x - 1 - first.x) * SIDE + p.z - 1 - first.z;
                loaded >> corner & square == square
            })
            .collect()
    }

    /// Defers work to the commit phase.
    pub fn escape(&mut self, f: impl FnOnce(&mut ChunkMap) + Send + 'static) {
        self.escapes.push(Box::new(f));
    }
}

/// Timing of one tick.
#[derive(Debug, Clone, Default)]
pub struct TickTimings {
    /// Milliseconds per phase.
    pub phases: [f32; 8],
    /// Active tiles this tick.
    pub active_tiles: usize,
}

/// The tile scheduler.
pub struct Lattice {
    pool: Pool,
    tile_ms: Mutex<HashMap<TilePos, f32>>,
    pass: AtomicU64,
    escapes: Mutex<Vec<(TilePos, Vec<Escape>)>>,
    claims: Mutex<HashMap<ChunkPos, (u64, TilePos)>>,
    busy: AtomicU64,
    // What each tile took since the last look while somebody wants to know.
    log: Mutex<Option<HashMap<TilePos, f32>>>,
}

impl Lattice {
    /// Scheduler with the given number of worker threads.
    pub fn new(threads: usize) -> Self {
        // Workers run tick stages.
        let pool = Pool::new(threads, "lattice", raise_tick_thread).expect("thread pool");
        Self {
            pool,
            tile_ms: Mutex::new(HashMap::new()),
            pass: AtomicU64::new(0),
            escapes: Mutex::new(Vec::new()),
            claims: Mutex::new(HashMap::new()),
            busy: AtomicU64::new(0),
            log: Mutex::new(None),
        }
    }

    /// Worker threads in the pool.
    pub fn threads(&self) -> usize {
        self.pool.threads()
    }

    /// Distinct workers that ran tile work since the last call.
    pub fn take_busy(&self) -> usize {
        self.busy.swap(0, Ordering::Relaxed).count_ones() as usize
    }

    /// Starts or stops to keep what each tile takes.
    pub fn log_tiles(&self, on: bool) {
        let mut log = self.log.lock();
        if log.is_some() != on {
            *log = on.then(HashMap::new);
        }
    }

    /// Milliseconds of each tile that ran since the last call.
    pub fn take_tiles(&self) -> Vec<(TilePos, f32)> {
        let mut log = self.log.lock();
        log.as_mut().map_or_else(Vec::new, |l| l.drain().collect())
    }

    /// The worker pool.
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// Groups tiles by color.
    pub fn colorize(&self, tiles: impl IntoIterator<Item = TilePos>) -> [Vec<TilePos>; 4] {
        let mut out: [Vec<TilePos>; 4] = Default::default();
        for t in tiles {
            out[t.color() as usize].push(t);
        }
        let ms = self.tile_ms.lock();
        for v in &mut out {
            v.sort_unstable();
            v.dedup();
            v.sort_by(|a, b| {
                ms.get(b)
                    .unwrap_or(&0.0)
                    .total_cmp(ms.get(a).unwrap_or(&0.0))
            });
        }
        out
    }

    /// Runs one parallel stage as four color passes.
    pub fn run_stage<F>(&self, chunks: &mut ChunkMap, tiles: &[Vec<TilePos>; 4], f: F)
    where
        F: Fn(&mut TileLease<'_>) + Sync,
    {
        let chunks: &ChunkMap = chunks;
        for color in tiles {
            let pass = self.pass.fetch_add(1, Ordering::Relaxed);
            let times: Vec<AtomicU32> = color.iter().map(|_| AtomicU32::new(0)).collect();
            self.pool.each(color.len(), |i| {
                let tile = color[i];
                if let Some(i) = pool::worker() {
                    self.busy.fetch_or(1 << (i % 64), Ordering::Relaxed);
                }
                if cfg!(debug_assertions) {
                    self.claim(pass, tile);
                }
                let start = Instant::now();
                let mut lease = TileLease {
                    tile,
                    chunks,
                    escapes: Vec::new(),
                };
                f(&mut lease);
                let ms = start.elapsed().as_secs_f32() * 1000.0;
                times[i].store(ms.to_bits(), Ordering::Relaxed);
                if !lease.escapes.is_empty() {
                    self.escapes.lock().push((tile, lease.escapes));
                }
            });
            let mut stats = self.tile_ms.lock();
            let mut log = self.log.lock();
            for (&tile, ms) in color.iter().zip(times) {
                let ms = f32::from_bits(ms.into_inner());
                if let Some(l) = log.as_mut() {
                    *l.entry(tile).or_default() += ms;
                }
                let e = stats.entry(tile).or_insert(ms);
                *e = *e * 0.9 + ms * 0.1;
            }
        }
    }

    // Debug check that no chunk is leased twice in one pass.
    fn claim(&self, pass: u64, tile: TilePos) {
        let mut claims = self.claims.lock();
        for pos in tile.lease_chunks() {
            if let Some((p, other)) = claims.insert(pos, (pass, tile)) {
                assert!(
                    p != pass || other == tile,
                    "lease overlap at {pos:?} between {tile:?} and {other:?}"
                );
            }
        }
    }

    /// Gives the calling thread one tile while no stage runs.
    pub fn alone<R>(
        &self,
        chunks: &mut ChunkMap,
        tile: TilePos,
        f: impl FnOnce(&mut TileLease<'_>) -> R,
    ) -> R {
        let mut lease = TileLease {
            tile,
            chunks,
            escapes: Vec::new(),
        };
        let r = f(&mut lease);
        if !lease.escapes.is_empty() {
            self.escapes.lock().push((tile, lease.escapes));
        }
        r
    }

    /// Runs a stage on a worker while the calling thread serves other work until it ends.
    pub fn run_stage_serving<F, S, W>(
        &self,
        chunks: &mut ChunkMap,
        tiles: &[Vec<TilePos>; 4],
        f: F,
        serve: S,
        wake: W,
    ) where
        F: Fn(&mut TileLease<'_>) + Sync,
        S: FnOnce(&AtomicBool),
        W: Fn() + Sync,
    {
        let done = AtomicBool::new(false);
        // A pool worker drives the color passes.
        let stage = || {
            self.run_stage(chunks, tiles, &f);
            done.store(true, Ordering::Release);
            wake();
        };
        self.pool.beside(stage, || serve(&done));
    }

    /// Runs deferred work in tile order with the whole world.
    pub fn commit(&self, chunks: &mut ChunkMap) -> usize {
        let mut list = std::mem::take(&mut *self.escapes.lock());
        list.sort_by_key(|(t, _)| *t);
        let mut n = 0;
        for (_, fs) in list {
            for f in fs {
                f(chunks);
                n += 1;
            }
        }
        n
    }

    /// Smoothed milliseconds per tile.
    pub fn tile_mspt(&self) -> HashMap<TilePos, f32> {
        self.tile_ms.lock().clone()
    }

    /// Drops stats of tiles no longer active.
    pub fn retain_tiles(&self, keep: impl Fn(&TilePos) -> bool) {
        self.tile_ms.lock().retain(|t, _| keep(t));
        self.claims.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_world::Chunk;
    use std::sync::atomic::AtomicUsize;

    fn map(n: i32) -> ChunkMap {
        let mut m = ChunkMap::default();
        for x in -n..n {
            for z in -n..n {
                m.insert(
                    ChunkPos::new(x, z),
                    Box::new(ChunkCell::new(Chunk::new(ChunkPos::new(x, z), 0))),
                );
            }
        }
        m
    }

    #[test]
    fn stage_touches_every_own_chunk_once() {
        let lattice = Lattice::new(4);
        let mut chunks = map(16);
        let tiles = lattice.colorize(chunks.keys().map(|&p| TilePos::of_chunk(p)));
        let count = AtomicUsize::new(0);
        lattice.run_stage(&mut chunks, &tiles, |lease| {
            for p in lease.own_chunks() {
                lease.chunk_mut(p).unwrap().unwrap().entities.push(1);
                count.fetch_add(1, Ordering::Relaxed);
            }
            let far = ChunkPos::new(lease.tile().x * TILE_CHUNKS + 100, 0);
            assert_eq!(lease.chunk_mut(far).err(), Some(OutOfLease(far)));
        });
        assert_eq!(count.load(Ordering::Relaxed), chunks.len());
        assert!(chunks.values_mut().all(|c| c.inner_mut().entities == [1]));
    }

    #[test]
    fn chunks_wait_for_the_ones_around_them() {
        let lattice = Lattice::new(2);
        let mut chunks = map(4);
        chunks.remove(&ChunkPos::new(1, 1));
        let tiles = lattice.colorize(chunks.keys().map(|&p| TilePos::of_chunk(p)));
        let ready = Mutex::new(Vec::new());
        lattice.run_stage(&mut chunks, &tiles, |lease| {
            ready.lock().extend(lease.ready_chunks());
        });
        let mut ready = ready.into_inner();
        ready.sort_by_key(|p| (p.x, p.z));
        let inner = (-3..3).flat_map(|x| (-3..3).map(move |z| ChunkPos::new(x, z)));
        let wanted: Vec<_> = inner
            .filter(|p| !(0..=2).contains(&p.x) || !(0..=2).contains(&p.z))
            .collect();
        assert_eq!(ready, wanted);
    }

    #[test]
    fn same_color_tiles_run_in_parallel() {
        let lattice = Lattice::new(4);
        let mut chunks = map(16);
        let tiles = lattice.colorize(chunks.keys().map(|&p| TilePos::of_chunk(p)));
        let color = tiles.iter().max_by_key(|c| c.len()).unwrap().clone();
        let one: [Vec<TilePos>; 4] = [color.clone(), Vec::new(), Vec::new(), Vec::new()];
        let start = Instant::now();
        lattice.run_stage(&mut chunks, &one, |_| {
            std::thread::sleep(std::time::Duration::from_millis(40));
        });
        let serial = 40 * color.len() as u128;
        assert!(color.len() >= 4);
        assert!(
            start.elapsed().as_millis() < serial / 2,
            "tiles ran one after another"
        );
        assert!(lattice.take_busy() >= 2);
        assert_eq!(lattice.take_busy(), 0);
    }

    #[test]
    fn tiles_are_logged_only_while_somebody_asks() {
        let lattice = Lattice::new(2);
        let mut chunks = map(8);
        let tiles = lattice.colorize(chunks.keys().map(|&p| TilePos::of_chunk(p)));
        let nap = |_: &mut TileLease<'_>| std::thread::sleep(std::time::Duration::from_millis(2));
        lattice.run_stage(&mut chunks, &tiles, nap);
        assert!(lattice.take_tiles().is_empty());
        lattice.log_tiles(true);
        lattice.run_stage(&mut chunks, &tiles, nap);
        lattice.run_stage(&mut chunks, &tiles, nap);
        let log = lattice.take_tiles();
        assert_eq!(log.len(), tiles.iter().map(Vec::len).sum::<usize>());
        assert!(log.iter().all(|(_, ms)| *ms >= 3.5), "both stages count");
        lattice.log_tiles(false);
        lattice.run_stage(&mut chunks, &tiles, nap);
        assert!(lattice.take_tiles().is_empty());
    }

    #[test]
    fn escapes_run_in_commit() {
        let lattice = Lattice::new(2);
        let mut chunks = map(4);
        let tiles = lattice.colorize([TilePos { x: 0, z: 0 }, TilePos { x: -1, z: 0 }]);
        lattice.run_stage(&mut chunks, &tiles, |lease| {
            let t = lease.tile();
            lease.escape(move |m| {
                m.get_mut(&ChunkPos::new(0, 0))
                    .unwrap()
                    .inner_mut()
                    .entities
                    .push(t.x);
            });
        });
        assert_eq!(lattice.commit(&mut chunks), 2);
        assert_eq!(
            chunks
                .get_mut(&ChunkPos::new(0, 0))
                .unwrap()
                .inner_mut()
                .entities,
            vec![-1, 0]
        );
    }
}
