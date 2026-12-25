// Natural spawning in a running flat world.

use super::*;
use crate::game::test_server::TestServer;
use crate::game::{Game, Shared};
use groups::NewMob;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::mob::allowed_in_peaceful;
use magnetite_lattice::TilePos;

// A flat world with one player standing at spawn.
fn world(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    let id = *s.game.views.keys().next().expect("player");
    (s, id)
}

// The mobs the spawner of every tile near the player makes on a tick.
fn natural(s: &mut TestServer, pid: i32, tick: u64) -> Vec<NewMob> {
    let g = &mut s.game;
    g.tick = tick;
    g.begin_spawning();
    let world = g.world_info();
    let at = g.entities.get(pid).expect("player").pos;
    let (cx, cz) = (at.x.floor() as i32 >> 4, at.z.floor() as i32 >> 4);
    let mut tiles = Vec::new();
    for x in cx - 8..=cx + 8 {
        for z in cz - 8..=cz + 8 {
            let t = TilePos::of_chunk(ChunkPos::new(x, z));
            if !tiles.contains(&t) {
                tiles.push(t);
            }
        }
    }
    let shared = Shared {
        entities: &g.entities,
        tick,
        chat_in: &g.chat_in,
        commands: &g.commands,
        suggestions: &g.suggestions,
        bridge: g.bridge.as_ref(),
        lending: &g.lending,
        out: &g.tile_out,
        world,
        spawn: &g.mob_spawn,
        maps: &g.maps,
        lists: &g.lists,
        sim: &g.sim_set,
        pois: &g.dims.cur.pois,
        lids: &g.dims.cur.lids,
        scoreboard: &g.world.cmd.scoreboard,
        host: &g.host,
        dragons: &g.dragons,
    };
    let out = std::sync::Mutex::new(Vec::new());
    let colored = g.lattice.colorize(tiles);
    g.lattice.run_stage(&mut g.chunks, &colored, |lease| {
        let view = LeaseView::new(lease, &shared);
        let mut fx = Vec::new();
        spawn_tile(&view, lease, shared.spawn, tick, &mut fx);
        out.lock().unwrap_or_else(|e| e.into_inner()).extend(fx);
    });
    out.into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .filter_map(|e| match e {
            Effect::Spawn(m) if m.mob().is_some() => Some(*m),
            _ => None,
        })
        .collect()
}

#[test]
fn night_monsters_keep_their_distance_and_their_rules() {
    let (mut s, pid) = world("natural-night");
    s.game.world.set_day_time(18000);
    let player = s.game.entities.get(pid).expect("player").pos;
    let spawn = Vec3::new(s.game.spawn[0], s.game.spawn[1], s.game.spawn[2]);
    let plains = biome_spawns(magnetite_world::biome_id("minecraft:plains"));
    let monsters: Vec<&str> = plains.lists[MONSTER].iter().map(|e| e.kind.name).collect();
    let mut seen = Vec::new();
    for tick in 1..60 {
        seen.extend(natural(&mut s, pid, tick));
    }
    let hostile: Vec<&NewMob> = seen
        .iter()
        .filter(|m| m.kind.category == "monster")
        .collect();
    assert!(!hostile.is_empty(), "no monsters at midnight");
    for m in &hostile {
        assert!(monsters.contains(&m.kind.name), "{}", m.kind.name);
        assert!(
            m.pos.distance_sqr(player) > 576.0,
            "{:?} near the player",
            m.pos
        );
        assert!(
            m.pos.distance_sqr(spawn) >= 576.0,
            "{:?} near the spawn",
            m.pos
        );
        // Husks need the desert and strays the snow.
        assert!(m.kind.name != "minecraft:husk" && m.kind.name != "minecraft:stray");
    }
    // Day light keeps monsters away from the open grass.
    s.game.world.set_day_time(6000);
    let mut day = Vec::new();
    for tick in 1000..1040 {
        day.extend(natural(&mut s, pid, tick));
    }
    // Slimes of slime chunks come at any light below forty.
    let lit: Vec<&str> = day
        .iter()
        .filter(|m| m.kind.category == "monster")
        .map(|m| m.kind.name)
        .collect();
    assert!(lit.iter().all(|n| *n == "minecraft:slime"), "{lit:?}");
}

