// In process checks of spawn places.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_block::flags;
use magnetite_command::rules::Value;

fn state(name: &str, props: &[(&str, &str)]) -> u32 {
    blocks::by_name(name).unwrap().state_with(props).unwrap()
}

fn put(s: &mut TestServer, at: [i32; 3], state: u32) {
    s.game.load_around(at, 0);
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, flags::CLIENTS | flags::KNOWN_SHAPE);
    });
}

fn point(pos: [i32; 3], forced: bool) -> SpawnPoint {
    SpawnPoint {
        pos,
        angle: 45.0,
        pitch: 10.0,
        forced,
        dim: 0,
    }
}

#[test]
fn new_players_spread_around_the_spawn() {
    let mut s = TestServer::new("spot-spread");
    let home = s.game.spawn;
    s.game.world.spawn_rot = [30.0, 5.0];
    let spot = s.game.world_spot();
    assert_eq!((spot.pos, spot.yaw, spot.pitch), (home, 30.0, 5.0));
    s.game
        .world
        .cmd
        .rules
        .set(id::RESPAWN_RADIUS, Value::Int(4));
    let found: Vec<[f64; 3]> = (0..60).map(|_| s.game.world_spot().pos).collect();
    for at in &found {
        assert!((at[0] - home[0]).abs() <= 4.0 && (at[2] - home[2]).abs() <= 4.0);
        assert_eq!(at[1], home[1]);
    }
    assert!(found.iter().any(|at| at != &found[0]));
}

#[test]
fn own_points_need_their_block_or_force() {
    let mut s = TestServer::new("spot-own");
    let [x, y, z] = s.game.spawn.map(|v| v.floor() as i32);
    let at = [x + 5, y, z];
    assert_eq!(s.game.own_spot(&point(at, false)), None);
    let forced = s.game.own_spot(&point(at, true)).expect("a forced point");
    assert_eq!((forced.yaw, forced.pitch), (45.0, 10.0));
    assert_eq!(forced.pos[1], f64::from(y) + 0.1);
    put(&mut s, at, state("stone", &[]));
    assert_eq!(s.game.own_spot(&point(at, true)), None);
    put(&mut s, at, state("oak_sign", &[]));
    assert!(s.game.own_spot(&point(at, true)).is_some());
    let half = |part| state("red_bed", &[("facing", "north"), ("part", part)]);
    put(&mut s, at, half("head"));
    put(&mut s, [at[0], y, z + 1], half("foot"));
    let bed = s.game.own_spot(&point(at, false)).expect("a bed");
    // The player looks at the bed.
    assert_eq!(
        bed.pos,
        [f64::from(at[0]) + 1.5, f64::from(y), f64::from(z) + 0.5]
    );
    assert!((bed.yaw - 90.0).abs() < 0.01 && bed.pitch == 0.0);
    let mut far = point(at, false);
    far.dim = 1;
    assert_eq!(s.game.own_spot(&far), None);
}
