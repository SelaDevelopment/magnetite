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
    // A sped up cycle.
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
    // A new rain duration is drawn on the next tick.
    s.tick();
    let rain_time = s.game.world.weather.rain_time;
    assert!((12000..=24000).contains(&rain_time), "{rain_time}");
    s.tick();
    assert!(s.game.world.weather.thundering, "thunder starts by itself");
    s.tick();
    let thunder_time = s.game.world.weather.thunder_time;
    assert!((3600..=15600).contains(&thunder_time), "{thunder_time}");
    // The levels ease up by a hundredth a tick.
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
    // Rain started once.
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
