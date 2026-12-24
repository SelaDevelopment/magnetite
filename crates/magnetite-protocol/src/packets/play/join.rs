use crate::types::{Angle, BitMask, ByteArray, GlobalPos, LpVec3, PosMoveRot, Property, VarInt};
use crate::{
    Decode, DecodeError, DecodeResult, Encode, Packet, decode_exact, empty_packet, packet,
    read_len, read_string, read_varint, write_varint,
};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;
use uuid::Uuid;

/// Join game.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Login {
    /// Player entity id.
    pub entity_id: i32,
    /// Hardcore mode.
    pub hardcore: bool,
    /// All dimension ids.
    pub dimensions: Vec<String>,
    /// Max players shown to the client.
    #[mc(varint)]
    pub max_players: i32,
    #[mc(varint)]
    pub view_distance: i32,
    #[mc(varint)]
    pub simulation_distance: i32,
    /// Reduced debug screen.
    pub reduced_debug_info: bool,
    /// Show the death screen.
    pub show_death_screen: bool,
    /// Limited crafting game rule.
    pub limited_crafting: bool,
    /// Spawn info.
    pub spawn: SpawnInfo,
    /// Server runs in online mode.
    pub online_mode: bool,
    /// Server enforces secure chat.
    pub enforces_secure_chat: bool,
}
packet!(Login, Play, Clientbound, cb::LOGIN);

/// Dimension and game mode info sent on join and respawn.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SpawnInfo {
    /// Network id of the dimension type.
    #[mc(varint)]
    pub dimension_type: i32,
    /// Dimension id.
    pub dimension: String,
    /// Game mode id.
    #[mc(varint)]
    pub game_mode: i32,
    /// Previous game mode plus one.
    #[mc(varint)]
    pub previous_game_mode: i32,
    /// Superflat world.
    pub is_flat: bool,
    /// Last death location.
    pub last_death: Option<GlobalPos>,
    /// Portal cooldown ticks.
    #[mc(varint)]
    pub portal_cooldown: i32,
    #[mc(varint)]
    pub sea_level: i32,
}

/// Game state change.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct GameEvent {
    /// Event id.
    pub event: u8,
    /// Event parameter.
    pub param: f32,
}
packet!(GameEvent, Play, Clientbound, cb::GAME_EVENT);

impl GameEvent {
    /// Tells the client chunks are about to load.
    pub const LEVEL_CHUNKS_LOAD_START: u8 = 13;
}

/// Center of the client chunk cache.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetChunkCacheCenter {
    /// Chunk X.
    #[mc(varint)]
    pub x: i32,
    /// Chunk Z.
    #[mc(varint)]
    pub z: i32,
}
packet!(
    SetChunkCacheCenter,
    Play,
    Clientbound,
    cb::SET_CHUNK_CACHE_CENTER
);

/// Client view distance.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetChunkCacheRadius {
    /// Radius in chunks.
    #[mc(varint)]
    pub radius: i32,
}
packet!(
    SetChunkCacheRadius,
    Play,
    Clientbound,
    cb::SET_CHUNK_CACHE_RADIUS
);

/// Simulation distance.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetSimulationDistance {
    /// Distance in chunks.
    #[mc(varint)]
    pub distance: i32,
}
packet!(
    SetSimulationDistance,
    Play,
    Clientbound,
    cb::SET_SIMULATION_DISTANCE
);

empty_packet!(
    /// Starts a chunk batch.
    ChunkBatchStart
);
packet!(ChunkBatchStart, Play, Clientbound, cb::CHUNK_BATCH_START);

/// Ends a chunk batch.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChunkBatchFinished {
    /// Chunks in the batch.
    #[mc(varint)]
    pub size: i32,
}
packet!(
    ChunkBatchFinished,
    Play,
    Clientbound,
    cb::CHUNK_BATCH_FINISHED
);

/// One heightmap.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Heightmap {
    /// Heightmap type id.
    pub kind: VarInt,
    /// Packed heights.
    pub data: Vec<i64>,
}

/// Chunk light arrays.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct LightData {
    /// Sections with sky light data.
    pub sky_mask: BitMask,
    /// Sections with block light data.
    pub block_mask: BitMask,
    /// Sections with all zero sky light.
    pub empty_sky_mask: BitMask,
    /// Sections with all zero block light.
    pub empty_block_mask: BitMask,
    /// Sky light arrays of 2048 bytes.
    pub sky: Vec<ByteArray>,
    /// Block light arrays of 2048 bytes.
    pub block: Vec<ByteArray>,
}

