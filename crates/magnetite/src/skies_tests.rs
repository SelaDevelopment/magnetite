// Clocks and weather of several worlds.

use super::*;
use crate::dimension::{END, NETHER};
use crate::game::test_server::TestServer;
use crate::plugin_client::sub;
use magnetite_command::rules::Value;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::{CommandSuggestions, GameEvent};
use magnetite_protocol::{Decode, Packet};

const THE_END: usize = 1;

fn sent<P: Packet + Decode>(s: &mut TestServer) -> Vec<P> {
    let of = |b: &Vec<u8>| {
        let mut r = b.as_slice();
        let pid = magnetite_protocol::read_varint(&mut r).ok()?;
        (pid == P::ID).then(|| P::decode(&mut r).ok()).flatten()
    };
    s.packets(0).iter().filter_map(|b| of(b)).collect()
}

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

fn ask(s: &TestServer, id: i32, op: i32, mode: i32, time: i64) {
    let mut w = WireWriter::new();
    w.int(id).int(op).int(mode).long(time);
    let bytes = w.finish();
    let host = s.game.host.clone();
    host.plugin_client(&mut WireReader::new(&bytes)).unwrap();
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
fn the_time_command_moves_the_clock_of_the_world_it_runs_in() {
    let mut s = TestServer::new("skies-command");
    let mut run = |line: &str| s.game.run_console_capture(line);
    assert_eq!(run("execute in the_end run time set 400").0, 400);
    assert_eq!(run("time of the_end query time").0, 0);
    let (code, text) = run("execute in the_nether run time set 400");
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        run("execute in the_nether run time of overworld set 9000").0,
        9000
    );
    assert_eq!(run("time set noon").0, 30_000);
    assert_eq!(run("time query day").0, 6000);
    assert_eq!(run("time query day repetition").0, 1);
    assert_eq!(run("time of the_end query day").0, 0);
    assert_eq!(ticks(&s, END, THE_END), 400);
    assert_eq!(ticks(&s, END, clock::OVERWORLD), 0);
    assert_eq!(ticks(&s, NETHER, clock::OVERWORLD), 9000);
}

#[test]
fn rules_and_difficulty_change_in_the_chosen_world() {
    let mut s = TestServer::new("skies-rules");
    let before = s.game.world.difficulty_of(name(OVERWORLD));
    let mut run = |line: &str| s.game.run_console_capture(line);
    run("execute in the_nether run gamerule advance_time false");
    run("execute in the_nether run difficulty hard");
    assert_eq!(run("gamerule advance_time").0, 1);
    assert_eq!(run("execute in the_nether run gamerule advance_time").0, 0);
    let w = &s.game.world;
    assert!(w.cmd.rules_of(name(OVERWORLD)).bool(rule::ADVANCE_TIME));
    assert!(!w.cmd.rules_of(name(NETHER)).bool(rule::ADVANCE_TIME));
    assert_eq!(w.difficulty_of(name(NETHER)).0 as i32, 3);
    assert_eq!(w.difficulty_of(name(OVERWORLD)), before);
}

#[test]
fn the_seed_is_the_one_of_the_chosen_world() {
    let mut s = TestServer::new("skies-seed");
    let dim = crate::cmd_host::bounds_tests::pack_world(&mut s, "skies_test:own", 0, 64);
    let mut def = s.game.worlds.get(dim).expect("the world").clone();
    def.seed = s.game.world.seed + 5;
    s.game.worlds.insert(def);
    let here = s.game.run_console_capture("seed").0;
    let there = "execute in skies_test:own run seed";
    assert_eq!(s.game.run_console_capture(there).0, here.wrapping_add(5));
}

