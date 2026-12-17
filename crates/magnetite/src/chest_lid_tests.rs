// A cat on a chest keeps it shut while it sits.

use super::jukebox_menu_tests::{click, of, put};
use super::*;
use crate::game::test_server::TestServer;

fn opens(s: &mut TestServer, pid: i32, at: [i32; 3]) -> bool {
    s.drain();
    click(s, pid, at);
    !of::<OpenScreen>(&s.packets(0)).is_empty()
}

#[test]
fn a_sitting_cat_keeps_a_chest_shut() {
    let mut s = TestServer::new("cat-on-chest");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let f = s.game.ent(pid).expect("player").pos;
    let chest = [
        f.x.floor() as i32 + 2,
        f.y.floor() as i32,
        f.z.floor() as i32,
    ];
    put(&mut s, chest, "minecraft:chest");
    let top = [
        f64::from(chest[0]) + 0.5,
        f64::from(chest[1]) + 0.875,
        f64::from(chest[2]) + 0.5,
    ];
    let cat = s.game.summon("minecraft:cat", top).expect("a cat");
    let pose = |s: &mut TestServer, on: bool| {
        let e = s.game.entities.get_mut(cat).expect("a cat");
        e.mob_mut().expect("a mob").x.no_ai = true;
        e.set_tamable_flag(1, on);
    };
    pose(&mut s, true);
    assert!(!opens(&mut s, pid, chest), "a sitting cat");
    pose(&mut s, false);
    assert!(opens(&mut s, pid, chest), "a standing cat");
}
