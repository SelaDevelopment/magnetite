// Compares the locator bar upkeep with the plain pass that redoes every pair on every due tick.

use crate::game::test_server::TestServer;

// Locator bar tracking packets one player got.
fn tracked_waypoints(s: &mut TestServer, i: usize) -> Vec<(i32, uuid::Uuid)> {
    use magnetite_protocol::packets::play::{TrackedWaypoint, WaypointId};
    use magnetite_protocol::{Decode, Packet};
    s.packets(i)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == TrackedWaypoint::ID).then_some(())?;
            let w = TrackedWaypoint::decode(&mut r).ok()?;
            match w.waypoint.id {
                WaypointId::Uuid(u) => Some((w.operation, u)),
                WaypointId::Name(_) => None,
            }
        })
        .collect()
}

#[test]
fn locator_bar_tracks_and_drops_players() {
    let mut s = TestServer::new("waypoints");
    s.join(0, 3, false);
    s.ingest();
    let uuid = |i: usize| magnetite_net::offline_uuid(&format!("p{i}"));
    for i in 0..3 {
        tracked_waypoints(&mut s, i);
    }
    // Every receiver is due once in four ticks.
    for _ in 0..4 {
        s.game.tick += 1;
        s.game.waypoints_tick();
    }
    for i in 0..3 {
        let mut got = tracked_waypoints(&mut s, i);
        got.sort();
        let mut want: Vec<(i32, uuid::Uuid)> =
            (0..3).filter(|&j| j != i).map(|j| (0, uuid(j))).collect();
        want.sort();
        assert_eq!(got, want, "player {i} tracks the others");
    }
    let gone = s
        .game
        .views
        .iter()
        .find(|(_, v)| v.link.uuid() == uuid(2))
        .map(|(&id, _)| id)
        .expect("player 2");
    s.game.quit(gone);
    for _ in 0..4 {
        s.game.tick += 1;
        s.game.waypoints_tick();
    }
    for i in 0..2 {
        assert_eq!(
            tracked_waypoints(&mut s, i),
            vec![(1, uuid(2))],
            "player {i} drops the one who left"
        );
    }
}
