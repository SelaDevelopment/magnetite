// Copies plugins read on other threads.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_data::blocks::default_state;

fn call(s: &TestServer, what: i32, ask: impl FnOnce(&mut WireWriter)) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    w.int(what);
    ask(&mut w);
    s.game.host.host_call(SNAPSHOTS, 0, &w.finish())
}

fn one(s: &TestServer, uuid: Uuid) -> Result<Vec<u8>, i32> {
    let (hi, lo) = uuid.as_u64_pair();
    call(s, sub::ENTITY, |w| {
        w.long(hi as i64).long(lo as i64);
    })
}

/// The fields of an entity record that the tests look at.
#[derive(Debug, PartialEq)]
struct Told {
    id: i32,
    uuid: Uuid,
    kind: String,
    pos: [f64; 3],
    health: Option<f64>,
    flags: i32,
    // The name, mode, ping, food, flying flag, slot and distance.
    player: Option<(String, [i32; 6])>,
}

fn told(r: &mut WireReader<'_>) -> Option<Told> {
    let id = r.int()?;
    let uuid = Uuid::from_u64_pair(r.long()? as u64, r.long()? as u64);
    let kind = r.str()?.to_owned();
    assert_eq!(r.int()?, 0, "the overworld");
    let pos = [r.double()?, r.double()?, r.double()?];
    for _ in 0..3 {
        r.double()?;
    }
    r.float()?;
    r.float()?;
    let health = Some(r.double()?).filter(|h| !h.is_nan());
    let flags = r.int()?;
    let player = if flags & bit::PLAYER != 0 {
        let name = r.str()?.to_owned();
        let mut rest = [0; 6];
        for v in &mut rest {
            *v = r.int()?;
        }
        Some((name, rest))
    } else {
        None
    };
    Some(Told {
        id,
        uuid,
        kind,
        pos,
        health,
        flags,
        player,
    })
}

fn all(bytes: &[u8]) -> (i64, Vec<Told>) {
    let mut r = WireReader::new(bytes);
    let tick = r.long().expect("tick");
    let n = r.int().expect("count");
    let list = (0..n).map(|_| told(&mut r).expect("a record")).collect();
    assert!(r.is_empty());
    (tick, list)
}

// A player and a pig next to it.
fn server(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.game.run_console_capture("gamerule spawn_mobs false");
    s.tick();
    let player = *s.game.views.keys().next().expect("a player");
    let p = s.game.entities.get(player).expect("the player").pos;
    let pig = s
        .game
        .summon("minecraft:pig", [p.x + 2.0, p.y, p.z])
        .expect("a pig");
    (s, player, pig)
}

#[test]
fn entities_are_read_as_of_the_last_tick() {
    let (mut s, player, pig) = server("snapshots-entity");
    let uuid = s.game.entities.get(pig).expect("the pig").uuid;
    assert_eq!(one(&s, uuid), Err(NOT_NOW), "nothing was published yet");
    s.tick();
    let (tick, list) = all(&one(&s, uuid).expect("the pig"));
    let published = call(&s, sub::TICK, |_| ()).expect("the tick");
    assert_eq!(WireReader::new(&published).long(), Some(tick));
    assert_eq!(tick, s.game.plugin_tick() as i64);
    let state = s.game.entities.published(pig).expect("the pig").read();
    assert_eq!(list[0].pos, [state.x, state.y, state.z]);
    assert_eq!((list[0].id, list[0].kind.as_str()), (pig, "minecraft:pig"));
    assert_eq!((list[0].health, &list[0].player), (Some(10.0), &None));
    assert!(all(&one(&s, Uuid::nil()).expect("an answer")).1.is_empty());
    // A change shows with the next tick.
    let e = s.game.entities.get_mut(pig).expect("the pig");
    crate::survival::set_flag_bit(e, 5, true);
    let flags = |s: &TestServer| all(&one(s, uuid).expect("the pig")).1[0].flags;
    assert_eq!(flags(&s) & bit::INVISIBLE, 0);
    s.tick();
    assert_eq!(flags(&s) & bit::INVISIBLE, bit::INVISIBLE);

    let (_, players) = all(&call(&s, sub::PLAYERS, |_| ()).expect("players"));
    assert_eq!(players.len(), 1);
    let p = s.game.entities.get(player).expect("the player");
    let sim = p.player().expect("a player");
    let (name, [mode, _, food, flying, slot, view]) = players[0].player.clone().expect("fields");
    assert_eq!(name, sim.link.profile.name);
    assert_eq!(mode, i32::from(sim.game_mode.id()));
    assert_eq!((food, flying, slot), (20, 0, 0));
    assert_eq!(view, s.game.views[&player].view_distance());
}

#[test]
fn the_first_question_reads_the_game_in_the_main_window() {
    let (s, _, pig) = server("snapshots-first");
    world_access::bind(&s.game);
    let answer = call(&s, sub::PLAYERS, |_| ());
    world_access::unbind();
    assert_eq!(all(&answer.expect("players")).1.len(), 1);
    assert!(s.game.entities.contains(pig));
}

#[test]
fn copies_stop_when_nobody_asks() {
    let (mut s, ..) = server("snapshots-idle");
    let kept = |s: &TestServer| s.game.host.snapshots.frame.read().is_some();
    s.tick();
    assert!(!kept(&s), "nobody asked");
    assert_eq!(call(&s, sub::PLAYERS, |_| ()), Err(NOT_NOW));
    s.game.host.snapshots.wanted.store(2, Ordering::Relaxed);
    s.tick();
    s.tick();
    assert!(kept(&s));
    s.tick();
    assert!(!kept(&s));
}

