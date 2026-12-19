// Game side checks of the creaking heart hurt call and the twitching death of its creaking.

use crate::game::test_server::TestServer;
use magnetite_nbt::Tag;
use magnetite_world::{BlockEntity, ChunkPos};

// A flat world with one player, a natural awake heart and the creaking it guards.
fn grove(name: &str) -> (TestServer, i32, i32, [i32; 3]) {
    let mut s = TestServer::new(&format!("creaking-{name}"));
    for x in -1..=1 {
        for z in -1..=1 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    // By day the heart would take its creaking away.
    s.game.run_console_capture("time set 18000");
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let id = s
        .game
        .summon("minecraft:creaking", [6.5, y, 6.5])
        .expect("creaking");
    let heart = [4, y as i32 + 1, 4];
    let uuid = {
        let e = s.game.entities.get_mut(id).expect("creaking");
        e.set_creaking_home(heart);
        e.uuid.as_u128()
    };
    let state = magnetite_data::blocks::by_name("creaking_heart")
        .and_then(|b| b.state_with(&[("creaking_heart_state", "awake"), ("natural", "true")]))
        .expect("heart state");
    let mut be = BlockEntity::new("minecraft:creaking_heart");
    let words = [96, 64, 32, 0].map(|shift| (uuid >> shift) as u32 as i32);
    be.data
        .insert("creaking".into(), Tag::IntArray(words.to_vec()));
    let c = s
        .game
        .chunks
        .get_mut(&ChunkPos::new(0, 0))
        .expect("chunk")
        .inner_mut();
    c.set_block(heart[0] as usize, heart[1], heart[2] as usize, state);
    c.set_block_entity(heart[0], heart[1], heart[2], be);
    (s, pid, id, heart)
}

#[test]
fn breaking_the_heart_makes_the_creaking_twitch_and_counts_the_kill() {
    let (mut s, pid, id, heart) = grove("twitch");
    s.game
        .with_level(|lvl| magnetite_block::blocks::twitch_protector(lvl, heart, Some(pid), false));
    let e = s.game.entities.get_mut(id).expect("creaking");
    assert!(e.creaking_tearing_down(), "it twitches");
    assert!(!e.is_alive());
    assert!(!e.removed, "the twitch lasts a while");
    let kills = magnetite_data::registries::CUSTOM_STAT
        .id("minecraft:mob_kills")
        .expect("stat") as i32;
    let p = s.game.entities.get_mut(pid).expect("player");
    let stats = &p.player().expect("player").stats;
    assert_eq!(stats.get(crate::stats::Kind::Custom, kills), 1);
}

#[test]
fn a_hit_creaking_starts_the_hurt_call_of_its_heart() {
    let (mut s, _, _, heart) = grove("hurt");
    s.game
        .game_op(magnetite_entity::GameOp::CreakingHurt { heart });
    let left = s.game.with_level(|lvl| {
        use magnetite_block::Level;
        lvl.block_entity(heart)
            .and_then(|be| be.data.get("hurt_call"))
            .and_then(Tag::as_i64)
    });
    assert_eq!(left, Some(99), "the first call went out with the hit");
}

#[test]
fn a_creaking_without_a_heart_does_not_twitch() {
    let mut s = TestServer::new("creaking-free");
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    let y = s.game.spawn[1];
    let id = s
        .game
        .summon("minecraft:creaking", [6.5, y, 6.5])
        .expect("creaking");
    s.game.creaking_twitch(id, None, true);
    let e = s.game.entities.get_mut(id).expect("creaking");
    assert!(e.is_alive());
    assert!(!e.creaking_tearing_down());
}

// Ticks the game until the creaking of a grove has run its entity stage this tick.
fn settle(s: &mut TestServer, id: i32) {
    for _ in 0..3 {
        s.tick();
        s.drain();
    }
    let ticked = s.game.entities.get(id).map(|e| e.last_tick);
    assert_eq!(ticked, Some(s.game.tick), "the creaking ticks");
}

fn kills(s: &mut TestServer, pid: i32) -> i32 {
    let kills = magnetite_data::registries::CUSTOM_STAT
        .id("minecraft:mob_kills")
        .expect("stat") as i32;
    let p = s.game.entities.get_mut(pid).expect("player");
    let stats = &p.player().expect("player").stats;
    stats.get(crate::stats::Kind::Custom, kills)
}

#[test]
fn the_twitch_counts_the_tick_the_heart_broke() {
    let (mut s, pid, id, heart) = grove("twitch-time");
    settle(&mut s, id);
    // A break in the player stage lands after the entity stage.
    s.game
        .with_level(|lvl| magnetite_block::blocks::twitch_protector(lvl, heart, Some(pid), false));
    let dt = |s: &mut TestServer| {
        s.game
            .entities
            .get(id)
            .map(|e| e.mob().expect("mob").death_time)
    };
    assert_eq!(dt(&mut s), Some(1));
    for _ in 0..44 {
        s.tick();
        s.drain();
    }
    assert_eq!(dt(&mut s), Some(45));
    assert!(s.game.entities.get(id).is_some_and(|e| !e.removed));
    s.tick();
    assert!(
        s.game.entities.get(id).is_none_or(|e| e.removed),
        "it crumbles forty five ticks after the break"
    );
}

#[test]
fn a_blast_blames_the_living_entity_behind_it() {
    let (mut s, pid, id, _) = grove("twitch-blame");
    let y = s.game.spawn[1];
    let zombie = s
        .game
        .summon("minecraft:zombie", [9.5, y, 9.5])
        .expect("zombie");
    // A mob behind the blast kills the creaking without a player kill.
    s.game.creaking_twitch(id, Some(zombie), true);
    assert!(
        s.game
            .entities
            .get(id)
            .is_some_and(|e| e.creaking_tearing_down())
    );
    assert_eq!(kills(&mut s, pid), 0);

    // A player behind the blast gets the kill.
    let (mut s, pid, id, _) = grove("twitch-blame-player");
    s.game.creaking_twitch(id, Some(pid), true);
    assert_eq!(kills(&mut s, pid), 1);
    let (mut s, pid, id, _) = grove("twitch-blame-tnt");
    let tnt = s.game.summon("minecraft:tnt", [9.5, y, 9.5]).expect("tnt");
    s.game.creaking_twitch(id, Some(tnt), true);
    assert!(
        s.game
            .entities
            .get(id)
            .is_some_and(|e| e.creaking_tearing_down())
    );
    assert_eq!(kills(&mut s, pid), 0);
}

#[test]
fn tnt_lit_by_a_player_blames_the_player_for_the_heart() {
    let (mut s, pid, id, heart) = grove("twitch-tnt");
    settle(&mut s, id);
    let uuid = s.game.entities.get(pid).expect("player").uuid.as_u128();
    let mut nbt = magnetite_nbt::Compound::new();
    nbt.insert("fuse".into(), Tag::Short(2));
    let words = [96, 64, 32, 0].map(|shift| (uuid >> shift) as u32 as i32);
    nbt.insert("owner".into(), Tag::IntArray(words.to_vec()));
    let at = [
        heart[0] as f64 + 1.5,
        heart[1] as f64,
        heart[2] as f64 + 0.5,
    ];
    let tnt = s
        .game
        .cmd_summon_with("minecraft:tnt", at, &nbt)
        .expect("tnt");
    for _ in 0..4 {
        s.tick();
        s.drain();
    }
    assert!(
        s.game.entities.get(tnt).is_none_or(|e| e.removed),
        "it blew"
    );
    assert!(
        s.game
            .entities
            .get(id)
            .is_none_or(|e| e.creaking_tearing_down() || e.removed),
        "the heart broke"
    );
    assert_eq!(kills(&mut s, pid), 1, "the player who lit it gets the kill");
}

#[test]
fn flint_and_steel_makes_the_player_own_the_tnt() {
    let (mut s, pid, id, heart) = grove("tnt-lit");
    settle(&mut s, id);
    let tnt_block = magnetite_data::blocks::default_state("tnt").expect("tnt");
    let at = [heart[0] + 1, heart[1], heart[2]];
    let flint = magnetite_data::registries::ITEM
        .id("flint_and_steel")
        .expect("item") as i32;
    s.game.with_level(|lvl| {
        magnetite_block::set_block(lvl, at, tnt_block, 3);
        let mut ctx = magnetite_block::UseContext {
            may_build: true,
            player: pid,
            hand: 0,
            item: magnetite_protocol::types::ItemStack::new(flint, 1),
            creative: false,
            sneaking: false,
            face: magnetite_block::Dir::Up,
            hit: [at[0] as f64 + 0.5, at[1] as f64 + 1.0, at[2] as f64 + 0.5],
            inside: false,
            yaw: 0.0,
            pitch: 0.0,
            eye: [0.0; 3],
            reach: 4.5,
            actions: Vec::new(),
            clicker: Default::default(),
        };
        let st = magnetite_block::Level::block(lvl, at);
        magnetite_block::behaviour(st).use_item_on(lvl, st, at, &mut ctx);
    });
    s.tick();
    let mut owner = None;
    for i in s.game.entities.ids() {
        if let Some(e) = s.game.entities.get(i)
            && e.kind.name == "minecraft:tnt"
        {
            owner = e
                .thing()
                .and_then(|t| t.owner.map(|o| (o, t.owner_is_player)));
        }
    }
    assert_eq!(owner, Some((pid, true)), "the lighter owns the blast");
}

#[test]
fn a_heart_brings_its_creaking_at_night() {
    let mut s = TestServer::new("creaking-rise");
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 2);
    s.join(0, 1, false);
    s.ingest();
    let y = s.game.spawn[1] as i32;
    let heart = [4, y + 1, 4];
    s.game.run_console_capture("time set 18000");
    for (dy, block) in [
        (0, "pale_oak_log"),
        (2, "pale_oak_log"),
        (1, "creaking_heart"),
    ] {
        let line = format!("setblock 4 {} 4 {block}", y + dy);
        assert_eq!(s.game.run_console_capture(&line).0, 1, "{line}");
    }
    for _ in 0..40 {
        s.tick();
        s.drain();
    }
    let mut found = Vec::new();
    for i in s.game.entities.ids() {
        if let Some(e) = s.game.entities.get(i)
            && e.kind.name == "minecraft:creaking"
        {
            found.push((e.id, e.uuid.as_u128(), e.creaking_home(), e.is_alive()));
        }
    }
    let [(id, uuid, home, alive)] = found[..] else {
        panic!("one creaking, not {found:?}");
    };
    assert_eq!(home, Some(heart));
    assert!(alive);
    let known = s.game.with_level(|l| {
        use magnetite_block::Level;
        let at = l.tracked_entity(id, uuid).expect("the creaking").pos;
        let away = (0..3).map(|i| (at[i] - f64::from(heart[i])).abs());
        away.fold(0.0, f64::max)
    });
    assert!(known < 20.0, "it rose near its heart");
    // The day takes it away again.
    s.game.run_console_capture("time set 6000");
    for _ in 0..40 {
        s.tick();
        s.drain();
    }
    assert!(s.game.entities.get(id).is_none_or(|e| e.removed));
}
