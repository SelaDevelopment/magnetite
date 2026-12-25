// In process checks of the poses other clients see and the room a pose leaves.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_entity::Vec3;

// Two players next to each other on the flat world.
fn world(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(&format!("pose-{name}"));
    s.join(0, 2, false);
    for _ in 0..3 {
        s.tick();
    }
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    for &id in &ids {
        let e = s.game.entities.get_mut(id).expect("player");
        e.player_mut().expect("player").awaiting_teleport = None;
    }
    s.game.run_console_capture("gamemode survival @a");
    s.tick();
    s.drain();
    let uuid = magnetite_net::offline_uuid("p0");
    let first = ids
        .into_iter()
        .find(|&id| s.game.entities.get(id).is_some_and(|e| e.uuid == uuid));
    (s, first.expect("the first player"))
}

fn now(s: &mut TestServer, id: i32) -> (i32, f32) {
    let e = s.game.entities.get(id).expect("player");
    (e.pose(), e.size().height)
}

#[test]
fn a_fixed_pose_stays_and_scale_counts() {
    let (mut s, id) = world("fixed");
    {
        let e = s.game.entities.get_mut(id).expect("player");
        e.plugin_state_mut().fixed_pose = true;
        set_pose(e, pose::SWIMMING);
    }
    s.tick();
    assert_eq!(now(&mut s, id), (pose::SWIMMING, 0.6));
    s.game
        .entities
        .get_mut(id)
        .expect("player")
        .plugin_state_mut()
        .fixed_pose = false;
    s.game
        .run_console_capture("attribute p0 minecraft:scale base set 2");
    s.tick();
    s.tick();
    let e = s.game.entities.get(id).expect("player");
    assert_eq!((e.pose(), e.size().height), (pose::STANDING, 3.6));
    assert_eq!(
        e.bbox().max.y - e.pos.y,
        Vec3::new(0.0, f64::from(3.6f32), 0.0).y
    );
}
