// In process checks of block position commands in worlds with their own build height.

use crate::game::Game;
use crate::game::test_server::TestServer;
use crate::worlds::{Flat, Gen, Source, load_type};
use magnetite_command::server::PlaceOp;
use magnetite_data::dims;
use magnetite_nbt::Tag;
use magnetite_world::{BlockEntity, ChunkPos};
use serde_json::json;

/// A data pack world of its own build height with a flat floor of 21 blocks from its bottom.
pub(crate) fn pack_world(s: &mut TestServer, key: &str, min_y: i32, height: i32) -> u8 {
    let mut ty = dims::type_of(dims::OVERWORLD).json.clone();
    ty["min_y"] = json!(min_y);
    ty["height"] = json!(height);
    ty["logical_height"] = json!(height);
    let ty = load_type(&format!("{key}_type"), ty).expect("valid type");
    let id = dims::register(key, ty.key).expect("registered");
    let mut def = s
        .game
        .worlds
        .get(dims::OVERWORLD)
        .expect("overworld")
        .clone();
    def.id = id;
    def.key = key.into();
    def.name = key.replace(':', "_");
    def.source = Source::Pack;
    let layers = vec![
        ("minecraft:bedrock".into(), 1),
        ("minecraft:stone".into(), 20),
    ];
    def.generator = Gen::Flat(Flat::plain(layers, "plains"));
    s.game.worlds.insert(def);
    id
}

/// Loads the chunks within a square radius around the origin of the active world.
pub(crate) fn load_square(g: &mut Game, r: i32) {
    for z in -r..=r {
        for x in -r..=r {
            g.ensure_chunk(ChunkPos::new(x, z));
        }
    }
}

/// Default state of a block.
pub(crate) fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn chest_at(g: &mut Game, p: [i32; 3]) {
    assert_eq!(
        g.set_blocks_with_light(&[(p, state("minecraft:chest"))]),
        vec![true]
    );
    let c = g
        .chunks
        .get_mut(&ChunkPos::new(p[0] >> 4, p[2] >> 4))
        .expect("chunk")
        .inner_mut();
    if c.block_entity(p[0], p[1], p[2]).is_none() {
        c.set_block_entity(p[0], p[1], p[2], BlockEntity::new("minecraft:chest"));
    }
}

fn custom_name(g: &Game, p: [i32; 3]) -> Option<Tag> {
    // Safe because tests run outside the stages.
    let c = unsafe { g.chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4))?.get() };
    c.block_entity(p[0], p[1], p[2])?
        .data
        .get("CustomName")
        .cloned()
}

#[test]
fn clone_and_data_reach_the_limits_of_a_tall_world() {
    let mut s = TestServer::new("bounds-tall");
    let tall = pack_world(&mut s, "bounds_test:tall", -64, 512);
    load_square(&mut s.game, 1);
    let chest = state("minecraft:chest");
    s.game
        .with_dim(tall, |g| {
            load_square(g, 1);
            chest_at(g, [1, 440, 1]);
            // Data works above the overworld top.
            g.run_command(None, "data merge block 1 440 1 {CustomName:\"Box\"}");
            assert_eq!(custom_name(g, [1, 440, 1]), Some(Tag::String("Box".into())));
            g.run_command(None, "setblock 2 447 2 minecraft:stone");
            g.run_command(None, "setblock 2 448 2 minecraft:stone");
            assert_eq!(g.bs([2, 447, 2]), state("minecraft:stone"));
            assert_eq!(g.bs([2, 448, 2]), 0);
            // A clone inside this world above the overworld top.
            g.run_command(None, "clone 1 440 1 1 440 1 3 445 3");
            assert_eq!(g.bs([3, 445, 3]), chest);
            assert_eq!(custom_name(g, [3, 445, 3]), Some(Tag::String("Box".into())));
            // A clone into the overworld keeps the overworld top.
            g.run_command(None, "clone 1 440 1 1 440 1 to minecraft:overworld 4 319 4");
            g.run_command(None, "clone 1 440 1 1 440 1 to minecraft:overworld 5 400 5");
        })
        .expect("tall world");
    assert_eq!(s.game.bs([4, 319, 4]), chest);
    assert_eq!(
        custom_name(&s.game, [4, 319, 4]),
        Some(Tag::String("Box".into()))
    );
    assert_eq!(s.game.bs([5, 400, 5]), 0);
    // A clone from the tall world to the overworld.
    s.game.run_command(
        None,
        "clone from bounds_test:tall 2 447 2 2 447 2 to minecraft:overworld 6 300 6",
    );
    assert_eq!(s.game.bs([6, 300, 6]), state("minecraft:stone"));
    s.game
        .run_command(None, "clone from bounds_test:tall 2 448 2 2 448 2 7 300 7");
    assert_eq!(
        s.game.bs([7, 300, 7]),
        0,
        "the source corner is past the tall world top"
    );
}

