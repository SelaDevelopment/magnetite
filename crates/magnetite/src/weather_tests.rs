// The vanilla weather cycle on a small flat world with a player on a detached link.

use crate::game::test_server::TestServer;
use magnetite_command::WeatherData;
use magnetite_protocol::packets::play::GameEvent;
use magnetite_protocol::{Decode, Packet};

// The weather game events player zero got since the last look.
fn events(s: &mut TestServer) -> Vec<(u8, f32)> {
    s.packets(0)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == GameEvent::ID)
                .then(|| GameEvent::decode(&mut r).ok())
                .flatten()
        })
        .map(|e| (e.event, e.param))
        .filter(|e| matches!(e.0, 1 | 2 | 7 | 8))
        .collect()
}

fn world(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    s.drain();
    s
}

#[test]
fn rain_turns_to_thunder_on_its_own_and_the_sky_follows_slowly() {
    let mut s = world("weather-cycle");
    // A sped up cycle, rain in three ticks and thunder in five, no command involved.
    s.game.world.weather = WeatherData {
        rain_time: 3,
        thunder_time: 5,
        ..Default::default()
    };
    let mut seen = Vec::new();
    for _ in 0..3 {
        s.tick();
    }
    assert!(
        s.game.world.weather.raining,
        "the rain timer flipped the flag"
    );
    assert!(!s.game.world.weather.thundering);
    // A new rain duration is drawn on the next tick, like RAIN_DURATION.
    s.tick();
    let rain_time = s.game.world.weather.rain_time;
    assert!((12000..=24000).contains(&rain_time), "{rain_time}");
    s.tick();
    assert!(s.game.world.weather.thundering, "thunder starts by itself");
    s.tick();
    let thunder_time = s.game.world.weather.thunder_time;
    assert!((3600..=15600).contains(&thunder_time), "{thunder_time}");
    // The levels ease up by a hundredth a tick, the flags flipped three and five ticks in.
    let w = s.game.world.weather;
    assert!((w.rain_level - 0.04).abs() < 1e-5, "{}", w.rain_level);
    assert!((w.thunder_level - 0.02).abs() < 1e-5, "{}", w.thunder_level);
    assert!(!w.is_raining(), "a little rain is no rain yet");
    seen.extend(events(&mut s));
    for _ in 0..120 {
        s.tick();
        seen.extend(events(&mut s));
    }
    let w = s.game.world.weather;
    assert_eq!((w.rain_level, w.thunder_level), (1.0, 1.0));
    assert!(w.is_raining() && w.is_thundering());
    // Rain started once, after the rain level passed a fifth, with both levels after it.
    let starts: Vec<usize> = seen
        .iter()
        .enumerate()
        .filter(|(_, e)| e.0 == 1)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(starts.len(), 1, "{seen:?}");
    let at = starts[0];
    assert!(seen[at + 1].0 == 7 && seen[at + 1].1 > 0.2, "{seen:?}");
    assert_eq!(seen[at + 2].0, 8);
    let rain: Vec<f32> = seen.iter().filter(|e| e.0 == 7).map(|e| e.1).collect();
    assert!(rain.windows(2).all(|p| p[1] >= p[0]), "{rain:?}");
    assert_eq!(rain.last(), Some(&1.0));
    assert!(!seen.iter().any(|e| e.0 == 2), "no stop while it rains");
    // Once full the levels stand still and nothing more goes out.
    s.tick();
    assert!(events(&mut s).is_empty());
}

#[test]
fn clear_weather_holds_the_flags_and_the_rule_stops_only_the_timers() {
    let mut s = world("weather-clear");
    s.game.run_command(None, "weather thunder 1000");
    let w = s.game.world.weather;
    assert_eq!(
        (
            w.clear_time,
            w.rain_time,
            w.thunder_time,
            w.raining,
            w.thundering
        ),
        (0, 1000, 1000, true, true)
    );
    for _ in 0..150 {
        s.tick();
    }
    assert!(s.game.world.weather.is_thundering());
    s.drain();
    // Forced clear weather counts down, holds both timers at one and lets the sky clear.
    s.game.run_command(None, "weather clear 500");
    s.tick();
    let w = s.game.world.weather;
    assert_eq!(w.clear_time, 499);
    assert!(!w.raining && !w.thundering);
    assert_eq!((w.rain_time, w.thunder_time), (1, 1));
    let mut seen = Vec::new();
    for _ in 0..110 {
        s.tick();
        seen.extend(events(&mut s));
    }
    assert!(seen.contains(&(2, 0.0)), "rain stopped {seen:?}");
    assert_eq!(s.game.world.weather.rain_level, 0.0);
    // Without the advance weather rule the timers stand, the levels still move.
    s.game.run_command(None, "gamerule advance_weather false");
    s.game.world.weather.raining = true;
    s.game.world.weather.rain_time = 40;
    let before = s.game.world.weather.clear_time;
    for _ in 0..10 {
        s.tick();
    }
    let w = s.game.world.weather;
    assert_eq!((w.clear_time, w.rain_time), (before, 40));
    assert!((w.rain_level - 0.1).abs() < 1e-5, "{}", w.rain_level);
}

#[test]
fn players_joining_in_the_rain_get_the_vanilla_weather_packets() {
    let mut s = world("weather-join");
    s.game.world.weather = WeatherData {
        raining: true,
        thundering: true,
        rain_time: 5000,
        thunder_time: 5000,
        ..Default::default()
    };
    s.game.world.weather.prepare();
    s.game.world.weather.thunder_level = 0.5;
    s.join(1, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let got: Vec<(u8, f32)> = s
        .packets(1)
        .iter()
        .filter_map(|b| {
            let mut r = b.as_slice();
            let pid = magnetite_protocol::read_varint(&mut r).ok()?;
            (pid == GameEvent::ID)
                .then(|| GameEvent::decode(&mut r).ok())
                .flatten()
        })
        .map(|e| (e.event, e.param))
        .collect();
    let at = got.iter().position(|e| e.0 == 1).expect("start raining");
    assert_eq!(got[at + 1], (7, 1.0));
    // The thunder level goes out weighed by the rain, like getThunderLevel.
    assert_eq!(got[at + 2].0, 8);
    assert!((got[at + 2].1 - 0.5).abs() < 0.05, "{got:?}");
}

#[test]
fn chunks_near_players_count_the_ticks_they_are_inhabited() {
    let mut s = world("weather-inhabited");
    let id = *s.game.views.keys().next().expect("p0");
    let p = s.game.entities.get(id).expect("player").pos;
    let home = magnetite_world::ChunkPos::new((p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4);
    let far = magnetite_world::ChunkPos::new(home.x + 30, home.z);
    s.game.ensure_chunk(far);
    let time = |s: &TestServer, c| {
        s.game
            .chunks
            .get(&c)
            // Safe because no stage runs between ticks.
            .map(|cell| unsafe { cell.get() }.meta.inhabited_time)
            .unwrap_or(-1)
    };
    let (a, b) = (time(&s, home), time(&s, far));
    for _ in 0..20 {
        s.tick();
    }
    assert_eq!(time(&s, home) - a, 20, "one tick each tick near a player");
    assert_eq!(time(&s, far), b, "far chunks stay");
}
