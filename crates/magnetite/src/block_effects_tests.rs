// Burning entities in cauldrons.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_block::state::{default_of, with_int};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

const CAULDRON: [i32; 3] = [4, 0, 4];

// A burning cow in a cauldron near the player.
fn cooked(name: &str, state: u32) -> (TestServer, i32, [i32; 3]) {
    let (mut s, _, y) = world(name);
    let at = [CAULDRON[0], y, CAULDRON[2]];
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, magnetite_block::flags::ALL);
    });
    let pos = [4.5, f64::from(y) + 0.3, 4.5];
    let cow = s.game.summon("minecraft:cow", pos).expect("a cow");
    let e = s.game.entities.get_mut(cow).expect("a cow");
    e.ignite(200);
    (s, cow, at)
}

fn fire(s: &TestServer, id: i32) -> i32 {
    let e = s.game.ent(id).expect("a cow");
    e.mob().expect("a mob").x.fire_ticks
}

#[test]
fn a_refused_change_keeps_the_mob_burning() {
    let wet = default_of("minecraft:water_cauldron");
    let (mut s, cow, at) = cooked("quench-refused", with_int(wet, "level", 2));
    fake::listen();
    fake::answer(ids::CAULDRON, vec![CANCELLED]);
    s.feel();
    fake::clear_answers();
    assert_eq!(s.game.bs(at), with_int(wet, "level", 2));
    assert!(fire(&s, cow) > 0);
}
