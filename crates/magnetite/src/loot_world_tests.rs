// Environment attribute checks in rolls, commands and predicates.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_entity::loot::attribute_check;
use magnetite_lattice::TilePos;
use serde_json::json;

const NOON: i64 = 6000;
const MIDNIGHT: i64 = 18000;

// A world with a patch of jungle away from the spawn.
fn world(name: &str) -> (TestServer, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    let sp = s.game.spawn.map(|v| v.floor() as i32);
    let (lo, hi) = ([sp[0] + 16, sp[2] + 16], [sp[0] + 31, sp[2] + 31]);
    for x in lo[0] >> 4..=hi[0] >> 4 {
        for z in lo[1] >> 4..=hi[1] >> 4 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let (_, out) = s.game.run_console_capture(&format!(
        "fillbiome {} {} {} {} {} {} minecraft:jungle",
        lo[0],
        sp[1],
        lo[1],
        hi[0],
        sp[1] + 8,
        hi[1]
    ));
    assert!(out.contains("iome"), "{out}");
    (s, [sp[0] + 24, sp[1], sp[2] + 24])
}

fn center(p: [i32; 3]) -> [f64; 3] {
    p.map(|v| f64::from(v) + 0.5)
}

fn check(attribute: &str, value: Value) -> Value {
    json!({
        "type": "minecraft:environment_attribute_check",
        "attribute": format!("minecraft:gameplay/{attribute}"),
        "value": value,
    })
}

#[test]
fn tile_workers_judge_by_their_own_world() {
    let (mut s, jungle) = world("attribute-tiles");
    s.game.world.set_day_time(NOON);
    let world = s.game.world_info();
    // The note of this thread says midnight.
    s.game.world.set_day_time(MIDNIGHT);
    s.game.world_info();
    let g = &mut s.game;
    let shared = Shared {
        entities: &g.entities,
        tick: g.tick,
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
    let tile = TilePos::of_chunk(ChunkPos::new(jungle[0] >> 4, jungle[2] >> 4));
    let colored = g.lattice.colorize([tile]);
    let seen = std::sync::Mutex::new(Vec::new());
    g.lattice.run_stage(&mut g.chunks, &colored, |lease| {
        let guard = enter(&shared, lease);
        let at = Some(center(jungle));
        let burn = attribute_check(None, &check("monsters_burn", json!(true)), at);
        let damp = attribute_check(None, &check("increased_fire_burnout", json!(true)), at);
        drop(guard);
        let left = TILE.get().is_none();
        let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.push((burn, damp, left));
    });
    let seen = seen.into_inner().unwrap_or_else(|e| e.into_inner());
    assert_eq!(seen, [(true, true, true)]);
}
