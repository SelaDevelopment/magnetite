// Tick, phase, worker and tile times for the metrics service of the Java API.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_lattice::{TilePos, pool};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

/// Host call of the metrics service.
pub(crate) const METRICS: i32 = 170;

/// Sub operations of the metrics call.
pub(crate) mod sub {
    /// The tick rate.
    pub const RATE: i32 = 0;
    /// Wall time and work of the phases.
    pub const PHASES: i32 = 1;
    /// The most expensive tiles.
    pub const TILES: i32 = 2;
    /// What the Server thread did.
    pub const SERVER_THREAD: i32 = 3;
    /// The time of each tick.
    pub const TICKS: i32 = 4;
}

/// Ticks of each window.
const WINDOWS: [u64; 5] = [100, 200, 1200, 6000, 18_000];

/// Ticks of the longest window.
const LONGEST: u64 = 18_000;

/// Steps in which a window moves on.
const STEPS: u64 = 10;

/// Phases of a tick.
const PHASES: usize = 8;

/// Values of several ticks in one.
trait Tally: Copy + Default {
    fn add(&mut self, other: &Self);
}

/// Tallies of the last ticks for every window.
#[derive(Clone, Copy)]
struct Windows<T>([[(u64, T); STEPS as usize]; WINDOWS.len()]);

impl<T: Tally> Default for Windows<T> {
    fn default() -> Self {
        Self([[(0, T::default()); STEPS as usize]; WINDOWS.len()])
    }
}

impl<T: Tally> Windows<T> {
    fn add(&mut self, tick: u64, value: &T) {
        for (ticks, steps) in WINDOWS.iter().zip(&mut self.0) {
            let step = tick / (ticks / STEPS);
            let slot = &mut steps[(step % STEPS) as usize];
            if slot.0 != step {
                *slot = (step, T::default());
            }
            slot.1.add(value);
        }
    }

    // What the window holds that ends with a tick.
    fn sum(&self, window: usize, tick: u64) -> T {
        let now = tick / (WINDOWS[window] / STEPS);
        let mut out = T::default();
        for (step, value) in &self.0[window] {
            if step + STEPS > now {
                out.add(value);
            }
        }
        out
    }
}

/// Phase times and the work of the Server thread.
#[derive(Clone, Copy, Default)]
struct Load {
    ticks: u32,
    wall: [f64; PHASES],
    longest: [f64; PHASES],
    // Milliseconds of work on all threads.
    workers: [f64; PHASES],
    // Milliseconds of work on the Server thread.
    busy: f64,
    handoffs: u64,
    // Milliseconds workers waited for the Server thread.
    waited: f64,
}

impl Tally for Load {
    fn add(&mut self, o: &Self) {
        self.ticks += o.ticks;
        for i in 0..PHASES {
            self.wall[i] += o.wall[i];
            self.longest[i] = self.longest[i].max(o.longest[i]);
            self.workers[i] += o.workers[i];
        }
        self.busy += o.busy;
        self.handoffs += o.handoffs;
        self.waited += o.waited;
    }
}

/// Times of one tile.
#[derive(Clone, Copy, Default)]
struct Cost {
    ticks: u32,
    ms: f32,
    longest: f32,
}

impl Tally for Cost {
    fn add(&mut self, o: &Self) {
        self.ticks += o.ticks;
        self.ms += o.ms;
        self.longest = self.longest.max(o.longest);
    }
}

/// Tiles by world and position with their times.
type Tiles = HashMap<(u8, TilePos), Windows<Cost>>;

#[derive(Default)]
struct Records {
    // Starts and milliseconds of the last ticks.
    times: VecDeque<(Instant, f32)>,
    // Ticks whose load was added.
    ticks: u64,
    load: Windows<Load>,
    // Kept while somebody asks.
    tiles: Option<Tiles>,
    // The last tick without tile times.
    since: u64,
    // When somebody asked for tiles last.
    asked: u64,
}

