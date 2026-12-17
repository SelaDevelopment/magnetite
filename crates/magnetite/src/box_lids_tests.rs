// Lids that rise when somebody looks into a shulker box.

use super::jukebox_menu_tests::{click, of, put};
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, server};
use magnetite_protocol::packets::play::OpenScreen;

#[test]
fn a_lid_lifts_what_stands_on_it() {
    let (mut s, id) = server("box-lid");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:shulker_box");
    let [x, y, z] = at.map(f64::from);
    let top = [x + 0.5, y + 1.0, z + 0.5];
    let stand = s.game.summon("minecraft:armor_stand", top);
    let stand = stand.expect("an armor stand");
    s.tick();
    let height = |s: &TestServer| s.game.ent(stand).expect("the stand").pos.y - y;
    assert_eq!(height(&s), 1.0);
    s.drain();
    click(&mut s, id, at);
    assert!(!of::<OpenScreen>(&s.packets(0)).is_empty());
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(height(&s), 1.5, "it rests on the open lid");
    // The lid closes when nobody looks inside.
    let block = magnetite_block::state::block_id(s.game.bs(at));
    s.game.run_block_events(vec![(at, block, 1, 0)]);
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.game.dims.cur.lids.is_empty());
    assert_eq!(height(&s), 1.0);
}

#[test]
fn a_block_on_the_lid_keeps_the_box_shut() {
    let (mut s, id) = server("box-shut");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:shulker_box");
    let above = [at[0], at[1] + 1, at[2]];
    put(&mut s, above, "minecraft:stone");
    s.drain();
    click(&mut s, id, at);
    assert!(of::<OpenScreen>(&s.packets(0)).is_empty());
    put(&mut s, above, "minecraft:air");
    click(&mut s, id, at);
    assert!(!of::<OpenScreen>(&s.packets(0)).is_empty());
}

#[test]
fn an_open_box_drops_the_torch_on_its_lid() {
    let (mut s, id) = server("box-torch");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:shulker_box");
    let above = [at[0], at[1] + 1, at[2]];
    put(&mut s, above, "minecraft:torch");
    s.tick();
    assert_ne!(s.game.bs(above), 0);
    s.drain();
    click(&mut s, id, at);
    assert!(!of::<OpenScreen>(&s.packets(0)).is_empty());
    s.tick();
    s.tick();
    assert_eq!(s.game.bs(above), 0);
}