/// One block entity inside a chunk packet.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChunkBlockEntity {
    /// Local x in the high four bits and local z in the low four bits.
    pub packed_xz: u8,
    /// World y.
    pub y: i16,
    /// Block entity type id.
    #[mc(varint)]
    pub kind: i32,
    /// Update tag.
    pub tag: magnetite_nbt::Tag,
}

/// Full chunk with light.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LevelChunkWithLight {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
    /// Client heightmaps.
    pub heightmaps: Vec<Heightmap>,
    /// Encoded sections from bottom to top.
    pub sections: ByteArray,
    /// Block entities the client renders.
    pub block_entities: Vec<ChunkBlockEntity>,
    pub light: LightData,
}
packet!(
    LevelChunkWithLight,
    Play,
    Clientbound,
    cb::LEVEL_CHUNK_WITH_LIGHT
);

/// Relative flags for player and entity teleports.
pub mod relative {
    /// X is relative.
    pub const X: i32 = 1;
    /// Y is relative.
    pub const Y: i32 = 2;
    /// Z is relative.
    pub const Z: i32 = 4;
    /// Yaw is relative.
    pub const YAW: i32 = 8;
    /// Pitch is relative.
    pub const PITCH: i32 = 16;
    /// Velocity X is relative.
    pub const DELTA_X: i32 = 32;
    /// Velocity Y is relative.
    pub const DELTA_Y: i32 = 64;
    /// Velocity Z is relative.
    pub const DELTA_Z: i32 = 128;
    /// Velocity is rotated with the view.
    pub const ROTATE_DELTA: i32 = 256;
}

/// Server teleports the player.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerPosition {
    /// Id the client confirms.
    #[mc(varint)]
    pub teleport_id: i32,
    /// Target.
    pub pos: PosMoveRot,
    /// Relative flags.
    pub relative: i32,
}
packet!(PlayerPosition, Play, Clientbound, cb::PLAYER_POSITION);

/// Tab list action bits.
pub mod info_action {
    /// Adds the player with name and properties.
    pub const ADD_PLAYER: u8 = 1;
    /// Chat session.
    pub const INITIALIZE_CHAT: u8 = 2;
    /// Game mode.
    pub const UPDATE_GAME_MODE: u8 = 4;
    /// Listed flag.
    pub const UPDATE_LISTED: u8 = 8;
    /// Ping.
    pub const UPDATE_LATENCY: u8 = 16;
    /// Display name.
    pub const UPDATE_DISPLAY_NAME: u8 = 32;
    /// Sort order.
    pub const UPDATE_LIST_ORDER: u8 = 64;
    /// Hat layer.
    pub const UPDATE_HAT: u8 = 128;
}

/// One tab list entry. Fields are written only when their action is set.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerInfoEntry {
    /// Player UUID.
    pub uuid: Uuid,
    pub name: String,
    /// Profile properties.
    pub properties: Vec<Property>,
    pub game_mode: i32,
    /// Shown in the tab list.
    pub listed: bool,
    /// Ping in milliseconds.
    pub latency: i32,
    /// Custom tab name.
    pub display_name: Option<Component>,
    /// Sort order.
    pub list_order: i32,
    /// Show the hat layer.
    pub show_hat: bool,
}

/// Adds or updates tab list entries.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerInfoUpdate {
    /// Action bits.
    pub actions: u8,
    pub entries: Vec<PlayerInfoEntry>,
}
packet!(PlayerInfoUpdate, Play, Clientbound, cb::PLAYER_INFO_UPDATE);

impl Encode for PlayerInfoUpdate {
    fn encode(&self, w: &mut Vec<u8>) {
        use info_action::*;
        w.push(self.actions);
        write_varint(w, self.entries.len() as i32);
        for e in &self.entries {
            e.uuid.encode(w);
            let a = self.actions;
            if a & ADD_PLAYER != 0 {
                e.name.encode(w);
                e.properties.encode(w);
            }
            if a & INITIALIZE_CHAT != 0 {
                false.encode(w);
            }
            if a & UPDATE_GAME_MODE != 0 {
                write_varint(w, e.game_mode);
            }
            if a & UPDATE_LISTED != 0 {
                e.listed.encode(w);
            }
            if a & UPDATE_LATENCY != 0 {
                write_varint(w, e.latency);
            }
            if a & UPDATE_DISPLAY_NAME != 0 {
                e.display_name.encode(w);
            }
            if a & UPDATE_LIST_ORDER != 0 {
                write_varint(w, e.list_order);
            }
            if a & UPDATE_HAT != 0 {
                e.show_hat.encode(w);
            }
        }
    }
}

