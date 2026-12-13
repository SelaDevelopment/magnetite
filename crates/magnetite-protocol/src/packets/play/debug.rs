// Debug and game test packets.

use super::rid;
use crate::samples::{Sample, add};
use crate::types::{BlockPos, VarInt};
use crate::{Decode, DecodeError, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;

/// Highlights a game test position.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct GameTestHighlightPos {
    /// Absolute position.
    pub absolute: BlockPos,
    /// Position relative to the test.
    pub relative: BlockPos,
}
packet!(
    GameTestHighlightPos,
    Play,
    Clientbound,
    cb::GAME_TEST_HIGHLIGHT_POS
);

/// Position written with variable length ints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Encode, Decode)]
pub struct VarVec3i {
    #[mc(varint)]
    pub x: i32,
    #[mc(varint)]
    pub y: i32,
    #[mc(varint)]
    pub z: i32,
}

/// Status text and size of a test instance block.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TestInstanceBlockStatus {
    /// Status text.
    pub status: Component,
    /// Size of the test.
    pub size: Option<VarVec3i>,
}
packet!(
    TestInstanceBlockStatus,
    Play,
    Clientbound,
    cb::TEST_INSTANCE_BLOCK_STATUS
);

/// Debug sample such as tick times.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugSample {
    /// Sample values.
    pub sample: Vec<i64>,
    /// Sample type, 0 tick time.
    #[mc(varint)]
    pub sample_type: i32,
}
packet!(DebugSample, Play, Clientbound, cb::DEBUG_SAMPLE);

/// Debug subscriptions the client wants.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugSubscriptionRequest {
    /// Subscription registry ids, at most 32.
    pub subscriptions: Vec<VarInt>,
}
packet!(
    DebugSubscriptionRequest,
    Play,
    Serverbound,
    sb::DEBUG_SUBSCRIPTION_REQUEST
);

/// Bee debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugBeeInfo {
    /// Hive.
    pub hive_pos: Option<BlockPos>,
    /// Flower.
    pub flower_pos: Option<BlockPos>,
    #[mc(varint)]
    pub travel_ticks: i32,
    /// Hives that were rejected.
    pub blacklisted_hives: Vec<BlockPos>,
}

/// Villager brain debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugBrainDump {
    /// Entity name.
    pub name: String,
    pub profession: String,
    /// Experience.
    pub xp: i32,
    pub health: f32,
    pub max_health: f32,
    /// Inventory text.
    pub inventory: String,
    /// Wants to spawn a golem.
    pub wants_golem: bool,
    pub anger_level: i32,
    /// Active activities.
    pub activities: Vec<String>,
    /// Running behaviors.
    pub behaviors: Vec<String>,
    /// Memory descriptions.
    pub memories: Vec<String>,
    /// Gossip descriptions.
    pub gossips: Vec<String>,
    /// Known points of interest.
    pub pois: Vec<BlockPos>,
    /// Potential points of interest.
    pub potential_pois: Vec<BlockPos>,
}

/// Breeze debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugBreezeInfo {
    /// Attack target entity id.
    pub attack_target: Option<VarInt>,
    pub jump_target: Option<BlockPos>,
}

/// One goal of a goal selector.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugGoal {
    #[mc(varint)]
    pub priority: i32,
    pub is_running: bool,
    /// Goal name, up to 255 chars.
    #[mc(max = 255)]
    pub name: String,
}

/// Goal selector debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugGoalInfo {
    pub goals: Vec<DebugGoal>,
}

/// Path finding node.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugPathNode {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub walked_distance: f32,
    pub cost_malus: f32,
    pub closed: bool,
    /// Path type id.
    #[mc(varint)]
    pub path_type: i32,
    /// Total cost.
    pub f: f32,
}

/// Path finder search state.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugPathSearch {
    pub open_set: Vec<DebugPathNode>,
    pub closed_set: Vec<DebugPathNode>,
    /// Target nodes, never empty.
    pub targets: Vec<DebugPathNode>,
}