#[test]
fn place_checks_loaded_chunks_like_vanilla() {
    let mut s = TestServer::new("bounds-place");
    // Y zero lies outside this world.
    let high = pack_world(&mut s, "bounds_test:high", 64, 64);
    load_square(&mut s.game, 2);
    let feature = |pos| PlaceOp::Feature {
        id: "minecraft:oak".into(),
        pos,
    };
    let unloaded = Err("argument.pos.unloaded");
    let r = s.game.cmd_place(&feature([8, -60, 8]));
    assert_ne!(r, unloaded);
    assert_ne!(
        r,
        Err("commands.place.feature.invalid"),
        "features are under worldgen/feature"
    );
    // The three by three chunks around the feature must be loaded.
    assert_eq!(s.game.cmd_place(&feature([40, -60, 8])), unloaded);
    let template = |id: &str, pos| PlaceOp::Template {
        id: id.into(),
        pos,
        rotation: 0,
        mirror: 0,
        integrity: 1.0,
        seed: None,
    };
    assert_eq!(
        s.game.cmd_place(&template("minecraft:nope", [8, -60, 8])),
        Err("commands.place.template.invalid")
    );
    // The far corner of the template size must be loaded too.
    let igloo = "minecraft:igloo/top";
    assert_eq!(s.game.cmd_place(&template(igloo, [44, -60, 8])), unloaded);
    assert_ne!(s.game.cmd_place(&template(igloo, [8, -60, 8])), unloaded);
    s.game
        .with_dim(high, |g| {
            load_square(g, 2);
            assert_eq!(g.cmd_place(&feature([8, 90, 8])), unloaded);
            assert_eq!(g.cmd_place(&template(igloo, [8, 90, 8])), unloaded);
            let jigsaw = PlaceOp::Jigsaw {
                pool: "minecraft:village/plains/town_centers".into(),
                target: "minecraft:bottom".into(),
                depth: 1,
                pos: [8, 90, 8],
            };
            assert_eq!(g.cmd_place(&jigsaw), unloaded);
        })
        .expect("high world");
}

#[test]
fn mobs_of_a_structure_stand_where_it_puts_them() {
    use magnetite_worldgen::structure::level::{EntitySpawn, Placed};
    let mut s = TestServer::new("placed-mobs");
    s.game.run_console_capture("forceload add 0 0");
    s.game.ensure_chunk(ChunkPos::new(0, 0));
    let mut exact = EntitySpawn::mob("minecraft:cow", (8, 70, 8));
    let spot = [8.25, 70.0, 8.75].map(Tag::Double).to_vec();
    let nbt = exact.nbt.as_mut().expect("data");
    nbt.insert("Pos".into(), Tag::List(spot));
    let out = Placed {
        entities: vec![EntitySpawn::mob("minecraft:pig", (4, 70, 4)), exact],
        ..Placed::default()
    };
    s.game.finish_placed(&[ChunkPos::new(0, 0)], out);
    let ids = s.game.entities.ids();
    let at = |kind: &str| {
        let all = ids.iter().filter_map(|id| s.game.ent(*id));
        let found = all.filter(|e| e.kind.name == kind);
        found.map(|e| e.pos.to_array()).collect::<Vec<_>>()
    };
    assert_eq!(at("minecraft:pig"), vec![[4.5, 70.0, 4.5]]);
    assert_eq!(at("minecraft:cow"), vec![[8.25, 70.0, 8.75]]);
}
