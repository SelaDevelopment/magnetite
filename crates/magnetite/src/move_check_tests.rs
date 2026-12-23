// In process checks of player moves.

use super::*;
use crate::game::test_server::{TestServer, on_tile};
use crate::menu_asks::tests::{Fired, got, put, server};
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_protocol::packets::play::{Inbound, MovePlayer};
use parking_lot::Mutex;

// A player in the middle of the spawn block.
fn ready(name: &str) -> (TestServer, i32, [f64; 3]) {
    let (mut s, id) = server(name);
    let at = s.game.spawn.map(|v| v.floor());
    let at = [at[0] + 0.5, at[1], at[2] + 0.5];
    let e = s.game.entities.get_mut(id).expect("player");
    (e.pos, e.vel, e.on_ground) = (Vec3::from_array(at), Vec3::ZERO, true);
    (s, id, at)
}

// Checks steps while plugins give an answer. Returns the reasons they heard.
fn ask(s: &mut TestServer, id: i32, steps: &[Step], answer: Option<Vec<u8>>) -> (bool, Fired) {
    let done = Mutex::new(None);
    on_tile(s, id, &|lease, shared| {
        fake::listen();
        fake::fired();
        if let Some(a) = &answer {
            fake::answer(ids::FAIL_MOVE, a.clone());
        }
        // Safe because the test runs this one tile alone.
        let e = unsafe { shared.entities.get_unchecked(id) }.expect("player");
        let ok = allows(lease, shared, e, steps);
        fake::clear_answers();
        *done.lock() = Some((ok, fake::fired()));
    });
    done.into_inner().expect("the tile ran")
}

fn reasons(fired: &Fired) -> Vec<String> {
    fired
        .iter()
        .filter(|f| f.0 == ids::FAIL_MOVE)
        .map(|f| {
            let mut r = fake::read(&f.1);
            r.int();
            r.str().expect("reason").to_string()
        })
        .collect()
}

fn check(s: &mut TestServer, id: i32, steps: &[Step]) -> (bool, Vec<String>) {
    let (ok, fired) = ask(s, id, steps, None);
    (ok, reasons(&fired))
}

fn east(at: [f64; 3], far: f64) -> Step {
    Step::To([at[0] + far, at[1], at[2]])
}

#[test]
fn players_walk_but_not_through_walls() {
    let (mut s, id, at) = ready("move-walls");
    assert_eq!(
        check(&mut s, id, &[east(at, 0.3), east(at, 0.6)]),
        (true, vec![])
    );
    let wall = [at[0].floor() as i32 + 1, at[1] as i32, at[2].floor() as i32];
    put(&mut s, wall, "stone", &[]);
    // Into the wall and behind it.
    assert_eq!(
        check(&mut s, id, &[east(at, 0.4)]),
        (false, vec!["CLIPPED_INTO_BLOCK".into()])
    );
    assert_eq!(
        check(&mut s, id, &[east(at, 0.1), east(at, 2.0)]),
        (
            false,
            vec!["MOVED_WRONGLY".into(), "CLIPPED_INTO_BLOCK".into()]
        )
    );
    // Creative players stop only at what they end up in.
    let e = s.game.entities.get_mut(id).expect("player");
    e.player_mut().expect("player").creative = true;
    assert!(check(&mut s, id, &[east(at, 2.0)]).0);
    assert!(!check(&mut s, id, &[east(at, 0.4)]).0);
}

#[test]
fn a_player_stuck_in_a_block_gets_out() {
    let (mut s, id, at) = ready("move-stuck");
    let here = at.map(|v| v.floor() as i32);
    put(&mut s, here, "stone", &[]);
    assert!(check(&mut s, id, &[east(at, 0.2)]).0);
    let [x, y, z] = at;
    assert!(check(&mut s, id, &[Step::To([x, y + 1.0, z])]).0);
}

