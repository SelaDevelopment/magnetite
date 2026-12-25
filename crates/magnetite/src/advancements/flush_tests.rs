// Checks that the trees the first flush skips would show nothing.

use super::*;
use crate::game::test_server::TestServer;

#[test]
fn skipped_trees_show_nothing() {
    let reg = adv::registry();
    // Recipe unlocks have no display.
    let mut ids: Vec<&String> = reg
        .map
        .keys()
        .filter(|k| !k.starts_with("minecraft:recipes/"))
        .collect();
    ids.sort();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let (mut skipped, mut kept) = (0, 0);
    for round in 0..400 {
        let mut p = Progress::default();
        for _ in 0..round % 10 {
            let a = &reg.map[ids[next(ids.len())]];
            if a.criteria.is_empty() || next(2) == 0 {
                for c in &a.criteria {
                    p.grant(a, &c.name, 1);
                }
                if a.criteria.is_empty() {
                    p.grant(a, "", 1);
                }
            } else {
                p.grant(a, &a.criteria[next(a.criteria.len())].name, 1);
            }
        }
        let lively = lively_roots(&p, &reg).expect("small progress");
        for root in &reg.roots {
            if reg.map[root].display.is_none() {
                continue;
            }
            let shown = reg.visible(root, &|i| reg.map.get(i).is_some_and(|a| p.is_done(a)));
            if lively.contains(root) {
                kept += 1;
            } else {
                skipped += 1;
                assert!(shown.is_empty(), "{root} shows {shown:?}");
            }
        }
    }
    assert!(skipped > 100 && kept > 100, "skipped {skipped} kept {kept}");
}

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
