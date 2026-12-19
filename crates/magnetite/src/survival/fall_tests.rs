// Tests of falls that riders share.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use crate::stats::Kind;
use magnetite_entity::Vec3;

fn health(s: &TestServer, id: i32) -> f32 {
    let e = s.game.ent(id).expect("an entity");
    e.player()
        .map_or_else(|| e.mob().expect("a mob").health, |p| p.survival.health)
}

// Drops a mount from high above the ground and returns what its riders lost.
fn drop_with(s: &mut TestServer, mount: i32, riders: &[i32], high: f64, y: i32) -> Vec<f32> {
    let before: Vec<f32> = riders.iter().map(|&r| health(s, r)).collect();
    let at = Vec3::new(8.5, f64::from(y) + high, 8.5);
    s.game.teleport_entity(mount, at);
    (0..60).for_each(|_| s.tick());
    let after = riders.iter().zip(before);
    after.map(|(&r, was)| was - health(s, r)).collect()
}

#[test]
fn a_rider_takes_the_fall_of_a_cart() {
    let (mut s, id, y) = world("fall-cart");
    s.game.run_console_capture("gamemode survival @a");
    s.game.run_console_capture("difficulty peaceful");
    let at = s.game.ent(id).expect("a player").pos;
    s.game.summon("minecraft:minecart", at.to_array());
    let cart = of_kind(&mut s, "minecraft:minecart")[0];
    s.game
        .run_console_capture("ride @a[limit=1] mount @e[type=minecart,limit=1]");
    assert_eq!(s.game.ent(id).expect("a player").vehicle, Some(cart));
    let lost = drop_with(&mut s, cart, &[id], 12.0, y);
    assert!(lost[0] >= 6.0, "{lost:?}");
    let p = s.game.ent(id).expect("a player");
    assert_eq!(p.vehicle, Some(cart));
    let value = magnetite_data::registries::CUSTOM_STAT
        .id("fall_one_cm")
        .expect("a statistic");
    let fell = p
        .player()
        .expect("a player")
        .stats
        .get(Kind::Custom, value as i32);
    assert!((900..=1300).contains(&fell), "{fell}");
}

#[test]
fn a_mob_on_a_mob_takes_the_same_fall() {
    let (mut s, _, y) = world("fall-mob");
    let at = [8.5, f64::from(y), 8.5];
    s.game.summon("minecraft:pig", at);
    s.game.summon("minecraft:cow", at);
    let (pig, cow) = (
        of_kind(&mut s, "minecraft:pig")[0],
        of_kind(&mut s, "minecraft:cow")[0],
    );
    s.game
        .run_console_capture("ride @e[type=cow,limit=1] mount @e[type=pig,limit=1]");
    assert_eq!(s.game.ent(cow).expect("a cow").vehicle, Some(pig));
    let lost = drop_with(&mut s, pig, &[pig, cow], 8.0, y);
    assert!(lost[0] >= 4.0 && lost[0] == lost[1], "{lost:?}");
}
