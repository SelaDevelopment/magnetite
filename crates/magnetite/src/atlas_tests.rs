// Explorer maps in a generated world.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_inventory::stack::{component, make};
use magnetite_protocol::types::ComponentValue;

// A world seed whose igloo is at this chunk.
const SEED: i64 = 8;
const IGLOO: ChunkPos = ChunkPos { x: -42, z: -57 };

fn server(name: &str) -> TestServer {
    TestServer::with_config(name, |c| {
        c.level_type = "minecraft:normal".into();
        c.level_seed = SEED.to_string();
        c.worldgen_threads = 2;
    })
}

fn igloo(skip_known: bool) -> Exploration {
    Exploration {
        destination: "minecraft:igloo".into(),
        decoration: "minecraft:igloo".into(),
        zoom: 2,
        radius: 100,
        skip_known,
    }
}

// The chunk a map of an igloo leads to.
fn led(s: &TestServer, map: &Exploration, at: [f64; 3]) -> Option<(i32, i32)> {
    let mut stack = make("map", 1);
    if !draw_in(&s.game.maps, dims::OVERWORLD, map, &mut stack, at) {
        assert!(component(&stack, "map_id").is_none());
        return None;
    }
    let Some(ComponentValue::Nbt(Tag::Compound(marks))) = component(&stack, "map_decorations")
    else {
        panic!("the map has a marker");
    };
    let mark = marks["+"].as_compound().expect("a marker");
    let at = |key: &str| match mark[key] {
        Tag::Double(v) => v as i32 >> 4,
        _ => panic!("a place"),
    };
    Some((at("x"), at("z")))
}

#[test]
fn explorer_maps_skip_structures_that_are_known() {
    let s = server("atlas-known");
    let generator = s.game.chunkgen.as_ref().expect("a generator").generator();
    let near = [
        f64::from(IGLOO.x * 16 + 8),
        300.0,
        f64::from(IGLOO.z * 16 + 8),
    ];
    let home = Some((IGLOO.x, IGLOO.z));
    assert_eq!(led(&s, &igloo(false), near), home);
    assert_eq!(led(&s, &igloo(false), near), home);
    // The first map that skips known places counts the igloo.
    assert_eq!(led(&s, &igloo(true), near), home);
    let next = led(&s, &igloo(true), near);
    assert!(next.is_some() && next != home, "{next:?}");
    // A search from inside of it never leads there.
    let s = server("atlas-inside");
    let starts = magnetite_worldgen::structure::StructureGenerator::new(generator);
    let starts = starts.starts_reaching(IGLOO);
    let start = starts.iter().find(|s| s.chunk == IGLOO).expect("an igloo");
    let (x, y, z) = start.pieces[0].bbox.center();
    let at = [x, y, z].map(f64::from);
    let next = led(&s, &igloo(true), at);
    assert!(next.is_some() && next != home, "{next:?}");
}

#[test]
fn maps_to_nowhere_stay_blank() {
    let s = server("atlas-nowhere");
    let near = [0.5, 64.0, 0.5];
    let mut map = igloo(true);
    map.radius = 0;
    assert_eq!(led(&s, &map, near), None);
    let mut stack = make("map", 1);
    // The nether has no igloos.
    assert!(!draw_in(
        &s.game.maps,
        dims::NETHER,
        &igloo(true),
        &mut stack,
        near
    ));
}

#[test]
fn treasure_maps_come_out_of_loot() {
    let mut s = server("atlas-loot");
    s.tick();
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    let mut run = |line: &str| s.game.run_console_capture(line);
    let (_, text) = run("loot spawn 0 100 0 loot minecraft:chests/shipwreck_map");
    let map = "minecraft:buried_treasure_map[minecraft:map_id]";
    let (_, found) = run(&format!(
        "execute if items entity @e[type=item] contents {map}"
    ));
    assert!(found.contains("passed"), "{text} {found}");
}

#[test]
fn known_structures_survive_a_save() {
    let mut known = Known::default();
    let at = ChunkPos::new(3, -4);
    assert!(known.take_save().is_none());
    assert!(known.add(dims::OVERWORLD, at, "minecraft:igloo"));
    assert!(!known.add(dims::OVERWORLD, at, "minecraft:igloo"));
    let saved = known.take_save().expect("a change");
    assert!(known.take_save().is_none());
    let back = Known::read(&saved);
    assert!(back.has(dims::OVERWORLD, at, "minecraft:igloo"));
    assert!(!back.has(dims::NETHER, at, "minecraft:igloo"));
    assert!(!back.has(dims::OVERWORLD, at, "minecraft:mansion"));
}
