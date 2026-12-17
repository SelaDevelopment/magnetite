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
