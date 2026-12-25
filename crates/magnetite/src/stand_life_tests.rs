// In process checks of armor stands in fire, lava and water.

use super::super::{Val, apply};
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};

fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    s.game.run_command(None, "gamemode creative p0");
    s.game.run_command(None, "weather clear");
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn ticks(s: &mut TestServer, n: usize) {
    for _ in 0..n {
        s.tick();
    }
}

fn stand(s: &mut TestServer, x: f64, y: i32, z: f64) -> i32 {
    s.game
        .summon("minecraft:armor_stand", [x, f64::from(y), z])
        .expect("stand")
}

#[test]
fn water_pushes_stands_unless_a_plugin_keeps_them_in_place() {
    let (mut s, _, y) = world("stand-current");
    // A source at x four spreads east and west along the flat ground.
    s.game
        .run_command(None, &format!("setblock 4 {y} 8 minecraft:water"));
    ticks(&mut s, 40);
    let free = stand(&mut s, 6.5, y, 8.5);
    let held = stand(&mut s, 6.5, y, 8.5);
    assert!(apply(&mut s.game, held, "can_move", &Val::Long(0)).is_some());
    assert_eq!(
        super::super::read(&s.game, s.game.ent(held).expect("stand"), "can_move"),
        Some(Val::Long(0))
    );
    ticks(&mut s, 40);
    let fx = s.game.ent(free).expect("stand").pos.x;
    let hx = s.game.ent(held).expect("stand").pos.x;
    assert!(fx > 7.0, "the current carried the stand east to {fx}");
    assert!((hx - 6.5).abs() < 1.0e-9, "the held stand stayed at {hx}");
    // Held in the air it does not fall either.
    let high = stand(&mut s, 2.5, y + 4, 2.5);
    assert!(apply(&mut s.game, high, "can_move", &Val::Long(0)).is_some());
    ticks(&mut s, 20);
    assert_eq!(s.game.ent(high).expect("stand").pos.y, f64::from(y + 4));
    assert!(apply(&mut s.game, high, "can_move", &Val::Long(1)).is_some());
    ticks(&mut s, 40);
    assert!((s.game.ent(high).expect("stand").pos.y - f64::from(y)).abs() < 0.01);
}

#[test]
fn pistons_skip_stands_a_plugin_keeps_in_place() {
    let (mut s, _, y) = world("stand-piston");
    let push = |s: &mut TestServer, z: i32, keep: bool| {
        s.game.run_command(
            None,
            &format!("setblock 4 {y} {z} minecraft:piston[facing=east]"),
        );
        let id = stand(s, 5.5, y, f64::from(z) + 0.5);
        if keep {
            assert!(apply(&mut s.game, id, "can_move", &Val::Long(0)).is_some());
        }
        s.game.run_command(
            None,
            &format!("setblock 3 {y} {z} minecraft:redstone_block"),
        );
        id
    };
    let moved = push(&mut s, 12, false);
    let kept = push(&mut s, 16, true);
    ticks(&mut s, 10);
    let mx = s.game.ent(moved).expect("stand").pos.x;
    let kx = s.game.ent(kept).expect("stand").pos.x;
    assert!(mx > 6.0, "the piston pushed the stand to {mx}");
    assert!((kx - 5.5).abs() < 1.0e-9, "the held stand stayed at {kx}");
}
