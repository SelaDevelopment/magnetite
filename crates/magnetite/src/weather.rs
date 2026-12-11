// The vanilla weather cycle and the levels the sky eases towards, like advanceWeatherCycle.

use crate::game::Game;
use crate::world_events::weather_cause;
use magnetite_command::server::{RAIN_DELAY, RAIN_DURATION, THUNDER_DELAY, THUNDER_DURATION};
use magnetite_net::Link;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::GameEvent;
use std::sync::Arc;

/// Game event ids of the weather packets, like ClientboundGameEventPacket.
mod event {
    pub const START_RAINING: u8 = 1;
    pub const STOP_RAINING: u8 = 2;
    pub const RAIN_LEVEL_CHANGE: u8 = 7;
    pub const THUNDER_LEVEL_CHANGE: u8 = 8;
}

fn packet(event: u8, param: f32) -> Arc<Vec<u8>> {
    Arc::new(GameEvent { event, param }.to_bytes())
}

// A draw from an inclusive range like UniformInt sample.
fn sample(range: (i32, i32)) -> i32 {
    range.0
        + magnetite_entity::entity_rng()
            .next_int(range.1 - range.0 + 1)
            .max(0)
}

impl Game {
    /// One tick of weather. Timers run only when the rule allows, levels always move.
    pub(crate) fn advance_weather(&mut self, advance: bool) {
        let was_raining = self.world.weather.is_raining();
        if advance {
            let w = self.world.weather;
            let (mut clear, mut thunder_time, mut rain_time) =
                (w.clear_time, w.thunder_time, w.rain_time);
            let (mut thundering, mut raining) = (w.thundering, w.raining);
            if clear > 0 {
                clear -= 1;
                thunder_time = i32::from(!thundering);
                rain_time = i32::from(!raining);
                thundering = false;
                raining = false;
            } else {
                if thunder_time > 0 {
                    thunder_time -= 1;
                    if thunder_time == 0 {
                        thundering = !thundering;
                    }
                } else if thundering {
                    thunder_time = sample(THUNDER_DURATION);
                } else {
                    thunder_time = sample(THUNDER_DELAY);
                }
                if rain_time > 0 {
                    rain_time -= 1;
                    if rain_time == 0 {
                        raining = !raining;
                    }
                } else if raining {
                    rain_time = sample(RAIN_DURATION);
                } else {
                    rain_time = sample(RAIN_DELAY);
                }
            }
            let w = &mut self.world.weather;
            w.thunder_time = thunder_time;
            w.rain_time = rain_time;
            w.clear_time = clear;
            self.set_thundering(thundering, weather_cause::NATURAL);
            self.set_raining(raining, weather_cause::NATURAL);
        }
        let w = &mut self.world.weather;
        w.o_thunder_level = w.thunder_level;
        let step = if w.thundering { 0.01 } else { -0.01 };
        w.thunder_level = (w.thunder_level + step).clamp(0.0, 1.0);
        w.o_rain_level = w.rain_level;
        let step = if w.raining { 0.01 } else { -0.01 };
        w.rain_level = (w.rain_level + step).clamp(0.0, 1.0);
        self.send_weather_levels(was_raining);
    }

    // The level changes and rain start or stop for players. Plugin weather keeps its rain.
    fn send_weather_levels(&self, was_raining: bool) {
        let w = self.world.weather;
        let rain = (w.o_rain_level != w.rain_level)
            .then(|| packet(event::RAIN_LEVEL_CHANGE, w.rain_level));
        let thunder = (w.o_thunder_level != w.thunder_level)
            .then(|| packet(event::THUNDER_LEVEL_CHANGE, w.thunder_level));
        let flip = (was_raining != w.is_raining()).then(|| {
            let kind = if was_raining {
                event::STOP_RAINING
            } else {
                event::START_RAINING
            };
            [
                packet(kind, 0.0),
                packet(event::RAIN_LEVEL_CHANGE, w.rain_level),
                packet(event::THUNDER_LEVEL_CHANGE, w.thunder_level),
            ]
        });
        if rain.is_none() && thunder.is_none() && flip.is_none() {
            return;
        }
        let own = self.host.player_ops.lock().weather.clone();
        for (id, v) in &self.views {
            if !crate::dimension::has_weather(v.dim) {
                continue;
            }
            if let Some(&downfall) = own.get(id) {
                if downfall && let Some(t) = &thunder {
                    v.link.send_raw(t.clone());
                }
                continue;
            }
            for p in rain.iter().chain(&thunder) {
                v.link.send_raw(p.clone());
            }
            for p in flip.iter().flatten() {
                v.link.send_raw(p.clone());
            }
        }
    }

    /// The weather a joining or travelling player gets, like PlayerList sendLevelInfo.
    pub(crate) fn send_weather_info(&self, link: &Link, dim: u8) {
        let w = self.world.weather;
        if !crate::dimension::has_weather(dim) || !w.is_raining() {
            return;
        }
        link.send_raw(packet(event::START_RAINING, 0.0));
        link.send_raw(packet(event::RAIN_LEVEL_CHANGE, w.rain_level));
        link.send_raw(packet(
            event::THUNDER_LEVEL_CHANGE,
            w.thunder_level * w.rain_level,
        ));
    }
}

#[cfg(test)]
#[path = "weather_tests.rs"]
mod tests;