/// Times the metrics service reads.
#[derive(Default)]
pub(crate) struct Meter(Mutex<Records>);

impl Records {
    // Keeps the times of tiles from now on.
    fn watch(&mut self) -> &Tiles {
        self.asked = self.ticks;
        if self.tiles.is_none() {
            self.since = self.ticks + 1;
        }
        self.tiles.get_or_insert_default()
    }
}

impl Meter {
    /// Keeps when a tick began and how long it took.
    pub fn tick(&self, start: Instant, ms: f32) {
        let mut r = self.0.lock();
        if r.times.len() as u64 >= LONGEST {
            r.times.pop_front();
        }
        r.times.push_back((start, ms));
    }

    // Adds one tick and tells whether tiles are wanted.
    fn note(&self, load: &Load, tiles: Vec<(u8, TilePos, f32)>) -> bool {
        let mut guard = self.0.lock();
        let r = &mut *guard;
        r.ticks += 1;
        let tick = r.ticks;
        r.load.add(tick, load);
        if tick - r.asked >= LONGEST {
            r.tiles = None;
        }
        let Some(known) = &mut r.tiles else {
            return false;
        };
        for (dim, tile, ms) in tiles {
            let cost = Cost {
                ticks: 1,
                ms,
                longest: ms,
            };
            known.entry((dim, tile)).or_default().add(tick, &cost);
        }
        // Tiles nobody ticks any more leave with the longest window.
        if tick.is_multiple_of(LONGEST / STEPS) {
            known.retain(|_, w| w.sum(WINDOWS.len() - 1, tick).ticks > 0);
        }
        true
    }

    // Ticks per second in a window.
    fn rate(&self, window: usize) -> f64 {
        let r = self.0.lock();
        let from = r.times.len().saturating_sub(WINDOWS[window] as usize);
        let (Some(first), Some(last)) = (r.times.get(from), r.times.back()) else {
            return 20.0;
        };
        let span = (last.0 - first.0).as_secs_f64();
        let steps = (r.times.len() - from - 1) as f64;
        if span > 0.0 {
            (steps / span).min(20.0)
        } else {
            20.0
        }
    }

    // The times of a window from old to new.
    fn times(&self, window: usize) -> Vec<f32> {
        let r = self.0.lock();
        let from = r.times.len().saturating_sub(WINDOWS[window] as usize);
        r.times.range(from..).map(|t| t.1).collect()
    }

    fn load(&self, window: usize) -> Load {
        let r = self.0.lock();
        r.load.sum(window, r.ticks)
    }

    // The tiles that took most in a window.
    fn tiles(&self, window: usize, limit: usize) -> Vec<(u8, TilePos, Cost)> {
        let mut guard = self.0.lock();
        let r = &mut *guard;
        let tick = r.ticks;
        let mut out: Vec<_> = r
            .watch()
            .iter()
            .map(|(&(dim, tile), w)| (dim, tile, w.sum(window, tick)))
            .filter(|t| t.2.ticks > 0)
            .collect();
        drop(guard);
        out.sort_unstable_by(|a, b| b.2.ms.total_cmp(&a.2.ms).then((a.0, a.1).cmp(&(b.0, b.1))));
        out.truncate(limit);
        out
    }

    /// Milliseconds a tile took per tick in the shortest window.
    pub fn tile_mean(&self, dim: u8, tile: TilePos) -> f64 {
        let mut r = self.0.lock();
        let tick = r.ticks;
        let found = r.watch().get(&(dim, tile));
        let ms = found.map_or(0.0, |w| f64::from(w.sum(0, tick).ms));
        let timed = tick.saturating_sub(r.since);
        ms / timed.clamp(1, u64::from(r.load.sum(0, tick).ticks).max(1)) as f64
    }
}

/// Times of the tick in progress.
pub(crate) struct Laps {
    last: Instant,
    load: Load,
    tiles: Vec<(u8, TilePos, f32)>,
}

