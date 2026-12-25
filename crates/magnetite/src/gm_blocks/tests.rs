// Structure, jigsaw and test block checks in process.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_block::{flags, set_block};
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{
    BlockEntityTagQuery, ByteVec3, EntityTagQuery, SetStructureBlock, TagQuery,
    TestInstanceBlockAction, TestInstanceBlockStatus, TestInstanceData, VarVec3,
};
use magnetite_protocol::types::BlockPos;
use magnetite_protocol::{Encode, Packet, read_varint};
use magnetite_worldgen::structure::template::Template;

// A flat world with one creative operator.
fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(&format!("gm-{name}"));
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    rights(&mut s, pid, true, 2);
    let y = s.game.spawn[1] as i32;
    s.drain();
    (s, pid, y)
}

fn rights(s: &mut TestServer, pid: i32, creative: bool, level: u8) {
    let link = s.game.views[&pid].link.clone();
    let profile = magnetite_command::lists::Profile {
        uuid: link.uuid(),
        name: link.profile.name.clone(),
    };
    s.game.lists.lock().set_level(profile, level);
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.creative = creative;
    }
}

fn st(name: &str) -> u32 {
    magnetite_block::state::default_of(name)
}

fn put(s: &mut TestServer, pos: Pos, state: u32) {
    s.game.with_level(|l| {
        set_block(l, pos, state, flags::ALL);
    });
}

fn data(s: &TestServer, pos: Pos) -> Compound {
    let c = s.game.chunks.get(&chunk_of(pos)).expect("chunk");
    // Safe because no stage runs in tests.
    unsafe { c.get() }
        .block_entity(pos[0] & 15, pos[1], pos[2] & 15)
        .expect("block entity")
        .data
        .clone()
}

fn edit(s: &mut TestServer, pos: Pos, f: impl FnOnce(&mut Compound)) {
    let c = s.game.chunks.get_mut(&chunk_of(pos)).expect("chunk");
    f(&mut c
        .inner_mut()
        .block_entity_mut(pos[0] & 15, pos[1], pos[2] & 15)
        .expect("block entity")
        .data);
}

fn send<P: Encode>(s: &mut TestServer, pid: i32, id: i32, p: &P) {
    let mut body = Vec::new();
    p.encode(&mut body);
    apply(&mut s.game, vec![Work::Packet(pid, id, body)]);
}

fn got<P: Packet>(s: &mut TestServer) -> Vec<P> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = read_varint(&mut r).ok()?;
            (id == P::ID).then_some(())?;
            P::decode(&mut r).ok()
        })
        .collect()
}

// Translation keys of the chat lines the player got.
fn said(s: &mut TestServer) -> Vec<String> {
    got::<SystemChat>(s)
        .iter()
        .map(|m| {
            let j = m.message.to_json();
            j.get("translate")
                .and_then(|v| v.as_str())
                .or_else(|| j.as_str())
                .unwrap_or("")
                .to_owned()
        })
        .collect()
}

fn bpos(p: Pos) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn v3(x: i8, y: i8, z: i8) -> ByteVec3 {
    ByteVec3 { x, y, z }
}

#[allow(clippy::too_many_arguments)]
fn structure_packet(
    pos: Pos,
    update: i32,
    mode: i32,
    name: &str,
    offset: ByteVec3,
    size: ByteVec3,
    integrity: f32,
    seed: i64,
) -> SetStructureBlock {
    SetStructureBlock {
        pos: bpos(pos),
        update_type: update,
        mode,
        name: name.into(),
        offset,
        size,
        mirror: 0,
        rotation: 0,
        data: String::new(),
        integrity,
        seed,
        // Ignore entities and show the box.
        flags: 1 | 4,
    }
}

