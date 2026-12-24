// What the metrics service reads of a running game.

use super::*;
use crate::game::test_server::TestServer;
use std::time::Duration;

fn call(s: &TestServer, args: &[i32]) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    for &a in args {
        w.int(a);
    }
    s.game.host.host_call(METRICS, 0, &w.finish())
}

fn cost(ms: f32) -> Cost {
    Cost {
        ticks: 1,
        ms,
        longest: ms,
    }
}

#[test]
fn a_window_forgets_what_is_older() {
    let mut w = Windows::<Cost>::default();
    for tick in 1..=1000 {
        w.add(tick, &cost(if tick == 700 { 50.0 } else { 1.0 }));
    }
    let short = w.sum(0, 1000);
    assert!((91..=100).contains(&short.ticks), "{}", short.ticks);
    assert_eq!((short.longest, short.ms), (1.0, short.ticks as f32));
    let long = w.sum(2, 1000);
    assert_eq!((long.ticks, long.longest), (1000, 50.0));
    // Without new ticks the window runs empty.
    assert_eq!(w.sum(0, 1100).ticks, 0);
}

#[test]
fn the_rate_follows_the_starts_of_the_ticks() {
    let m = Meter::default();
    assert_eq!((m.rate(0), m.times(0)), (20.0, Vec::new()));
    let start = Instant::now();
    for i in 0..300u32 {
        // The first ticks were slower than the last hundred.
        let at = if i < 200 {
            i * 200
        } else {
            40_000 + (i - 200) * 100
        };
        m.tick(start + Duration::from_millis(u64::from(at)), i as f32);
    }
    let (rate, times) = (m.rate(0), m.times(0));
    assert!((rate - 10.0).abs() < 1.0e-6, "{rate}");
    assert_eq!(times, (200..300).map(|i| i as f32).collect::<Vec<_>>());
    let (rate, times) = (m.rate(4), m.times(4));
    assert!(rate < 7.0 && times.len() == 300, "{rate}");
    // Fast ticks count as twenty.
    let m = Meter::default();
    for i in 0..10 {
        m.tick(start + Duration::from_millis(i), 1.0);
    }
    assert_eq!(m.rate(0), 20.0);
}

#[test]
fn only_the_longest_window_of_times_is_kept() {
    let m = Meter::default();
    let start = Instant::now();
    for i in 0..LONGEST + 50 {
        m.tick(start + Duration::from_millis(i * 50), i as f32);
    }
    let times = m.times(4);
    assert_eq!((times.len() as u64, times[0]), (LONGEST, 50.0));
}

#[test]
fn a_tick_fills_the_phases() {
    let mut s = TestServer::new("metrics-phases");
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let load = s.game.host.meter.load(0);
    assert_eq!(load.ticks, 5);
    let total: f64 = load.wall.iter().sum();
    assert!(load.busy > 0.0 && load.busy <= total, "{}", load.busy);
    for phase in 0..PHASES {
        assert!(load.workers[phase] > 0.0, "phase {phase}");
        assert!(load.longest[phase] <= load.wall[phase]);
    }
    // Workers add to the work of the Server thread.
    assert!(load.workers.iter().sum::<f64>() > load.busy);
    let bytes = call(&s, &[sub::PHASES, 100]).expect("phases");
    let mut r = WireReader::new(&bytes);
    let mean = r.double().expect("mean");
    assert!((mean - load.wall[0] / 5.0).abs() < 1.0e-9);
    assert!(r.double().expect("longest") >= mean);
    let bytes = call(&s, &[sub::SERVER_THREAD, 100]).expect("load");
    assert_eq!(WireReader::new(&bytes).double(), Some(load.busy / 5.0));
}

#[test]
fn tiles_are_timed_after_the_first_question() {
    let mut s = TestServer::new("metrics-tiles");
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let ask = |s: &TestServer, limit| {
        let bytes = call(s, &[sub::TILES, 1200, limit]).expect("tiles");
        let mut r = WireReader::new(&bytes);
        let n = r.int().expect("count");
        let mut out = Vec::new();
        for _ in 0..n {
            let at = [r.int(), r.int(), r.int()].map(|v| v.expect("place"));
            let ms = [r.double(), r.double()].map(|v| v.expect("time"));
            out.push((at, ms, r.int().expect("ticks")));
        }
        out
    };
    assert!(ask(&s, 10).is_empty(), "nobody asked before");
    // The tick after the question starts to measure.
    for _ in 0..5 {
        s.tick();
    }
    let tiles = ask(&s, 1000);
    assert!(!tiles.is_empty());
    let total = |t: &([i32; 3], [f64; 2], i32)| t.1[0] * f64::from(t.2);
    assert!(
        tiles
            .windows(2)
            .all(|p| total(&p[0]) >= total(&p[1]) - 1.0e-3)
    );
    for (at, [mean, longest], ticks) in &tiles {
        assert_eq!(at[0], 0, "the overworld");
        assert!(*mean > 0.0 && longest + 1.0e-6 >= *mean);
        assert!((1..=4).contains(ticks), "{ticks}");
    }
    assert_eq!(ask(&s, 2).len(), 2);
}

#[test]
fn tiles_stop_after_a_window_without_questions() {
    let m = Meter::default();
    let tile = TilePos { x: 1, z: 2 };
    m.tiles(0, 1);
    let mut on = 0;
    for _ in 0..LONGEST + 10 {
        on += u64::from(m.note(&Load::default(), vec![(0, tile, 1.0)]));
    }
    assert_eq!(on, LONGEST - 1);
    assert!(m.0.lock().tiles.is_none());
}

#[test]
fn the_mean_of_a_tile_counts_the_ticks_it_slept() {
    let m = Meter::default();
    let tile = TilePos { x: 1, z: 2 };
    assert_eq!(m.tile_mean(0, tile), 0.0);
    let one = Load {
        ticks: 1,
        ..Load::default()
    };
    // The first tick only starts to measure.
    m.note(&one, Vec::new());
    for tick in 0..20 {
        let ran = (tick % 2 == 0).then_some((0, tile, 3.0));
        m.note(&one, ran.into_iter().collect());
    }
    assert_eq!(m.tile_mean(0, tile), 1.5);
    for _ in 0..200 {
        m.note(&one, vec![(0, tile, 2.0)]);
    }
    assert_eq!(m.tile_mean(0, tile), 2.0);
}

#[test]
fn wrong_questions_are_refused() {
    let s = TestServer::new("metrics-refuse");
    for args in [&[][..], &[0], &[0, 99], &[9, 100], &[2, 100], &[2, 100, -1]] {
        assert_eq!(call(&s, args), Err(-1), "{args:?}");
    }
}
