// Which chunks plugin code may read on the current thread. Only the Server thread ever opens a view.

use magnetite_lattice::{ChunkMap, LeaseChunks};
use magnetite_world::ChunkPos;
use std::cell::Cell;

#[derive(Clone, Copy)]
enum View {
    Closed,
    // The whole map while no tile stage runs.
    Map(*const ChunkMap),
    // One lent lease while its tile worker waits.
    Lease(LeaseChunks<'static>),
}

thread_local! {
    // The game while the Server thread runs plugin code, for reads in other dimensions.
    static GAME: Cell<*const crate::game::Game> = const { Cell::new(std::ptr::null()) };
    static VIEW: Cell<View> = const { Cell::new(View::Closed) };
    // Dimension whose chunks the view and any lent lease hold.
    static ACTIVE: Cell<u8> = const { Cell::new(0) };
}

/// Records which dimension is swapped into the game, so reads of other ones go through it.
pub(crate) fn set_active(dim: u8) {
    ACTIVE.with(|a| a.set(dim));
}

/// The dimension swapped into the game, as this thread last saw it.
pub(crate) fn active() -> u8 {
    ACTIVE.with(Cell::get)
}

/// Result of one block read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    /// The chunk is not loaded.
    Unloaded,
    /// The block state id.
    State(u32),
}

/// Lets this thread read every chunk until close. The map must stay at this address.
pub(crate) fn open(map: &ChunkMap) {
    VIEW.with(|v| v.set(View::Map(map)));
}

/// Lets this thread read the nether and the end through the game until unbind.
pub(crate) fn bind(game: &crate::game::Game) {
    GAME.with(|g| g.set(game));
}

/// Ends reads in other dimensions on this thread.
pub(crate) fn unbind() {
    GAME.with(|g| g.set(std::ptr::null()));
}

/// Reads the game, none unless the Server thread runs plugin code in the main window.
pub(crate) fn game<R>(f: impl FnOnce(&crate::game::Game) -> R) -> Option<R> {
    let game = GAME.with(Cell::get);
    if game.is_null() {
        return None;
    }
    // Safe because the main window keeps the game borrowed on this thread while the pointer is set.
    Some(f(unsafe { &*game }))
}

/// Changes the game from plugin code, none unless the Server thread runs it in the main window.
pub(crate) fn game_mut<R>(f: impl FnOnce(&mut crate::game::Game) -> R) -> Option<R> {
    let game = GAME.with(Cell::get);
    if game.is_null() {
        return None;
    }
    // Safe because plugin code runs on the Server thread in the main window that bound the game.
    Some(f(unsafe { &mut *game.cast_mut() }))
}

/// Loads chunks of a world plugin code reads, true when it could. Only the main window loads.
pub(crate) fn load_chunks(dim: u8, chunks: &[ChunkPos]) -> bool {
    // Like a Paper sync load, kept small so one read never stalls the tick for long.
    const MOST: usize = 16;
    game_mut(|g| {
        g.with_dim(dim, |g| {
            for &c in chunks.iter().take(MOST) {
                g.ensure_chunk(c);
            }
        })
        .is_some()
    })
    .unwrap_or(false)
}

/// Reads blocks of another dimension, false when the world is not loaded or not bound.
pub(crate) fn read_blocks_dim(
    dim: u8,
    positions: &[[i32; 3]],
    mut out: impl FnMut(usize, Read),
) -> bool {
    // The active dimension is what the open view or a lent lease holds.
    if dim == ACTIVE.with(Cell::get) {
        return read_blocks(positions, out);
    }
    let game = GAME.with(Cell::get);
    if game.is_null() {
        return false;
    }
    // Safe because bind keeps the game borrowed on this thread while the pointer is set.
    let Some(map) = unsafe { &*game }.chunk_map_of(dim) else {
        return false;
    };
    for (i, p) in positions.iter().enumerate() {
        let r = match map.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4)) {
            // Safe because no stage runs while the Server thread reads.
            Some(cell) => Read::State(unsafe { cell.get() }.block(
                (p[0] & 15) as usize,
                p[1],
                (p[2] & 15) as usize,
            )),
            None => Read::Unloaded,
        };
        out(i, r);
    }
    true
}

