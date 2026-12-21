// Unit tests of fire and cold.

use super::*;
use crate::game::test_server::TestServer;

#[test]
fn fire_thaws_a_player() {
    let mut s = TestServer::new("fire-thaws");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let e = s.game.entities.get_mut(pid).expect("player");
    state(e).expect("state").frozen_ticks = 90;
    ignite_for_seconds(e, 2.0);
    let st = state(e).expect("state");
    assert_eq!((st.frozen_ticks, st.fire_ticks), (0, 40));
}

// A player in a fresh test world.
fn burning(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    (s, pid)
}

fn fire(e: &mut GameEntity) -> i32 {
    state(e).expect("state").fire_ticks
}

#[test]
fn a_burn_hurts_before_it_counts_down() {
    let (mut s, pid) = burning("fire-counts");
    let e = s.game.entities.get_mut(pid).expect("player");
    ignite_for_seconds(e, 1.0);
    let health = |e: &mut GameEntity| state(e).expect("state").health;
    let full = health(e);
    let mut fx = Vec::new();
    burn_down(e, 100, &mut fx);
    assert_eq!((fire(e), health(e)), (19, full - 1.0));
    for t in 101..120 {
        burn_down(e, t, &mut fx);
    }
    assert_eq!((fire(e), health(e)), (0, full - 1.0));
}

#[test]
fn fire_catches_on_after_a_second_even_with_resistance() {
    let (mut s, pid) = burning("fire-catches");
    s.game.run_console_capture("effect give @a fire_resistance");
    let e = s.game.entities.get_mut(pid).expect("player");
    for t in 0..19 {
        touch_fire(e, [0, 0, 0], 100 + t);
        touch_fire(e, [1, 0, 0], 100 + t);
    }
    assert!(fire(e) < 0, "two blocks of fire count once");
    touch_fire(e, [0, 0, 0], 119);
    assert_eq!(fire(e), 160);
    // Away from fire the second starts over.
    state(e).expect("state").fire_ticks = -3;
    burn_down(e, 200, &mut Vec::new());
    assert_eq!(fire(e), -CATCHES_AFTER);
}

#[test]
fn fire_that_ends_the_cold_hisses_once() {
    let (mut s, pid) = burning("fire-hisses");
    let e = s.game.entities.get_mut(pid).expect("player");
    e.age += 100;
    let hisses = |e: &mut GameEntity| {
        let mut fx = Vec::new();
        warm(e, &mut fx);
        fx.iter()
            .filter(|f| matches!(f, Effect::Sound { .. }))
            .count()
    };
    assert_eq!(hisses(e), 0, "it was not cold");
    state(e).expect("state").frozen_ticks = 50;
    assert_eq!(hisses(e), 1);
    state(e).expect("state").frozen_ticks = 50;
    assert_eq!(hisses(e), 0, "the sound rests for a second");
    e.age += 20;
    state(e).expect("state").frozen_ticks = 50;
    assert_eq!(hisses(e), 1);
}
