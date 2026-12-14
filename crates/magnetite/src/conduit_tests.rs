// In process checks of conduits, their frame, the power they give and the mobs they hunt.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_block::flags;
use magnetite_command::rules::{Value, id as rule};
use magnetite_data::blocks::default_state;
use magnetite_entity::Vec3;
use parking_lot::MutexGuard;

fn state(name: &str) -> u32 {
    default_state(name).expect("block")
}

// Every server of the process shares the pulses, so these checks run one after another.
static TURN: Mutex<()> = Mutex::new(());

// A pool with a conduit in the middle, the frame blocks come first in the order of the cube.
fn pool(name: &str, frame: usize) -> (MutexGuard<'static, ()>, TestServer, i32, Pos) {
    let turn = TURN.lock();
    PULSES.lock().clear();
    memories().lock().clear();
    let mut s = TestServer::new(&format!("conduit-{name}"));
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    let pos = [8, y + 4, 8];
    let mut left = frame;
    s.game.with_level(|l| {
        for d in cube(4) {
            let wall = d.iter().any(|v| v.abs() == 4);
            let block = if wall {
                state("glass")
            } else if d.iter().all(|v| v.abs() <= 2) && in_frame(d) && left > 0 {
                left -= 1;
                state("prismarine")
            } else {
                state("water")
            };
            magnetite_block::set_block(l, offset(pos, d), block, flags::CLIENTS);
        }
        magnetite_block::set_block(l, pos, state("conduit"), flags::CLIENTS);
    });
    (turn, s, id, pos)
}

fn swim(s: &mut TestServer, id: i32, at: Vec3) {
    let e = s.game.entities.get_mut(id).expect("entity");
    (e.pos, e.vel) = (at, Vec3::ZERO);
}

// Runs until the next look at the frame is done and the player had a tick after it.
fn run_check(s: &mut TestServer, id: i32, at: Vec3) {
    loop {
        swim(s, id, at);
        let due = s.game.world.game_time % CHECK == 0;
        s.tick();
        if due {
            break;
        }
    }
    for _ in 0..2 {
        swim(s, id, at);
        s.tick();
    }
}

fn powered(s: &mut TestServer, id: i32) -> bool {
    let e = s.game.entities.get_mut(id).expect("player");
    crate::survival::effects::has_effect(e, "conduit_power")
}

fn blocks(s: &mut TestServer, pos: Pos) -> usize {
    s.game.with_level(|l| frame_blocks(l, pos))
}

#[test]
fn the_frame_has_three_rings_and_needs_water_inside() {
    assert_eq!(cube(2).filter(|&d| in_frame(d)).count(), 42);
    let (_turn, mut s, _, pos) = pool("frame", 42);
    assert_eq!(blocks(&mut s, pos), 42);
    let dry = offset(pos, [1, 0, 0]);
    s.game.with_level(|l| {
        magnetite_block::set_block(l, dry, state("stone"), flags::CLIENTS);
    });
    assert_eq!(blocks(&mut s, pos), 0);
}

#[test]
fn players_in_the_water_get_power_and_dry_ones_do_not() {
    let (_turn, mut s, id, pos) = pool("power", 16);
    let dry = Vec3::new(0.5, f64::from(pos[1]) - 4.0, 0.5);
    run_check(&mut s, id, dry);
    assert!(!powered(&mut s, id), "out of the water");
    let wet = Vec3::new(10.5, f64::from(pos[1]), 10.5);
    run_check(&mut s, id, wet);
    assert!(powered(&mut s, id));
}

#[test]
fn a_frame_of_fifteen_blocks_does_nothing() {
    let (_turn, mut s, id, pos) = pool("small", 15);
    let wet = Vec3::new(10.5, f64::from(pos[1]), 10.5);
    run_check(&mut s, id, wet);
    assert!(!powered(&mut s, id));
}

#[test]
fn a_full_frame_hunts_hostile_mobs_in_the_water() {
    let (_turn, mut s, id, pos) = pool("hunt", 42);
    let wet = Vec3::new(10.5, f64::from(pos[1]), 10.5);
    let drowned = s.game.summon("drowned", wet.to_array()).expect("mob");
    let cod = s.game.summon("cod", wet.to_array()).expect("fish");
    let health = |s: &TestServer, id: i32| s.game.ent(id).and_then(|e| e.mob()).map(|m| m.health);
    let before = (health(&s, drowned), health(&s, cod));
    let dry = Vec3::new(0.5, f64::from(pos[1]) - 4.0, 0.5);
    run_check(&mut s, id, dry);
    let uuid = s.game.ent(drowned).expect("mob").uuid;
    let saved = s.game.with_level(|l| {
        let be = l.block_entity(pos).expect("conduit");
        be.data.get(TARGET).and_then(read_uuid)
    });
    assert_eq!(saved, Some(uuid));
    assert!(health(&s, drowned) < before.0);
    assert_eq!(health(&s, cod), before.1, "fish are left alone");
    s.game.remove_entity(drowned);
    run_check(&mut s, id, dry);
    let target = s.game.with_level(|l| {
        let be = l.block_entity(pos).expect("conduit");
        be.data.contains_key(TARGET)
    });
    assert!(!target, "the target is gone");
}
