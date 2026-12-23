// Checks of the registry entries, tags and data packs plugins bring.

use super::*;
use crate::game::test_server::TestServer;
use crate::plugin_server::sub;
use crate::world_access;
use magnetite_command::cond::{set_plugin_tags, tag_values};
use magnetite_protocol::packets::play::UpdateTagsPlay;
use magnetite_protocol::types::VarInt;
use magnetite_protocol::{Decode, Packet};
use serde_json::json;

// One bootstrap call of a plugin.
fn call(s: &TestServer, op: i32, build: impl FnOnce(&mut WireWriter)) -> Result<Vec<u8>, i32> {
    let mut w = WireWriter::new();
    w.int(sub::BOOTSTRAP).int(op);
    build(&mut w);
    let bytes = w.finish();
    let mut out = WireWriter::new();
    world_access::bind(&s.game);
    let host = &s.game.host;
    let r = host.plugin_server(&mut WireReader::new(&bytes), &mut out);
    world_access::unbind();
    r.map(|()| out.finish())
}

// Defines an entry and returns the complaint.
fn defined(s: &TestServer, registry: &str, key: &str, json: &Value) -> String {
    let out = call(s, ask::DEFINE, |w| {
        w.str(registry).str(key).int(0).str(&json.to_string());
    })
    .expect("an answer");
    WireReader::new(&out).str().expect("text").to_owned()
}

fn entries(s: &TestServer, registry: &str) -> BTreeMap<String, Value> {
    let out = call(s, ask::ENTRIES, |w| {
        w.str(registry);
    })
    .expect("entries");
    let mut r = WireReader::new(&out);
    let count = r.int().expect("count");
    let mut read = || {
        let key = r.str().expect("key").to_owned();
        let json = serde_json::from_str(r.str().expect("json")).expect("valid json");
        (key, json)
    };
    (0..count).map(|_| read()).collect()
}

#[test]
fn plugins_add_and_change_registry_entries() {
    let s = TestServer::new("bootstrap-entries");
    let registry = "minecraft:banner_pattern";
    let before = entries(&s, registry);
    assert_eq!(
        before["minecraft:creeper"]["asset_id"], "minecraft:creeper",
        "the vanilla entries come with their data"
    );
    let added = json!({"asset_id": "regtest:star", "translation_key": "regtest.star"});
    assert_eq!(defined(&s, registry, "regtest:star", &added), "");
    let reg = network::registry(registry).expect("banner patterns");
    let id = reg.id_of("regtest:star").expect("the new pattern");
    assert_eq!(id as usize, before.len(), "new entries come last");
    assert!(reg.entries[id as usize].nbt_bytes().is_some());
    assert_eq!(
        files::data_json("banner_pattern/regtest:star.json").as_ref(),
        Some(&added)
    );

    // A change keeps the number of the entry.
    let old = reg.id_of("minecraft:flow");
    let changed = json!({"asset_id": "regtest:wave", "translation_key": "regtest.wave"});
    assert_eq!(defined(&s, registry, "minecraft:flow", &changed), "");
    let reg = network::registry(registry).expect("banner patterns");
    assert_eq!(reg.id_of("minecraft:flow"), old);
    let now = entries(&s, registry);
    assert_eq!(now["minecraft:flow"], changed);
    assert_eq!(now["regtest:star"], added);
    assert_eq!(now.len(), before.len() + 1);
}

#[test]
fn entries_nobody_can_use_are_refused() {
    let s = TestServer::new("bootstrap-refused");
    let half = json!({"description": {"text": "Half"}, "weight": 1});
    let why = defined(&s, "minecraft:enchantment", "regtest:half", &half);
    assert!(why.contains("missing"), "{why}");
    let reg = network::registry("minecraft:enchantment").expect("enchantments");
    assert!(reg.id_of("regtest:half").is_none());
    let why = defined(&s, "minecraft:game_event", "regtest:ping", &json!({}));
    assert!(why.contains("missing"), "{why}");
    let why = defined(&s, "minecraft:menu", "regtest:menu", &json!({}));
    assert!(why.contains("no new entries"), "{why}");
}

// Every tag of a registry with the flags of its lines.
fn tags_of(s: &TestServer, registry: &str) -> BTreeMap<String, Vec<(String, i32)>> {
    let out = call(s, ask::TAG_LINES, |w| {
        w.str(registry);
    })
    .expect("tags");
    let mut r = WireReader::new(&out);
    let count = r.int().expect("count");
    let mut read = || {
        let name = r.str().expect("name").to_owned();
        let lines = r.int().expect("lines");
        let mut line = || (r.str().expect("id").to_owned(), r.int().expect("flags"));
        (name, (0..lines).map(|_| line()).collect())
    };
    (0..count).map(|_| read()).collect()
}

// True for the packet with every tag.
fn told(packet: &[u8]) -> bool {
    VarInt::decode(&mut &*packet).is_ok_and(|id| id.0 == UpdateTagsPlay::ID)
}