#[test]
fn peaceful_and_the_game_rules_stop_monsters() {
    let (mut s, pid) = world("natural-rules");
    s.game.world.set_day_time(18000);
    let mut monsters = |change: fn(&mut Game), from: u64| -> Vec<&'static str> {
        change(&mut s.game);
        (from..from + 60)
            .flat_map(|tick| natural(&mut s, pid, tick))
            .filter(|m| m.kind.category == "monster")
            .map(|m| m.kind.name)
            .collect()
    };
    let off = |g: &mut Game| g.set_rule(rule::SPAWN_MONSTERS, Value::Bool(false));
    assert!(monsters(off, 1).is_empty(), "the rule stops them");
    let peaceful = |g: &mut Game| {
        g.set_rule(rule::SPAWN_MONSTERS, Value::Bool(true));
        g.write_difficulty(0);
    };
    // Some kinds of the monster category live in peaceful too.
    let mut left = monsters(peaceful, 100);
    left.retain(|name| !allowed_in_peaceful(name));
    assert!(left.is_empty(), "{left:?} in peaceful");
    let back = monsters(|g| g.write_difficulty(2), 200);
    assert!(back.iter().any(|name| !allowed_in_peaceful(name)));
}

// A chunk with a structure start of one piece over the whole chunk and its reference.
fn structure_chunk(id: &str) -> Chunk {
    use magnetite_nbt::{Compound, Tag};
    let mut c = Chunk::new(
        ChunkPos::new(0, 0),
        magnetite_world::biome_id("minecraft:plains"),
    );
    let mut piece = Compound::new();
    piece.insert("BB".into(), Tag::IntArray(vec![0, -64, 0, 15, 100, 15]));
    let mut start = Compound::new();
    start.insert("Children".into(), Tag::List(vec![Tag::Compound(piece)]));
    let mut starts = Compound::new();
    starts.insert(id.into(), Tag::Compound(start));
    let mut refs = Compound::new();
    refs.insert(id.into(), Tag::LongArray(vec![0]));
    c.meta
        .structures
        .insert("starts".into(), Tag::Compound(starts));
    c.meta
        .structures
        .insert("References".into(), Tag::Compound(refs));
    c
}

#[test]
fn structures_override_the_lists_even_when_empty() {
    let chambers = structure_chunk("minecraft:trial_chambers");
    let get = |p: ChunkPos| (p == ChunkPos::new(0, 0)).then_some(&chambers);
    // Trial chambers keep every category empty inside their pieces.
    for cat in 0..CATEGORIES.len() {
        let list = structure_spawns(&get, [5, 10, 5], cat).expect("an override");
        assert!(list.is_empty(), "category {cat}");
    }
    assert!(
        structure_spawns(&get, [5, 120, 5], MONSTER).is_none(),
        "above the piece"
    );
    // A swamp hut brings its witch.
    let hut = structure_chunk("minecraft:swamp_hut");
    let get = |p: ChunkPos| (p == ChunkPos::new(0, 0)).then_some(&hut);
    let witch = structure_spawns(&get, [5, 10, 5], MONSTER).expect("hut monsters");
    assert_eq!(
        witch.iter().map(|e| e.kind.name).collect::<Vec<_>>(),
        ["minecraft:witch"]
    );
    assert!(structure_spawns(&get, [5, 10, 5], WATER_AMBIENT).is_none());
    let fortress = structure_chunk("minecraft:fortress");
    let get = |p: ChunkPos| (p == ChunkPos::new(0, 0)).then_some(&fortress);
    assert!(structure_hit(
        &get,
        [5, 10, 5],
        &|id| id == "minecraft:fortress",
        true
    ));
    let enemies = structure_spawns(&get, [5, 10, 5], MONSTER).expect("fortress");
    assert!(enemies.iter().any(|e| e.kind.name == "minecraft:blaze"));
}
