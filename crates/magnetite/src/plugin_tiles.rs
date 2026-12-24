// Tiles, phases and tile tasks for the tile and threading services of the Java API.

use crate::game::Game;
use crate::host::GameHost;
use crate::world_access;
use magnetite_jvm::Host;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_lattice::TilePos;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// Host call of the tile and threading services.
pub(crate) const TILES: i32 = 174;

/// Sub operations of the tile call.
mod sub {
    /// The running phase and what the calling thread may touch.
    pub const HERE: i32 = 0;
    /// Asks for one run of the tile tasks.
    pub const RUN: i32 = 1;
    /// What one tile holds.
    pub const HELD: i32 = 2;
    /// The tiles of a world that ticked last.
    pub const ACTIVE: i32 = 3;
    /// Copies what every tile holds for other threads.
    pub const COPY: i32 = 4;
    /// The mean time of one tile.
    pub const TIME: i32 = 5;
}

/// Answer while the game cannot be read.
const NOT_NOW: i32 = -2;

/// The tiles one world ticked and the tick they ran in.
#[derive(Default)]
pub(crate) struct Ticked {
    tick: u64,
    tiles: [Vec<TilePos>; 4],
}

impl Ticked {
    // The tiles when they ran in the last tick.
    fn last(&self, now: u64) -> impl Iterator<Item = TilePos> {
        let fresh = self.tick > 0 && self.tick + 1 >= now;
        let tiles = self.tiles.iter().flatten().copied();
        tiles.filter(move |_| fresh)
    }
}

/// What a tile owns.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Held {
    pub active: bool,
    pub chunks: u32,
    pub entities: u32,
    pub players: u32,
}

/// What every tile held in one tick.
struct Copied {
    tick: i64,
    tiles: HashMap<(u8, TilePos), Held>,
}

/// What the tile and threading services share with the game.
#[derive(Default)]
pub(crate) struct Desk {
    // The running phase plus one or zero between ticks.
    phase: AtomicI32,
    // True while plugins wait for a run of their tile tasks.
    tasks: AtomicBool,
    copied: Mutex<Option<Arc<Copied>>>,
}

impl Desk {
    /// Notes the phase that starts now.
    pub fn begin(&self, phase: i32) {
        self.phase.store(phase + 1, Ordering::Relaxed);
    }

    /// Notes that no tick runs.
    pub fn rest(&self) {
        self.phase.store(0, Ordering::Relaxed);
    }

    // Takes the wish for a run of the tile tasks.
    fn take_tasks(&self) -> bool {
        self.tasks.load(Ordering::Relaxed) && self.tasks.swap(false, Ordering::Acquire)
    }
}

fn read_tile(r: &mut WireReader<'_>) -> Option<TilePos> {
    Some(TilePos {
        x: r.int()?,
        z: r.int()?,
    })
}

