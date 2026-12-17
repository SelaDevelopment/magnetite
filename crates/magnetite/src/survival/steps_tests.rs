// Statistics and exhaustion of moving.

use super::*;
use crate::game::test_server::TestServer;
use crate::host::flag;
use crate::menu_asks::tests::server;
use crate::stats::Kind;
use magnetite_data::registries::CUSTOM_STAT;
use magnetite_entity::plugin_hooks::{fake, ids};

const STEP: f64 = 0.3;

struct Scene {
    feet: u32,
    head: u32,
}

impl BlockView for Scene {
    fn block(&self, _: i32, y: i32, _: i32) -> u32 {
        match y {
            100 => self.feet,
            101 => self.head,
            _ => 0,
        }
    }
}

// The statistics that grew and the exhaustion plugins heard of.
type Walked = (Vec<(String, i32)>, Option<(String, f64)>);

// The distance stats that are not zero.
fn customs(e: &GameEntity) -> Vec<(String, i32)> {
    let p = e.player().expect("a player");
    (0..CUSTOM_STAT.len() as u32)
        .filter_map(|id| CUSTOM_STAT.name(id).map(|n| (n, id as i32)))
        .filter(|(n, _)| n.ends_with("_one_cm"))
        .map(|(n, id)| (n.to_owned(), p.stats.get(Kind::Custom, id)))
        .filter(|s| s.1 > 0)
        .collect()
}

fn state_of(name: &str) -> u32 {
    bs::default_of(&format!("minecraft:{name}"))
}

// Walks once and returns what changed.
fn step(s: &mut TestServer, id: i32, scene: &Scene, d: Vec3) -> Walked {
    let e = s.game.entities.get_mut(id).expect("a player");
    e.pos.y = 100.0;
    e.update_fluids(scene);
    fake::listen();
    fake::fired();
    let before = customs(e);
    walked(e, scene, d);
    let mut grown = customs(e);
    grown.retain(|g| !before.contains(g));
    for g in &mut grown {
        let old = before.iter().find(|b| b.0 == g.0).map_or(0, |b| b.1);
        g.1 -= old;
    }
    let tired = fake::fired().into_iter().find(|f| f.0 == ids::EXHAUSTION);
    let tired = tired.map(|(_, p)| {
        let mut r = fake::read(&p);
        r.int();
        let why = r.str().expect("a reason");
        (why, r.double().expect("an amount"))
    });
    (grown, tired)
}

fn set(s: &mut TestServer, id: i32, change: impl Fn(&mut GameEntity)) {
    change(s.game.entities.get_mut(id).expect("a player"));
}

fn check(got: Walked, stat: (&str, i32), why: Option<&str>) {
    let name = format!("minecraft:{}_one_cm", stat.0);
    assert_eq!(got.0, vec![(name, stat.1)]);
    assert_eq!(got.1.as_ref().map(|w| w.0.as_str()), why);
}

#[test]
fn steps_on_the_ground_count_by_how_the_player_walks() {
    let (mut s, id) = server("steps-ground");
    let air = Scene { feet: 0, head: 0 };
    let d = Vec3::new(STEP, 0.0, 0.0);
    set(&mut s, id, |e| e.on_ground = true);
    check(step(&mut s, id, &air, d), ("walk", 30), Some("WALK"));
    set(&mut s, id, |e| {
        crate::player_pose::set_pose(e, pose::CROUCHING);
    });
    check(step(&mut s, id, &air, d), ("crouch", 30), Some("CROUCH"));
    set(&mut s, id, |e| e.player_mut().unwrap().sprinting = true);
    let got = step(&mut s, id, &air, d);
    let cost = got.1.as_ref().map_or(0.0, |t| t.1);
    assert!((cost - 0.03).abs() < 1.0e-6, "costs {cost}");
    check(got, ("sprint", 30), Some("SPRINT"));
    let still = step(&mut s, id, &air, Vec3::ZERO);
    assert_eq!(still, (Vec::new(), None));
}

#[test]
fn steps_in_water_count_by_depth() {
    let (mut s, id) = server("steps-water");
    let water = state_of("water");
    let d = Vec3::new(STEP, 0.4, 0.0);
    let shallow = Scene {
        feet: water,
        head: 0,
    };
    let deep = Scene {
        feet: water,
        head: water,
    };
    let got = step(&mut s, id, &shallow, d);
    check(got, ("walk_on_water", 30), Some("WALK_ON_WATER"));
    let got = step(&mut s, id, &deep, d);
    check(got, ("walk_under_water", 50), Some("WALK_UNDERWATER"));
    set(&mut s, id, |e| super::super::set_flag_bit(e, 4, true));
    let got = step(&mut s, id, &deep, d);
    check(got, ("swim", 50), Some("SWIM"));
}

#[test]
fn climbing_gliding_and_flying_cost_nothing() {
    let (mut s, id) = server("steps-air");
    let ladder = Scene {
        feet: state_of("ladder"),
        head: 0,
    };
    let air = Scene { feet: 0, head: 0 };
    set(&mut s, id, |e| e.on_ground = false);
    let up = Vec3::new(0.0, 0.2, 0.0);
    check(step(&mut s, id, &ladder, up), ("climb", 20), None);
    let down = step(&mut s, id, &ladder, Vec3::new(0.0, -0.2, 0.0));
    assert!(down.0.is_empty());
    let d = Vec3::new(STEP, 0.4, 0.0);
    check(step(&mut s, id, &air, d), ("fly", 30), None);
    assert!(
        step(&mut s, id, &air, Vec3::new(0.2, 0.0, 0.0))
            .0
            .is_empty()
    );
    set(&mut s, id, |e| super::super::set_flag_bit(e, 7, true));
    check(step(&mut s, id, &air, d), ("aviate", 50), None);
    set(&mut s, id, |e| e.vehicle = Some(1));
    assert!(step(&mut s, id, &air, d).0.is_empty());
}

#[test]
fn a_turtle_helmet_stores_breath_out_of_water() {
    let (mut s, id) = server("steps-turtle");
    s.tick();
    let helmet = magnetite_inventory::stack::item_id("minecraft:turtle_helmet");
    set(&mut s, id, |e| {
        let one = magnetite_protocol::types::ItemStack::new(helmet, 1);
        e.player_mut().unwrap().inventory.slots[39] = one;
        e.player().unwrap().host.set_flag(flag::FLYING, false);
    });
    s.tick();
    s.tick();
    let e = s.game.ent(id).expect("a player");
    let breath = crate::survival::effects::effect_of(e, "water_breathing").expect("the effect");
    assert!(breath.duration >= 198 && !breath.visible && breath.icon);
}
