// Plants, honey, snow and fire act on what touches them.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_block::state::default_of;
use magnetite_entity::Vec3;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

// Moves a player and lets the block scan see it.
fn stand(s: &mut TestServer, id: i32, pos: Vec3) {
    let e = s.game.entities.get_mut(id).expect("a player");
    e.pos = pos;
    e.start_way();
    e.on_ground = false;
    let now = e.pub_state();
    s.game
        .entities
        .published(id)
        .expect("a player")
        .publish(&now);
}

#[test]
fn a_plugin_keeps_a_player_from_burning_in_fire() {
    let (mut s, id, y) = world("feel-fire");
    let at = [4, y, 4];
    s.game.with_level(|l| {
        magnetite_block::set_block(
            l,
            at,
            default_of("minecraft:fire"),
            magnetite_block::flags::CLIENTS,
        );
    });
    stand(&mut s, id, Vec3::new(4.5, f64::from(y), 4.5));
    let burns = |s: &TestServer| {
        let e = s.game.ent(id).expect("a player");
        e.player().expect("a player").survival.fire_ticks > 0
    };
    let stay = |s: &mut TestServer, ticks: u32| {
        for _ in 0..ticks {
            s.game.tick += 1;
            s.feel();
        }
    };
    fake::listen();
    fake::answer(ids::INSIDE_BLOCK, vec![CANCELLED]);
    stay(&mut s, 30);
    assert!(!burns(&s));
    fake::clear_answers();
    stay(&mut s, 19);
    assert!(!burns(&s), "fire takes a second to catch on");
    stay(&mut s, 1);
    assert!(burns(&s));
}
