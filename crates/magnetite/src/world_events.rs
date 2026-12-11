// World events on the Server thread, weather, lightning, spawn and time skips, plus ping.

use crate::game::Game;
use crate::plugin_events::{cancelled, fire};
use magnetite_jvm::events as ev;

/// What the world events saw last, so changes made by commands are noticed once.
#[derive(Debug, Default)]
pub(crate) struct WorldEvents {
    // The raining and thundering flags of the weather data.
    weather: Option<(bool, bool)>,
    spawn: Option<([i32; 3], [f32; 2])>,
    /// Cause of the next bolt the summon path adds, the command when none.
    pub(crate) bolt_cause: Option<&'static str>,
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

/// Lightning causes by their Bukkit names.
pub(crate) mod lightning_cause {
    /// A thunderstorm.
    pub(crate) const WEATHER: &str = "WEATHER";
    /// The summon command.
    pub(crate) const COMMAND: &str = "COMMAND";
    /// A channeling trident.
    pub(crate) const ENCHANTMENT: &str = "ENCHANTMENT";
    /// A skeleton horse trap.
    pub(crate) const TRAP: &str = "TRAP";
}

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
fn flag_cancelled(sub: i32, to: bool, cause: &str) -> bool {
    cancelled(ev::WEATHER, |w| {
        w.int(overworld()).int(sub).int(i32::from(to)).str(cause);
    })
}

/// A lightning bolt about to strike, before it exists. True when a listener cancelled it.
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

/// A jump of the overworld clock. None when cancelled, else the ticks to skip.
pub(crate) fn time_skip(reason: &str, ticks: i64) -> Option<i64> {
    let Some(v) = fire(ev::WORLD_CHANGE, |w| {
        w.int(overworld()).int(TIME_SKIP).str(reason).long(ticks);
    }) else {
        return Some(ticks);
    };
    if v.cancelled() {
        return None;
    }
    Some(v.reader().long().unwrap_or(ticks))
}

// The world spawn moved, with where it was.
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
    /// Sets the raining flag through the weather event like Paper. A cancel keeps the flag.
    pub(crate) fn set_raining(&mut self, on: bool, cause: &str) {
        if self.world.weather.raining != on && !flag_cancelled(RAIN, on, cause) {
            self.world.weather.raining = on;
        }
        self.note_weather();
    }

    /// Sets the thundering flag through the thunder event, like setThundering of Paper.
    pub(crate) fn set_thundering(&mut self, on: bool, cause: &str) {
        if self.world.weather.thundering != on && !flag_cancelled(THUNDER, on, cause) {
            self.world.weather.thundering = on;
        }
        self.note_weather();
    }

    fn note_weather(&mut self) {
        let w = self.world.weather;
        self.world_events.weather = Some((w.raining, w.thundering));
    }

    /// Clears rain and thunder after a night slept through, like ServerLevel resetWeatherCycle.
    pub(crate) fn reset_weather_cycle(&mut self, cause: &str) {
        self.world.weather.rain_time = 0;
        self.set_raining(false, cause);
        self.world.weather.thunder_time = 0;
        self.set_thundering(false, cause);
    }

    /// A plugin wrote the weather flags, the plugin cause of Paper setStorm and setThundering.
    pub(crate) fn plugin_weather(&mut self, raining: bool, thundering: bool) {
        self.set_raining(raining, weather_cause::PLUGIN);
        self.set_thundering(thundering, weather_cause::PLUGIN);
    }

    /// Notices weather and spawn changes of commands before packets go out. A cancel reverts.
    pub(crate) fn world_events_check(&mut self) {
        let w = self.world.weather;
        if let Some(seen) = self.world_events.weather
            && seen != (w.raining, w.thundering)
        {
            self.world.weather.raining = seen.0;
            self.world.weather.thundering = seen.1;
            self.set_raining(w.raining, weather_cause::COMMAND);
            self.set_thundering(w.thundering, weather_cause::COMMAND);
        }
        self.note_weather();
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

    /// Plugin checks of an entity the summon path adds. False when a listener cancelled it.
    pub(crate) fn summon_allowed<P>(
        &mut self,
        e: &magnetite_entity::Entity<P>,
        pos: [f64; 3],
    ) -> bool {
        use magnetite_entity::vehicle_events::{Ref, create};
        if e.kind.name == "minecraft:lightning_bolt" {
            let cause = self
                .world_events
                .bolt_cause
                .take()
                .unwrap_or(lightning_cause::COMMAND);
            return self.strike_allowed(e.id, pos, cause);
        }
        let vehicle = matches!(
            e.ext(),
            Some(magnetite_entity::Ext::Boat(_) | magnetite_entity::Ext::Cart(_))
        );
        !(vehicle && create(Ref::of(e)))
    }

    /// Work after the summon path added an entity, a real bolt sets its fire.
    pub(crate) fn summoned(&mut self, id: i32, kind: &str, pos: [f64; 3]) {
        if kind == "minecraft:lightning_bolt" {
            self.lightning_fire(id, pos);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_without_listeners_goes_where_asked() {
        for to in [true, false] {
            assert!(!flag_cancelled(RAIN, to, weather_cause::COMMAND));
            assert!(!flag_cancelled(THUNDER, to, weather_cause::NATURAL));
        }
        assert_eq!(time_skip(skip_reason::COMMAND, 500), Some(500));
        assert!(!lightning(0, 3, [0.0; 3], lightning_cause::WEATHER));
    }
}
