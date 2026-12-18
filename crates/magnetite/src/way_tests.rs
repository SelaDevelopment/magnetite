// What bodies pass between two ticks counts too.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::world;
use magnetite_block::state::default_of;
use magnetite_entity::Vec3;

fn put(s: &mut TestServer, at: [i32; 3], block: &str) {
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, default_of(block), magnetite_block::flags::CLIENTS);
    });
}

fn fall(s: &TestServer, id: i32) -> f64 {
    s.game.ent(id).expect("a player").fall_distance
}

// A player that fell thirty blocks comes down four more in one tick and is still in the air.
fn drop_past(name: &str, block: Option<&str>) -> f64 {
    let (mut s, id, y) = world(name);
    s.game.run_console_capture("gamemode survival @a");
    if let Some(b) = block {
        put(&mut s, [4, y + 4, 4], b);
    }
    let feet = f64::from(y);
    let e = s.game.entities.get_mut(id).expect("a player");
    let from = Vec3::new(4.5, feet + 6.5, 4.5);
    e.pos = Vec3::new(4.5, feet + 2.5, 4.5);
    (e.on_ground, e.fall_distance) = (false, 30.0);
    let p = &mut e.player_mut().expect("a player").survival;
    p.put_at(from);
    p.last_ground = false;
    s.tick();
    fall(&s, id)
}

#[test]
fn what_a_player_falls_past_ends_the_fall() {
    assert_eq!(drop_past("way-air", None), 34.0);
    assert_eq!(drop_past("way-ladder", Some("minecraft:ladder")), 4.0);
    assert_eq!(drop_past("way-web", Some("minecraft:cobweb")), 0.0);
    assert_eq!(drop_past("way-water", Some("minecraft:water")), 0.0);
    assert_eq!(drop_past("way-torch", Some("minecraft:torch")), 34.0);
}

#[test]
fn a_teleport_down_is_no_fall_and_ends_none() {
    let (mut s, id, y) = world("way-teleport");
    s.game.run_console_capture("gamemode survival @a");
    for high in [6, 60] {
        let e = s.game.entities.get_mut(id).expect("a player");
        (e.on_ground, e.fall_distance) = (false, 2.0);
        let to = Vec3::new(4.5, f64::from(y + high), 4.5);
        crate::game::teleport(e, to.to_array());
        s.tick();
        assert_eq!(fall(&s, id), 2.0);
    }
}

#[test]
fn an_arrow_trips_a_wire_it_flies_over_in_one_tick() {
    let (mut s, _, y) = world("way-wire");
    let at = [4, y, 4];
    put(&mut s, at, "minecraft:tripwire");
    let spot = [1.5, f64::from(y) + 0.3, 4.5];
    let id = s.game.summon("minecraft:arrow", spot).expect("an arrow");
    let now = s.game.tick;
    let e = s.game.entities.get_mut(id).expect("an arrow");
    e.pos.x = 7.5;
    e.last_tick = now;
    s.game.entity_block_hooks();
    let wire = s.game.bs(at);
    assert!(magnetite_block::state::flag(wire, "powered"));
}