/// Entity path debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugPathInfo {
    /// Target reached.
    pub reached: bool,
    /// Index of the next node.
    pub next_node_index: i32,
    pub target: BlockPos,
    /// Path nodes.
    pub nodes: Vec<DebugPathNode>,
    /// Search state.
    pub search: DebugPathSearch,
    pub max_node_distance: f32,
    /// Ticks until navigation next checks whether the mob is stuck.
    #[mc(varint)]
    pub stuck_countdown: i32,
}

/// Beehive debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugHiveInfo {
    /// Block registry id.
    #[mc(varint)]
    pub block: i32,
    /// Bees inside.
    #[mc(varint)]
    pub occupant_count: i32,
    #[mc(varint)]
    pub honey_level: i32,
    /// Sedated by smoke.
    pub sedated: bool,
}

/// Point of interest debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugPoiInfo {
    /// Position.
    pub pos: BlockPos,
    /// Point of interest type registry id.
    #[mc(varint)]
    pub poi_type: i32,
    /// Free tickets.
    #[mc(varint)]
    pub free_ticket_count: i32,
}

/// Box from min to max corner.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugBoundingBox {
    /// Min corner.
    pub min: BlockPos,
    /// Max corner.
    pub max: BlockPos,
}

/// One structure piece.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugStructurePiece {
    pub bounds: DebugBoundingBox,
    /// First piece.
    pub is_start: bool,
}

/// Structure debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugStructureInfo {
    /// Bounds of the structure.
    pub bounds: DebugBoundingBox,
    pub pieces: Vec<DebugStructurePiece>,
}

/// Game event debug data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugGameEventInfo {
    /// Game event registry id.
    #[mc(varint)]
    pub event: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Typed value of one debug subscription.
#[derive(Debug, Clone, PartialEq)]
pub enum DebugValue {
    /// Subscription bees.
    Bees(DebugBeeInfo),
    /// Subscription brains.
    Brains(Box<DebugBrainDump>),
    /// Subscription breezes.
    Breezes(DebugBreezeInfo),
    /// Subscription goal selectors.
    GoalSelectors(DebugGoalInfo),
    /// Subscription entity paths.
    EntityPaths(Box<DebugPathInfo>),
    /// Subscription entity block intersections, 0 in block, 1 in fluid, 2 in air.
    EntityBlockIntersections(i32),
    /// Subscription bee hives.
    BeeHives(DebugHiveInfo),
    /// Subscription pois.
    Pois(DebugPoiInfo),
    /// Subscription redstone wire orientations, index from 0 to 47.
    RedstoneWireOrientations(i32),
    /// Subscription village sections, carries no data.
    VillageSections,
    /// Subscription raids.
    Raids(Vec<BlockPos>),
    /// Subscription structures.
    Structures(Vec<DebugStructureInfo>),
    /// Subscription game event listeners, listener radius.
    GameEventListeners(i32),
    /// Subscription neighbor updates.
    NeighborUpdates(BlockPos),
    /// Subscription game events.
    GameEvents(DebugGameEventInfo),
}

impl DebugValue {
    /// Registry id of the debug subscription this value belongs to.
    pub fn subscription_id(&self) -> i32 {
        match self {
            Self::Bees(_) => 1,
            Self::Brains(_) => 2,
            Self::Breezes(_) => 3,
            Self::GoalSelectors(_) => 4,
            Self::EntityPaths(_) => 5,
            Self::EntityBlockIntersections(_) => 6,
            Self::BeeHives(_) => 7,
            Self::Pois(_) => 8,
            Self::RedstoneWireOrientations(_) => 9,
            Self::VillageSections => 10,
            Self::Raids(_) => 11,
            Self::Structures(_) => 12,
            Self::GameEventListeners(_) => 13,
            Self::NeighborUpdates(_) => 14,
            Self::GameEvents(_) => 15,
        }
    }

