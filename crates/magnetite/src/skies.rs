// Clocks and weather every world keeps for itself.

use crate::dimension::{OVERWORLD, has_weather, name};
use crate::game::Game;
use crate::storage::FileWriter;
use crate::worlds::{folder_of_key, unwrap, wrap};
use magnetite_command::WorldState;
use magnetite_command::clock::{self, CLOCKS, Clock, Clocks};
use magnetite_command::rules::id as rule;
use magnetite_command::server::{WeatherData, changed};
use magnetite_data::network;
use magnetite_nbt::{Compound, Tag};
use magnetite_net::Link;
use magnetite_protocol::packets::play::{ClockUpdate, SetTime};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const CLOCK_FILE: &str = "world_clocks.dat";
const WEATHER_FILE: &str = "weather.dat";

fn file(root: &Path, key: &str, name: &str) -> PathBuf {
    root.join(folder_of_key(key))
        .join("data/minecraft")
        .join(name)
}

fn long(c: &Compound, key: &str) -> Option<i64> {
    c.get(key).and_then(Tag::as_i64)
}

/// Reads the clocks of a saved file.
pub(crate) fn read_clocks(saved: &Compound) -> Clocks {
    let one = |id: &str| {
        let c = saved.get(id)?.as_compound()?;
        let part = |k: &str, d: f32| match c.get(k) {
            Some(Tag::Float(v)) => *v,
            Some(Tag::Double(v)) => *v as f32,
            _ => d,
        };
        Some(Clock {
            ticks: long(c, "total_ticks")?,
            partial: part("partial_tick", 0.0),
            rate: part("rate", 1.0),
            paused: long(c, "paused") == Some(1),
        })
    };
    CLOCKS.map(|id| one(id).unwrap_or_default())
}

/// Puts the clocks into a saved file and keeps the ones it does not know.
pub(crate) fn write_clocks(clocks: &Clocks, out: &mut Compound) {
    for (id, c) in CLOCKS.iter().zip(clocks) {
        let mut saved = Compound::new();
        saved.insert("total_ticks".into(), Tag::Long(c.ticks));
        if c.partial != 0.0 {
            saved.insert("partial_tick".into(), Tag::Float(c.partial));
        }
        if c.rate != 1.0 {
            saved.insert("rate".into(), Tag::Float(c.rate));
        }
        if c.paused {
            saved.insert("paused".into(), Tag::from(true));
        }
        out.insert((*id).into(), Tag::Compound(saved));
    }
}

/// Reads the weather under the names of its clear, rain and thunder timers.
pub(crate) fn read_weather(saved: &Compound, timers: [&str; 3]) -> WeatherData {
    let [clear_time, rain_time, thunder_time] = timers.map(|k| long(saved, k).unwrap_or(0) as i32);
    let mut w = WeatherData {
        clear_time,
        rain_time,
        thunder_time,
        raining: long(saved, "raining") == Some(1),
        thundering: long(saved, "thundering") == Some(1),
        ..WeatherData::default()
    };
    w.prepare();
    w
}

/// Names of the weather timers in their own file.
pub(crate) const TIMERS: [&str; 3] = ["clear_weather_time", "rain_time", "thunder_time"];

/// Puts the weather into a saved file.
pub(crate) fn write_weather(w: &WeatherData, out: &mut Compound) {
    let times = [w.clear_time, w.rain_time, w.thunder_time];
    for (k, v) in TIMERS.iter().zip(times) {
        out.insert((*k).into(), Tag::Int(v));
    }
    out.insert("raining".into(), Tag::from(w.raining));
    out.insert("thundering".into(), Tag::from(w.thundering));
}

/// Loads the clocks and weather of a world other than the overworld.
pub(crate) fn load(files: &FileWriter, root: &Path, key: &str, old: bool, w: &mut WorldState) {
    let saved = |name| unwrap(files.read(&file(root, key, name)));
    // Older saves shared one sky.
    let shared = if old {
        w.sky_of(name(OVERWORLD))
    } else {
        Default::default()
    };
    let clocks = saved(CLOCK_FILE).map_or(shared.0, |c| read_clocks(&c));
    let weather = saved(WEATHER_FILE).map_or(shared.1, |c| read_weather(&c, TIMERS));
    let sky = w.sky_mut(key);
    (*sky.0, *sky.1) = (clocks, weather);
}

/// Queues the clocks and weather of a world other than the overworld.
pub(crate) fn save(files: &FileWriter, root: &Path, key: &str, w: &WorldState) {
    let (clocks, weather) = w.sky_of(key);
    let mut out = Compound::new();
    write_clocks(&clocks, &mut out);
    files.write(file(root, key, CLOCK_FILE), wrap(out), false);
    let mut out = Compound::new();
    write_weather(&weather, &mut out);
    files.write(file(root, key, WEATHER_FILE), wrap(out), false);
}

// Ids of the clocks in the registry clients know.
fn network_ids() -> [i32; CLOCKS.len()] {
    static IDS: OnceLock<[i32; CLOCKS.len()]> = OnceLock::new();
    *IDS.get_or_init(|| {
        let known = network::registry("minecraft:world_clock");
        CLOCKS.map(|id| known.and_then(|r| r.id_of(id)).unwrap_or(0) as i32)
    })
}

/// Time of day of a world for plugins with its weather flags, rain timer and whether the clock stands.
pub(crate) type Glance = [i64; 4];

/// Bit of the glance flags for a bright sky.
pub(crate) const BRIGHT: i64 = 4;

