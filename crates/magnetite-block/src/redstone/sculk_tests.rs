// Vibration listeners of sculk sensors, shriekers and catalysts on the test world.

use super::testlevel::TestLevel;
use crate::level::Level;
use crate::sculk::{self, SculkCall};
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

// Delivers emitted events to the block listeners within range, like the game dispatcher.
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

#[test]
fn sneaking_and_dampened_steps_are_ignored() {
    let mut l = world();
    l.put([0, 1, 0], "sculk_sensor", &[]);
    let time = l.game_time();
    let mut quiet = player(7);
    quiet.careful = true;
    assert_eq!(hear_all(&mut l, &step([3.5, 1.0, 0.5], quiet), time), 0);
    let wool = crate::state::default_of("minecraft:white_wool");
    let on_wool = Emission::new(GameEvent::Step, [3.5, 1.0, 0.5])
        .by(Some(player(7)))
        .with_state(Some(wool));
    assert_eq!(hear_all(&mut l, &on_wool, time), 0);
    // A sneaking player still makes noise that is not a quiet event.
    let place = Emission::at_block(GameEvent::BlockPlace, [3, 1, 0]).by(Some(quiet));
    assert_eq!(hear_all(&mut l, &place, time), 1);
}

#[test]
fn wool_blocks_and_range_limits() {
    let mut l = world();
    l.put([0, 1, 0], "sculk_sensor", &[]);
    l.put_raw([2, 1, 0], "white_wool", &[]);
    let time = l.game_time();
    assert_eq!(hear_all(&mut l, &step([4.5, 1.0, 0.5], player(7)), time), 0);
    assert_eq!(hear_all(&mut l, &step([0.5, 1.0, 9.5], player(7)), time), 0);
    assert_eq!(hear_all(&mut l, &step([0.5, 1.0, 5.5], player(7)), time), 1);
}

#[test]
fn calibrated_sensor_filters_by_back_input() {
    let mut l = world();
    let sensor = [0, 1, 0];
    l.put_raw(sensor, "calibrated_sculk_sensor", &[("facing", "north")]);
    // The back of a north facing sensor is south, a lever there gives full power.
    l.put_raw([0, 1, 1], "redstone_block", &[]);
    let time = l.game_time();
    assert_eq!(
        hear_all(&mut l, &step([3.5, 1.0, -0.5], player(7)), time),
        0
    );
    l.put_raw([0, 1, 1], "air", &[]);
    assert_eq!(
        hear_all(&mut l, &step([12.5, 1.0, 0.5], player(7)), time),
        1
    );
}

#[test]
fn amethyst_resonates_the_frequency() {
    let mut l = world();
    let sensor = [0, 1, 0];
    l.put(sensor, "sculk_sensor", &[]);
    l.put_raw([0, 2, 0], "amethyst_block", &[]);
    let time = l.game_time();
    let e = Emission::at_block(GameEvent::BlockPlace, [2, 1, 0]).by(Some(player(7)));
    assert_eq!(hear_all(&mut l, &e, time), 1);
    for _ in 0..6 {
        l.tick();
    }
    assert_eq!(l.prop(sensor, "sculk_sensor_phase"), Some("active"));
    assert!(l.vibes.iter().any(|v| v.event == GameEvent::Resonate13));
    let clicks = l
        .vibes
        .iter()
        .find(|v| v.event == GameEvent::SculkSensorTendrilsClicking)
        .expect("tendrils event");
    assert_eq!(clicks.source.map(|s| s.id), Some(7));
}

#[test]
fn a_shrieker_hears_a_sensor_and_asks_to_shriek() {
    let mut l = world();
    let shrieker = [0, 1, 0];
    l.put(shrieker, "sculk_shrieker", &[]);
    let time = l.game_time();
    let e =
        Emission::at_block(GameEvent::SculkSensorTendrilsClicking, [3, 1, 0]).by(Some(player(9)));
    assert_eq!(hear_all(&mut l, &e, time), 1);
    let no_player = Emission::at_block(GameEvent::SculkSensorTendrilsClicking, [3, 1, 1]);
    assert_eq!(hear_all(&mut l, &no_player, time), 0);
    for _ in 0..6 {
        l.tick();
    }
    assert_eq!(
        l.sculk_calls,
        vec![SculkCall::Shriek {
            pos: shrieker,
            player: 9
        }]
    );
    sculk::shriek(&mut l, shrieker, 2, Some(9));
    assert_eq!(l.prop(shrieker, "shrieking"), Some("true"));
    assert!(l.vibes.iter().any(|v| v.event == GameEvent::Shriek));
    l.run(95);
    assert_eq!(l.prop(shrieker, "shrieking"), Some("false"));
    assert!(l.sculk_calls.contains(&SculkCall::Respond {
        pos: shrieker,
        warning: 2
    }));
}

#[test]
fn a_catalyst_blooms_and_spreads_sculk() {
    let mut l = world();
    let catalyst = [0, 1, 0];
    l.put(catalyst, "sculk_catalyst", &[]);
    let mut dying = Source {
        kind: magnetite_data::entities::by_name("minecraft:zombie")
            .unwrap()
            .id,
        living: true,
        unresolved: false,
        ..Source::by_id(3)
    };
    dying.xp_reward = 5;
    let e = Emission::new(GameEvent::EntityDie, [2.5, 1.0, 0.5]).by(Some(dying));
    let bloom = sculk::catalyst_hear(&mut l, catalyst, &e).expect("catalyst hears a death");
    assert!(bloom.took_xp);
    assert_eq!(l.prop(catalyst, "bloom"), Some("true"));
    for _ in 0..200 {
        l.tick();
    }
    assert_eq!(l.prop(catalyst, "bloom"), Some("false"));
    let sculk_blocks = (-6..=6)
        .flat_map(|x| (-6..=6).map(move |z| [x, 0, z]))
        .filter(|p| l.name(*p) == "minecraft:sculk")
        .count();
    assert!(sculk_blocks > 0, "the charge turned stone into sculk");
}
