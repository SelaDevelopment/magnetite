use super::AVOID;
use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use magnetite_entity::Vec3;
use magnetite_entity::mob::teleport::random_landing;

#[test]
fn a_mob_strays_to_a_spot_near_it() {
    let (mut s, id, y) = world("stray-mob");
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(3.0, 0.0, 0.0);
    s.game.summon("minecraft:fox", at.to_array());
    let fox = of_kind(&mut s, "minecraft:fox")[0];
    s.game.stray(fox, 16.0, true);
    let to = s.game.ent(fox).expect("the fox").pos;
    assert!((to.x - at.x).abs() <= 8.0 && (to.z - at.z).abs() <= 8.0);
    assert!(to.x != at.x && to.y.floor() == f64::from(y), "{to:?}");
}

#[test]
fn a_rider_gets_off_before_it_strays() {
    let (mut s, id, _) = world("stray-rider");
    let at = s.game.ent(id).expect("a player").pos;
    s.game.summon("minecraft:oak_boat", at.to_array());
    let boat = of_kind(&mut s, "minecraft:oak_boat")[0];
    let ride = "ride @a[limit=1] mount @e[type=oak_boat,limit=1]";
    s.game.run_console_capture(ride);
    assert_eq!(s.game.ent(id).expect("a player").vehicle, Some(boat));
    s.game.stray(id, 16.0, true);
    let p = s.game.ent(id).expect("a player");
    assert!(p.vehicle.is_none() && p.pos.x != at.x);
    assert!(s.game.ent(boat).expect("the boat").passengers.is_empty());
}

#[test]
fn nobody_lands_inside_a_solid_entity() {
    let (mut s, id, y) = world("stray-solid");
    let at = s.game.ent(id).expect("a player").pos + Vec3::new(4.5, 0.0, 0.0);
    let size = s.game.ent(id).expect("a player").size();
    let spot = |s: &TestServer| {
        let to = Vec3::new(at.x, f64::from(y), at.z);
        random_landing(&s.game.settled(), size, 0, to, AVOID)
    };
    assert!(spot(&s).is_some());
    s.game
        .summon("minecraft:oak_boat", [at.x, f64::from(y), at.z]);
    s.tick();
    assert!(spot(&s).is_none());
}
