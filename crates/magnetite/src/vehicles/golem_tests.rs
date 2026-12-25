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
