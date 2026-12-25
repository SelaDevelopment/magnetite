// In process checks of block position commands in worlds with their own build height.

use crate::game::Game;
use crate::game::test_server::TestServer;
use crate::worlds::{Flat, Gen, Source, load_type};
use magnetite_data::dims;
use magnetite_world::ChunkPos;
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
