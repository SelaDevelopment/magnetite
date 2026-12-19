// Environment attribute checks in rolls, commands and predicates.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_block::Level;
use magnetite_block::loot::{LootParams, drops_with};
use magnetite_entity::loot::{LootExtra, attribute_check, mob_env, roll_table_raw, test};
use magnetite_entity::{LootContext, Rng};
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

// Whether a roll that only knows its origin meets a condition.
fn rolled(c: &Value, origin: Option<[f64; 3]>) -> bool {
    let ctx = LootContext {
        origin,
        ..Default::default()
    };
    let extra = LootExtra::default();
    let mut rng = Rng::new(1);
    let mut env = mob_env(&ctx, &extra, None, &mut rng);
    let table = json!({"pools": [{"rolls": 1, "conditions": [c], "entries": [
        {"type": "minecraft:item", "name": "minecraft:stick"}
    ]}]});
    let mut out = Vec::new();
    roll_table_raw(&mut env, &table, &mut out);
    assert_eq!(test(&mut env, c, 0), !out.is_empty());
    !out.is_empty()
}

#[test]
fn rolls_see_the_time_the_weather_and_the_biome() {
    let (mut s, jungle) = world("attribute-rolls");
    let home = s.game.spawn;
    let burn = check("monsters_burn", json!(true));
    let damp = check("increased_fire_burnout", json!(true));
    let sky = |v: f64| check("sky_light_level", json!(v));
    s.game.world.set_day_time(NOON);
    s.game.world_info();
    world_access::open(&s.game.chunks);
    assert!(rolled(&burn, Some(home)), "monsters burn at noon");
    assert!(rolled(&damp, Some(center(jungle))), "the jungle is damp");
    assert!(!rolled(&damp, Some(home)), "the spawn is not");
    // Without an origin a positional attribute keeps its default and any other one its world value.
    assert!(!rolled(&burn, None));
    assert!(rolled(&check("monsters_burn", json!(false)), None));
    assert!(rolled(&sky(15.0), None));
    s.game.world.set_day_time(MIDNIGHT);
    s.game.world_info();
    assert!(!rolled(&burn, Some(home)), "nothing burns at midnight");
    assert!(rolled(&sky(4.0), None));
    assert!(!rolled(&sky(15.0), None));
    s.game.world.set_day_time(NOON);
    s.game.world.weather.rain_level = 1.0;
    s.game.world_info();
    assert!(!rolled(&sky(15.0), None), "rain takes light");
    // Unknown attributes and values of another type never hold.
    assert!(!rolled(&check("no_such_thing", json!(true)), Some(home)));
    assert!(!rolled(&check("monsters_burn", json!("yes")), Some(home)));
    world_access::close();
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

#[test]
fn block_drops_ask_their_level() {
    let (mut s, jungle) = world("attribute-blocks");
    s.game.world.set_day_time(NOON);
    let barrier = magnetite_data::blocks::default_state("minecraft:barrier").expect("barrier");
    let table = json!({"pools": [{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:stick"}
    ], "conditions": [
        check("monsters_burn", json!(true)), check("increased_fire_burnout", json!(true))
    ]}]});
    let mut found = 0;
    // Another test server may load its own tables meanwhile.
    for _ in 0..20 {
        let tables = [("minecraft:blocks/barrier".to_string(), table.clone())];
        magnetite_entity::set_pack_loot_tables(tables.into());
        let roll = |l: &mut dyn Level, p| drops_with(l, barrier, p, &LootParams::default()).len();
        found = s.game.with_level(|l| roll(l, jungle));
        let home = s.game.spawn.map(|v| v.floor() as i32);
        assert_eq!(s.game.with_level(|l| roll(l, home)), 0);
        if found > 0 {
            break;
        }
    }
    assert_eq!(found, 1);
}

#[test]
fn commands_judge_at_the_place_they_run() {
    let (mut s, jungle) = world("attribute-commands");
    s.game.world.set_day_time(NOON);
    let mut runs = |key: &str, at: [i32; 3], attribute: &str| {
        let line = format!(
            "execute positioned {} {} {} if predicate {{{key}:\"environment_attribute_check\",attribute:\"gameplay/{attribute}\",value:true}}",
            at[0], at[1], at[2]
        );
        let (_, out) = s.game.run_console_capture(&line);
        assert!(
            out.contains("Test passed") || out.contains("Test failed"),
            "{out}"
        );
        out.contains("Test passed")
    };
    let home = [jungle[0] - 24, jungle[1], jungle[2] - 24];
    for key in ["condition", "type"] {
        assert!(runs(key, jungle, "increased_fire_burnout"));
        assert!(!runs(key, home, "increased_fire_burnout"));
        assert!(runs(key, home, "monsters_burn"));
        assert!(!runs(key, home, "water_evaporates"));
    }
}

#[test]
fn other_dimensions_use_their_own_values() {
    let (mut s, _) = world("attribute-dims");
    s.game.world.set_day_time(NOON);
    assert!(s.game.enter(1), "the nether loads");
    let dry = check("water_evaporates", json!(true));
    s.game.world_info();
    assert!(rolled(&dry, Some([0.5, 64.0, 0.5])));
    assert!(rolled(&check("fast_lava", json!(true)), None));
    s.game.enter(crate::dimension::OVERWORLD);
    assert!(!rolled(&dry, Some(s.game.spawn)));
    assert!(s.game.attribute_check(1, &dry, Some([0.5, 64.0, 0.5])));
}
