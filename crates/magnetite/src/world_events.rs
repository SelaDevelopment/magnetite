// World events on the Server thread.

use crate::game::Game;
use crate::host::GameHost;
use crate::plugin_events::{cancelled, fire, listening};
use magnetite_entity::plugin_hooks::ids;
use magnetite_jvm::events as ev;
use std::sync::Arc;

/// What the world events saw last.
#[derive(Debug, Default)]
pub(crate) struct WorldEvents {
    spawn: Option<([i32; 3], [f32; 2])>,
}

/// Weather causes by their Bukkit names.
pub(crate) mod weather_cause {
    /// The weather cycle.
    pub(crate) const NATURAL: &str = "NATURAL";
    /// The weather command.
    pub(crate) const COMMAND: &str = "COMMAND";
    /// Players slept through the night.
    pub(crate) const SLEEP: &str = "SLEEP";
    /// A plugin set it.
    pub(crate) const PLUGIN: &str = "PLUGIN";
}

/// Lightning cause of a thunderstorm by its Bukkit name.
pub(crate) const STORM: &str = "WEATHER";

/// Time skip reasons by their Bukkit names.
pub(crate) mod skip_reason {
    /// The time command.
    pub(crate) const COMMAND: &str = "COMMAND";
    /// Players slept through the night.
    pub(crate) const NIGHT_SKIP: &str = "NIGHT_SKIP";
}

// Sub kinds of the weather event.
const RAIN: i32 = 0;
const THUNDER: i32 = 1;
const LIGHTNING: i32 = 2;

// Sub kinds of the world change event.
const SPAWN_CHANGE: i32 = 2;
const TIME_SKIP: i32 = 3;

fn overworld() -> i32 {
    i32::from(crate::dimension::OVERWORLD)
}

// One rain or thunder flag about to change. True when a listener cancelled it.
fn flag_cancelled(dim: u8, sub: i32, to: bool, cause: &str) -> bool {
    cancelled(ev::WEATHER, |w| {
        w.int(i32::from(dim)).int(sub).int(i32::from(to)).str(cause);
    })
}

/// True when some plugin listens to the weather.
pub(crate) fn lightning_listening() -> bool {
    listening(ev::WEATHER)
}

/// A lightning bolt about to strike. True when a listener cancelled it.
pub(crate) fn lightning(dim: u8, id: i32, pos: [f64; 3], cause: &str) -> bool {
    cancelled(ev::WEATHER, |w| {
        w.int(i32::from(dim)).int(LIGHTNING);
        w.int(id).str("minecraft:lightning_bolt");
        for c in pos {
            w.double(c);
        }
        w.str(cause);
    })
}

/// A jump of a clock of a world. None when cancelled.
pub(crate) fn time_skip(dim: u8, clock: usize, reason: &str, ticks: i64) -> Option<i64> {
    let Some(v) = fire(ev::WORLD_CHANGE, |w| {
        w.int(i32::from(dim)).int(TIME_SKIP).int(clock as i32);
        w.str(reason).long(ticks);
    }) else {
        return Some(ticks);
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().long().unwrap_or(ticks))
}

// The world spawn moved.
fn spawn_changed(prev: [i32; 3], rot: [f32; 2]) {
    fire(ev::WORLD_CHANGE, |w| {
        w.int(overworld()).int(SPAWN_CHANGE);
        for c in prev {
            w.double(f64::from(c));
        }
        w.double(f64::from(rot[0]));
        w.double(f64::from(rot[1]));
    });
}

impl Game {
    /// Sets the raining flag of a world through the weather event. A cancel keeps the flag.
    pub(crate) fn set_raining(&mut self, dim: u8, on: bool, cause: &str) -> bool {
        let key = crate::dimension::name(dim);
        if self.world.sky_of(key).1.raining != on {
            if flag_cancelled(dim, RAIN, on, cause) {
                return false;
            }
            self.world.sky_mut(key).1.raining = on;
        }
        true
    }

    /// Sets the thundering flag of a world through the thunder event.
    pub(crate) fn set_thundering(&mut self, dim: u8, on: bool, cause: &str) -> bool {
        let key = crate::dimension::name(dim);
        if self.world.sky_of(key).1.thundering != on {
            if flag_cancelled(dim, THUNDER, on, cause) {
                return false;
            }
            self.world.sky_mut(key).1.thundering = on;
        }
        true
    }

    /// Clears rain and thunder of the active world after a night slept through.
    pub(crate) fn reset_weather_cycle(&mut self, cause: &str) {
        let dim = self.dims.active;
        if self.set_raining(dim, false, cause) {
            self.set_weather_time(dim, 1, 0);
        }
        if self.set_thundering(dim, false, cause) {
            self.set_weather_time(dim, 2, 0);
        }
    }

    /// The weather command in the active world.
    pub(crate) fn command_weather(&mut self, clear: i32, rain: i32, raining: bool, thunder: bool) {
        let dim = self.dims.active;
        for (field, ticks) in [(0, clear), (1, rain), (2, rain)] {
            self.set_weather_time(dim, field, ticks);
        }
        self.set_raining(dim, raining, weather_cause::COMMAND);
        self.set_thundering(dim, thunder, weather_cause::COMMAND);
    }

    /// A plugin wrote the weather flags of a world.
    pub(crate) fn plugin_weather(&mut self, dim: u8, raining: bool, thundering: bool) {
        self.set_raining(dim, raining, weather_cause::PLUGIN);
        self.set_thundering(dim, thundering, weather_cause::PLUGIN);
    }

    /// Notices spawn changes of commands before packets go out.
    pub(crate) fn world_events_check(&mut self) {
        let spawn = (self.world.spawn, self.world.spawn_rot);
        if let Some(prev) = self.world_events.spawn
            && prev != spawn
        {
            spawn_changed(prev.0, prev.1);
        }
        self.world_events.spawn = Some(spawn);
    }

    /// A bolt about to be added at a position. False when a listener cancelled the strike.
    pub(crate) fn strike_allowed(&self, id: i32, pos: [f64; 3], cause: &str) -> bool {
        !lightning(self.dims.active, id, pos, cause)
    }
}

/// The ping hook the network layer calls on its own threads.
pub(crate) struct PingHook(pub(crate) magnetite_jvm::Bridge);

impl magnetite_net::ping::PingHook for PingHook {
    fn listening(&self) -> bool {
        self.0.listening(ev::SERVER_PING)
    }

    fn ping(&self, payload: &[u8]) -> Option<Vec<u8>> {
        self.0.event(ev::SERVER_PING, payload)
    }
}

/// The hook of the server list query. Plugins start after the query does.
pub(crate) struct QueryHook(pub(crate) Arc<GameHost>);

impl magnetite_net::ping::PingHook for QueryHook {
    fn listening(&self) -> bool {
        self.0.bridge.get().is_some_and(|b| b.listening(ids::QUERY))
    }

    fn ping(&self, payload: &[u8]) -> Option<Vec<u8>> {
        self.0.bridge.get()?.event(ids::QUERY, payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_without_listeners_goes_where_asked() {
        for to in [true, false] {
            assert!(!flag_cancelled(0, RAIN, to, weather_cause::COMMAND));
            assert!(!flag_cancelled(0, THUNDER, to, weather_cause::NATURAL));
        }
        assert_eq!(time_skip(0, 0, skip_reason::COMMAND, 500), Some(500));
        assert!(!lightning(0, 3, [0.0; 3], STORM));
    }
}
