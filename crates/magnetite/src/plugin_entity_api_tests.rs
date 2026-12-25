// In process checks of the paths plugins plan for mobs.

use super::{ACT, QUERY, act, action, query};
use crate::game::test_server::TestServer;
use magnetite_entity::own::method;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_world::ChunkPos;

// One host call in the main window.
fn call(s: &mut TestServer, op: i32, w: WireWriter) -> Result<Vec<u8>, i32> {
    crate::world_access::open(&s.game.chunks);
    crate::world_access::bind(&s.game);
    let r = s.game.host.host_call(op, 0, &w.finish());
    crate::world_access::unbind();
    r
}

// A server with a zombie at the spawn.
fn zombie(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    let at = s.game.spawn.map(|v| v.floor() as i32);
    for x in -2..=2 {
        for z in -2..=2 {
            let near = ChunkPos::new((at[0] >> 4) + x, (at[2] >> 4) + z);
            s.game.ensure_chunk(near);
        }
    }
    let pos = [
        f64::from(at[0]) + 0.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    ];
    let id = s.game.summon("minecraft:zombie", pos).expect("a zombie");
    if let Some(e) = s.game.entities.get_mut(id) {
        e.on_ground = true;
    }
    (s, id, at)
}

// Takes the goals of a mob so that only the plugin moves it.
fn calm(s: &mut TestServer, id: i32) {
    let e = s.game.entities.get_mut(id).expect("the zombie");
    let mob = e.mob_mut().expect("a mob");
    let goals: Vec<u32> = mob.goal_infos().iter().map(|g| g.uid).collect();
    mob.remove_goals(&goals);
}

fn numbers(out: &[u8]) -> Vec<i32> {
    let mut r = WireReader::new(out);
    let n = r.int().expect("count");
    (0..n).map(|_| r.int().expect("number")).collect()
}

fn plan(s: &mut TestServer, id: i32, to: [i32; 3], reach: i32) -> Result<Vec<i32>, i32> {
    let mut w = WireWriter::new();
    w.int(id).int(query::FIND_PATH);
    for v in to {
        w.int(v);
    }
    w.int(reach).int(-1);
    call(s, QUERY, w).map(|out| numbers(&out))
}

fn ask(s: &mut TestServer, id: i32, kind: i32) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.int(id).int(kind);
    call(s, QUERY, w).expect("an answer")
}

fn act(s: &mut TestServer, id: i32, kind: i32, args: &[i64]) {
    let mut w = WireWriter::new();
    w.int(id).int(kind).int(args.len() as i32);
    for a in args {
        w.long(*a);
    }
    w.bytes(&[]);
    call(s, ACT, w).expect("done");
}

fn rules(s: &mut TestServer, id: i32) -> [i32; 3] {
    let out = ask(s, id, query::PATH_RULES);
    let mut r = WireReader::new(&out);
    [(); 3].map(|()| r.int().expect("rule"))
}

#[test]
fn a_path_of_a_plugin_is_walked() {
    let (mut s, id, at) = zombie("plugin-path");
    let to = [at[0] + 6, at[1], at[2]];
    let path = plan(&mut s, id, to, 0).expect("a path");
    let last = path.len() - 4;
    assert_eq!(path[..5], [0, 1, to[0], to[1], to[2]]);
    assert_eq!(path[5..8], at, "starts at the mob");
    assert_eq!(path[last..last + 3], to, "ends at the block");
    assert!(
        numbers(&ask(&mut s, id, query::PATH)).len() <= 5,
        "only planned"
    );
    let mut args = vec![1.0_f64.to_bits() as i64];
    args.extend(path.iter().map(|&n| i64::from(n)));
    act(&mut s, id, action::PATH_FOLLOW, &args);
    let walked = numbers(&ask(&mut s, id, query::PATH));
    assert_eq!(walked[2..5], to);
    assert!(walked.len() > 5);
    act(&mut s, id, action::PATH_STOP, &[]);
    assert!(numbers(&ask(&mut s, id, query::PATH)).len() <= 5, "stopped");
}

#[test]
fn a_reach_ends_a_path_early() {
    let (mut s, id, at) = zombie("plugin-path-reach");
    let to = [at[0] + 6, at[1], at[2]];
    let path = plan(&mut s, id, to, 2).expect("a path");
    let last = path.len() - 4;
    assert_eq!((path[1], path[last]), (1, at[0] + 4));
}

#[test]
fn path_rules_of_a_mob_change_one_at_a_time() {
    let (mut s, id, _) = zombie("plugin-path-rules");
    assert_eq!(rules(&mut s, id), [0, 1, 0], "zombies sink");
    act(&mut s, id, action::PATH_RULE, &[0, 1]);
    assert_eq!(rules(&mut s, id), [1, 1, 0]);
    act(&mut s, id, action::PATH_RULE, &[2, 1]);
    act(&mut s, id, action::PATH_RULE, &[1, 0]);
    assert_eq!(rules(&mut s, id), [1, 0, 1]);
}

// How many of many asks say that the sun burns a mob.
fn burns(s: &mut TestServer, id: i32) -> usize {
    let mut hits = 0;
    for _ in 0..400 {
        let out = ask(s, id, query::DAYLIGHT);
        hits += usize::from(WireReader::new(&out).int() == Some(1));
    }
    hits
}

