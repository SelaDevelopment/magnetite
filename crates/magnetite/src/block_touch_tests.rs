// Entities press and break blocks with their whole box.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, put, server};
use magnetite_block::Level;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

// A cow that stands half a block away from the middle of a place.
fn world(name: &str) -> (TestServer, [i32; 3]) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamerule spawn_mobs false");
    s.game.run_console_capture("kill @e[type=!player]");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    s.game
        .run_console_capture(&format!("summon cow {x}.5 {y} {}.2 {{NoAI:1b}}", z + 1));
    s.tick();
    fake::listen();
    fake::clear_answers();
    fake::fired();
    (s, at)
}

fn prop(s: &mut TestServer, at: [i32; 3], key: &str) -> Option<&'static str> {
    let state = s.game.with_level(|l| l.block(at));
    magnetite_block::state::prop(state, key)
}

#[test]
fn an_entity_at_the_edge_presses_a_plate() {
    let (mut s, at) = world("touch-edge");
    fake::answer(ids::PHYSICAL, vec![CANCELLED]);
    put(&mut s, at, "minecraft:oak_pressure_plate", &[]);
    s.tick();
    assert_eq!(prop(&mut s, at, "powered"), Some("false"));
    fake::clear_answers();
    s.tick();
    assert_eq!(prop(&mut s, at, "powered"), Some("true"));
    assert!(fake::fired().iter().any(|f| f.0 == ids::INSIDE_BLOCK));
}

#[test]
fn a_plugin_keeps_an_entity_from_a_block_it_stands_in() {
    let (mut s, at) = world("touch-inside");
    fake::answer(ids::INSIDE_BLOCK, vec![CANCELLED]);
    put(&mut s, at, "minecraft:oak_pressure_plate", &[]);
    s.tick();
    assert_eq!(prop(&mut s, at, "powered"), Some("false"));
    assert!(!fake::fired().iter().any(|f| f.0 == ids::PHYSICAL));
    fake::clear_answers();
}

#[test]
fn plugins_hear_of_a_tilted_leaf_and_not_of_lava() {
    let (mut s, at) = world("touch-told");
    let told = || fake::fired().iter().any(|f| f.0 == ids::INSIDE_BLOCK);
    s.game.with_level(|l| {
        let leaf = magnetite_block::state::default_of("minecraft:big_dripleaf");
        let full = magnetite_block::state::with(leaf, "tilt", "full");
        magnetite_block::set_block(l, at, full, magnetite_block::flags::CLIENTS);
    });
    fake::fired();
    s.tick();
    assert!(told());
    put(&mut s, at, "minecraft:lava", &[]);
    fake::fired();
    s.tick();
    assert!(!told());
}
