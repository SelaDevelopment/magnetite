// Which chunks plugin code may read on the current thread. Only the Server thread ever opens a view.

use crate::game::{Game, GameEntity};
use magnetite_jvm::Lending;
use magnetite_lattice::{ChunkMap, LeaseChunks, TilePos};
use magnetite_world::ChunkPos;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

#[derive(Clone, Copy)]
enum View {
    Closed,
    // The whole map while no tile stage runs.
    Map(*const ChunkMap),
    // One lent lease while its tile worker waits.
    Lease(LeaseChunks<'static>),
}

thread_local! {
    // The game while the Server thread runs plugin code in the main window.
    static GAME: Cell<*const Game> = const { Cell::new(std::ptr::null()) };
    // The game for the whole tick.
    static TICKING: Cell<*const Game> = const { Cell::new(std::ptr::null()) };
    // True while plugin code runs that no game code waits for.
    static FREE: Cell<bool> = const { Cell::new(false) };
    // True while game code waits for a plugin call at any depth.
    static WAITED: Cell<bool> = const { Cell::new(false) };
    // Plugin calls that keep their changes together.
    static HELD: Cell<u32> = const { Cell::new(0) };
    // What holds the tile workers back while a stage runs.
    static STAGE: Cell<*const Lending> = const { Cell::new(std::ptr::null()) };
    static VIEW: Cell<View> = const { Cell::new(View::Closed) };
    // Dimension whose chunks the view and any lent lease hold.
    static ACTIVE: Cell<u8> = const { Cell::new(0) };
    // Dimensions that waiting game code works in with one bit each.
    static USED: Cell<[u64; 4]> = const { Cell::new([0; 4]) };
}

/// Records which dimension is swapped into the game.
pub(crate) fn set_active(dim: u8) {
    ACTIVE.with(|a| a.set(dim));
}

/// The dimension swapped into the game.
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
pub(crate) fn bind(game: &Game) {
    GAME.with(|g| g.set(game));
}

// Puts the marks of this thread back when dropped.
struct Marks {
    game: *const Game,
    free: bool,
    waited: bool,
    held: u32,
    used: [u64; 4],
}

impl Marks {
    fn set(game: *const Game, free: bool) -> Self {
        let waited = WAITED.get() || !free && !FREE.get();
        let mut used = [0; 4];
        if waited || !free {
            used = USED.get();
        }
        if !free {
            let dim = usize::from(active());
            used[dim / 64] |= 1 << (dim % 64);
        }
        Self {
            used: USED.replace(used),
            game: GAME.with(|g| g.replace(game)),
            free: FREE.with(|f| f.replace(free)),
            waited: WAITED.replace(waited),
            held: HELD.with(|h| h.replace(0)),
        }
    }
}

impl Drop for Marks {
    fn drop(&mut self) {
        GAME.with(|g| g.set(self.game));
        FREE.with(|f| f.set(self.free));
        WAITED.set(self.waited);
        HELD.with(|h| h.set(self.held));
        USED.set(self.used);
    }
}

/// Runs plugin code that no game code waits for. Its changes land at once.
pub(crate) fn plugin_code<R>(game: &Game, f: impl FnOnce() -> R) -> R {
    let _marks = Marks::set(game, true);
    f()
}

/// Lends the game to plugin calls that change nothing in it.
pub(crate) fn lend<R>(game: &Game, f: impl FnOnce() -> R) -> R {
    let _marks = Marks::set(game, false);
    WAITED.set(true);
    f()
}

/// True while plugin changes may land at once.
pub(crate) fn free() -> bool {
    FREE.with(Cell::get) && HELD.with(Cell::get) == 0 && in_main_window()
}

// True while game code waits for the plugin call that runs.
fn waited() -> bool {
    WAITED.get() || !FREE.get()
}

/// True while game code may still work with what a call takes away.
pub(crate) fn nested() -> bool {
    in_main_window() && waited()
}

/// True while game code that waits for a plugin works in a world.
pub(crate) fn in_use(dim: u8) -> bool {
    let bit = 1 << (dim % 64);
    waited() && (active() == dim || USED.get()[usize::from(dim / 64)] & bit != 0)
}

/// Keeps plugin changes together until the matching release.
pub(crate) fn hold() {
    HELD.with(|h| h.set(h.get() + 1));
}

/// Ends one hold.
pub(crate) fn release() {
    HELD.with(|h| h.set(h.get().saturating_sub(1)));
}

/// Lets events on this thread read the game until the tick ends.
pub(crate) fn begin_tick(game: &Game) {
    TICKING.with(|g| g.set(game));
}

/// Ends what begin_tick started.
pub(crate) fn end_tick() {
    TICKING.with(|g| g.set(std::ptr::null()));
}

/// Marks that tile workers run on other threads.
pub(crate) fn set_stage(lending: Option<&Lending>) {
    STAGE.with(|s| s.set(lending.map_or(std::ptr::null(), std::ptr::from_ref)));
}

/// The world whose chunks this thread may touch and the tile when it borrows only one.
pub(crate) fn reach() -> Option<(u8, Option<TilePos>)> {
    let tile = match VIEW.with(Cell::get) {
        View::Closed => return None,
        View::Map(_) => None,
        View::Lease(lease) => Some(lease.tile()),
    };
    Some((active(), tile))
}

/// True while the Server thread runs plugin code that may change the game.
pub(crate) fn in_main_window() -> bool {
    !GAME.with(Cell::get).is_null()
}

// The game for reads. During a stage the other tiles stop first.
fn reader<'a>() -> Option<&'a Game> {
    let mut game = GAME.with(Cell::get);
    if game.is_null() {
        game = TICKING.with(Cell::get);
        let stage = STAGE.with(Cell::get);
        // Safe because the stage that set the pointer ends after every job.
        if game.is_null() || !stage.is_null() && !unsafe { &*stage }.pause() {
            return None;
        }
    }
    // Safe because the tick keeps the game in place and nothing else runs on it now.
    Some(unsafe { &*game })
}

/// Ends reads in other dimensions on this thread.
pub(crate) fn unbind() {
    GAME.with(|g| g.set(std::ptr::null()));
}

/// Reads the game.
pub(crate) fn game<R>(f: impl FnOnce(&Game) -> R) -> Option<R> {
    reader().map(f)
}

// True when this thread borrows the chunks around an entity.
fn leased(game: &Game, id: i32) -> bool {
    let View::Lease(lease) = VIEW.with(Cell::get) else {
        return false;
    };
    game.entities.published(id).is_some_and(|s| {
        let s = s.read();
        (-1..=1)
            .all(|x| (-1..=1).all(|z| lease.covers(ChunkPos::new(s.chunk_x + x, s.chunk_z + z))))
    })
}

/// Reads one entity when no tile has to stop for it.
pub(crate) fn calmly<R>(id: i32, f: impl Fn(&GameEntity) -> R) -> Option<R> {
    if let Some(r) = crate::lent::with(id, |e| f(e)) {
        return Some(r);
    }
    let main = GAME.with(Cell::get);
    let game = if main.is_null() {
        TICKING.with(Cell::get)
    } else {
        main
    };
    if game.is_null() {
        return None;
    }
    // Safe because the tick keeps the game in place and entity lookups are shared by all tiles.
    let g = unsafe { &*game };
    let still = !main.is_null() || STAGE.with(Cell::get).is_null() || leased(g, id);
    // Safe because no tile changes the entity now.
    still.then(|| unsafe { g.entities.get_shared(id) }.map(f))?
}

/// Reads one entity and the blocks next to it.
pub(crate) fn entity<R>(id: i32, f: impl FnOnce(&Game, &GameEntity) -> R) -> Option<Option<R>> {
    // An entity an event is about answers first.
    let mut f = Some(f);
    let lent = crate::lent::with(id, |e| game(|g| f.take().map(|f| f(g, e)))).flatten();
    if let Some(r) = lent {
        return Some(r);
    }
    let f = f?;
    let ticking = TICKING.with(Cell::get);
    if !ticking.is_null() {
        // Safe because the tick keeps the game in place and entity lookups are shared by all tiles.
        let g = unsafe { &*ticking };
        // Safe because only the tile that waits for this thread may change the entity.
        if leased(g, id)
            && let Some(e) = unsafe { g.entities.get_shared(id) }
        {
            return Some(Some(f(g, e)));
        }
    }
    game(|g| {
        // Safe because no tile moves while the game is readable.
        match unsafe { g.entities.get_shared(id) } {
            Some(e) => Some(f(g, e)),
            None => g.host.with_left(id, |e| f(g, e)),
        }
    })
}

/// Changes the game from plugin code.
pub(crate) fn game_mut<R>(f: impl FnOnce(&mut Game) -> R) -> Option<R> {
    let game = GAME.with(Cell::get);
    if game.is_null() {
        return None;
    }
    // Plugin code the closure causes may not change what the closure works on.
    let _marks = Marks::set(game, false);
    // Safe because plugin code runs on the Server thread in the main window that bound the game.
    let game = unsafe { &mut *game.cast_mut() };
    let dim = game.dims.active;
    let changed = catch_unwind(AssertUnwindSafe(|| f(game)));
    // The tick goes on in its own world after a call that failed.
    if changed.is_err() && game.dims.active != dim {
        game.enter(dim);
    }
    Some(changed.unwrap_or_else(|p| resume_unwind(p)))
}

/// Loads chunks of a world plugin code reads. Only the main window loads.
pub(crate) fn load_chunks(dim: u8, chunks: &[ChunkPos]) -> bool {
    // Kept small so one read never stalls the tick for long.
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

/// Reads blocks of another dimension.
pub(crate) fn read_blocks_dim(
    dim: u8,
    positions: &[[i32; 3]],
    mut out: impl FnMut(usize, Read),
) -> bool {
    // The active dimension is what the open view or a lent lease holds.
    if dim == ACTIVE.with(Cell::get) && read_blocks(positions, &mut out) {
        return true;
    }
    let Some(map) = reader().and_then(|g| g.chunk_map_of(dim)) else {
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

/// Runs a closure on a readable chunk. Err is minus two if unreadable.
pub(crate) fn with_chunk<R>(
    dim: u8,
    chunk: [i32; 2],
    f: impl FnOnce(&magnetite_world::Chunk) -> R,
) -> Result<R, i32> {
    let pos = ChunkPos::new(chunk[0], chunk[1]);
    let here = dim == ACTIVE.with(Cell::get);
    match VIEW.with(Cell::get) {
        View::Closed if here => return Err(-2),
        View::Map(map) if here => {
            // Safe because the Server thread opened the view and no stage runs.
            return unsafe { &*map }
                .get(&pos)
                .map(|c| f(unsafe { c.get() }))
                .ok_or(-3);
        }
        // Safe because the tile worker that owns the lease waits for this thread.
        View::Lease(lease) if here => match unsafe { lease.chunk(pos) } {
            Ok(Some(c)) => return Ok(f(c)),
            Ok(None) => return Err(-3),
            Err(_) => {}
        },
        _ => {}
    }
    let map = reader().ok_or(-2)?.chunk_map_of(dim).ok_or(-3)?;
    // Safe because no tile moves while the Server thread reads.
    map.get(&pos).map(|c| f(unsafe { c.get() })).ok_or(-3)
}

// Chunks this thread may read.
struct ReadOnly(u8);

impl crate::blocks::ChunkAccess for ReadOnly {
    fn chunk(&self, pos: ChunkPos) -> Option<&magnetite_world::Chunk> {
        // Safe because the view stays open while plugin code runs.
        with_chunk(self.0, [pos.x, pos.z], |c| unsafe {
            &*std::ptr::from_ref::<magnetite_world::Chunk>(c)
        })
        .ok()
    }

    fn chunk_mut(&mut self, _pos: ChunkPos) -> Option<&mut magnetite_world::Chunk> {
        None
    }

    // A level that only reads blocks knows no entities.
    fn each_in(
        &self,
        _area: crate::chunk_area::ChunkArea,
        _visit: impl FnMut(&magnetite_world::Chunk),
    ) {
    }
}

// World facts for a level that only reads blocks.
fn bare_info(dim: u8) -> crate::blocks::WorldInfo {
    crate::blocks::WorldInfo {
        rules: None,
        game_time: 0,
        frozen: false,
        raining: false,
        thundering: false,
        storm: [0.0; 2],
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
        sea: 63,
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
    entity: Option<i32>,
    shown: Option<u32>,
) -> Vec<magnetite_protocol::types::ItemStack> {
    use magnetite_block::Level;
    use magnetite_block::loot::{LootParams, drops_with};
    let state = shown.unwrap_or_else(|| level.block(pos));
    let be = level.block_entity(pos).filter(|_| shown.is_none()).cloned();
    let params = LootParams {
        tool: (!tool.is_empty()).then_some(tool),
        entity,
        be: be.as_ref(),
        ..Default::default()
    };
    drops_with(level, state, pos, &params)
}

/// Rolls the drops of a block for a tool and the entity that breaks it. A shown state replaces the one in the world. Outside the main window every write is discarded.
pub(crate) fn drops(
    dim: u8,
    pos: [i32; 3],
    tool: &magnetite_protocol::types::ItemStack,
    entity: Option<i32>,
    shown: Option<u32>,
) -> Option<Vec<magnetite_protocol::types::ItemStack>> {
    let game = GAME.with(Cell::get);
    if game.is_null() {
        let info = bare_info(dim);
        let mut chunks = ReadOnly(dim);
        with_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |_| ()).ok()?;
        let mut out = crate::blocks::BlockOut::default();
        let mut level = crate::blocks::GameLevel::new(&mut chunks, info, 0x5eed, &mut out);
        return Some(roll_drops(&mut level, pos, tool, entity, shown));
    }
    // Safe because plugin code runs on the Server thread in the main window that bound the game.
    let _marks = Marks::set(game, false);
    let game = unsafe { &mut *game.cast_mut() };
    game.with_dim(dim, |g| {
        g.ensure_chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4));
        g.with_level(|level| roll_drops(level, pos, tool, entity, shown))
    })
}

/// Stops reads on this thread.
pub(crate) fn close() {
    VIEW.with(|v| v.set(View::Closed));
}

/// Runs a closure that may read the chunks of one lease.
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

/// Reads blocks.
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
#[path = "world_access_tests.rs"]
mod stage_tests;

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
