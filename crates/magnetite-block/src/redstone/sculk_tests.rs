// Vibration listeners of sculk sensors, shriekers and catalysts on the test world.

use super::testlevel::TestLevel;
use crate::level::Level;
use crate::sculk::{self};
use magnetite_entity::gameevent::{Emission, GameEvent, Source};

fn player(id: i32) -> Source {
    Source {
        kind: magnetite_data::entities::by_name("minecraft:player")
            .unwrap()
            .id,
        living: true,
        targetable: true,
        player: Some(id),
        unresolved: false,
        ..Source::by_id(id)
    }
}

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-20..=20, -20..=20);
    l
}

// Delivers emitted events to the block listeners within range.
fn deliver(l: &mut TestLevel) {
    let events = std::mem::take(&mut l.vibes);
    let time = l.game_time();
    for e in events {
        hear_all(l, &e, time);
    }
}

fn hear_all(l: &mut TestLevel, e: &Emission, time: i64) -> usize {
    let mut heard = 0;
    for x in -20..=20 {
        for y in 0..4 {
            for z in -20..=20 {
                let p = [x, y, z];
                let Some(kind) = l.block_entity(p).map(|b| b.kind.clone()) else {
                    continue;
                };
                let Some(r) = sculk::listener_radius(&kind) else {
                    continue;
                };
                let at = magnetite_entity::gameevent::center(p);
                if magnetite_entity::gameevent::in_listener_range(at, e.pos, r)
                    && sculk::hear(l, p, &kind, e, time)
                {
                    heard += 1;
                }
            }
        }
    }
    heard
}

fn step(at: [f64; 3], s: Source) -> Emission {
    let grass = crate::state::default_of("minecraft:stone");
    Emission::new(GameEvent::Step, at)
        .by(Some(s))
        .with_state(Some(grass))
}

#[test]
fn a_step_powers_a_sensor_by_distance() {
    let mut l = world();
    let sensor = [0, 1, 0];
    l.put(sensor, "sculk_sensor", &[]);
    let time = l.game_time();
    assert_eq!(hear_all(&mut l, &step([3.5, 1.0, 0.5], player(7)), time), 1);
    for _ in 0..8 {
        l.tick();
        deliver(&mut l);
    }
    assert_eq!(l.prop(sensor, "sculk_sensor_phase"), Some("active"));
    // Three blocks away with a radius of eight.
    assert_eq!(l.int(sensor, "power"), 10);
    assert!(
        l.sounds
            .iter()
            .any(|s| s.ends_with("sculk_sensor.clicking"))
    );
    l.run(45);
    assert_eq!(l.prop(sensor, "sculk_sensor_phase"), Some("inactive"));
}
