// Optional fine timing inside the slow tick phases, logged next to the tick stats.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// A timed part of a phase.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Part {
    Joins,
    Quits,
    ChunkLoad,
    Unload,
    SimArea,
    Commands,
    Advancements,
    AdvScan,
    AdvJudge,
    AdvFlush,
    Waypoints,
    WaySources,
    WayDue,
    WayRun,
    Clock,
    Tab,
    Chat,
    PlayerEvents,
    PlayerMove,
    PlayerRoute,
    PlayerInteract,
    PlayerSurvival,
    PlayerOther,
    Spawning,
    NaturalSpawn,
    EntityMob,
    EntityItem,
    EntityThing,
    EntityOther,
    Commit,
    Teleports,
    TileWork,
    Rehome,
    BlockOut,
    Effects,
    GameEvents,
    Vehicles,
    BlockHooks,
    BlockEffects,
    Portals,
    Save,
    Dims,
    Survival,
    Maps,
    Raids,
    Traders,
    Compass,
    EnderEye,
    VehicleStats,
    Bosses,
    Spawners,
    Hives,
    Plugins,
    Snapshots,
    Positions,
    Views,
    Mirror,
    Stream,
    Deliver,
    Track,
    Keepalive,
    Packets,
    NearSends,
    TrackWhole,
    TrackEach,
    TrackLeft,
}

const NAMES: [&str; COUNT] = [
    "joins",
    "quits",
    "chunk_load",
    "unload",
    "sim_area",
    "commands",
    "advancements",
    "adv_scan",
    "adv_judge",
    "adv_flush",
    "waypoints",
    "way_sources",
    "way_due",
    "way_run",
    "clock",
    "tab",
    "chat",
    "player_events",
    "player_move*",
    "player_route*",
    "player_interact*",
    "player_survival*",
    "player_other*",
    "spawning",
    "natural_spawn*",
    "entity_mob*",
    "entity_item*",
    "entity_thing*",
    "entity_other*",
    "commit",
    "teleports",
    "tile_work",
    "rehome",
    "block_out",
    "effects",
    "game_events",
    "vehicles",
    "block_hooks",
    "block_effects",
    "portals",
    "save",
    "dims",
    "survival",
    "maps",
    "raids",
    "traders",
    "compass",
    "ender_eye",
    "vehicle_stats",
    "bosses",
    "spawners",
    "hives",
    "plugins",
    "snapshots",
    "positions",
    "views",
    "mirror",
    "stream*",
    "deliver*",
    "track*",
    "keepalive*",
    "packets#",
    "near_sends#",
    "track_whole#",
    "track_each#",
    "track_left#",
];

const COUNT: usize = Part::TrackLeft as usize + 1;

// One counter per cache line, so threads adding to different parts do not collide.
#[repr(align(64))]
struct Slot(AtomicU64);

static ON: AtomicBool = AtomicBool::new(false);
static SLOTS: [Slot; COUNT] = [const { Slot(AtomicU64::new(0)) }; COUNT];
// The longest log line write since the last report, in nanoseconds.
static LOG_MAX: AtomicU64 = AtomicU64::new(0);