impl Game {
    /// Moves the clocks and the weather of every world by a tick.
    pub(crate) fn tick_skies(&mut self) {
        let dims: Vec<u8> = self.worlds.defs.keys().copied().collect();
        for dim in dims {
            let rules = self.world.cmd.rules_of(name(dim));
            let time = rules.bool(rule::ADVANCE_TIME);
            let weather = rules.bool(rule::ADVANCE_WEATHER);
            if time {
                let clocks = self.world.sky_mut(name(dim)).0;
                clocks.iter_mut().for_each(Clock::advance);
            }
            if has_weather(dim) {
                self.advance_weather(dim, weather);
            }
        }
    }

    /// Tells the players of every world its game time.
    pub(crate) fn send_game_time(&self) {
        self.broadcast_packet(&SetTime {
            game_time: self.world.game_time,
            clocks: Vec::new(),
        });
    }

    /// The clocks of a world as one of its players sees them.
    pub(crate) fn clock_packet(&self, dim: u8, player: Option<i32>) -> SetTime {
        let key = name(dim);
        let runs = self.world.cmd.rules_of(key).bool(rule::ADVANCE_TIME);
        let clocks = self.world.sky_of(key).0;
        let own = player.and_then(|id| self.host.player_ops.lock().time.get(&id).copied());
        let follows = clock::default_of(key);
        let of = |(i, c): (usize, &Clock)| {
            let mut sent = ClockUpdate {
                clock: network_ids()[i],
                total_ticks: c.ticks,
                partial_tick: c.partial,
                rate: if c.paused || !runs { 0.0 } else { c.rate },
            };
            if follows == Some(i)
                && let Some((ticks, relative)) = own
            {
                // A fixed time stays in the day of the world.
                let from = if relative { 0 } else { c.ticks % 24_000 };
                sent.total_ticks = c.ticks - from + ticks;
                sent.rate = if relative { sent.rate } else { 0.0 };
            }
            sent
        };
        SetTime {
            game_time: self.world.game_time,
            clocks: clocks.iter().enumerate().map(of).collect(),
        }
    }

    /// Sends the clocks of a world to its players.
    pub(crate) fn send_clocks(&self, dim: u8) {
        for (&id, v) in self.views.iter().filter(|(_, v)| v.dim == dim) {
            v.link.send(&self.clock_packet(dim, Some(id)));
        }
    }

    /// Sends the clocks of the active world when a command changed them.
    pub(crate) fn settle_clocks(&mut self) {
        if self.world.changed & changed::TIME != 0 {
            self.world.changed &= !changed::TIME;
            self.send_clocks(self.dims.active);
        }
    }

    /// Sends a player the plugin weather or the weather of the world again.
    pub(crate) fn show_weather(&self, id: i32) {
        let Some(v) = self.views.get(&id) else {
            return;
        };
        let w = self.world.sky_of(name(v.dim)).1;
        let own = self.host.player_ops.lock().weather.get(&id).copied();
        let rain = own.unwrap_or(has_weather(v.dim) && w.is_raining());
        let thunder = has_weather(v.dim) && w.is_thundering();
        for packet in crate::plugin_client::weather_packets(rain, thunder) {
            v.link.send(&packet);
        }
    }

    /// Clocks and weather for a player that arrives in a world.
    pub(crate) fn send_sky(&self, id: i32, link: &Link, dim: u8) {
        link.send(&self.clock_packet(dim, Some(id)));
        self.send_weather_info(link, dim);
    }

    /// Changes one clock of a world and tells its players.
    pub(crate) fn change_clock(&mut self, dim: u8, clock: usize, f: impl FnOnce(&mut Clock)) {
        f(&mut self.world.sky_mut(name(dim)).0[clock]);
        self.send_clocks(dim);
    }

    /// Sets one weather timer of a world.
    pub(crate) fn set_weather_time(&mut self, dim: u8, field: i32, ticks: i32) {
        self.world.sky_mut(name(dim)).1.set_timer(field, ticks);
    }

    /// Ticks of the overworld clock a world keeps.
    pub(crate) fn day_time_of(&self, dim: u8) -> i64 {
        self.world.sky_of(name(dim)).0[clock::OVERWORLD].ticks
    }

    /// True when it rains or thunders in a world.
    pub(crate) fn storms_in(&self, dim: u8) -> [bool; 2] {
        let w = self.world.sky_of(name(dim)).1;
        let here = has_weather(dim);
        [here && w.is_raining(), here && w.is_thundering()]
    }

    /// Daylight of a world without a fixed time.
    pub(crate) fn bright_outside(&self, dim: u8) -> bool {
        let (clocks, w) = self.world.sky_of(name(dim));
        let storm = if has_weather(dim) {
            [w.rain_level, w.thunder_level]
        } else {
            [0.0; 2]
        };
        let day = clocks[clock::OVERWORLD].ticks;
        !magnetite_data::dims::type_of(dim).fixed_time
            && crate::environment::sky_darken(dim, day, storm[0], storm[1]) < 4
    }

    /// What plugins read of the sky of a world.
    pub(crate) fn glance(&self, dim: u8) -> Glance {
        let (clocks, w) = self.world.sky_of(name(dim));
        let own = clock::default_of(name(dim)).map(|i| clocks[i]);
        let flags = i64::from(w.raining)
            | i64::from(w.thundering) << 1
            | if self.bright_outside(dim) { BRIGHT } else { 0 };
        [
            own.map_or(0, |c| c.ticks),
            flags,
            i64::from(w.rain_time),
            i64::from(own.is_some_and(|c| c.paused)),
        ]
    }
}

#[cfg(test)]
#[path = "skies_tests.rs"]
mod tests;