#[test]
fn plugins_fill_tags_of_a_registry() {
    // Tags belong to the whole process.
    if !crate::game::test_server::own_jvm_process(module_path!(), "plugins_fill_tags_of_a_registry")
    {
        return;
    }
    let mut s = TestServer::new("bootstrap-tags");
    s.join(0, 1, false);
    s.tick();
    let before = tags_of(&s, "minecraft:instrument");
    let lines = &before["minecraft:goat_horns"];
    assert!(
        lines.contains(&("minecraft:regular_goat_horns".to_owned(), 3)),
        "nested tags stay apart: {lines:?}"
    );
    s.drain();
    call(&s, ask::SET_TAGS, |w| {
        w.int(1).str("minecraft:instrument").str("regtest:loud");
        w.int(1).str("minecraft:ponder_goat_horn");
    })
    .expect("tags");
    let mut packets = s.packets(0).into_iter();
    assert!(packets.any(|p| told(&p)), "players hear about it");
    let loud = tag_values("instrument", "regtest:loud");
    assert!(
        loud.iter().any(|n| n == "minecraft:ponder_goat_horn"),
        "{loud:?}"
    );
    let reg = network::registry("minecraft:instrument").expect("instruments");
    let id = reg.id_of("minecraft:ponder_goat_horn").expect("a horn") as i32;
    let sent = &network::tags()["minecraft:instrument"];
    assert_eq!(sent["regtest:loud"], [id]);
    assert!(!sent["minecraft:goat_horns"].is_empty(), "the rest stays");
    assert_eq!(
        tags_of(&s, "minecraft:instrument"),
        before,
        "plugins start from the data of the game"
    );
    call(&s, ask::SET_TAGS, |w| {
        w.int(0);
    })
    .expect("no tags");
    assert!(tag_values("instrument", "regtest:loud").is_empty());
    set_plugin_tags(PluginTags::new());
}

