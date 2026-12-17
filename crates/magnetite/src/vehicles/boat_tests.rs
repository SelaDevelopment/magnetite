// Placing boats on a running game.

use super::interact::use_boat;
use crate::entities::TileOut;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, run, server};
use magnetite_entity::{Effect, Vec3};
use magnetite_inventory::stack::make;

// Uses a boat item while looking down at a spot and returns where the boat lands.
fn place(s: &mut TestServer, id: i32, spot: [f64; 3]) -> Option<Vec3> {
    let (_, out) = run(s, id, &|| {}, &|ctx| {
        let eye = ctx.player.pos + Vec3::new(0.0, ctx.player.eye_height(), 0.0);
        let d = Vec3::from_array(spot) - eye;
        let flat = d.x.hypot(d.z);
        let yaw = (-d.x).atan2(d.z).to_degrees() as f32;
        let pitch = (-d.y).atan2(flat).to_degrees() as f32;
        let boat = make("minecraft:oak_boat", 1);
        let used = use_boat(
            ctx,
            "minecraft:oak_boat",
            &boat,
            0,
            eye.to_array(),
            yaw,
            pitch,
        );
        assert!(used.is_some(), "a boat item");
    });
    landed(&out)
}

fn landed(out: &TileOut) -> Option<Vec3> {
    out.effects.iter().find_map(|e| match e {
        Effect::Spawn(e) if e.kind.name == "minecraft:oak_boat" => Some(e.pos),
        _ => None,
    })
}

#[test]
fn a_boat_lands_on_the_ground_and_not_on_top_of_someone() {
    let (mut s, id) = server("boat-ground");
    let [x, y, z] = beside(&mut s, id);
    let spot = [f64::from(x) + 1.3, f64::from(y), f64::from(z) + 0.4];
    let at = place(&mut s, id, spot).expect("a boat on the ground");
    assert_eq!(at.y, spot[1]);
    assert!((at.x - spot[0]).abs() < 0.01 && (at.z - spot[2]).abs() < 0.01);
    // The player stands in the way.
    assert_eq!(place(&mut s, id, [spot[0] - 1.6, spot[1], spot[2]]), None);
    // A boat is there already.
    s.game.run_console_capture(&format!(
        "summon oak_boat {} {} {}",
        spot[0], spot[1], spot[2]
    ));
    s.tick();
    assert_eq!(place(&mut s, id, spot), None);
}

#[test]
fn nobody_places_a_boat_from_inside_a_mob() {
    let (mut s, id) = server("boat-inside");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let [x, y, z] = beside(&mut s, id);
    let spot = [f64::from(x) + 1.9, f64::from(y), f64::from(z) + 0.4];
    assert!(place(&mut s, id, spot).is_some());
    let at = s.game.entities.get(id).expect("a player").pos;
    let golem = s.game.summon("minecraft:iron_golem", at.to_array());
    assert!(golem.is_some());
    assert_eq!(place(&mut s, id, spot), None);
}

#[test]
fn things_rest_on_a_boat() {
    let (mut s, id) = server("boat-deck");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let [x, y, z] = beside(&mut s, id);
    let spot = [f64::from(x) + 4.5, f64::from(y), f64::from(z) + 0.5];
    let boat = s.game.summon("minecraft:oak_boat", spot).expect("a boat");
    let above = [spot[0], spot[1] + 2.0, spot[2]];
    let stand = s.game.summon("minecraft:armor_stand", above);
    let stand = stand.expect("an armor stand");
    for _ in 0..40 {
        s.tick();
    }
    let boat = s.game.ent(boat).expect("the boat").bbox();
    let e = s.game.ent(stand).expect("the armor stand");
    assert_eq!(e.pos.y, boat.max.y);
    assert!(e.on_ground);
}