    /// Writes the value without the subscription id.
    pub fn encode_value(&self, w: &mut Vec<u8>) {
        match self {
            Self::Bees(v) => v.encode(w),
            Self::Brains(v) => v.encode(w),
            Self::Breezes(v) => v.encode(w),
            Self::GoalSelectors(v) => v.encode(w),
            Self::EntityPaths(v) => v.encode(w),
            Self::EntityBlockIntersections(v)
            | Self::RedstoneWireOrientations(v)
            | Self::GameEventListeners(v) => write_varint(w, *v),
            Self::BeeHives(v) => v.encode(w),
            Self::Pois(v) => v.encode(w),
            Self::VillageSections => {}
            Self::Raids(v) => v.encode(w),
            Self::Structures(v) => v.encode(w),
            Self::NeighborUpdates(v) => v.encode(w),
            Self::GameEvents(v) => v.encode(w),
        }
    }

    /// Reads the value of a subscription.
    pub fn decode_value(id: i32, r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match id {
            1 => Self::Bees(Decode::decode(r)?),
            2 => Self::Brains(Box::new(Decode::decode(r)?)),
            3 => Self::Breezes(Decode::decode(r)?),
            4 => Self::GoalSelectors(Decode::decode(r)?),
            5 => Self::EntityPaths(Box::new(Decode::decode(r)?)),
            6 => Self::EntityBlockIntersections(read_varint(r)?),
            7 => Self::BeeHives(Decode::decode(r)?),
            8 => Self::Pois(Decode::decode(r)?),
            9 => Self::RedstoneWireOrientations(read_varint(r)?),
            10 => Self::VillageSections,
            11 => Self::Raids(Decode::decode(r)?),
            12 => Self::Structures(Decode::decode(r)?),
            13 => Self::GameEventListeners(read_varint(r)?),
            14 => Self::NeighborUpdates(Decode::decode(r)?),
            15 => Self::GameEvents(Decode::decode(r)?),
            _ => return Err(DecodeError::Invalid("debug subscription")),
        })
    }
}

/// Update of one debug value, which may clear it.
#[derive(Debug, Clone, PartialEq)]
pub enum DebugUpdate {
    /// Sets the value.
    Set(DebugValue),
    /// Clears the value of the subscription with this registry id.
    Clear(i32),
}

impl Encode for DebugUpdate {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Set(v) => {
                write_varint(w, v.subscription_id());
                w.push(1);
                v.encode_value(w);
            }
            Self::Clear(id) => {
                write_varint(w, *id);
                w.push(0);
            }
        }
    }
}

impl Decode for DebugUpdate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        if bool::decode(r)? {
            Ok(Self::Set(DebugValue::decode_value(id, r)?))
        } else {
            Ok(Self::Clear(id))
        }
    }
}

/// Debug event carrying one value.
#[derive(Debug, Clone, PartialEq)]
pub struct DebugEventValue(pub DebugValue);

impl Encode for DebugEventValue {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.0.subscription_id());
        self.0.encode_value(w);
    }
}

impl Decode for DebugEventValue {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        DebugValue::decode_value(id, r).map(Self)
    }
}

/// Chunk position packed into one long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PackedChunkPos {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
}

impl Encode for PackedChunkPos {
    fn encode(&self, w: &mut Vec<u8>) {
        let v = (self.x as u32 as u64) | ((self.z as u32 as u64) << 32);
        (v as i64).encode(w);
    }
}

impl Decode for PackedChunkPos {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = i64::decode(r)?;
        Ok(Self {
            x: v as i32,
            z: (v >> 32) as i32,
        })
    }
}

/// Debug value of a block.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugBlockValue {
    /// Block.
    pub pos: BlockPos,
    pub update: DebugUpdate,
}
packet!(DebugBlockValue, Play, Clientbound, cb::DEBUG_BLOCK_VALUE);