fn send_pack(s: &TestServer, id: &str, always: bool, files: &[(&str, &str)]) -> i32 {
    let out = call(s, ask::ADD_PACK, |w| {
        let format = magnetite_data::version::DATA_PACK_FORMAT.0;
        let meta = json!({
            "pack": {"description": "Ours", "min_format": format, "max_format": format}
        });
        w.str(id).str(r#"{"text":"Title"}"#);
        w.int(i32::from(always)).int(0);
        w.bytes(meta.to_string().as_bytes()).int(files.len() as i32);
        for (path, text) in files {
            w.str(path).bytes(text.as_bytes());
        }
    })
    .expect("a pack");
    WireReader::new(&out).int().expect("number")
}

#[test]
fn packs_of_plugins_load_like_the_ones_of_a_world() {
    let s = TestServer::new("bootstrap-packs");
    let function = ("packtest/function/a.mcfunction", "say hi");
    assert_eq!(send_pack(&s, "demo/one", true, &[function]), 2);
    send_pack(&s, "demo/two", false, &[function]);
    call(&s, ask::REMOVE_PACK, |w| {
        w.str("demo/two");
    })
    .expect("gone");
    call(&s, ask::USE_PACKS, |_| {}).expect("used");
    call(&s, ask::LOAD, |_| {}).expect("loaded");
    let cmd = &s.game.world.cmd;
    assert!(cmd.loaded);
    assert!(cmd.library.packs.iter().any(|(id, _)| id == "demo/one"));
    assert!(!cmd.library.packs.iter().any(|(id, _)| id == "demo/two"));
    call(&s, ask::CLEAR_PACKS, |_| {}).expect("cleared");
    let dir = s.game.pack_folder();
    assert!(magnetite_command::datapack::load_packs(&dir).is_empty());
}

// Files of a pack with a dimension and what its land is made of.
fn land_pack() -> Vec<(&'static str, String)> {
    let mut biome = magnetite_data::files::data_json("worldgen/biome/plains.json").expect("plains");
    biome["features"] = json!([["landtest:lamps"]]);
    let count = json!([
        {"type": "minecraft:count", "count": 4},
        {"type": "minecraft:in_square"},
        {"type": "minecraft:heightmap", "heightmap": "MOTION_BLOCKING"}
    ]);
    let file = |v: serde_json::Value| v.to_string();
    vec![
        ("landtest/worldgen/biome/moor.json", file(biome)),
        (
            "landtest/worldgen/feature/lamp.json",
            file(
                json!({"type": "minecraft:simple_block", "to_place": {"id": "minecraft:sea_lantern"}}),
            ),
        ),
        (
            "landtest/worldgen/placed_feature/lamps.json",
            file(json!({"feature": "landtest:lamp", "placement": count})),
        ),
        (
            "landtest/worldgen/structure/ruin.json",
            file(
                json!({"type": "minecraft:desert_pyramid", "biomes": "landtest:moor",
                "spawn_overrides": {}, "step": "surface_structures"}),
            ),
        ),
        (
            "landtest/worldgen/structure_set/ruins.json",
            file(json!({
                "placement": {"type": "minecraft:random_spread", "salt": 7, "separation": 1, "spacing": 2},
                "structures": [{"structure": "landtest:ruin", "weight": 1}]
            })),
        ),
        (
            "landtest/dimension/land.json",
            file(json!({"type": "minecraft:overworld", "generator": {
                "type": "minecraft:noise", "settings": "minecraft:overworld",
                "biome_source": {"type": "minecraft:fixed", "biome": "landtest:moor"}
            }})),
        ),
    ]
}

#[test]
fn packs_of_plugins_bring_worlds() {
    // Biomes and generators belong to the whole process.
    if !crate::game::test_server::own_jvm_process(module_path!(), "packs_of_plugins_bring_worlds") {
        return;
    }
    let mut s = TestServer::new("bootstrap-worlds");
    let files = land_pack();
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    send_pack(&s, "demo/land", true, &files);
    call(&s, ask::USE_PACKS, |_| {}).expect("used");
    let moor = magnetite_data::biomes::id_of("landtest:moor").expect("the biome is known");
    let dim = magnetite_data::dims::id_of("landtest:land").expect("the dimension is known");
    assert!(s.game.worlds.contains(dim));
    assert!(
        s.game
            .host
            .world_list
            .read()
            .iter()
            .any(|w| w.key == "landtest:land")
    );
    let defs = magnetite_worldgen::structure::defs::Defs::get();
    assert!(defs.structure_index("landtest:ruin").is_some());
    assert!(defs.set_index("landtest:ruins").is_some());
    let lamp = magnetite_data::blocks::default_state("minecraft:sea_lantern").expect("a lamp");
    let (lamps, biome) = s
        .game
        .with_dim(dim, |g| {
            let mut lamps = 0;
            let mut biome = None;
            // The ruins of some seeds cover every lamp of one chunk.
            for i in 0..9 {
                let pos = magnetite_world::ChunkPos::new(i % 3, i / 3);
                g.ensure_chunk(pos);
                let c = g.chunks.get_mut(&pos).expect("a chunk").inner_mut();
                let (low, high) = (c.min_y(), c.min_y() + c.height());
                let column = |i: usize| (low..high).map(move |y| (i % 16, y, i / 16));
                let blocks = (0..256).flat_map(column);
                lamps += blocks.filter(|&(x, y, z)| c.block(x, y, z) == lamp).count();
                biome = Some(c.biome(0, 64, 0));
            }
            (lamps, biome)
        })
        .expect("the world runs");
    assert!(lamps > 0, "the feature places blocks");
    assert_eq!(biome, Some(moor));
}

#[test]
fn plugins_change_and_add_game_events() {
    let s = TestServer::new("bootstrap-events");
    let set = |key: &str, range: i32| {
        let data = json!({ "notification_radius": range }).to_string();
        let out = call(&s, ask::DEFINE, |w| {
            w.str("minecraft:game_event").str(key).int(0).str(&data);
        })
        .expect("an event");
        assert_eq!(WireReader::new(&out).str(), Some(""));
    };
    set("minecraft:elytra_glide", 17);
    set("regtest:boom", 40);
    set("regtest:boom", 41);
    let boom = GameEvent::from_name("regtest:boom").expect("an added event");
    assert_eq!(GameEvent::ElytraGlide.radius(), 17);
    assert_eq!((boom.radius(), boom.frequency()), (41, 0));
    assert_eq!(GameEvent::from_id(boom.id()), Some(boom));
    assert_eq!(boom.name(), "regtest:boom");
    let out = call(&s, ask::ENTRIES, |w| {
        w.str("minecraft:game_event");
    })
    .expect("events");
    let mut r = WireReader::new(&out);
    let count = r.int().expect("count");
    let all: BTreeMap<String, String> = (0..count)
        .map(|_| (r.str().unwrap().to_owned(), r.str().unwrap().to_owned()))
        .collect();
    assert_eq!(all["minecraft:step"], r#"{"notification_radius":16}"#);
    assert_eq!(all["regtest:boom"], r#"{"notification_radius":41}"#);
    let names = crate::snapshots::registry("minecraft:game_event").expect("names");
    let end = &names[names.len() - 20..];
    assert!(end.windows(12).any(|w| w == b"regtest:boom"));
}

#[test]
fn changed_tags_reach_blocks_and_new_players() {
    // Tags belong to the whole process.
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "changed_tags_reach_blocks_and_new_players",
    ) {
        return;
    }
    let s = TestServer::new("bootstrap-late-tags");
    let stone = magnetite_block::state::default_of("minecraft:stone");
    let odd = || magnetite_block::ticking::in_tag(stone, "regtest:odd");
    let sent = || {
        let packet = magnetite_net::registry_payloads().1;
        packet.windows(11).any(|w| w == b"regtest:odd")
    };
    assert!(!odd() && !sent());
    call(&s, ask::SET_TAGS, |w| {
        w.int(1).str("minecraft:block").str("regtest:odd");
        w.int(1).str("minecraft:stone");
    })
    .expect("tags");
    assert!(odd() && sent());
    call(&s, ask::SET_TAGS, |w| {
        w.int(0);
    })
    .expect("no tags");
    assert!(!odd() && !sent());
}