#[test]
fn stairs_and_slabs_are_no_walls() {
    let (mut s, id, at) = ready("move-steps");
    let next = [at[0].floor() as i32 + 1, at[1] as i32, at[2].floor() as i32];
    put(&mut s, next, "stone_slab", &[]);
    let [x, y, z] = at;
    assert_eq!(
        check(&mut s, id, &[Step::To([x + 0.3, y + 0.5, z])]),
        (true, vec![])
    );
}

#[test]
fn a_door_opened_in_the_same_tick_is_open() {
    let (mut s, id, at) = ready("move-door");
    let door = [at[0].floor() as i32 + 1, at[1] as i32, at[2].floor() as i32];
    let closed = magnetite_data::blocks::by_name("oak_fence_gate")
        .and_then(|b| b.state_with(&[("facing", "east"), ("open", "false")]))
        .expect("gate");
    s.game.with_level(|l| {
        use magnetite_block::flags;
        magnetite_block::set_block(l, door, closed, flags::ALL);
    });
    assert!(!check(&mut s, id, &[east(at, 1.0)]).0);
    assert!(check(&mut s, id, &[Step::Used(door), east(at, 1.0)]).0);
    // A wall does not open.
    put(&mut s, door, "stone", &[]);
    assert!(!check(&mut s, id, &[Step::Used(door), east(at, 1.0)]).0);
    assert!(!check(&mut s, id, &[Step::Dug(door), east(at, 1.0)]).0);
}

#[test]
fn a_tick_looks_only_at_blocks_near_the_player() {
    let (mut s, id, at) = ready("move-far");
    s.game
        .world
        .cmd
        .rules
        .set(rule::PLAYER_MOVEMENT_CHECK, Value::Bool(false));
    assert!(!check(&mut s, id, &[east(at, 1.0e7), east(at, 0.0)]).0);
    assert!(!check(&mut s, id, &[east(at, f64::INFINITY), east(at, 0.0)]).0);
    let around: Vec<Step> = (0..10)
        .flat_map(|_| [east(at, 13.0), east(at, 0.0)])
        .collect();
    assert!(check(&mut s, id, &around[..6]).0);
    assert!(!check(&mut s, id, &around).0);
}

#[test]
fn too_fast_goes_back() {
    let (mut s, id, at) = ready("move-fast");
    assert!(check(&mut s, id, &[east(at, 9.0)]).0);
    let far = [east(at, 11.0)];
    assert_eq!(
        check(&mut s, id, &far),
        (false, vec!["MOVED_TOO_QUICKLY".into()])
    );
    // Two packets may go further than one.
    assert!(check(&mut s, id, &[east(at, 7.0), east(at, 13.0)]).0);
    s.game
        .world
        .cmd
        .rules
        .set(rule::PLAYER_MOVEMENT_CHECK, Value::Bool(false));
    assert!(check(&mut s, id, &far).0);
}

#[test]
fn plugins_let_a_bad_move_pass() {
    let (mut s, id, at) = ready("move-allowed");
    let allow = |on: i32| {
        let mut b = vec![0];
        b.extend(on.to_le_bytes());
        b.extend(0i32.to_le_bytes());
        b
    };
    let far = [east(at, 11.0)];
    assert!(ask(&mut s, id, &far, Some(allow(1))).0);
    assert!(!ask(&mut s, id, &far, Some(allow(0))).0);
}

fn walk(s: &mut TestServer, id: i32, pos: [f64; 3]) {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player_mut().expect("player").awaiting_teleport = None;
    let to = MovePlayer {
        pos: Some(pos),
        rot: None,
        on_ground: false,
        horizontal_collision: false,
    };
    s.game.views[&id].link.inbound.push(Inbound::Move(to));
    s.tick();
}

#[test]
fn the_void_kills() {
    let (mut s, id, at) = ready("move-void");
    let low = f64::from(magnetite_data::dims::type_of(0).min_y) - 60.0;
    let e = s.game.entities.get_mut(id).expect("player");
    e.pos.y = low;
    for i in 1..=8 {
        walk(&mut s, id, [at[0], low - f64::from(i) * 3.0, at[2]]);
    }
    let e = s.game.entities.get_mut(id).expect("player");
    assert!(e.pos.y < low - 20.0, "{}", e.pos.y);
    assert!(e.player().expect("player").survival.health < 20.0);
}