impl Decode for PlayerInfoUpdate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        use info_action::*;
        let actions = u8::decode(r)?;
        let n = read_len(r, r.len())?;
        let mut entries = Vec::with_capacity(n);
        for _ in 0..n {
            let mut e = PlayerInfoEntry {
                uuid: Uuid::decode(r)?,
                ..Default::default()
            };
            if actions & ADD_PLAYER != 0 {
                e.name = read_string(r, 16)?;
                e.properties = Vec::decode(r)?;
            }
            if actions & INITIALIZE_CHAT != 0 && bool::decode(r)? {
                Uuid::decode(r)?;
                i64::decode(r)?;
                ByteArray::decode(r)?;
                ByteArray::decode(r)?;
            }
            if actions & UPDATE_GAME_MODE != 0 {
                e.game_mode = read_varint(r)?;
            }
            if actions & UPDATE_LISTED != 0 {
                e.listed = bool::decode(r)?;
            }
            if actions & UPDATE_LATENCY != 0 {
                e.latency = read_varint(r)?;
            }
            if actions & UPDATE_DISPLAY_NAME != 0 {
                e.display_name = Option::decode(r)?;
            }
            if actions & UPDATE_LIST_ORDER != 0 {
                e.list_order = read_varint(r)?;
            }
            if actions & UPDATE_HAT != 0 {
                e.show_hat = bool::decode(r)?;
            }
            entries.push(e);
        }
        Ok(Self { actions, entries })
    }
}

/// Removes tab list entries.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerInfoRemove {
    /// Players to remove.
    pub uuids: Vec<Uuid>,
}
packet!(PlayerInfoRemove, Play, Clientbound, cb::PLAYER_INFO_REMOVE);

/// Spawns an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AddEntity {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Entity UUID.
    pub uuid: Uuid,
    /// Entity type id.
    #[mc(varint)]
    pub kind: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub velocity: LpVec3,
    pub pitch: Angle,
    pub yaw: Angle,
    pub head_yaw: Angle,
    /// Type specific data.
    #[mc(varint)]
    pub data: i32,
}
packet!(AddEntity, Play, Clientbound, cb::ADD_ENTITY);

/// Absolute entity position.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityPositionSync {
    /// Entity id.
    pub id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
}
packet!(
    EntityPositionSync,
    Play,
    Clientbound,
    cb::ENTITY_POSITION_SYNC
);

impl Encode for EntityPositionSync {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id);
        // Linear path type.
        write_varint(w, 0);
        (self.x, self.y).encode(w);
        self.z.encode(w);
        (self.yaw, self.pitch).encode(w);
        self.head_yaw.encode(w);
        self.on_ground.encode(w);
    }
}

impl Decode for EntityPositionSync {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        if read_varint(r)? != 0 {
            return Err(DecodeError::Invalid("stepped position path"));
        }
        Ok(Self {
            id,
            x: f64::decode(r)?,
            y: f64::decode(r)?,
            z: f64::decode(r)?,
            yaw: f32::decode(r)?,
            pitch: f32::decode(r)?,
            head_yaw: f32::decode(r)?,
            on_ground: bool::decode(r)?,
        })
    }
}

/// Small position delta in units of one 4096th of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Delta {
    /// X delta.
    pub dx: i16,
    /// Y delta.
    pub dy: i16,
    /// Z delta.
    pub dz: i16,
}

impl Delta {
    /// Delta between two positions.
    pub fn between(from: [f64; 3], to: [f64; 3]) -> Option<Self> {
        let q = |v: f64| (v * 4096.0).round() as i64;
        let d = |a: f64, b: f64| i16::try_from(q(b) - q(a)).ok();
        Some(Self {
            dx: d(from[0], to[0])?,
            dy: d(from[1], to[1])?,
            dz: d(from[2], to[2])?,
        })
    }
}

fn write_move_head(w: &mut Vec<u8>, id: i32, on_ground: bool, d: Delta) {
    write_varint(w, id);
    // No steps.
    write_varint(w, on_ground as i32);
    d.dx.encode(w);
    d.dy.encode(w);
    d.dz.encode(w);
}

fn read_move_head(r: &mut &[u8]) -> DecodeResult<(i32, bool, Delta)> {
    let id = read_varint(r)?;
    let props = read_varint(r)?;
    if props >> 1 != 0 {
        return Err(DecodeError::Invalid("stepped move"));
    }
    let d = Delta {
        dx: i16::decode(r)?,
        dy: i16::decode(r)?,
        dz: i16::decode(r)?,
    };
    Ok((id, props & 1 != 0, d))
}

