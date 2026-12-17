// Riders that get off on a running game.

use super::{Landing, landing};
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, server};
use magnetite_block::flags;
use magnetite_entity::{Gone, Vec3, VehicleOp, pose};

// A player on a mount that looks south.
fn ride(name: &str, kind: &str) -> (TestServer, i32, i32, [i32; 3]) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamerule spawn_mobs false");
    let at = beside(&mut s, id);
    let [x, y, z] = at.map(f64::from);
    let mount = s.game.summon(kind, [x + 0.5, y, z + 0.5]).expect("a mount");
    let m = s.game.entities.get_mut(mount).expect("a mount");
    m.yaw = 0.0;
    let op = VehicleOp::Mount {
        passenger: id,
        vehicle: mount,
        force: true,
    };
    crate::vehicles::apply(&mut s.game, op);
    assert_eq!(s.game.ent(id).expect("a player").vehicle, Some(mount));
    (s, id, mount, at)
}

fn put(s: &mut TestServer, at: [i32; 3], name: &str) {
    let state = magnetite_data::blocks::default_state(name).expect("a block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, flags::ALL);
    });
}

fn land(s: &mut TestServer, mount: i32, id: i32) -> Landing {
    landing(&mut s.game, mount, id).expect("a landing")
}

#[test]
fn riders_step_off_beside_a_pig() {
    let (mut s, id, pig, [x, y, z]) = ride("off-pig", "minecraft:pig");
    let middle = |x: i32, z: i32| Vec3::new(f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5);
    // The right side of a mount that looks south is west.
    assert_eq!(land(&mut s, pig, id).at, middle(x - 1, z));
    put(&mut s, [x - 1, y, z], "stone");
    assert_eq!(land(&mut s, pig, id).at, middle(x + 1, z));
    put(&mut s, [x + 1, y + 1, z], "stone");
    let low = land(&mut s, pig, id);
    assert_eq!(low.at, middle(x - 1, z - 1));
    assert_eq!(low.pose, Some(pose::STANDING));
}

#[test]
fn riders_crouch_where_they_cannot_stand() {
    let (mut s, id, pig, [x, y, z]) = ride("off-low", "minecraft:pig");
    for dx in -2..=2 {
        for dz in -2..=2 {
            put(&mut s, [x + dx, y + 2, z + dz], "stone");
            put(&mut s, [x + dx, y, z + dz], "smooth_stone_slab");
        }
    }
    let low = land(&mut s, pig, id);
    assert_eq!(low.pose, Some(pose::CROUCHING));
    assert_eq!(low.at.y, f64::from(y) + 0.5);
}

#[test]
fn riders_leave_a_horse_on_the_side_of_their_main_hand() {
    let (mut s, id, horse, [x, y, z]) = ride("off-horse", "minecraft:horse");
    let right = land(&mut s, horse, id).at;
    assert!(right.x < f64::from(x) - 0.4 && right.y == f64::from(y));
    assert!((right.z - f64::from(z) - 0.5).abs() < 1e-4);
    for up in 0..3 {
        put(&mut s, [right.x.floor() as i32, y + up, z], "stone");
    }
    let left = land(&mut s, horse, id).at;
    assert!(left.x > f64::from(x) + 1.4);
}

#[test]
fn riders_of_monsters_land_on_top_of_them() {
    let (mut s, id, ravager, _) = ride("off-ravager", "minecraft:ravager");
    let top = s.game.ent(ravager).expect("a mob").bbox().max.y;
    assert_eq!(land(&mut s, ravager, id).at.y, top);
}

#[test]
fn riders_of_a_vehicle_that_is_gone_find_free_space() {
    let (mut s, id, pig, [x, y, z]) = ride("off-gone", "minecraft:pig");
    let at = Vec3::new(f64::from(x) + 0.2, f64::from(y), f64::from(z) + 0.5);
    s.game.entities.get_mut(id).expect("a player").pos = at;
    s.game.entities.get_mut(pig).expect("a pig").removed = true;
    assert_eq!(land(&mut s, pig, id).at, at);
    put(&mut s, [x - 1, y, z], "stone");
    let moved = land(&mut s, pig, id).at;
    assert!((moved.x - f64::from(x) - 0.3).abs() < 1e-5, "{moved:?}");
    assert_eq!((moved.y, moved.z), (at.y, at.z));
}

#[test]
fn getting_off_puts_the_player_beside_the_mount() {
    let (mut s, id, _, [x, y, z]) = ride("off-done", "minecraft:pig");
    assert!(s.game.cmd_dismount(id));
    let p = s.game.ent(id).expect("a player");
    assert_eq!(p.vehicle, None);
    let beside = Vec3::new(f64::from(x) - 0.5, f64::from(y), f64::from(z) + 0.5);
    assert_eq!(p.pos, beside);
}

#[test]
fn young_piglins_stack_up_on_a_young_hoglin() {
    let (mut s, _, hoglin, [x, y, z]) = ride("off-stack", "minecraft:hoglin");
    let rider = s.game.ent(hoglin).expect("a hoglin").passengers[0];
    assert!(s.game.cmd_dismount(rider));
    let at = [x, y, z].map(|v| f64::from(v) + 0.5);
    let mut under = hoglin;
    for _ in 0..3 {
        let piglin = s.game.summon("minecraft:piglin", at).expect("a piglin");
        assert!(
            s.game
                .entities
                .get_mut(piglin)
                .expect("a piglin")
                .make_baby()
        );
        let op = VehicleOp::Mount {
            passenger: piglin,
            vehicle: hoglin,
            force: false,
        };
        crate::vehicles::apply(&mut s.game, op);
        assert_eq!(s.game.ent(piglin).expect("a piglin").vehicle, Some(under));
        under = piglin;
    }
}

#[test]
fn riders_of_a_dead_mount_find_free_space() {
    let (mut s, id, pig, [x, y, z]) = ride("off-dead", "minecraft:pig");
    let at = Vec3::new(f64::from(x) + 0.5, f64::from(y) + 0.7, f64::from(z) + 0.5);
    s.game.entities.get_mut(id).expect("a player").pos = at;
    put(&mut s, [x, y + 2, z], "stone");
    s.game.remove_entity(pig, Gone::Death);
    let p = s.game.ent(id).expect("a player");
    assert_eq!(p.vehicle, None);
    let head = p.pos.y + f64::from(p.size().height);
    assert!(
        (head - f64::from(y + 2)).abs() < 1.0e-5,
        "the head is at {head}"
    );
}