#[test]
fn turning_is_news_and_tiny_steps_add_up() {
    let (mut s, id, at) = ready("move-news");
    let e = s.game.entities.get_mut(id).expect("player");
    (e.yaw, e.pitch) = (0.0, 0.0);
    told_all(e);
    assert_eq!(news(e, at), None);
    e.yaw = 8.0;
    assert_eq!(news(e, at), None);
    e.pitch = 5.0;
    assert_eq!(news(e, at), Some([at[0], at[1], at[2], 0.0, 0.0]));
    told_all(e);
    let near = [at[0] + 0.05, at[1], at[2]];
    assert_eq!(news(e, near), None);
    e.pos = Vec3::from_array(near);
    arrived(e);
    remember(e, [8.0, 5.0]);
    let on = [at[0] + 0.1, at[1], at[2]];
    assert_eq!(news(e, on), Some([at[0], at[1], at[2], 8.0, 5.0]));
    // A teleport starts over.
    e.pos.x += 50.0;
    remember(e, [8.0, 5.0]);
    assert_eq!(news(e, e.pos.to_array()), None);
}

#[test]
fn block_packets_name_their_block() {
    let pos = [-5i64, -60, 77];
    let v = (pos[0] & 0x3ff_ffff) << 38 | (pos[2] & 0x3ff_ffff) << 12 | (pos[1] & 0xfff);
    let mut body = vec![0];
    body.extend(v.to_be_bytes());
    let at = [-5, -60, 77];
    assert_eq!(block_step(sb::USE_ITEM_ON, &body), Some(Step::Used(at)));
    assert_eq!(block_step(sb::PLAYER_ACTION, &body), Some(Step::Dug(at)));
    body[0] = 4;
    assert_eq!(block_step(sb::PLAYER_ACTION, &body), None);
    assert_eq!(block_step(sb::USE_ITEM_ON, &body[..4]), None);
}

#[test]
fn the_world_border_is_a_wall() {
    let (mut s, id, at) = ready("move-border");
    s.game
        .run_console_capture(&format!("worldborder center {} {}", at[0], at[2]));
    s.game.run_console_capture("worldborder set 5");
    assert!(check(&mut s, id, &[east(at, 2.1)]).0);
    let (ok, why) = check(&mut s, id, &[east(at, 3.0)]);
    assert!(!ok);
    assert_eq!(why, ["MOVED_WRONGLY", "CLIPPED_INTO_BLOCK"]);
}

#[test]
fn the_ground_is_sent_again_to_a_player_who_stands_on_nothing() {
    let (mut s, id, at) = ready("move-ground");
    let shown = |s: &mut TestServer| {
        s.drain();
        on_tile(s, id, &|lease, shared| {
            // Safe because the test runs this one tile alone.
            let e = unsafe { shared.entities.get_unchecked(id) }.expect("player");
            show_ground(&LeaseView::new(lease, shared), lease, shared.tick, e);
        });
        let sent = got::<BlockUpdate>(s).into_iter();
        sent.map(|b| [b.pos.x, b.pos.y, b.pos.z])
            .collect::<Vec<_>>()
    };
    assert!(shown(&mut s).is_empty(), "the floor holds");
    let high = [at[0], at[1] + 3.0, at[2]];
    s.game.entities.get_mut(id).expect("player").pos = Vec3::from_array(high);
    let below = [at[0], at[1] + 2.0, at[2]].map(|v| v.floor() as i32);
    assert_eq!(shown(&mut s), [below]);
    assert!(shown(&mut s).is_empty(), "not again at once");
    s.game.tick += 200;
    assert_eq!(shown(&mut s), [below]);
    s.game.tick += 200;
    s.game.entities.get_mut(id).expect("player").on_ground = false;
    assert!(shown(&mut s).is_empty(), "it falls");
}