/// Runs a closure on a readable chunk. Err is minus two if unreadable, minus three if unloaded.
pub(crate) fn with_chunk<R>(
    dim: u8,
    chunk: [i32; 2],
    f: impl FnOnce(&magnetite_world::Chunk) -> R,
) -> Result<R, i32> {
    let pos = ChunkPos::new(chunk[0], chunk[1]);
    if dim != ACTIVE.with(Cell::get) {
        let game = GAME.with(Cell::get);
        if game.is_null() {
            return Err(-2);
        }
        // Safe because bind keeps the game borrowed on this thread while the pointer is set.
        let Some(map) = unsafe { &*game }.chunk_map_of(dim) else {
            return Err(-3);
        };
        // Safe because no stage runs while the Server thread reads.
        return map.get(&pos).map(|c| f(unsafe { c.get() })).ok_or(-3);
    }
    match VIEW.with(Cell::get) {
        View::Closed => Err(-2),
        // Safe because the Server thread opened the view and no stage runs.
        View::Map(map) => unsafe { &*map }
            .get(&pos)
            .map(|c| f(unsafe { c.get() }))
            .ok_or(-3),
        // Safe because the tile worker that owns the lease waits for this thread.
        View::Lease(lease) => match unsafe { lease.chunk(pos) } {
            Ok(Some(c)) => Ok(f(c)),
            Ok(None) => Err(-3),
            Err(_) => Err(-2),
        },
    }
}

// Chunks this thread may read, with every write dropped.
struct ReadOnly(u8);

impl crate::blocks::ChunkAccess for ReadOnly {
    fn chunk(&self, pos: ChunkPos) -> Option<&magnetite_world::Chunk> {
        // Safe because the view stays open while plugin code runs, and nothing writes then.
        with_chunk(self.0, [pos.x, pos.z], |c| unsafe {
            &*std::ptr::from_ref::<magnetite_world::Chunk>(c)
        })
        .ok()
    }

    fn chunk_mut(&mut self, _pos: ChunkPos) -> Option<&mut magnetite_world::Chunk> {
        None
    }
}

// World facts for a level that only reads blocks.
fn bare_info(dim: u8) -> crate::blocks::WorldInfo {
    crate::blocks::WorldInfo {
        rules: None,
        game_time: 0,
        raining: false,
        thundering: false,
        sky_darken: 0,
        random_tick_speed: 3,
        sun_angle: 0.0,
        spawn_protection: 0,
        spawn_xz: [0, 0],
        border_center: [0.0, 0.0],
        border_size: 0.0,
        dim,
        day_time: 0,
        raids: [None; 8],
        seed: 0,
        allow_flight: false,
        neighbor_update_limit: None,
        debug_neighbors: false,
    }
}

/// Runs a closure on a level over readable chunks. Others read as air and writes are dropped.
pub(crate) fn read_level<R>(dim: u8, f: impl FnOnce(&dyn magnetite_block::Level) -> R) -> R {
    let mut chunks = ReadOnly(dim);
    let mut out = crate::blocks::BlockOut::default();
    let level = crate::blocks::GameLevel::new(&mut chunks, bare_info(dim), 0x5eed, &mut out);
    f(&level)
}

fn roll_drops<A: crate::blocks::ChunkAccess>(
    level: &mut crate::blocks::GameLevel<'_, A>,
    pos: [i32; 3],
    tool: &magnetite_protocol::types::ItemStack,
) -> Vec<magnetite_protocol::types::ItemStack> {
    use magnetite_block::Level;
    use magnetite_block::loot::{LootParams, drops_with};
    let state = level.block(pos);
    let be = level.block_entity(pos).cloned();
    let params = LootParams {
        tool: (!tool.is_empty()).then_some(tool),
        entity: true,
        explosion_radius: None,
        be: be.as_ref(),
    };
    drops_with(level, state, pos, &params)
}

