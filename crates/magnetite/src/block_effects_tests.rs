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
fn a_cauldron_puts_out_a_burning_mob() {
    let wet = default_of("minecraft:water_cauldron");
    let (mut s, cow, at) = cooked("quench", with_int(wet, "level", 2));
    fake::listen();
    s.game.block_effects();
    assert_eq!(s.game.bs(at), with_int(wet, "level", 1));
    assert_eq!(fire(&s, cow), 0);
    let told = fake::fired()
        .into_iter()
        .any(|(id, p)| id == ids::CAULDRON && String::from_utf8_lossy(&p).contains("EXTINGUISH"));
    assert!(told);
}

#[test]
fn a_refused_change_keeps_the_mob_burning() {
    let wet = default_of("minecraft:water_cauldron");
    let (mut s, cow, at) = cooked("quench-refused", with_int(wet, "level", 2));
    fake::listen();
    fake::answer(ids::CAULDRON, vec![CANCELLED]);
    s.game.block_effects();
    fake::clear_answers();
    assert_eq!(s.game.bs(at), with_int(wet, "level", 2));
    assert!(fire(&s, cow) > 0);
}

#[test]
fn a_lava_cauldron_burns_a_mob() {
    let (mut s, cow, at) = cooked("lava-cauldron", default_of("minecraft:lava_cauldron"));
    let health = |s: &TestServer| s.game.ent(cow).and_then(|e| e.mob()).map(|m| m.health);
    let before = health(&s);
    s.game.entities.get_mut(cow).expect("a cow").extinguish();
    s.game.block_effects();
    assert!(fire(&s, cow) > 200);
    assert!(health(&s) < before);
    assert_eq!(s.game.bs(at), default_of("minecraft:lava_cauldron"));
}