/// Relative entity move.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveEntityPos {
    /// Entity id.
    pub id: i32,
    pub delta: Delta,
    pub on_ground: bool,
}
packet!(MoveEntityPos, Play, Clientbound, cb::MOVE_ENTITY_POS);

impl Encode for MoveEntityPos {
    fn encode(&self, w: &mut Vec<u8>) {
        write_move_head(w, self.id, self.on_ground, self.delta);
    }
}

impl Decode for MoveEntityPos {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let (id, on_ground, delta) = read_move_head(r)?;
        Ok(Self {
            id,
            delta,
            on_ground,
        })
    }
}

/// Relative entity move with rotation.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveEntityPosRot {
    /// Entity id.
    pub id: i32,
    pub delta: Delta,
    pub yaw: Angle,
    pub pitch: Angle,
    pub on_ground: bool,
}
packet!(MoveEntityPosRot, Play, Clientbound, cb::MOVE_ENTITY_POS_ROT);

impl Encode for MoveEntityPosRot {
    fn encode(&self, w: &mut Vec<u8>) {
        write_move_head(w, self.id, self.on_ground, self.delta);
        self.yaw.encode(w);
        self.pitch.encode(w);
    }
}

impl Decode for MoveEntityPosRot {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let (id, on_ground, delta) = read_move_head(r)?;
        Ok(Self {
            id,
            delta,
            yaw: Angle::decode(r)?,
            pitch: Angle::decode(r)?,
            on_ground,
        })
    }
}

/// Entity rotation.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MoveEntityRot {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    pub on_ground: bool,
    pub yaw: Angle,
    pub pitch: Angle,
}
packet!(MoveEntityRot, Play, Clientbound, cb::MOVE_ENTITY_ROT);

/// Head rotation.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RotateHead {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    pub head_yaw: Angle,
}
packet!(RotateHead, Play, Clientbound, cb::ROTATE_HEAD);

/// Despawns entities.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct RemoveEntities {
    /// Entity ids.
    pub ids: Vec<VarInt>,
}
packet!(RemoveEntities, Play, Clientbound, cb::REMOVE_ENTITIES);

/// System chat message.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SystemChat {
    pub message: Component,
    /// Show above the hotbar.
    pub overlay: bool,
}
packet!(SystemChat, Play, Clientbound, cb::SYSTEM_CHAT);

/// World spawn point.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetDefaultSpawnPosition {
    /// Spawn position.
    pub pos: GlobalPos,
    pub yaw: f32,
    pub pitch: f32,
}
packet!(
    SetDefaultSpawnPosition,
    Play,
    Clientbound,
    cb::SET_DEFAULT_SPAWN_POSITION
);

/// Player ability flags and speeds.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerAbilities {
    /// Invulnerable, flying, can fly and instant build bits.
    pub flags: u8,
    pub fly_speed: f32,
    pub walk_speed: f32,
}
packet!(PlayerAbilities, Play, Clientbound, cb::PLAYER_ABILITIES);

/// Arm swing.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SwingAnimation {
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    /// Hand.
    #[mc(varint)]
    pub hand: i32,
    /// Swing type.
    #[mc(varint)]
    pub kind: i32,
    /// Duration in ticks.
    #[mc(varint)]
    pub duration: i32,
}
packet!(SwingAnimation, Play, Clientbound, cb::SWING_ANIMATION);

/// Keep alive in play.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct KeepAlivePlay {
    /// Id to echo.
    pub id: i64,
}
packet!(KeepAlivePlay, Play, Clientbound, cb::KEEP_ALIVE);

/// Disconnect in play.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DisconnectPlay {
    pub reason: Component,
}
packet!(DisconnectPlay, Play, Clientbound, cb::DISCONNECT);

empty_packet!(
    /// Starts or ends a bundle.
    BundleDelimiter
);
packet!(BundleDelimiter, Play, Clientbound, cb::BUNDLE_DELIMITER);

/// Client confirms a teleport.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AcceptTeleportation {
    /// Teleport id.
    #[mc(varint)]
    pub id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}
packet!(
    AcceptTeleportation,
    Play,
    Serverbound,
    sb::ACCEPT_TELEPORTATION
);

/// Player movement from any of the four move packets.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MovePlayer {
    /// New position if sent.
    pub pos: Option<[f64; 3]>,
    /// New yaw and pitch if sent.
    pub rot: Option<[f32; 2]>,
    /// On ground flag.
    pub on_ground: bool,
    /// Horizontal collision flag.
    pub horizontal_collision: bool,
}

