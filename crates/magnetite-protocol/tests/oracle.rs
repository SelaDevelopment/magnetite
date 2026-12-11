// Compares our encodings with golden bytes from vanilla, skipped when xtask fixtures are missing.

use magnetite_data::network;
use magnetite_nbt::Tag;
use magnetite_protocol::packets::config::UpdateEnabledFeatures;
use magnetite_protocol::packets::play::*;
use magnetite_protocol::types::{Angle, BlockPos, GlobalPos, LpVec3, PosMoveRot};
use magnetite_protocol::{Decode, Encode};
use magnetite_text::{Component, NamedColor};
use std::collections::BTreeMap;
use uuid::Uuid;

const SAMPLE: Uuid = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

fn fixtures() -> Option<BTreeMap<String, String>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generated/oracle/oracle.json"
    );
    let text = std::fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn bytes(p: &impl Encode) -> Vec<u8> {
    let mut v = Vec::new();
    p.encode(&mut v);
    v
}

#[test]
fn packets_match_vanilla() {
    let Some(fx) = fixtures() else {
        eprintln!("oracle fixtures missing, run cargo xtask oracle");
        return;
    };
    let golden = |name: &str| hex(&fx[name]);
    let overworld_type = network::registry("minecraft:dimension_type")
        .unwrap()
        .id_of("minecraft:overworld")
        .unwrap();

    let login = Login {
        entity_id: 7,
        hardcore: false,
        dimensions: vec!["minecraft:overworld".into()],
        max_players: 100,
        view_distance: 10,
        simulation_distance: 8,
        reduced_debug_info: false,
        show_death_screen: true,
        limited_crafting: false,
        spawn: SpawnInfo {
            dimension_type: overworld_type as i32,
            dimension: "minecraft:overworld".into(),
            hashed_seed: 12345,
            game_mode: 1,
            previous_game_mode: 0,
            is_debug: false,
            is_flat: true,
            last_death: None,
            portal_cooldown: 0,
            sea_level: 63,
        },
        online_mode: true,
        enforces_secure_chat: false,
    };
    assert_eq!(bytes(&login), golden("login"), "login");

    let add = AddEntity {
        id: 42,
        uuid: SAMPLE,
        kind: magnetite_data::registries::ENTITY_TYPE
            .id("minecraft:player")
            .unwrap() as i32,
        x: 1.5,
        y: 64.0,
        z: -2.25,
        velocity: LpVec3 {
            x: 0.5,
            y: -0.25,
            z: 0.1,
        },
        pitch: Angle::from_degrees(30.0),
        yaw: Angle::from_degrees(90.0),
        head_yaw: Angle::from_degrees(45.0),
        data: 0,
    };
    assert_eq!(bytes(&add), golden("add_entity"), "add_entity");

    let mv = MoveEntityPos {
        id: 42,
        delta: Delta {
            dx: 100,
            dy: -50,
            dz: 4096,
        },
        on_ground: true,
    };
    assert_eq!(bytes(&mv), golden("move_entity_pos"), "move_entity_pos");
    let mvr = MoveEntityPosRot {
        id: 42,
        delta: Delta {
            dx: 1,
            dy: 2,
            dz: 3,
        },
        yaw: Angle(64),
        pitch: Angle(-10i8 as u8),
        on_ground: false,
    };
    assert_eq!(
        bytes(&mvr),
        golden("move_entity_pos_rot"),
        "move_entity_pos_rot"
    );

    let sync = EntityPositionSync {
        id: 42,
        x: 1.5,
        y: 64.0,
        z: -2.25,
        yaw: 90.0,
        pitch: 30.0,
        on_ground: true,
    };
    assert_eq!(
        bytes(&sync),
        golden("entity_position_sync"),
        "entity_position_sync"
    );

    let pos = PlayerPosition {
        teleport_id: 5,
        pos: PosMoveRot {
            x: 0.5,
            y: 65.0,
            z: 0.5,
            ..Default::default()
        },
        relative: 0,
    };
    assert_eq!(bytes(&pos), golden("player_position"), "player_position");
    let pos2 = PlayerPosition {
        teleport_id: 6,
        pos: PosMoveRot {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            ..Default::default()
        },
        relative: relative::YAW | relative::PITCH,
    };
    assert_eq!(
        bytes(&pos2),
        golden("player_position_relative_rot"),
        "player_position_relative_rot"
    );

    let ev = GameEvent {
        event: GameEvent::LEVEL_CHUNKS_LOAD_START,
        param: 0.0,
    };
    assert_eq!(bytes(&ev), golden("game_event"), "game_event");

    let chat = SystemChat {
        message: Component::text("hello"),
        overlay: false,
    };
    assert_eq!(
        bytes(&chat),
        golden("system_chat_plain"),
        "system_chat_plain"
    );

    // Compound key order differs from vanilla, so compare decoded NBT.
    let styled = SystemChat {
        message: Component::text("hi").color(NamedColor::Gold).bold(true),
        overlay: true,
    };
    let (ours, theirs) = (bytes(&styled), golden("system_chat_styled"));
    let (mut a, mut b) = (ours.as_slice(), theirs.as_slice());
    assert_eq!(
        Tag::decode(&mut a).unwrap(),
        Tag::decode(&mut b).unwrap(),
        "system_chat_styled nbt"
    );
    assert_eq!(a, b, "system_chat_styled overlay");

    let spawn = SetDefaultSpawnPosition {
        pos: GlobalPos {
            dimension: "minecraft:overworld".into(),
            pos: BlockPos { x: 0, y: 64, z: 0 },
        },
        yaw: 0.0,
        pitch: 0.0,
    };
    assert_eq!(
        bytes(&spawn),
        golden("set_default_spawn_position"),
        "set_default_spawn_position"
    );

    let abilities = PlayerAbilities {
        flags: 13,
        fly_speed: 0.05,
        walk_speed: 0.1,
    };
    assert_eq!(
        bytes(&abilities),
        golden("player_abilities"),
        "player_abilities"
    );

    use info_action::*;
    let info = PlayerInfoUpdate {
        actions: ADD_PLAYER | UPDATE_GAME_MODE | UPDATE_LISTED | UPDATE_LATENCY,
        entries: vec![PlayerInfoEntry {
            uuid: SAMPLE,
            name: "Steve".into(),
            game_mode: 1,
            listed: true,
            latency: 25,
            ..Default::default()
        }],
    };
    assert_eq!(
        bytes(&info),
        golden("player_info_update"),
        "player_info_update"
    );

    let features = UpdateEnabledFeatures {
        features: vec!["minecraft:vanilla".into()],
    };
    assert_eq!(
        bytes(&features),
        golden("update_enabled_features"),
        "update_enabled_features"
    );
}