#[test]
fn the_sun_burns_a_mob_now_and_then_by_day_under_the_open_sky() {
    let (mut s, id, at) = zombie("api-daylight");
    let sunny = burns(&mut s, id);
    assert!((1..120).contains(&sunny), "{sunny} of 400");
    s.game.world.set_day_time(18_000);
    assert_eq!(burns(&mut s, id), 0, "at night");
    s.game.world.set_day_time(6000);
    if let Some(e) = s.game.entities.get_mut(id) {
        e.pos.y = f64::from(at[1]) - 2.0;
    }
    assert_eq!(burns(&mut s, id), 0, "under the ground");
}

#[test]
fn a_plugin_walks_and_jumps_a_mob_without_a_path() {
    let (mut s, id, at) = zombie("entity-steer");
    calm(&mut s, id);
    s.join(0, 1, false);
    let x = f64::from(at[0]);
    let to = [x + 6.5, f64::from(at[1]), f64::from(at[2]) + 0.5];
    for _ in 0..10 {
        let args = [to[0], to[1], to[2], 1.0].map(|v| v.to_bits() as i64);
        act(&mut s, id, action::STEER, &args);
        s.tick();
    }
    let e = s.game.entities.get(id).expect("the zombie");
    assert!(e.pos.x > x + 0.8, "it walked to {:?}", e.pos);
    let y = e.pos.y;
    act(&mut s, id, action::JUMP, &[]);
    s.tick();
    s.tick();
    let e = s.game.entities.get(id).expect("the zombie");
    assert!(e.pos.y > y, "it jumped to {:?}", e.pos);
}

#[test]
fn a_plugin_lets_a_mob_step_sideways() {
    let (mut s, id, at) = zombie("entity-strafe");
    calm(&mut s, id);
    s.join(0, 1, false);
    let start = s.game.entities.get(id).expect("the zombie").pos;
    for _ in 0..10 {
        if let Some(e) = s.game.entities.get_mut(id) {
            e.yaw = 0.0;
        }
        let args = [0.0f64, 1.0].map(|v| v.to_bits() as i64);
        act(&mut s, id, action::STEER, &args);
        s.tick();
    }
    // A mob without a turn looks to the south and has the east on its left.
    let e = s.game.entities.get(id).expect("the zombie");
    assert!(e.pos.x > start.x + 0.1, "from {start:?} to {:?}", e.pos);
    assert!((e.pos.z - start.z).abs() < 0.05, "{start:?} {:?}", e.pos);
    assert_eq!(e.pos.y, f64::from(at[1]));
}

#[test]
fn a_strike_the_plugin_class_knows_of_does_not_ask_it_again() {
    let (mut s, id, at) = zombie("entity-strike");
    let pos = [
        f64::from(at[0]) + 1.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    ];
    let cow = s.game.summon("minecraft:cow", pos).expect("a cow");
    let asks = i64::from(method::ATTACK);
    act(&mut s, id, action::OWN_CLASS, &[asks]);
    fake::listen();
    fake::answer(ids::OWN_ENTITY, vec![2]);
    act(&mut s, id, act::ATTACK, &[i64::from(cow)]);
    s.game.apply_entity_api_ops();
    let hurt_by = |s: &mut TestServer| {
        let out = ask(s, cow, query::HURT_BY);
        WireReader::new(&out).int()
    };
    assert_eq!(hurt_by(&mut s), Some(-1), "the class struck its own way");
    act(&mut s, id, act::ATTACK, &[i64::from(cow), 1]);
    s.game.apply_entity_api_ops();
    assert_eq!(hurt_by(&mut s), Some(id));
    let e = s.game.entities.get(id).expect("the zombie");
    assert!(e.answers(method::ATTACK), "it is asked the next time");
    fake::clear_answers();
}

#[test]
fn a_shot_of_the_parent_class_does_not_ask_it_again() {
    let (mut s, _, at) = zombie("plugin-shot");
    let pos = |x: i32| [f64::from(x) + 0.5, f64::from(at[1]), f64::from(at[2]) + 0.5];
    let cow = s
        .game
        .summon("minecraft:cow", pos(at[0] + 6))
        .expect("a cow");
    let id = s
        .game
        .summon("minecraft:snow_golem", pos(at[0]))
        .expect("a golem");
    let balls = |s: &TestServer| {
        let ids = s.game.entities.ids();
        let kind = |i: &i32| s.game.ent(*i).map(|e| e.kind.name);
        ids.iter()
            .filter(|i| kind(i) == Some("minecraft:snowball"))
            .count()
    };
    act(&mut s, id, action::OWN_CLASS, &[i64::from(method::SHOOT)]);
    fake::listen();
    fake::answer(ids::OWN_ENTITY, vec![2]);
    fake::fired();
    for _ in 0..3 {
        act(
            &mut s,
            id,
            action::SHOOT,
            &[i64::from(cow), 1.0f64.to_bits() as i64],
        );
    }
    s.game.apply_entity_api_ops();
    assert_eq!(balls(&s), 3, "each call of the parent method shoots once");
    let asked = |(kind, _): &(u16, Vec<u8>)| *kind == ids::OWN_ENTITY;
    assert!(!fake::fired().iter().any(asked));
    assert!(s.game.ent(id).expect("the golem").answers(method::SHOOT));
    assert!(
        s.game.mob_shoots(id, cow, 1.0),
        "the class shot its own way"
    );
    assert_eq!(balls(&s), 3);
    assert!(!s.game.mob_shoots(cow, id, 1.0), "a cow cannot shoot");
    fake::clear_answers();
}
