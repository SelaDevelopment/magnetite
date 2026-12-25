// Clocks and weather of several worlds.

use super::*;
use crate::dimension::{END, NETHER};
use crate::game::test_server::TestServer;
use magnetite_command::rules::Value;

const THE_END: usize = 1;

fn joined(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    s.drain();
    let id = *s.game.views.keys().next().unwrap();
    (s, id)
}

fn ticks(s: &TestServer, dim: u8, clock: usize) -> i64 {
    s.game.world.sky_of(name(dim)).0[clock].ticks
}

#[test]
fn every_world_counts_its_own_clocks() {
    let mut s = TestServer::new("skies-clocks");
    s.game.change_clock(END, THE_END, |c| c.set(500));
    s.game.with_dim(NETHER, |g| {
        g.set_rule(rule::ADVANCE_TIME, Value::Bool(false));
    });
    let nether = ticks(&s, NETHER, clock::OVERWORLD);
    let day = ticks(&s, OVERWORLD, clock::OVERWORLD);
    for _ in 0..10 {
        s.tick();
    }
    assert_eq!(ticks(&s, END, THE_END), 510);
    assert_eq!(ticks(&s, OVERWORLD, THE_END), 10);
    assert_eq!(ticks(&s, OVERWORLD, clock::OVERWORLD), day + 10);
    assert_eq!(ticks(&s, NETHER, clock::OVERWORLD), nether);
}

#[test]
fn every_world_saves_its_own_sky() {
    let mut s = TestServer::new("skies-saved");
    s.game.change_clock(END, THE_END, |c| {
        c.ticks = 321;
        c.partial = 0.5;
        c.rate = 1.5;
    });
    s.game.command_weather(40, 0, false, false);
    s.game
        .with_dim(NETHER, |g| g.command_weather(0, 60, true, true));
    s.game.save_world_data();
    s.game.store.flush();
    let store = &s.game.store;
    let mut w = WorldState::default();
    w.set_day_time(8000);
    for dim in [NETHER, END] {
        load(&store.files, &store.root, name(dim), true, &mut w);
    }
    let (clocks, weather) = w.sky_of(name(END));
    assert_eq!(clocks[THE_END].ticks, 321);
    assert_eq!((clocks[THE_END].partial, clocks[THE_END].rate), (0.5, 1.5));
    assert_eq!(weather.clear_time, 0);
    let weather = w.sky_of(name(NETHER)).1;
    assert_eq!((weather.rain_time, weather.thunder_time), (60, 60));
    assert!(weather.raining && weather.thundering);
}

#[test]
fn worlds_of_an_older_save_start_with_the_shared_sky() {
    let s = TestServer::new("skies-older-save");
    let store = &s.game.store;
    let mut w = WorldState::default();
    w.set_day_time(8000);
    w.weather.rain_time = 55;
    let root = store.root.join("nothing");
    load(&store.files, &root, name(NETHER), true, &mut w);
    load(&store.files, &root, "test:fresh", false, &mut w);
    let (clocks, weather) = w.sky_of(name(NETHER));
    assert_eq!((clocks[0].ticks, weather.rain_time), (8000, 55));
    let (clocks, weather) = w.sky_of("test:fresh");
    assert_eq!((clocks[0].ticks, weather.rain_time), (0, 0));
}

#[test]
fn plugins_see_and_set_the_sky_of_each_world() {
    let (mut s, _) = joined("skies-plugins");
    s.game.change_clock(END, THE_END, |c| c.set(777));
    s.game.change_clock(NETHER, clock::OVERWORLD, |c| c.set(50));
    s.game.plugin_weather(END, true, false);
    assert_eq!(s.game.glance(END)[..2], [777, 1]);
    assert_eq!(s.game.glance(NETHER)[..2], [0, 0], "no clock and no day");
    assert_eq!(s.game.glance(OVERWORLD)[1] & BRIGHT, BRIGHT);
    s.game.world.set_day_time(18_000);
    assert_eq!(s.game.glance(OVERWORLD)[1], 0);
}
