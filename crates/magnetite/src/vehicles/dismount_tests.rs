// Riders that get off on a running game.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, server};
use magnetite_entity::{Vec3, VehicleOp};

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

#[test]
fn getting_off_puts_the_player_beside_the_mount() {
    let (mut s, id, _, [x, y, z]) = ride("off-done", "minecraft:pig");
    assert!(s.game.cmd_dismount(id));
    let p = s.game.ent(id).expect("a player");
    assert_eq!(p.vehicle, None);
    let beside = Vec3::new(f64::from(x) - 0.5, f64::from(y), f64::from(z) + 0.5);
    assert_eq!(p.pos, beside);
}