#[test]
fn structure_save_writes_a_file_and_load_places_it() {
    let (mut s, pid, y) = world("save-load");
    let name = "magnetite_test:gm/house";
    let block = [0, y, 0];
    put(&mut s, block, st("minecraft:structure_block"));
    put(&mut s, [0, y + 1, 0], st("minecraft:stone"));
    put(&mut s, [1, y + 1, 0], st("minecraft:oak_stairs"));
    put(&mut s, [0, y + 2, 1], st("minecraft:chest"));
    edit(&mut s, [0, y + 2, 1], |d| {
        d.insert(
            "LootTable".into(),
            Tag::String("minecraft:chests/igloo_chest".into()),
        );
    });
    let save = structure_packet(block, 1, 0, name, v3(0, 1, 0), v3(2, 2, 2), 1.0, 0);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &save);
    assert_eq!(said(&mut s), vec!["structure_block.save_success"]);
    let d = data(&s, block);
    assert_eq!(d.get("mode").and_then(Tag::as_str), Some("SAVE"));
    assert_eq!(d.get("name").and_then(Tag::as_str), Some(name));
    assert_eq!(d.get("sizeX").and_then(Tag::as_i64), Some(2));
    assert_eq!(
        magnetite_block::state::prop(block_at(&s.game, block), "mode"),
        Some("save")
    );
    let file = s
        .game
        .store
        .root
        .join("generated/magnetite_test/structure/gm/house.nbt");
    let t = Template::read_file(&file).expect("saved file");
    assert_eq!(t.size, (2, 2, 2));
    assert_eq!(t.palettes[0].len(), 8, "air is kept");
    // A load block elsewhere first takes the size.
    let load = [8, y, 0];
    put(&mut s, load, st("minecraft:structure_block"));
    let mut p = structure_packet(load, 2, 1, name, v3(0, 1, 0), v3(0, 0, 0), 1.0, 0);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert_eq!(said(&mut s), vec!["structure_block.load_prepare"]);
    assert_eq!(data(&s, load).get("sizeY").and_then(Tag::as_i64), Some(2));
    p.size = v3(2, 2, 2);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert_eq!(said(&mut s), vec!["structure_block.load_success"]);
    assert_eq!(block_at(&s.game, [8, y + 1, 0]), st("minecraft:stone"));
    assert_eq!(
        magnetite_block::state::name(block_at(&s.game, [9, y + 1, 0])),
        "minecraft:oak_stairs"
    );
    let chest = data(&s, [8, y + 2, 1]);
    assert_eq!(
        chest.get("LootTable").and_then(Tag::as_str),
        Some("minecraft:chests/igloo_chest")
    );
    assert!(
        chest.get("LootTableSeed").is_some(),
        "a loot seed is rolled"
    );
    // A bad name is refused and an unknown one is not found.
    p.name = "Bad Name".into();
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    p.name = "magnetite_test:gm/missing".into();
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert_eq!(
        said(&mut s),
        vec![
            "structure_block.invalid_structure_name",
            "structure_block.load_not_found"
        ]
    );
    Template::forget(name);
}

#[test]
fn structure_packets_need_a_creative_operator() {
    let (mut s, pid, y) = world("rights");
    let block = [0, y, 0];
    put(&mut s, block, st("minecraft:structure_block"));
    let p = structure_packet(
        block,
        0,
        3,
        "magnetite_test:gm/x",
        v3(1, 1, 1),
        v3(3, 3, 3),
        1.0,
        0,
    );
    rights(&mut s, pid, false, 4);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert_eq!(data(&s, block).get("name").and_then(Tag::as_str), Some(""));
    rights(&mut s, pid, true, 1);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert_eq!(data(&s, block).get("name").and_then(Tag::as_str), Some(""));
    rights(&mut s, pid, true, 2);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    let d = data(&s, block);
    assert_eq!(
        d.get("name").and_then(Tag::as_str),
        Some("magnetite_test:gm/x")
    );
    assert_eq!(d.get("mode").and_then(Tag::as_str), Some("DATA"));
    assert_eq!(d.get("posX").and_then(Tag::as_i64), Some(1));
}

#[test]
fn redstone_saves_in_memory_unloads_and_loads() {
    let (mut s, pid, y) = world("redstone");
    let name = "magnetite_test:gm/pulse";
    let saver = [0, y, 0];
    put(&mut s, saver, st("minecraft:structure_block"));
    put(&mut s, [0, y + 1, 0], st("minecraft:gold_block"));
    let p = structure_packet(saver, 0, 0, name, v3(0, 1, 0), v3(1, 1, 1), 1.0, 0);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    assert!(Template::load(name).is_none());
    put(&mut s, [1, y, 0], st("minecraft:redstone_block"));
    let t = Template::load(name).expect("saved in memory");
    assert_eq!(t.palettes[0][0].state, st("minecraft:gold_block"));
    assert!(
        !s.game
            .store
            .root
            .join("generated/magnetite_test/structure/gm/pulse.nbt")
            .exists(),
        "a redstone save stays in memory"
    );
    assert_eq!(data(&s, saver).get("powered"), Some(&Tag::Byte(1)));
    // A powered load block places it.
    let loader = [8, y, 0];
    put(&mut s, loader, st("minecraft:structure_block"));
    let p = structure_packet(loader, 0, 1, name, v3(0, 1, 0), v3(1, 1, 1), 1.0, 0);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    put(&mut s, [9, y, 0], st("minecraft:redstone_block"));
    assert_eq!(block_at(&s.game, [8, y + 1, 0]), st("minecraft:gold_block"));
    // A powered corner block forgets it.
    let corner = [16, y, 0];
    put(&mut s, corner, st("minecraft:structure_block"));
    let p = structure_packet(corner, 0, 2, name, v3(0, 1, 0), v3(0, 0, 0), 1.0, 0);
    send(&mut s, pid, sb::SET_STRUCTURE_BLOCK, &p);
    put(&mut s, [17, y, 0], st("minecraft:redstone_block"));
    assert!(Template::load(name).is_none());
}

fn instance_packet(
    pos: Pos,
    action: i32,
    test: Option<&str>,
    size: [i32; 3],
) -> TestInstanceBlockAction {
    TestInstanceBlockAction {
        pos: bpos(pos),
        action,
        data: TestInstanceData {
            test: test.map(str::to_owned),
            size: VarVec3 {
                x: size[0],
                y: size[1],
                z: size[2],
            },
            rotation: 0,
            ignore_entities: false,
            status: 0,
            error_message: None,
        },
    }
}