impl GameHost {
    /// Answers the tile call.
    pub(crate) fn tile_call(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::HERE => {
                let network = std::thread::current().name() == Some(crate::NET_THREAD);
                w.int(self.desk.phase.load(Ordering::Relaxed) - 1)
                    .int(i32::from(network));
                if let Some((dim, tile)) = world_access::reach() {
                    w.int(i32::from(dim));
                    if let Some(t) = tile {
                        w.int(t.x).int(t.z);
                    }
                }
            }
            sub::RUN => self.desk.tasks.store(true, Ordering::Release),
            sub::HELD => {
                let tile = read_tile(r).ok_or(-1)?;
                let held = match self.world_dim(world) {
                    Some(dim) => self.look(
                        |g| g.tile_held(dim, tile),
                        |c| c.tiles.get(&(dim, tile)).copied().unwrap_or_default(),
                    )?,
                    None => Held::default(),
                };
                w.int(i32::from(held.active));
                for n in [held.chunks, held.entities, held.players] {
                    w.int(n as i32);
                }
            }
            sub::ACTIVE => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let tiles: Vec<TilePos> = self.look(
                    |g| g.ticked_tiles(dim).collect(),
                    |c| {
                        let here = c.tiles.iter().filter(|(k, h)| k.0 == dim && h.active);
                        here.map(|(k, _)| k.1).collect()
                    },
                )?;
                w.int(tiles.len() as i32);
                for t in tiles {
                    w.int(t.x).int(t.z);
                }
            }
            sub::COPY => {
                let made = world_access::game(Game::copy_tiles).ok_or(NOT_NOW)?;
                *self.desk.copied.lock() = Some(Arc::new(made));
            }
            sub::TIME => {
                let tile = read_tile(r).ok_or(-1)?;
                let dim = self.world_dim(world);
                w.double(dim.map_or(0.0, |dim| self.meter.tile_mean(dim, tile)));
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // Reads the game or a copy of the last tick.
    fn look<R>(
        &self,
        live: impl FnOnce(&Game) -> R,
        kept: impl FnOnce(&Copied) -> R,
    ) -> Result<R, i32> {
        if let Some(found) = world_access::game(live) {
            return Ok(found);
        }
        let copied = self.desk.copied.lock().clone();
        let fresh = copied.filter(|c| c.tick + 1 >= self.current_tick());
        fresh.map(|c| kept(&c)).ok_or(NOT_NOW)
    }
}

impl Game {
    /// Runs what plugins put on tiles while no tile runs.
    pub(crate) fn tile_tasks(&mut self) {
        if !self.host.desk.take_tasks() {
            return;
        }
        if let Some(b) = self.bridge {
            crate::plugin_hooks::flush();
            world_access::plugin_code(self, || b.run_tile_tasks());
        }
    }

    /// Keeps which tiles the active world ticked.
    pub(crate) fn note_ticked(&mut self, tiles: [Vec<TilePos>; 4]) {
        self.dims.cur.ticked = Ticked {
            tick: self.plugin_tick(),
            tiles,
        };
    }

    // The tiles of a world that ran in the last tick.
    fn ticked_tiles(&self, dim: u8) -> impl Iterator<Item = TilePos> {
        let now = self.plugin_tick();
        let ticked = self.dims.extra(dim).map(|e| &e.ticked);
        ticked.into_iter().flat_map(move |t| t.last(now))
    }

    // Counts what a chunk adds to its tile.
    fn count_chunk(&self, held: &mut Held, entities: &[i32]) {
        let players = entities.iter().filter(|id| self.views.contains_key(id));
        let players = players.count() as u32;
        held.chunks += 1;
        held.players += players;
        held.entities += entities.len() as u32 - players;
    }

    // What a tile owns and whether it ran.
    fn tile_held(&self, dim: u8, tile: TilePos) -> Held {
        Held {
            active: self.ticked_tiles(dim).any(|t| t == tile),
            ..self.tile_counts(dim, tile)
        }
    }

    /// Counts what a tile owns.
    pub(crate) fn tile_counts(&self, dim: u8, tile: TilePos) -> Held {
        let mut held = Held::default();
        let map = self.chunk_map_of(dim);
        for cell in tile.chunks().filter_map(|at| map?.get(&at)) {
            // Safe because no tile moves while the game is readable.
            self.count_chunk(&mut held, &unsafe { cell.get() }.entities);
        }
        held
    }

    // Counts what every tile owns.
    fn copy_tiles(&self) -> Copied {
        let mut tiles: HashMap<(u8, TilePos), Held> = HashMap::new();
        for dim in self.loaded_dims() {
            for (&at, cell) in self.chunk_map_of(dim).into_iter().flatten() {
                let held = tiles.entry((dim, TilePos::of_chunk(at))).or_default();
                // Safe because no tile moves while the game is readable.
                self.count_chunk(held, &unsafe { cell.get() }.entities);
            }
            for tile in self.ticked_tiles(dim) {
                tiles.entry((dim, tile)).or_default().active = true;
            }
        }
        Copied {
            tick: self.plugin_tick() as i64,
            tiles,
        }
    }
}

#[cfg(test)]
#[path = "plugin_tiles_tests.rs"]
mod tests;