impl MovePlayer {
    fn read(r: &mut &[u8], pos: bool, rot: bool) -> DecodeResult<Self> {
        let pos = if pos {
            Some([f64::decode(r)?, f64::decode(r)?, f64::decode(r)?])
        } else {
            None
        };
        let rot = if rot {
            Some([f32::decode(r)?, f32::decode(r)?])
        } else {
            None
        };
        let flags = u8::decode(r)?;
        Ok(Self {
            pos,
            rot,
            on_ground: flags & 1 != 0,
            horizontal_collision: flags & 2 != 0,
        })
    }

    /// Encodes as the matching serverbound packet with id.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Vec::new();
        let id = match (self.pos.is_some(), self.rot.is_some()) {
            (true, false) => sb::MOVE_PLAYER_POS,
            (true, true) => sb::MOVE_PLAYER_POS_ROT,
            (false, true) => sb::MOVE_PLAYER_ROT,
            (false, false) => sb::MOVE_PLAYER_STATUS_ONLY,
        };
        write_varint(&mut w, id);
        if let Some(p) = self.pos {
            p.iter().for_each(|v| v.encode(&mut w));
        }
        if let Some(r) = self.rot {
            r.iter().for_each(|v| v.encode(&mut w));
        }
        w.push(self.on_ground as u8 | (self.horizontal_collision as u8) << 1);
        w
    }
}

/// Chat message from the client. Signatures are read and ignored.
#[derive(Debug, Clone, PartialEq)]
pub struct Chat {
    /// Message text.
    pub message: String,
    /// Client timestamp in milliseconds.
    pub timestamp: i64,
}

impl Chat {
    fn read(r: &mut &[u8]) -> DecodeResult<Self> {
        let message = read_string(r, 256)?;
        let timestamp = i64::decode(r)?;
        let _salt = i64::decode(r)?;
        if bool::decode(r)? {
            crate::take(r, 256)?;
        }
        let _offset = read_varint(r)?;
        crate::take(r, 3)?;
        let _checksum = u8::decode(r)?;
        Ok(Self { message, timestamp })
    }

    /// Encodes an unsigned chat packet with id.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Vec::new();
        write_varint(&mut w, sb::CHAT);
        self.message.encode(&mut w);
        self.timestamp.encode(&mut w);
        0i64.encode(&mut w);
        false.encode(&mut w);
        write_varint(&mut w, 0);
        w.extend_from_slice(&[0, 0, 0]);
        w.push(0);
        w
    }
}

/// Serverbound play packets the server handles.
#[derive(Debug)]
pub enum Inbound {
    /// Teleport confirm.
    AcceptTeleportation(AcceptTeleportation),
    /// Movement.
    Move(MovePlayer),
    Chat(Chat),
    /// Command without the slash.
    ChatCommand(String),
    /// Client chunk rate.
    ChunkBatchReceived(f32),
    /// Keep alive reply.
    KeepAlive(i64),
    /// Client finished loading.
    PlayerLoaded,
    /// Left click swing.
    Punch,
    /// Sprint, sneak and similar.
    PlayerCommand {
        /// Action id.
        action: i32,
        /// Strength of a riding jump.
        data: i32,
    },
    /// Movement keys.
    PlayerInput(u8),
    /// Settings changed in game.
    ClientInformation(crate::packets::config::ClientInformation),
    /// End of a client tick.
    ClientTickEnd,
    /// Melee attack on an entity.
    Attack(super::Attack),
    /// Use or interact with an entity.
    Interact(super::Interact),
    /// Tab completion request.
    CommandSuggestion(super::CommandSuggestion),
    /// Game mode switcher.
    ChangeGameMode(super::ChangeGameMode),
    /// Plugin channel message.
    CustomPayload(super::CustomPayloadPlayIn),
    /// Flying toggled by the client.
    PlayerAbilities(super::PlayerAbilitiesIn),
    /// Selected hotbar slot.
    SetCarriedItem(super::SetCarriedItem),
    /// Any other packet with its id and body.
    Other(i32, Vec<u8>),
}