#[test]
fn test_instance_query_set_reset_and_save() {
    let (mut s, pid, y) = world("instance");
    let block = [0, y, 0];
    put(&mut s, block, st("minecraft:test_instance_block"));
    let test = Some("minecraft:always_pass");
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 1, test, [0, 0, 0]),
    );
    let status = got::<TestInstanceBlockStatus>(&mut s);
    assert_eq!(status.len(), 1);
    let empty = Template::load("minecraft:empty").expect("empty template");
    let size = status[0].size.expect("size");
    assert_eq!((size.x, size.y, size.z), empty.size);
    let text = status[0].message_json();
    assert!(text.contains("test_instance.type.function"), "{text}");
    assert!(text.contains("minecraft:always_pass"), "{text}");
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 0, None, [0, 0, 0]),
    );
    let none = got::<TestInstanceBlockStatus>(&mut s);
    assert!(
        none[0]
            .message_json()
            .contains("test_instance.description.no_test")
    );
    // Set stores the data.
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 2, test, [3, 2, 3]),
    );
    let d = data(&s, block);
    let inner = d.get("data").and_then(Tag::as_compound).expect("data");
    assert_eq!(
        inner.get("test").and_then(Tag::as_str),
        Some("minecraft:always_pass")
    );
    assert_eq!(inner.get("size"), Some(&Tag::IntArray(vec![3, 2, 3])));
    put(&mut s, [1, y + 1, 1], st("minecraft:dirt"));
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 3, test, [3, 2, 3]),
    );
    assert!(said(&mut s).contains(&"test_instance_block.reset_success".to_owned()));
    assert_eq!(block_at(&s.game, [1, y + 1, 1]), 0, "the box is cleared");
    // Save writes the template the test names into the generated folder.
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 4, test, [3, 2, 3]),
    );
    let file = s
        .game
        .store
        .root
        .join("generated/minecraft/structure/empty.nbt");
    let saved = Template::read_file(&file).expect("saved test structure");
    assert_eq!(saved.size, (3, 2, 3));
    assert!(
        saved.palettes[0].is_empty(),
        "air stays out of test structures"
    );
    Template::forget("minecraft:empty");
    // Running needs the GameTest runner.
    send(
        &mut s,
        pid,
        sb::TEST_INSTANCE_BLOCK_ACTION,
        &instance_packet(block, 6, None, [3, 2, 3]),
    );
    assert_eq!(said(&mut s), vec!["test_instance_block.error.no_test"]);
}

#[test]
fn tag_queries_answer_operators_only() {
    let (mut s, pid, y) = world("query");
    let chest = [0, y, 0];
    put(&mut s, chest, st("minecraft:chest"));
    edit(&mut s, chest, |d| {
        d.insert("Lock".into(), Tag::String("k".into()));
    });
    let q = BlockEntityTagQuery {
        transaction_id: 7,
        pos: bpos(chest),
    };
    send(&mut s, pid, sb::BLOCK_ENTITY_TAG_QUERY, &q);
    let r = got::<TagQuery>(&mut s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].transaction_id, 7);
    let Some(Tag::Compound(c)) = &r[0].tag else {
        panic!("chest data");
    };
    assert!(c.get("Lock").is_some());
    // No block entity still answers.
    let q = BlockEntityTagQuery {
        transaction_id: 8,
        pos: bpos([3, y, 3]),
    };
    send(&mut s, pid, sb::BLOCK_ENTITY_TAG_QUERY, &q);
    assert_eq!(got::<TagQuery>(&mut s)[0].tag, None);
    let pig = s
        .game
        .summon("minecraft:pig", [2.5, f64::from(y), 2.5])
        .expect("pig");
    let q = EntityTagQuery {
        transaction_id: 9,
        entity_id: pig,
    };
    send(&mut s, pid, sb::ENTITY_TAG_QUERY, &q);
    let r = got::<TagQuery>(&mut s);
    let Some(Tag::Compound(c)) = &r[0].tag else {
        panic!("pig data");
    };
    assert!(c.get("id").is_none(), "saved without the id");
    assert!(c.get("Pos").is_some());
    // Without the gamemaster permission nothing comes back, creative or not.
    rights(&mut s, pid, true, 1);
    send(&mut s, pid, sb::ENTITY_TAG_QUERY, &q);
    send(
        &mut s,
        pid,
        sb::BLOCK_ENTITY_TAG_QUERY,
        &BlockEntityTagQuery {
            transaction_id: 10,
            pos: bpos(chest),
        },
    );
    assert!(got::<TagQuery>(&mut s).is_empty());
}

trait MessageJson {
    fn message_json(&self) -> String;
}

impl MessageJson for TestInstanceBlockStatus {
    fn message_json(&self) -> String {
        self.status.to_json().to_string()
    }
}
