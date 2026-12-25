// In process checks of what a click points at.

use super::aim::{Aim, aim};
use super::spear_tests::with_arena;
use super::tests::{mob, ready, world};
use crate::game::test_server::TestServer;
use magnetite_block::Dir;
use magnetite_entity::Vec3;
use magnetite_protocol::types::ItemStack;

// What a player looks at with the same reach for blocks and entities.
fn look(s: &mut TestServer, id: i32, blocks: f64, entities: f64) -> Aim {
    let mut seen = Aim::Air;
    with_arena(s, id, |a, p, _| seen = aim(a, p, blocks, entities));
    seen
}

fn stand(name: &str) -> (TestServer, i32, f64) {
    let (mut s, ids, y) = world(name, 1);
    ready(&mut s, ids[0], Vec3::new(0.5, y, 0.5), ItemStack::empty());
    (s, ids[0], y)
}

#[test]
fn the_nearest_of_a_mob_and_a_wall_is_hit() {
    let (mut s, id, y) = stand("aim-mob");
    let wall = [3, y as i32 + 1, 0];
    s.game.run_console_capture(&format!(
        "setblock {} {} {} stone",
        wall[0], wall[1], wall[2]
    ));
    let behind = mob(&mut s, "minecraft:zombie", Vec3::new(5.0, y, 0.5));
    assert_eq!(look(&mut s, id, 6.0, 6.0), Aim::Block(wall, Dir::West));
    let front = mob(&mut s, "minecraft:zombie", Vec3::new(2.0, y, 0.5));
    let Aim::Entity(hit, far) = look(&mut s, id, 6.0, 6.0) else {
        panic!("the mob in front is not hit");
    };
    assert_eq!(hit, front);
    assert_ne!(hit, behind);
    assert!((far - 1.2).abs() < 0.01, "hit at {far}");
    // Asked for blocks only.
    assert_eq!(look(&mut s, id, 6.0, 0.0), Aim::Block(wall, Dir::West));
}