/// Notes how long writing one log line took.
pub(crate) fn log_write(started: Option<Instant>) {
    if let Some(t) = started {
        LOG_MAX.fetch_max(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
}

/// The start of a log line write while the fine timing is on.
pub(crate) fn log_start() -> Option<Instant> {
    ON.load(Ordering::Relaxed).then(Instant::now)
}

/// Turns the fine timing on or off.
pub(crate) fn enable(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Adds to a counted part, the packets one view sent for example.
pub(crate) fn count(part: Part, n: u64) {
    if n > 0 && ON.load(Ordering::Relaxed) {
        SLOTS[part as usize].0.fetch_add(n, Ordering::Relaxed);
    }
}

/// Times consecutive parts, doing nothing while the fine timing is off.
pub(crate) struct Clock(Option<Instant>);

impl Clock {
    pub(crate) fn start() -> Self {
        Self(ON.load(Ordering::Relaxed).then(Instant::now))
    }

    /// Charges the time since the last lap to a part.
    pub(crate) fn lap(&mut self, part: Part) {
        if let Some(last) = self.0 {
            let now = Instant::now();
            let ns = (now - last).as_nanos() as u64;
            SLOTS[part as usize].0.fetch_add(ns, Ordering::Relaxed);
            self.0 = Some(now);
        }
    }
}

// The part totals when the current tick began, and the parts of the slowest tick since the last report.
struct Slowest {
    start: [u64; COUNT],
    ms: f32,
    parts: [u64; COUNT],
}

static SLOWEST: parking_lot::Mutex<Slowest> = parking_lot::Mutex::new(Slowest {
    start: [0; COUNT],
    ms: 0.0,
    parts: [0; COUNT],
});

/// Notes the part totals as a tick begins.
pub(crate) fn tick_begin() {
    if ON.load(Ordering::Relaxed) {
        let mut s = SLOWEST.lock();
        for (v, slot) in s.start.iter_mut().zip(&SLOTS) {
            *v = slot.0.load(Ordering::Relaxed);
        }
    }
}

/// Keeps what each part took in this tick when it is the slowest since the last report.
pub(crate) fn tick_end(ms: f32) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut s = SLOWEST.lock();
    if ms > s.ms {
        let s = &mut *s;
        s.ms = ms;
        for ((part, start), slot) in s.parts.iter_mut().zip(&s.start).zip(&SLOTS) {
            *part = slot.0.load(Ordering::Relaxed).saturating_sub(*start);
        }
    }
}

// The biggest timed parts of the slowest tick, then starts over.
fn slowest_parts() -> String {
    let mut s = SLOWEST.lock();
    let mut top: Vec<(&str, u64)> = NAMES
        .iter()
        .zip(s.parts)
        .filter(|(n, v)| !n.ends_with('#') && *v >= 200_000)
        .map(|(n, v)| (*n, v))
        .collect();
    top.sort_by_key(|t| std::cmp::Reverse(t.1));
    top.truncate(10);
    let parts: Vec<String> = top
        .iter()
        .map(|(n, v)| format!("{n} {:.1}", *v as f64 / 1.0e6))
        .collect();
    let line = format!(" | slowest tick {:.1} ms in {}", s.ms, parts.join(" "));
    s.ms = 0.0;
    s.parts = [0; COUNT];
    line
}

/// Milliseconds per tick of every part since the last report. A star sums workers, a hash counts.
pub(crate) fn report(ticks: u64) -> Option<String> {
    if !ON.load(Ordering::Relaxed) || ticks == 0 {
        return None;
    }
    let mut out = String::from("tick detail per tick");
    out.push_str(&slowest_parts());
    for (i, name) in NAMES.iter().enumerate() {
        let v = SLOTS[i].0.swap(0, Ordering::Relaxed);
        if v == 0 {
            continue;
        }
        if name.ends_with('#') {
            out.push_str(&format!(" | {name} {}", v / ticks));
        } else {
            out.push_str(&format!(" | {name} {:.2}", v as f64 / 1.0e6 / ticks as f64));
        }
    }
    let log = LOG_MAX.swap(0, Ordering::Relaxed);
    out.push_str(&format!(" | log_write_max {:.2}", log as f64 / 1.0e6));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laps_add_up_only_while_on() {
        enable(false);
        let mut c = Clock::start();
        c.lap(Part::Hives);
        assert!(report(1).is_none());
        enable(true);
        tick_begin();
        let mut c = Clock::start();
        std::thread::sleep(std::time::Duration::from_millis(2));
        c.lap(Part::Hives);
        count(Part::Packets, 10);
        tick_end(7.5);
        tick_begin();
        tick_end(1.0);
        let line = report(2).expect("on");
        assert!(line.contains("hives"), "{line}");
        assert!(line.contains("packets#"), "{line}");
        let slow = line.split(" | ").find(|s| s.starts_with("slowest tick"));
        assert!(
            slow.is_some_and(|s| s.starts_with("slowest tick 7.5 ms in") && s.contains("hives")),
            "{line}"
        );
        assert!(report(1).is_some_and(|l| !l.contains("hives")));
        enable(false);
    }
}