/// Rolls the drops of a block for a tool. Outside the main window every write is discarded.
pub(crate) fn drops(
    dim: u8,
    pos: [i32; 3],
    tool: &magnetite_protocol::types::ItemStack,
) -> Option<Vec<magnetite_protocol::types::ItemStack>> {
    let game = GAME.with(Cell::get);
    if game.is_null() {
        let info = bare_info(dim);
        let mut chunks = ReadOnly(dim);
        with_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |_| ()).ok()?;
        let mut out = crate::blocks::BlockOut::default();
        let mut level = crate::blocks::GameLevel::new(&mut chunks, info, 0x5eed, &mut out);
        return Some(roll_drops(&mut level, pos, tool));
    }
    // Safe because plugin code runs on the Server thread in the main window that bound the game.
    let game = unsafe { &mut *game.cast_mut() };
    game.with_dim(dim, |g| {
        g.ensure_chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4));
        g.with_level(|level| {
            use magnetite_block::Level;
            use magnetite_block::loot::{LootParams, drops_with};
            let state = level.block(pos);
            let be = level.block_entity(pos).cloned();
            let params = LootParams {
                tool: (!tool.is_empty()).then_some(tool),
                entity: true,
                explosion_radius: None,
                be: be.as_ref(),
            };
            drops_with(level, state, pos, &params)
        })
    })
}

/// Stops reads on this thread.
pub(crate) fn close() {
    VIEW.with(|v| v.set(View::Closed));
}

/// Runs a closure that may read the chunks of one lease, then restores the previous view.
pub(crate) fn with_lease<R>(lease: LeaseChunks<'_>, f: impl FnOnce() -> R) -> R {
    // Safe because the view is restored before the lease borrow ends.
    let lease: LeaseChunks<'static> = unsafe { std::mem::transmute(lease) };
    let before = VIEW.with(|v| v.replace(View::Lease(lease)));
    struct Restore(View);
    impl Drop for Restore {
        fn drop(&mut self) {
            VIEW.with(|v| v.set(self.0));
        }
    }
    let _restore = Restore(before);
    f()
}

/// Reads blocks, or returns false when any of them may not be read here.
pub(crate) fn read_blocks(positions: &[[i32; 3]], mut out: impl FnMut(usize, Read)) -> bool {
    let view = VIEW.with(Cell::get);
    let chunk_of = |p: &[i32; 3]| ChunkPos::new(p[0] >> 4, p[2] >> 4);
    match view {
        View::Closed => false,
        View::Map(map) => {
            // Safe because the Server thread opened the view and no stage runs.
            let map = unsafe { &*map };
            for (i, p) in positions.iter().enumerate() {
                let r = match map.get(&chunk_of(p)) {
                    // Safe for the same reason.
                    Some(cell) => Read::State(unsafe { cell.get() }.block(
                        (p[0] & 15) as usize,
                        p[1],
                        (p[2] & 15) as usize,
                    )),
                    None => Read::Unloaded,
                };
                out(i, r);
            }
            true
        }
        View::Lease(lease) => {
            // Safe because the tile worker that owns the lease waits for this thread.
            if positions
                .iter()
                .any(|p| unsafe { lease.chunk(chunk_of(p)) }.is_err())
            {
                return false;
            }
            for (i, p) in positions.iter().enumerate() {
                let r = match unsafe { lease.chunk(chunk_of(p)) } {
                    Ok(Some(c)) => {
                        Read::State(c.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize))
                    }
                    _ => Read::Unloaded,
                };
                out(i, r);
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_world::{ChunkCell, FlatGenerator};

    #[test]
    fn reads_follow_the_view() {
        let generator = FlatGenerator::default();
        let mut map = ChunkMap::default();
        let pos = ChunkPos::new(0, 0);
        map.insert(pos, Box::new(ChunkCell::new(generator.generate(pos))));
        let below = generator.surface_y() - 1;
        let probe = [[1, below, 1], [100, below, 100]];
        let mut got = Vec::new();
        assert!(!read_blocks(&probe, |_, r| got.push(r)));
        open(&map);
        assert!(read_blocks(&probe, |_, r| got.push(r)));
        assert!(matches!(got[0], Read::State(s) if s != 0));
        assert_eq!(got[1], Read::Unloaded);
        // Another thread never sees this thread's view.
        let other = std::thread::scope(|s| s.spawn(|| read_blocks(&probe, |_, _| {})).join());
        assert!(!other.unwrap());
        close();
        assert!(!read_blocks(&probe, |_, _| {}));
    }
}
