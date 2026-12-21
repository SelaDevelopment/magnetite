// The world border around blocks and entities of a running world.

use super::*;
use crate::game::test_server::{TestServer, on_tile};
use crate::menu_asks::tests::{run, server};
use crate::survival::consume::consume;
use magnetite_entity::Vec3;
use magnetite_inventory::stack::make;

// A player in the middle of a border and the side east of it.
fn fenced(name: &str, size: i32) -> (TestServer, i32, Vec3, f64) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamerule spawn_mobs false");
    let at = s.game.ent(id).expect("a player").pos;
    let (x, z) = (at.x.floor() + 0.5, at.z.floor() + 0.5);
    for c in [
        format!("worldborder center {x} {z}"),
        format!("worldborder set {size}"),
    ] {
        s.game.run_console_capture(&c);
    }
    let at = Vec3::new(x, at.y.floor(), z);
    s.game.entities.get_mut(id).expect("a player").pos = at;
    (s, id, at, x + f64::from(size) / 2.0)
}

#[test]
fn a_thrown_cow_stays_inside() {
    let (mut s, _, at, side) = fenced("border-cow", 9);
    let from = at + Vec3::new(2.0, 0.0, 0.0);
    let cow = s.game.summon("minecraft:cow", from.to_array());
    let cow = cow.expect("a cow");
    s.tick();
    let e = s.game.entities.get_mut(cow).expect("a cow");
    e.vel = Vec3::new(1.5, 0.4, 0.0);
    for _ in 0..10 {
        s.tick();
        let x = s.game.ent(cow).expect("a cow").pos.x;
        assert!(x <= side - 0.449, "{x} of {side}");
    }
}

#[test]
fn nobody_hits_what_stands_outside() {
    let (mut s, id, at, _) = fenced("border-hit", 3);
    let spot = at + Vec3::new(2.5, 0.0, 0.0);
    let cow = s.game.summon("minecraft:cow", spot.to_array());
    let cow = cow.expect("a cow");
    s.tick();
    let health = |s: &TestServer| s.game.ent(cow).and_then(|e| e.mob()).map(|m| m.health);
    let before = health(&s);
    let hit = |s: &mut TestServer| {
        on_tile(s, id, &|lease, shared| {
            // Safe because the test runs this one tile alone.
            let p = unsafe { shared.entities.get_unchecked(id) }.expect("a player");
            let mut fx = Vec::new();
            crate::entities::attack_target(lease, shared, id, p, cow, &mut fx);
        });
    };
    hit(&mut s);
    assert_eq!(health(&s), before);
    s.game.run_console_capture("worldborder set 100");
    s.tick();
    hit(&mut s);
    assert!(health(&s) < before);
}

#[test]
fn furnaces_rest_outside() {
    let (mut s, _, at, _) = fenced("border-furnace", 3);
    let [x, y, z] = at.to_array().map(|v| v.floor() as i32);
    let at = [x + 4, y, z];
    let items = "{Items:[{Slot:0b,id:raw_iron,count:1},{Slot:1b,id:coal,count:1}]}";
    let put = format!("setblock {} {y} {z} furnace{items}", at[0]);
    s.game.run_console_capture(&put);
    let lit = |s: &TestServer| magnetite_block::state::flag(s.game.bs(at), "lit");
    for _ in 0..4 {
        s.tick();
    }
    assert!(!lit(&s));
    s.game.run_console_capture("worldborder set 100");
    for _ in 0..4 {
        s.tick();
    }
    assert!(lit(&s));
}

#[test]
fn chorus_fruit_leads_to_places_inside() {
    let (mut s, id, at, _) = fenced("border-chorus", 5);
    let fruit = make("minecraft:chorus_fruit", 1);
    let mut moved = false;
    for _ in 0..12 {
        let (_, out) = run(&mut s, id, &|| {}, &|ctx| consume(ctx, &fruit));
        s.game.apply_effects(out.effects);
        let to = s.game.ent(id).expect("a player").pos;
        let off = to - at;
        assert!(off.x.abs() <= 2.5 && off.z.abs() <= 2.5, "{off:?}");
        moved |= off.x != 0.0;
    }
    assert!(moved);
}

#[test]
fn players_respawn_inside_when_the_world_spawn_lies_outside() {
    let (mut s, _) = server("border-spawn");
    let inside = |v: f64| (95.0..=105.0).contains(&v);
    assert!(!inside(s.game.common_spot().1.pos[0]));
    s.game.run_console_capture("worldborder center 100 100");
    s.game.run_console_capture("worldborder set 10");
    let [x, y, z] = s.game.common_spot().1.pos;
    assert!(inside(x) && inside(z), "{x} {z}");
    let [mob_x, mob_y, mob_z] = s.game.mob_spot();
    assert_eq!([mob_x, mob_y, mob_z], [100.5, y, 100.5]);
    let packet = s.game.spawn_packet().pos.pos;
    assert_eq!([packet.x, packet.z], [100, 100]);
}

#[test]
fn a_player_in_a_wall_only_feels_the_wall() {
    let (mut s, id, at, _) = fenced("border-walled", 3);
    s.game.entities.get_mut(id).expect("a player").pos = at + Vec3::new(20.0, 0.0, 0.0);
    s.tick();
    let hurt = |s: &mut TestServer, walled: bool| {
        let e = s.game.entities.get_mut(id).expect("a player");
        let p = e.player_mut().expect("a player");
        p.survival.walled = walled;
        p.survival.invul = 0;
        p.survival.health = 20.0;
        s.game.border_damage();
        let p = s.game.ent(id).and_then(|e| e.player()).expect("a player");
        p.survival.health < 20.0
    };
    assert!(!hurt(&mut s, true));
    assert!(hurt(&mut s, false));
}

#[test]
fn old_borders_warn_in_ticks() {
    let mut level = Compound::new();
    level.insert("BorderSize".into(), Tag::Double(100.0));
    level.insert("BorderWarningTime".into(), Tag::Double(10.0));
    let old = legacy(Path::new("no such world"), &level).expect("a border");
    assert_eq!(old.get("warning_time"), Some(&Tag::Int(200)));
    let version = |v: i32, c: &Compound| in_ticks(c.clone(), Some(&Tag::Int(v)));
    let now = version(magnetite_anvil::DATA_VERSION, &old);
    assert_eq!(now.get("warning_time"), Some(&Tag::Int(200)));
    let older = version(4600, &old);
    assert_eq!(older.get("warning_time"), Some(&Tag::Int(4000)));
}
