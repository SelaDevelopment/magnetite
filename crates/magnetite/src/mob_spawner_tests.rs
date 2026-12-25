// Mob spawner blocks and spawner minecarts on a small flat world.

use super::*;
use crate::blocks::BlockOut;
use crate::game::test_server::TestServer;
use magnetite_world::BlockEntity;

fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(&format!("spawner-{name}"));
    for x in -4..=4 {
        for z in -4..=4 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, pid, y)
}

fn entry(id: &str) -> Tag {
    let mut e = Compound::new();
    e.insert("id".into(), Tag::String(id.into()));
    let mut d = Compound::new();
    d.insert("entity".into(), Tag::Compound(e));
    Tag::Compound(d)
}

// A spawner block with saved data.
fn place(s: &mut TestServer, at: Pos, data: Compound) {
    let state = magnetite_data::blocks::default_state("spawner").expect("spawner");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, 3);
        l.set_block_entity(
            at,
            BlockEntity {
                kind: KIND.into(),
                data,
            },
        );
    });
}

// Data of a spawner ready to try.
fn ready(id: &str) -> Compound {
    let mut d = entry(id).as_compound().cloned().unwrap_or_default();
    d.insert("custom_spawn_rules".into(), Tag::Compound(Compound::new()));
    let mut c = Compound::new();
    c.insert("SpawnData".into(), Tag::Compound(d));
    c.insert("Delay".into(), Tag::Short(0));
    c
}

// One spawner block tick the way the world stage runs it.
fn tick(s: &mut TestServer, at: Pos) {
    let info = s.game.world_info();
    let mut out = BlockOut::default();
    let mut fx = Vec::new();
    {
        let g = &mut s.game;
        let mut level =
            GameLevel::new(&mut g.chunks, info, g.tick, &mut out).with_entities(&g.entities);
        tick_block(&mut level, at, &info, &g.mob_spawn, &mut fx);
    }
    s.game.apply_block_out(out);
    s.game.apply_effects(fx);
}

fn data_at(s: &mut TestServer, at: Pos) -> Compound {
    s.game
        .with_level(|l| l.block_entity(at).map(|b| b.data.clone()))
        .expect("spawner")
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    let ids = s.game.entities.ids();
    ids.into_iter()
        .filter(|&id| s.game.entities.get(id).is_some_and(|e| e.kind.name == kind))
        .count()
}

fn short(c: &Compound, k: &str) -> i64 {
    c.get(k).and_then(Tag::as_i64).unwrap_or(-999)
}

#[test]
fn saved_spawners_keep_the_vanilla_keys() {
    let mut c = Compound::new();
    c.insert("Delay".into(), Tag::Short(7));
    c.insert("MinSpawnDelay".into(), Tag::Short(10));
    c.insert("MaxSpawnDelay".into(), Tag::Short(30));
    c.insert("SpawnCount".into(), Tag::Short(2));
    c.insert("MaxNearbyEntities".into(), Tag::Short(3));
    c.insert("RequiredPlayerRange".into(), Tag::Short(9));
    c.insert("SpawnRange".into(), Tag::Short(5));
    c.insert("SpawnData".into(), entry("cow"));
    let sp = BaseSpawner::load(&c);
    assert_eq!(
        (sp.delay, sp.min_delay, sp.max_delay, sp.count),
        (7, 10, 30, 2)
    );
    assert_eq!((sp.max_nearby, sp.player_range, sp.spawn_range), (3, 9, 5));
    // Ids get their namespace.
    assert_eq!(
        sp.next_data().and_then(SpawnData::id),
        Some("minecraft:cow")
    );
    assert_eq!(sp.potentials.len(), 1);
    let mut out = Compound::new();
    sp.save(&mut out);
    for k in [
        "Delay",
        "MinSpawnDelay",
        "MaxSpawnDelay",
        "SpawnCount",
        "MaxNearbyEntities",
        "RequiredPlayerRange",
        "SpawnRange",
    ] {
        assert!(matches!(out.get(k), Some(Tag::Short(_))), "{k} is a short");
    }
    assert!(matches!(out.get("SpawnPotentials"), Some(Tag::List(l)) if l.len() == 1));
    // Saved data loads back to the same saved data.
    let mut again = Compound::new();
    BaseSpawner::load(&out).save(&mut again);
    assert_eq!(again, out);

    // A generated spawner has its entity and no potentials.
    let mut generated = Compound::new();
    generated.insert("SpawnData".into(), entry("minecraft:skeleton"));
    generated.insert("SpawnPotentials".into(), Tag::List(Vec::new()));
    let sp = BaseSpawner::load(&generated);
    assert!(sp.potentials.is_empty());
    assert_eq!(sp.delay, 20);
    assert_eq!(
        sp.next_data().and_then(SpawnData::id),
        Some("minecraft:skeleton")
    );
    // Without potentials the entry becomes the only one.
    assert_eq!(BaseSpawner::load(&c).potentials.len(), 1);
    let empty = BaseSpawner::load(&Compound::new());
    assert_eq!(empty.potentials, vec![(SpawnData::default(), 1)]);
    assert!(empty.next_data().is_none());
}

#[test]
fn far_players_rules_and_crowds_stop_a_spawner() {
    let (mut s, _, y) = world("stops");
    let mut far = ready("pig");
    far.insert("RequiredPlayerRange".into(), Tag::Short(1));
    let at = [24, y, 24];
    place(&mut s, at, far);
    tick(&mut s, at);
    assert_eq!(short(&data_at(&mut s, at), "Delay"), 0, "nobody near");
    assert_eq!(count(&mut s, "minecraft:pig"), 0);

    // No room for more mobs ends the try with a new delay.
    let mut full = ready("pig");
    full.insert("MaxNearbyEntities".into(), Tag::Short(0));
    let at = [1, y, 1];
    place(&mut s, at, full);
    tick(&mut s, at);
    assert_eq!(count(&mut s, "minecraft:pig"), 0);
    assert!(short(&data_at(&mut s, at), "Delay") >= 200);

    // The game rule turns every spawner off.
    s.game
        .run_command(None, "gamerule spawner_blocks_work false");
    let at = [3, y, -2];
    place(&mut s, at, ready("pig"));
    tick(&mut s, at);
    assert_eq!(short(&data_at(&mut s, at), "Delay"), 0);
}