/// Debug value of a chunk.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugChunkValue {
    pub chunk: PackedChunkPos,
    pub update: DebugUpdate,
}
packet!(DebugChunkValue, Play, Clientbound, cb::DEBUG_CHUNK_VALUE);

/// Debug value of an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugEntityValue {
    #[mc(varint)]
    pub entity_id: i32,
    pub update: DebugUpdate,
}
packet!(DebugEntityValue, Play, Clientbound, cb::DEBUG_ENTITY_VALUE);

/// One time debug event.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DebugEvent {
    /// Event value.
    pub event: DebugEventValue,
}
packet!(DebugEvent, Play, Clientbound, cb::DEBUG_EVENT);

fn sample_node(x: i32) -> DebugPathNode {
    DebugPathNode {
        x,
        y: 64,
        z: 8,
        walked_distance: 1.5,
        cost_malus: 0.0,
        closed: false,
        path_type: 1,
        f: 3.25,
    }
}

fn debug_values() -> Vec<(&'static str, DebugValue)> {
    use magnetite_data::registries as reg;
    let pos = BlockPos {
        x: 10,
        y: 70,
        z: -5,
    };
    let bounds = DebugBoundingBox {
        min: BlockPos { x: 0, y: 60, z: 0 },
        max: BlockPos {
            x: 15,
            y: 80,
            z: 15,
        },
    };
    vec![
        (
            "bees",
            DebugValue::Bees(DebugBeeInfo {
                hive_pos: Some(pos),
                flower_pos: None,
                travel_ticks: 40,
                blacklisted_hives: vec![pos],
            }),
        ),
        (
            "brains",
            DebugValue::Brains(Box::new(DebugBrainDump {
                name: "Villager".into(),
                profession: "minecraft:farmer".into(),
                xp: 12,
                health: 20.0,
                max_health: 20.0,
                inventory: String::new(),
                wants_golem: false,
                anger_level: -1,
                activities: vec!["minecraft:work".into()],
                behaviors: vec!["Walk".into()],
                memories: vec!["home: 1, 2, 3".into()],
                gossips: vec![],
                pois: vec![pos],
                potential_pois: vec![],
            })),
        ),
        (
            "breezes",
            DebugValue::Breezes(DebugBreezeInfo {
                attack_target: Some(VarInt(17)),
                jump_target: Some(pos),
            }),
        ),
        (
            "goal_selectors",
            DebugValue::GoalSelectors(DebugGoalInfo {
                goals: vec![DebugGoal {
                    priority: 2,
                    is_running: true,
                    name: "LookAtPlayer".into(),
                }],
            }),
        ),
        (
            "entity_paths",
            DebugValue::EntityPaths(Box::new(DebugPathInfo {
                reached: false,
                next_node_index: 1,
                target: pos,
                nodes: vec![sample_node(1), sample_node(2)],
                search: DebugPathSearch {
                    open_set: vec![sample_node(3)],
                    closed_set: vec![sample_node(1)],
                    targets: vec![sample_node(4)],
                },
                max_node_distance: 16.0,
                stuck_countdown: 42,
            })),
        ),
        (
            "entity_block_intersections",
            DebugValue::EntityBlockIntersections(1),
        ),
        (
            "bee_hives",
            DebugValue::BeeHives(DebugHiveInfo {
                block: rid(&reg::BLOCK, "minecraft:bee_nest"),
                occupant_count: 2,
                honey_level: 5,
                sedated: true,
            }),
        ),
        (
            "pois",
            DebugValue::Pois(DebugPoiInfo {
                pos,
                poi_type: rid(&reg::POINT_OF_INTEREST_TYPE, "minecraft:beehive"),
                free_ticket_count: 1,
            }),
        ),
        (
            "redstone_wire_orientations",
            DebugValue::RedstoneWireOrientations(5),
        ),
        ("village_sections", DebugValue::VillageSections),
        (
            "raids",
            DebugValue::Raids(vec![pos, BlockPos { x: 1, y: 2, z: 3 }]),
        ),
        (
            "structures",
            DebugValue::Structures(vec![DebugStructureInfo {
                bounds: bounds.clone(),
                pieces: vec![DebugStructurePiece {
                    bounds,
                    is_start: true,
                }],
            }]),
        ),
        ("game_event_listeners", DebugValue::GameEventListeners(8)),
        ("neighbor_updates", DebugValue::NeighborUpdates(pos)),
        (
            "game_events",
            DebugValue::GameEvents(DebugGameEventInfo {
                event: rid(&reg::GAME_EVENT, "minecraft:block_place"),
                x: 1.5,
                y: 64.0,
                z: -2.5,
            }),
        ),
    ]
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let _id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    add(
        out,
        "play/game_test_highlight_pos",
        GameTestHighlightPos {
            absolute: BlockPos {
                x: 100,
                y: 64,
                z: -20,
            },
            relative: BlockPos { x: 1, y: 2, z: 3 },
        },
    );
    add(
        out,
        "play/test_instance_block_status",
        TestInstanceBlockStatus {
            status: Component::text("Running"),
            size: Some(VarVec3i { x: 5, y: 4, z: 5 }),
        },
    );
    add(
        out,
        "play/test_instance_block_status_no_size",
        TestInstanceBlockStatus {
            status: Component::text("Idle"),
            size: None,
        },
    );

    add(
        out,
        "play/debug_sample",
        DebugSample {
            sample: vec![1_000_000, 2_500_000, 900_000],
            sample_type: 0,
        },
    );
    add(
        out,
        "play/debug_subscription_request",
        DebugSubscriptionRequest {
            subscriptions: vec![VarInt(4)],
        },
    );
    add(
        out,
        "play/debug_subscription_request_empty",
        DebugSubscriptionRequest {
            subscriptions: vec![],
        },
    );
    let bee = debug_values().remove(0).1;
    add(
        out,
        "play/debug_block_value",
        DebugBlockValue {
            pos: BlockPos { x: 3, y: 64, z: -9 },
            update: DebugUpdate::Set(bee.clone()),
        },
    );
    add(
        out,
        "play/debug_chunk_value",
        DebugChunkValue {
            chunk: PackedChunkPos { x: -3, z: 12 },
            update: DebugUpdate::Set(bee.clone()),
        },
    );
    add(
        out,
        "play/debug_entity_value",
        DebugEntityValue {
            entity_id: 42,
            update: DebugUpdate::Set(bee.clone()),
        },
    );
    add(
        out,
        "play/debug_event",
        DebugEvent {
            event: DebugEventValue(bee),
        },
    );
    for (name, value) in debug_values() {
        let kind = value.subscription_id();
        add(
            out,
            &format!("play/debug_block_value_{name}"),
            DebugBlockValue {
                pos: BlockPos { x: 3, y: 64, z: -9 },
                update: DebugUpdate::Set(value.clone()),
            },
        );
        add(
            out,
            &format!("play/debug_event_{name}"),
            DebugEvent {
                event: DebugEventValue(value.clone()),
            },
        );
        add(
            out,
            &format!("play/debug_block_value_clear_{name}"),
            DebugBlockValue {
                pos: BlockPos { x: 3, y: 64, z: -9 },
                update: DebugUpdate::Clear(kind),
            },
        );
        if kind % 2 == 0 {
            add(
                out,
                &format!("play/debug_entity_value_{name}"),
                DebugEntityValue {
                    entity_id: 42,
                    update: DebugUpdate::Set(value),
                },
            );
        } else {
            add(
                out,
                &format!("play/debug_chunk_value_{name}"),
                DebugChunkValue {
                    chunk: PackedChunkPos { x: -3, z: 12 },
                    update: DebugUpdate::Set(value),
                },
            );
        }
    }
}