impl Default for Laps {
    fn default() -> Self {
        Self {
            last: Instant::now(),
            load: Load::default(),
            tiles: Vec::new(),
        }
    }
}

fn millis(nanos: u64) -> f64 {
    nanos as f64 / 1.0e6
}

impl Game {
    /// Starts to time the phases of a tick.
    pub(crate) fn begin_laps(&self) {
        self.lattice.pool().take_busy_ns();
        self.lending.take_idle_ns();
        self.lending.take_handoffs();
        pool::take_waited_ns();
        *self.laps.lock() = Laps::default();
    }

    /// Adds the time since the last lap to a phase.
    pub(crate) fn lap(&self, phase: usize) {
        let mut laps = self.laps.lock();
        let now = Instant::now();
        let took = (now - laps.last).as_nanos() as u64;
        let idle = pool::take_waited_ns() + self.lending.take_idle_ns();
        let (handoffs, waited) = self.lending.take_handoffs();
        let here = millis(took.saturating_sub(idle));
        let workers = self.lattice.pool().take_busy_ns();
        laps.last = now;
        let load = &mut laps.load;
        load.wall[phase] += millis(took);
        // A worker that waits for a listener does not work.
        load.workers[phase] += here + millis(workers.saturating_sub(waited));
        load.busy += here;
        load.handoffs += handoffs;
        load.waited += millis(waited);
    }

    /// Keeps what the tiles of the active world took.
    pub(crate) fn lap_tiles(&self) {
        let dim = self.dims.active;
        let taken = self.lattice.take_tiles();
        let tiles = taken.into_iter().map(|(tile, ms)| (dim, tile, ms));
        self.laps.lock().tiles.extend(tiles);
    }

    /// Adds the finished tick to the metrics.
    pub(crate) fn end_laps(&self) {
        let mut laps = self.laps.lock();
        let mut load = laps.load;
        load.ticks = 1;
        load.longest = load.wall;
        let tiles = std::mem::take(&mut laps.tiles);
        let wanted = self.host.meter.note(&load, tiles);
        self.lattice.log_tiles(wanted);
    }
}

impl GameHost {
    /// Answers the metrics call.
    pub(crate) fn metrics_call(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let what = r.int().ok_or(-1)?;
        let ticks = r.int().ok_or(-1)?;
        let window = WINDOWS.iter().position(|&t| t == ticks as u64).ok_or(-1)?;
        // Before the first tick every sum is zero.
        let per = |sum: f64, n: u64| if n == 0 { 0.0 } else { sum / n as f64 };
        match what {
            sub::RATE => {
                w.double(self.meter.rate(window));
            }
            sub::TICKS => {
                let times = self.meter.times(window);
                w.int(times.len() as i32);
                for ms in times {
                    w.int(ms.to_bits() as i32);
                }
            }
            sub::PHASES => {
                let load = self.meter.load(window);
                let n = u64::from(load.ticks);
                for i in 0..PHASES {
                    w.double(per(load.wall[i], n))
                        .double(load.longest[i])
                        .double(per(load.workers[i], n));
                }
            }
            sub::TILES => {
                let limit = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                let tiles = self.meter.tiles(window, limit);
                w.int(tiles.len() as i32);
                for (dim, tile, cost) in tiles {
                    w.int(i32::from(dim)).int(tile.x).int(tile.z);
                    w.double(per(f64::from(cost.ms), u64::from(cost.ticks)))
                        .double(f64::from(cost.longest))
                        .int(cost.ticks as i32);
                }
            }
            sub::SERVER_THREAD => {
                let load = self.meter.load(window);
                let n = u64::from(load.ticks);
                w.double(per(load.busy, n))
                    .double(per(load.handoffs as f64, n))
                    .double(per(load.waited * 1000.0, load.handoffs));
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "plugin_metrics_tests.rs"]
mod tests;
