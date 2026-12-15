// In process checks of geysers.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_data::blocks::default_state;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_entity::{Rng, new_mob, spawned};

// Potent sulfur under one block of water on top of a block.
fn spring(name: &str, below: &str) -> (TestServer, i32, Pos) {
    let mut s = TestServer::new(&format!("geyser-{name}"));
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    let pos = [8, y + 4, 8];
    s.game.with_level(|l| {
        let mut put = |up: i32, name: &str| {
            let state = default_state(name).expect("block");
            for x in -1..=1 {
                for z in -1..=1 {
                    let here = if x == 0 && z == 0 { state } else { stone() };
                    if up < 2 {
                        let at = [pos[0] + x, pos[1] + up, pos[2] + z];
                        magnetite_block::set_block(l, at, here, flags::ALL);
                    }
                }
            }
        };
        put(-1, below);
        put(0, "potent_sulfur");
        put(1, "water");
    });
    (s, id, pos)
}

fn stone() -> u32 {
    default_state("stone").expect("block")
}

fn now(s: &mut TestServer, pos: Pos) -> Option<&'static str> {
    s.game.with_level(|l| prop(l.block(pos), GEYSER_STATE))
}

fn pig(s: &mut TestServer, pos: Pos) -> i32 {
    let kind = magnetite_data::entities::by_name("pig").expect("pig");
    let at = Vec3::new(
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 1.2,
        f64::from(pos[2]) + 0.5,
    );
    let e = new_mob(0, kind, at, Rng::new(3)).expect("mob");
    s.game.add_entity(spawned(e))
}

#[test]
fn lava_makes_a_geyser_that_never_stops() {
    let (mut s, _, pos) = spring("lava", "lava");
    assert_eq!(now(&mut s, pos), Some("continuous"));
    fake::listen();
    let id = pig(&mut s, pos);
    let mut top = f64::MIN;
    for _ in 0..40 {
        s.tick();
        top = top.max(s.game.entities.get(id).expect("pig").pos.y);
    }
    assert!(top > f64::from(pos[1]) + 3.0, "{top}");
    let lifts = fake::fired();
    assert!(lifts.iter().any(|(k, _)| *k == ids::GEYSER));
}

#[test]
fn magma_makes_a_geyser_that_rests() {
    let (mut s, _, pos) = spring("magma", "magma_block");
    assert_eq!(now(&mut s, pos), Some("dormant"));
    let mut seen = Vec::new();
    for _ in 0..20 * 40 {
        s.tick();
        let state = now(&mut s, pos).expect("state");
        if seen.last() != Some(&state) {
            seen.push(state);
        }
    }
    assert!(
        seen.starts_with(&["dormant", "erupting", "dormant"]),
        "{seen:?}"
    );
}

#[test]
fn gas_makes_players_dizzy() {
    let (mut s, id, pos) = spring("gas", "stone");
    assert_eq!(now(&mut s, pos), Some("wet"));
    let dizzy = |s: &mut TestServer, up: f64| {
        for _ in 0..22 {
            let e = s.game.entities.get_mut(id).expect("player");
            let at = [pos[0], pos[1], pos[2]].map(f64::from);
            e.pos = Vec3::new(at[0] + 0.5, at[1] + up, at[2] + 0.5);
            e.vel = Vec3::ZERO;
            s.tick();
        }
        let e = s.game.entities.get_mut(id).expect("player");
        crate::survival::effects::has_effect(e, "nausea")
    };
    assert!(!dizzy(&mut s, 3.0));
    assert!(dizzy(&mut s, 1.0));
}

#[test]
fn the_wait_depends_on_the_place_and_the_water() {
    for x in 0..50 {
        let at = [x, 60, -x];
        assert!((15..=30).contains(&wait(7, at, true, 1)));
        assert!((1..=2).contains(&wait(7, at, false, 1)));
        assert_eq!(wait(7, at, true, 4), wait(7, at, true, 1) + 30);
    }
}
