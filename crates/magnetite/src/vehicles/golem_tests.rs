// Golems and withers come alive in every direction.

use crate::game::test_server::TestServer;
use magnetite_block::{behaviour, set_block};
use magnetite_data::blocks::{default_state, is_air_state};
use magnetite_entity::Vec3;

fn state(name: &str) -> u32 {
    default_state(name).expect("block")
}

fn world(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let y = s.game.spawn[1].floor() as i32;
    (s, y)
}

fn put(s: &mut TestServer, cells: &[[i32; 3]], block: &str) {
    for &p in cells {
        s.game.with_level(|l| set_block(l, p, state(block), 3));
    }
}

// Puts a skull down the way a player does.
fn place_skull(s: &mut TestServer, pos: [i32; 3]) {
    let skull = state("wither_skeleton_skull");
    s.game.with_level(|l| {
        set_block(l, pos, skull, 3);
        behaviour(skull).placed_by(l, skull, pos, None);
    });
}

fn built(s: &TestServer, kind: &str) -> Vec<(i32, Vec3, f32)> {
    let ids = s.game.entities.ids();
    ids.into_iter()
        .filter_map(|id| {
            let e = s.game.ent(id)?;
            (e.kind.name == kind && !e.removed).then_some((id, e.pos, e.yaw))
        })
        .collect()
}

#[test]
fn an_iron_golem_stands_on_the_ground_and_knows_its_builder() {
    let (mut s, y) = world("golem-stands");
    put(
        &mut s,
        &[[20, y, 0], [19, y + 1, 0], [20, y + 1, 0], [21, y + 1, 0]],
        "iron_block",
    );
    put(&mut s, &[[20, y + 2, 0]], "carved_pumpkin");
    let golems = built(&s, "minecraft:iron_golem");
    assert_eq!(golems.len(), 1);
    let (id, pos, _) = golems[0];
    assert_eq!(pos, Vec3::new(20.5, f64::from(y) + 0.05, 0.5));
    let e = s.game.ent(id).expect("golem");
    let flags = magnetite_data::entity_data::iron_golem::DATA_FLAGS_ID.index;
    let made = magnetite_protocol::types::MetaValue::Byte(1);
    assert_eq!(e.meta.get(flags), Some(&made));
    let full = e.mob().map(|m| m.health);
    for _ in 0..20 {
        s.tick();
    }
    let e = s.game.ent(id).expect("golem");
    assert_eq!(e.mob().map(|m| m.health), full, "nothing chokes it");
}

#[test]
fn golems_can_be_built_lying_down_and_upside_down() {
    let (mut s, y) = world("golem-lies");
    // The body lies to the south of its head.
    put(
        &mut s,
        &[[20, y, 2], [19, y, 1], [20, y, 1], [21, y, 1]],
        "iron_block",
    );
    put(&mut s, &[[20, y, 0]], "jack_o_lantern");
    let golems = built(&s, "minecraft:iron_golem");
    assert_eq!(golems.len(), 1);
    assert_eq!(golems[0].1, Vec3::new(20.5, f64::from(y) + 0.05, 2.5));
    assert!(is_air_state(s.game.bs([20, y, 1])));
    // The head hangs below two blocks of snow.
    put(&mut s, &[[30, y + 4, 0], [30, y + 5, 0]], "snow_block");
    put(&mut s, &[[30, y + 3, 0]], "carved_pumpkin");
    let golems = built(&s, "minecraft:snow_golem");
    assert_eq!(golems.len(), 1);
    assert_eq!(golems[0].1, Vec3::new(30.5, f64::from(y) + 5.05, 0.5));
}

#[test]
fn only_a_placed_skull_wakes_a_wither() {
    let (mut s, y) = world("golem-wither");
    put(
        &mut s,
        &[[20, y, 0], [19, y + 1, 0], [20, y + 1, 0], [21, y + 1, 0]],
        "soul_sand",
    );
    let heads = [[19, y + 2, 0], [20, y + 2, 0], [21, y + 2, 0]];
    put(&mut s, &heads, "wither_skeleton_skull");
    assert!(built(&s, "minecraft:wither").is_empty());
    place_skull(&mut s, heads[1]);
    let withers = built(&s, "minecraft:wither");
    assert_eq!(withers.len(), 1);
    assert_eq!(withers[0].1, Vec3::new(20.5, f64::from(y) + 0.55, 0.5));
    assert_eq!(withers[0].2, 90.0);
    assert!(is_air_state(s.game.bs(heads[0])));
}