#[test]
fn rain_falls_in_one_world() {
    let (mut s, _) = joined("skies-rain");
    let files = s.game.store.files.clone();
    let root = s.game.store.root.clone();
    load(&files, &root, name(END), false, &mut s.game.world);
    s.game
        .run_command(None, "execute in the_nether run weather thunder 1000");
    s.game.run_command(None, "weather rain 700");
    let of = |s: &TestServer, dim| s.game.world.sky_of(name(dim)).1;
    assert!(of(&s, NETHER).thundering && !of(&s, OVERWORLD).thundering);
    assert_eq!(of(&s, END).rain_time, 0);
    for _ in 0..30 {
        s.tick();
    }
    assert_eq!(of(&s, NETHER).rain_time, 1000, "no sky to rain from");
    assert_eq!(of(&s, OVERWORLD).rain_time, 670);
    assert_eq!(s.game.storms_in(OVERWORLD), [true, false]);
    assert_eq!(s.game.storms_in(NETHER), [false, false]);
    let events: Vec<GameEvent> = sent(&mut s);
    assert!(events.iter().any(|e| e.event == 1), "the rain started");
}

#[test]
fn players_hear_only_of_the_clocks_of_their_world() {
    let (mut s, id) = joined("skies-packets");
    s.game.change_clock(NETHER, clock::OVERWORLD, |c| c.set(1));
    assert!(sent::<SetTime>(&mut s).is_empty());
    s.game
        .change_clock(OVERWORLD, clock::OVERWORLD, |c| c.set(70_000));
    let seen: Vec<SetTime> = sent(&mut s);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].clocks.len(), CLOCKS.len());
    assert_eq!(seen[0].clocks[0].total_ticks, 70_000);
    // The rule stops the clock clients run by themselves.
    s.game.set_rule(rule::ADVANCE_TIME, Value::Bool(false));
    assert_eq!(sent::<SetTime>(&mut s)[0].clocks[0].rate, 0.0);
    s.game.set_rule(rule::ADVANCE_TIME, Value::Bool(true));
    assert_eq!(sent::<SetTime>(&mut s)[0].clocks[0].rate, 1.0);
    // A fixed time stays in the day of the world.
    ask(&s, id, sub::TIME, 0, 500);
    s.game.apply_player_ops();
    let own = sent::<SetTime>(&mut s)[0].clocks[0].clone();
    assert_eq!((own.total_ticks, own.rate), (48_500, 0.0));
    ask(&s, id, sub::TIME, 1, 500);
    s.game.apply_player_ops();
    let own = sent::<SetTime>(&mut s)[0].clocks[0].clone();
    assert_eq!((own.total_ticks, own.rate), (70_500, 1.0));
    ask(&s, id, sub::TIME, -1, 0);
    s.game.apply_player_ops();
    assert_eq!(sent::<SetTime>(&mut s)[0].clocks[0].total_ticks, 70_000);
    // The regular game time packet leaves the clocks alone.
    for _ in 0..20 {
        s.tick();
    }
    let seen: Vec<SetTime> = sent(&mut s);
    assert!(!seen.is_empty() && seen.iter().all(|p| p.clocks.is_empty()));
}

#[test]
fn time_suggestions_follow_the_world_of_the_player() {
    let (mut s, id) = joined("skies-suggestions");
    s.game.run_command(None, "op p0");
    let offered = |s: &mut TestServer, line: &str| {
        s.drain();
        s.game.suggestions.push((id, 1, line.to_owned()));
        s.tick();
        let found: Vec<CommandSuggestions> = sent(s);
        let all = found.into_iter().flat_map(|p| p.suggestions);
        let texts: Vec<String> = all.map(|e| e.text).collect();
        texts.contains(&"minecraft:noon".to_owned())
    };
    assert!(offered(&mut s, "/time set "));
    assert!(!offered(&mut s, "/time of the_end set "));
    s.game
        .run_console_capture("execute in the_end run tp p0 0 70 0");
    s.tick();
    assert!(!offered(&mut s, "/time set "));
    assert!(offered(&mut s, "/time of overworld set "));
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
