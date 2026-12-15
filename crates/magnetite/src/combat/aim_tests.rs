// In process checks of what a click points at, no bots.

use super::aim::{Aim, aim};
use super::spear_tests::with_arena;
use super::tests::{mob, player, ready, world};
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
fn looking_ahead_over_flat_ground_hits_nothing() {
    let (mut s, id, _) = stand("aim-air");
    assert_eq!(look(&mut s, id, 4.5, 4.5), Aim::Air);
}

#[test]
fn looking_down_hits_the_top_of_the_ground() {
    let (mut s, id, y) = stand("aim-down");
    player(&mut s, id).pitch = 90.0;
    assert_eq!(
        look(&mut s, id, 4.5, 4.5),
        Aim::Block([0, y as i32 - 1, 0], Dir::Up)
    );
}

#[test]
fn a_wall_is_hit_on_the_side_facing_the_player_and_only_within_reach() {
    let (mut s, id, y) = stand("aim-wall");
    let wall = [3, y as i32 + 1, 0];
    s.game.run_console_capture(&format!(
        "setblock {} {} {} stone",
        wall[0], wall[1], wall[2]
    ));
    assert_eq!(look(&mut s, id, 4.5, 4.5), Aim::Block(wall, Dir::West));
    assert_eq!(look(&mut s, id, 2.0, 2.0), Aim::Air);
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
    // Asked for blocks only, the mob does not count.
    assert_eq!(look(&mut s, id, 6.0, 0.0), Aim::Block(wall, Dir::West));
}

#[test]
fn interaction_entities_are_hit_and_markers_are_not() {
    let (mut s, id, y) = stand("aim-interaction");
    let at = Vec3::new(2.0, y, 0.5).to_array();
    s.game.summon("minecraft:marker", at).expect("marker");
    assert_eq!(look(&mut s, id, 4.5, 4.5), Aim::Air);
    s.game.run_console_capture(&format!(
        "summon interaction {} {} {} {{width:1f,height:2f}}",
        at[0], at[1], at[2]
    ));
    s.tick();
    let p = player(&mut s, id);
    p.pos = Vec3::new(0.5, y, 0.5);
    p.pitch = 0.0;
    p.yaw = -90.0;
    assert!(matches!(look(&mut s, id, 4.5, 4.5), Aim::Entity(..)));
}
