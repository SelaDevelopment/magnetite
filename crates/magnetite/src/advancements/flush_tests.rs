// Checks that the trees the first flush skips would show nothing.

use super::*;
use crate::game::test_server::TestServer;

#[test]
fn a_change_right_after_the_join_keeps_the_saved_progress() {
    let mut s = TestServer::new("adv-early");
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    assert!(s.game.adv_award(id, "minecraft:story/root", None));
    save(&s.game.store.root, s.game.entities.get(id).expect("player"));
    crate::textsave::flush();
    // Nothing of the file was read yet.
    *s.game.adv_state(id).expect("state") = PlayerAdv::default();
    assert!(s.game.adv_award(id, "minecraft:nether/root", None));
    s.tick();
    let st = s.game.adv_state(id).expect("state");
    assert!(st.loaded);
    for earned in ["minecraft:story/root", "minecraft:nether/root"] {
        assert!(st.progress.done.contains_key(earned), "{earned}");
    }
}