// Refuses the body of a packet for later unless it decodes to its end.
fn whole(id: i32, body: &[u8]) -> DecodeResult<()> {
    macro_rules! check {
        ($($packet:ident)*) => {
            match id {
                $(<super::$packet as Packet>::ID => {
                    decode_exact::<super::$packet>(body).map(drop)
                })*
                _ => Ok(()),
            }
        };
    }
    check!(
        BlockEntityTagQuery ChangeDifficultyIn ChatAck ChatCommandSigned ChatSessionUpdate
        ClientCommand ConfigurationAcknowledged ContainerButtonClick ContainerClick
        ContainerCloseIn ContainerSlotStateChanged CookieResponsePlay CustomClickActionPlay
        DebugSubscriptionRequest EditBook EntityTagQuery JigsawGenerate LockDifficulty
        MoveVehicleIn PaddleBoat PickItemFromBlock PickItemFromEntity PingRequestPlay
        PlaceRecipe PlayerAction PongPlay RecipeBookChangeSettings RecipeBookSeenRecipe
        RenameItem ResourcePackPlay SeenAdvancements SelectBundleItem SelectTrade SetBeacon
        SetCommandBlock SetCommandMinecart SetGameRule SetJigsawBlock SetStructureBlock
        SetTestBlock SignUpdate SpectatorAction TeleportToEntity TestInstanceBlockAction
        UseItem UseItemOn
    )
}

impl Inbound {
    /// Decodes a packet body by id.
    pub fn decode(id: i32, body: &[u8]) -> DecodeResult<Self> {
        crate::as_packet(|| Self::read(id, body))
    }

    fn read(id: i32, body: &[u8]) -> DecodeResult<Self> {
        let mut r = body;
        let r = &mut r;
        let v = match id {
            sb::ACCEPT_TELEPORTATION => Self::AcceptTeleportation(AcceptTeleportation::decode(r)?),
            sb::MOVE_PLAYER_POS => Self::Move(MovePlayer::read(r, true, false)?),
            sb::MOVE_PLAYER_POS_ROT => Self::Move(MovePlayer::read(r, true, true)?),
            sb::MOVE_PLAYER_ROT => Self::Move(MovePlayer::read(r, false, true)?),
            sb::MOVE_PLAYER_STATUS_ONLY => Self::Move(MovePlayer::read(r, false, false)?),
            sb::CHAT => Self::Chat(Chat::read(r)?),
            sb::CHAT_COMMAND => Self::ChatCommand(read_string(r, 32767)?),
            sb::CHUNK_BATCH_RECEIVED => Self::ChunkBatchReceived(f32::decode(r)?),
            sb::KEEP_ALIVE => Self::KeepAlive(i64::decode(r)?),
            sb::PLAYER_LOADED => Self::PlayerLoaded,
            sb::PUNCH => Self::Punch,
            sb::PLAYER_COMMAND => {
                let _entity = read_varint(r)?;
                let action = read_varint(r)?;
                let data = read_varint(r)?;
                Self::PlayerCommand { action, data }
            }
            sb::PLAYER_INPUT => Self::PlayerInput(u8::decode(r)?),
            sb::CLIENT_INFORMATION => Self::ClientInformation(decode_exact(body)?),
            sb::CLIENT_TICK_END => Self::ClientTickEnd,
            sb::ATTACK => Self::Attack(super::Attack::decode(r)?),
            sb::INTERACT => Self::Interact(super::Interact::decode(r)?),
            sb::COMMAND_SUGGESTION => Self::CommandSuggestion(super::CommandSuggestion::decode(r)?),
            sb::CHANGE_GAME_MODE => Self::ChangeGameMode(super::ChangeGameMode::decode(r)?),
            sb::CUSTOM_PAYLOAD => Self::CustomPayload(super::CustomPayloadPlayIn::decode(r)?),
            sb::PLAYER_ABILITIES => Self::PlayerAbilities(super::PlayerAbilitiesIn::decode(r)?),
            sb::SET_CARRIED_ITEM => Self::SetCarriedItem(super::SetCarriedItem::decode(r)?),
            other => {
                whole(other, body)?;
                return Ok(Self::Other(other, body.to_vec()));
            }
        };
        if !matches!(v, Self::ClientInformation(_)) && !r.is_empty() {
            return Err(DecodeError::Trailing(r.len()));
        }
        Ok(v)
    }
}

/// Unloads a chunk on the client.
#[derive(Debug, Clone, PartialEq)]
pub struct ForgetLevelChunk {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
}
packet!(ForgetLevelChunk, Play, Clientbound, cb::FORGET_LEVEL_CHUNK);

impl Encode for ForgetLevelChunk {
    fn encode(&self, w: &mut Vec<u8>) {
        ((self.x as u32 as i64) | ((self.z as u32 as i64) << 32)).encode(w);
    }
}

impl Decode for ForgetLevelChunk {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = i64::decode(r)?;
        Ok(Self {
            x: v as i32,
            z: (v >> 32) as i32,
        })
    }
}

fn raw(id: i32, body: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    write_varint(&mut v, id);
    body(&mut v);
    v
}