fn submit(s: &TestServer, id: i64, entities: bool, chunks: &[[i32; 4]]) {
    let sent = call(s, sub::SUBMIT, |w| {
        w.long(id).int(i32::from(entities)).int(chunks.len() as i32);
        for v in chunks.iter().flatten() {
            w.int(*v);
        }
    });
    assert_eq!(sent, Ok(Vec::new()));
}

fn done(s: &TestServer) -> Vec<i64> {
    let bytes = call(s, sub::DONE, |_| ()).expect("captures");
    let mut r = WireReader::new(&bytes);
    let n = r.int().expect("count");
    (0..n).map(|_| r.long().expect("an id")).collect()
}

#[test]
fn a_capture_holds_one_tick_of_a_world() {
    let (mut s, _, pig) = server("snapshots-capture");
    let p = s.game.entities.get(pig).expect("the pig").pos;
    let at = [p.x.floor() as i32, 200, p.z.floor() as i32];
    let home = ChunkPos::new(at[0] >> 4, at[2] >> 4);
    let stone = default_state("stone").expect("stone");
    s.game.apply_bulk_blocks(&[(at, stone)]);
    // The same chunk twice and one far away.
    let one = [home.x, home.z, home.x, home.z];
    submit(&s, 5, true, &[one, one, [9000, 9000, 9001, 9001]]);
    assert!(done(&s).is_empty());
    s.tick();
    assert_eq!(done(&s), [5]);
    assert!(done(&s).is_empty());
    // Later changes do not reach the copy.
    s.game.apply_bulk_blocks(&[(at, 0)]);
    s.tick();
    let world = call(&s, sub::WORLD, |w| {
        w.long(5);
    });
    let world = world.expect("the world");
    let mut r = WireReader::new(&world);
    assert_eq!(r.int(), Some(1));
    assert_eq!(r.long(), Some(s.game.plugin_tick() as i64 - 1));
    r.long().expect("time");
    r.long().expect("weather");
    assert_eq!(r.int(), Some(1), "one chunk");
    let n = r.int().expect("entities");
    let list: Vec<Told> = (0..n).map(|_| told(&mut r).expect("a record")).collect();
    assert!(list.iter().any(|e| e.id == pig));
    assert!(list.iter().any(|e| e.player.is_some()));

    let chunk = |index: i32| {
        call(&s, sub::CHUNK, |w| {
            w.long(5).int(index);
        })
    };
    let bytes = chunk(0).expect("the chunk");
    let mut r = WireReader::new(&bytes);
    assert_eq!((r.int(), r.int()), (Some(home.x), Some(home.z)));
    let sections = r.int().expect("sections");
    let mut found = None;
    let cell = (at[1] & 15) << 8 | (at[2] & 15) << 4 | (at[0] & 15);
    for i in 0..sections {
        let bits = r.int().expect("bits") as u32;
        let palette: Vec<i32> = (0..r.int().expect("palette"))
            .map(|_| r.int().expect("a state"))
            .collect();
        let words: Vec<i64> = (0..r.int().expect("words"))
            .map(|_| r.long().expect("a word"))
            .collect();
        if i == (at[1] - magnetite_world::MIN_Y) >> 4 {
            let per = 64 / bits;
            let word = words[(cell as u32 / per) as usize] as u64;
            let raw = word >> (cell as u32 % per * bits) & ((1 << bits) - 1);
            found = Some(palette[raw as usize] as u32);
        }
    }
    assert_eq!(found, Some(stone));
    for _ in 0..sections * 2 {
        assert!(matches!(r.bytes().expect("light").len(), 1 | 2048));
    }
    let heights: Vec<i32> = (0..256).map(|_| r.int().expect("a height")).collect();
    let column = ((at[2] & 15) << 4 | (at[0] & 15)) as usize;
    assert_eq!(heights[column], at[1] + 1 - magnetite_world::MIN_Y);
    assert_eq!(r.int(), Some(magnetite_world::MIN_Y));
    assert_eq!(r.int(), Some(sections * 16));
    let runs: i32 = (0..r.int().expect("runs"))
        .map(|_| (r.int().expect("blocks"), r.int().expect("a biome")).0)
        .sum();
    assert_eq!(runs, sections * 4096);
    assert!(r.is_empty());

    assert_eq!(chunk(1), Err(-1));
    let dropped = call(&s, sub::DROP, |w| {
        w.long(5);
    });
    assert_eq!(dropped, Ok(Vec::new()));
    assert_eq!(chunk(0), Err(-1));
}

#[test]
fn a_capture_takes_what_is_loaded() {
    let (mut s, ..) = server("snapshots-loaded");
    submit(&s, 1, false, &[[i32::MIN, i32::MIN, i32::MAX, i32::MAX]]);
    submit(&s, 2, true, &[]);
    s.game.host.snapshots.asked.lock()[1].dim = 200;
    s.game.publish_snapshots();
    assert_eq!(done(&s), [1, 2]);
    let ready = |id| s.game.host.snapshots.capture(id).expect("a capture");
    assert_eq!(ready(1).chunks.len(), s.game.chunks.len());
    assert!(ready(1).frame.is_none());
    assert!(ready(2).sky.is_none(), "the world closed");
}