pub(crate) fn samples(out: &mut Vec<crate::samples::Sample>) {
    use crate::samples::{add, add_raw};
    use crate::types::BlockPos;
    use crate::{Direction::Serverbound, State::Play};
    let id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");
    add(
        out,
        "play/login",
        Login {
            entity_id: 7,
            hardcore: false,
            dimensions: vec!["minecraft:overworld".into()],
            max_players: 20,
            view_distance: 10,
            simulation_distance: 8,
            reduced_debug_info: false,
            show_death_screen: true,
            limited_crafting: false,
            spawn: SpawnInfo {
                dimension_type: 0,
                dimension: "minecraft:overworld".into(),
                game_mode: 1,
                previous_game_mode: 0,
                is_flat: true,
                last_death: Some(GlobalPos {
                    dimension: "minecraft:overworld".into(),
                    pos: BlockPos { x: 1, y: -60, z: 2 },
                }),
                portal_cooldown: 0,
                sea_level: 63,
            },
            online_mode: true,
            enforces_secure_chat: false,
        },
    );
    add(
        out,
        "play/game_event",
        GameEvent {
            event: GameEvent::LEVEL_CHUNKS_LOAD_START,
            param: 0.0,
        },
    );
    add(
        out,
        "play/set_chunk_cache_center",
        SetChunkCacheCenter { x: -3, z: 7 },
    );
    add(
        out,
        "play/set_chunk_cache_radius",
        SetChunkCacheRadius { radius: 10 },
    );
    add(
        out,
        "play/set_simulation_distance",
        SetSimulationDistance { distance: 8 },
    );
    add(out, "play/chunk_batch_start", ChunkBatchStart);
    add(
        out,
        "play/chunk_batch_finished",
        ChunkBatchFinished { size: 9 },
    );
    let mut sections = Vec::new();
    for _ in 0..24 {
        sections.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
    }
    add(
        out,
        "play/level_chunk_with_light",
        LevelChunkWithLight {
            x: 1,
            z: -1,
            heightmaps: [1, 4, 5]
                .map(|k| Heightmap {
                    kind: VarInt(k),
                    data: vec![0; 37],
                })
                .to_vec(),
            sections: ByteArray(sections),
            block_entities: Vec::new(),
            light: LightData {
                sky_mask: BitMask::from_u64(1 << 25),
                empty_sky_mask: BitMask::from_u64(1),
                empty_block_mask: BitMask::low(26),
                sky: vec![ByteArray(vec![0xff; 2048])],
                ..Default::default()
            },
        },
    );
    add(
        out,
        "play/player_position",
        PlayerPosition {
            teleport_id: 5,
            pos: PosMoveRot {
                x: 0.5,
                y: 65.0,
                z: 0.5,
                dx: 0.1,
                dy: 0.0,
                dz: -0.1,
                yaw: 90.0,
                pitch: 10.0,
            },
            relative: relative::YAW | relative::PITCH,
        },
    );
    add(
        out,
        "play/player_info_update",
        PlayerInfoUpdate {
            actions: 0xfd,
            entries: vec![PlayerInfoEntry {
                uuid: id,
                name: "Steve".into(),
                properties: vec![Property {
                    name: "textures".into(),
                    value: "abc".into(),
                    signature: None,
                }],
                game_mode: 1,
                listed: true,
                latency: 25,
                display_name: Some(Component::text("Steve")),
                list_order: 3,
                show_hat: true,
            }],
        },
    );
    add(
        out,
        "play/player_info_remove",
        PlayerInfoRemove { uuids: vec![id] },
    );
    add(
        out,
        "play/add_entity",
        AddEntity {
            id: 42,
            uuid: id,
            kind: 151,
            x: 1.5,
            y: 64.0,
            z: -2.25,
            velocity: LpVec3 {
                x: 0.5,
                y: -0.25,
                z: 0.125,
            },
            pitch: Angle(10),
            yaw: Angle(64),
            head_yaw: Angle(70),
            data: 0,
        },
    );
    add(
        out,
        "play/entity_position_sync",
        EntityPositionSync {
            id: 42,
            x: 1.5,
            y: 64.0,
            z: -2.25,
            yaw: 90.0,
            pitch: 30.0,
            head_yaw: 45.0,
            on_ground: true,
        },
    );
    add(
        out,
        "play/move_entity_pos",
        MoveEntityPos {
            id: 42,
            delta: Delta {
                dx: 100,
                dy: -50,
                dz: 4096,
            },
            on_ground: true,
        },
    );
    add(
        out,
        "play/move_entity_pos_rot",
        MoveEntityPosRot {
            id: 42,
            delta: Delta {
                dx: 1,
                dy: 2,
                dz: 3,
            },
            yaw: Angle(64),
            pitch: Angle(246),
            on_ground: false,
        },
    );
    add(
        out,
        "play/move_entity_rot",
        MoveEntityRot {
            id: 42,
            on_ground: true,
            yaw: Angle(1),
            pitch: Angle(2),
        },
    );
    add(
        out,
        "play/rotate_head",
        RotateHead {
            id: 42,
            head_yaw: Angle(128),
        },
    );
    add(
        out,
        "play/remove_entities",
        RemoveEntities {
            ids: vec![VarInt(1), VarInt(42)],
        },
    );
    add(
        out,
        "play/system_chat",
        SystemChat {
            message: Component::text("hello"),
            overlay: true,
        },
    );
    add(
        out,
        "play/set_default_spawn_position",
        SetDefaultSpawnPosition {
            pos: GlobalPos {
                dimension: "minecraft:overworld".into(),
                pos: BlockPos { x: 0, y: 64, z: 0 },
            },
            yaw: 45.0,
            pitch: 0.0,
        },
    );
    add(
        out,
        "play/player_abilities_out",
        PlayerAbilities {
            flags: 13,
            fly_speed: 0.05,
            walk_speed: 0.1,
        },
    );
    add(
        out,
        "play/swing_animation",
        SwingAnimation {
            id: 42,
            hand: 0,
            kind: 1,
            duration: 6,
        },
    );
    add(out, "play/keep_alive_out", KeepAlivePlay { id: 99 });
    add(
        out,
        "play/disconnect",
        DisconnectPlay {
            reason: Component::text("bye"),
        },
    );
    add(out, "play/bundle_delimiter", BundleDelimiter);
    add(
        out,
        "play/forget_level_chunk",
        ForgetLevelChunk { x: -5, z: 9 },
    );

    add(
        out,
        "play/accept_teleportation",
        AcceptTeleportation {
            id: 5,
            x: 0.5,
            y: 65.0,
            z: 0.5,
            yaw: 90.0,
            pitch: 10.0,
        },
    );
    let moves = [
        (
            "pos",
            MovePlayer {
                pos: Some([1.0, 2.0, 3.0]),
                rot: None,
                on_ground: true,
                horizontal_collision: false,
            },
        ),
        (
            "pos_rot",
            MovePlayer {
                pos: Some([1.0, 2.0, 3.0]),
                rot: Some([90.0, 10.0]),
                on_ground: false,
                horizontal_collision: true,
            },
        ),
        (
            "rot",
            MovePlayer {
                pos: None,
                rot: Some([90.0, 10.0]),
                on_ground: true,
                horizontal_collision: false,
            },
        ),
        (
            "status_only",
            MovePlayer {
                pos: None,
                rot: None,
                on_ground: true,
                horizontal_collision: false,
            },
        ),
    ];
    for (name, m) in moves {
        add_raw(
            out,
            &format!("play/move_player_{name}"),
            Play,
            Serverbound,
            m.to_bytes(),
        );
    }
    add_raw(
        out,
        "play/chat",
        Play,
        Serverbound,
        Chat {
            message: "hi".into(),
            timestamp: 1700000000000,
        }
        .to_bytes(),
    );
    add_raw(
        out,
        "play/chat_command",
        Play,
        Serverbound,
        raw(sb::CHAT_COMMAND, |v| "tps".encode(v)),
    );
    add_raw(
        out,
        "play/chunk_batch_received",
        Play,
        Serverbound,
        raw(sb::CHUNK_BATCH_RECEIVED, |v| 9.5f32.encode(v)),
    );
    add_raw(
        out,
        "play/client_tick_end",
        Play,
        Serverbound,
        raw(sb::CLIENT_TICK_END, |_| {}),
    );
    add_raw(
        out,
        "play/player_loaded",
        Play,
        Serverbound,
        raw(sb::PLAYER_LOADED, |_| {}),
    );
    add_raw(out, "play/punch", Play, Serverbound, raw(sb::PUNCH, |_| {}));
    add_raw(
        out,
        "play/player_command",
        Play,
        Serverbound,
        raw(sb::PLAYER_COMMAND, |v| {
            write_varint(v, 42);
            write_varint(v, 1);
            write_varint(v, 0);
        }),
    );
    add_raw(
        out,
        "play/player_input",
        Play,
        Serverbound,
        raw(sb::PLAYER_INPUT, |v| v.push(17)),
    );
    add_raw(
        out,
        "play/keep_alive_in",
        Play,
        Serverbound,
        raw(sb::KEEP_ALIVE, |v| 99i64.encode(v)),
    );
}
