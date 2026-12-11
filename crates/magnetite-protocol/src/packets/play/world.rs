// Block, chunk, sound and world packets.

use super::LightData;
use crate::samples::{Sample, add};
use crate::types::{BitMask, BlockPos, ByteArray, Particle, SoundDef, SoundEvent, VarInt};
use crate::{
    Decode, DecodeResult, Encode, packet, read_len, read_string, read_varint, read_varlong,
    write_varint, write_varlong,
};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;

/// Three doubles.
#[derive(Debug, Clone, Copy, PartialEq, Default, Encode, Decode)]
pub struct WorldVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Three signed bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Encode, Decode)]
pub struct ByteVec3 {
    pub x: i8,
    pub y: i8,
    pub z: i8,
}

/// Three VarInts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VarVec3 {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Encode for VarVec3 {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.x);
        write_varint(w, self.y);
        write_varint(w, self.z);
    }
}

impl Decode for VarVec3 {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            x: read_varint(r)?,
            y: read_varint(r)?,
            z: read_varint(r)?,
        })
    }
}

/// Packs a section position into one long.
pub fn pack_section_pos(x: i32, y: i32, z: i32) -> i64 {
    ((x as i64 & 0x3F_FFFF) << 42) | (y as i64 & 0xF_FFFF) | ((z as i64 & 0x3F_FFFF) << 20)
}

/// Sound categories in vanilla order, listing every vanilla value.
pub mod sound_source {
    pub const MASTER: i32 = 0;
    pub const MUSIC: i32 = 1;
    pub const RECORDS: i32 = 2;
    pub const WEATHER: i32 = 3;
    pub const BLOCKS: i32 = 4;
    /// Hostile mobs.
    pub const HOSTILE: i32 = 5;
    /// Neutral mobs.
    pub const NEUTRAL: i32 = 6;
    pub const PLAYERS: i32 = 7;
    pub const AMBIENT: i32 = 8;
    /// Voices.
    pub const VOICE: i32 = 9;
    /// User interface.
    pub const UI: i32 = 10;
}

/// Block face ids as used by block packets.
pub mod block_face_id {
    pub const DOWN: i32 = 0;
    pub const UP: i32 = 1;
    pub const NORTH: i32 = 2;
    pub const SOUTH: i32 = 3;
    pub const WEST: i32 = 4;
    pub const EAST: i32 = 5;
}

/// Player action ids, listing every vanilla value.
pub mod player_action_kind {
    /// Start digging.
    pub const START_DESTROY_BLOCK: i32 = 0;
    /// Change digging direction.
    pub const CHANGE_DESTROY_DIRECTION: i32 = 1;
    /// Abort digging.
    pub const ABORT_DESTROY_BLOCK: i32 = 2;
    /// Finish digging.
    pub const STOP_DESTROY_BLOCK: i32 = 3;
    /// Drop the whole stack.
    pub const DROP_ALL_ITEMS: i32 = 4;
    /// Drop one item.
    pub const DROP_ITEM: i32 = 5;
    /// Release the used item.
    pub const RELEASE_USE_ITEM: i32 = 6;
    /// Swap with the offhand.
    pub const SWAP_ITEM_WITH_OFFHAND: i32 = 7;
    /// Stab with a spear.
    pub const STAB: i32 = 8;
}

/// Temporary block shown to one player.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AddTransientBlock {
    /// Position.
    pub pos: BlockPos,
    /// Block state id.
    #[mc(varint)]
    pub state: i32,
}
packet!(
    AddTransientBlock,
    Play,
    Clientbound,
    cb::ADD_TRANSIENT_BLOCK
);

/// Acknowledges block changes up to a sequence.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockChangedAck {
    /// Sequence number.
    #[mc(varint)]
    pub sequence: i32,
}
packet!(BlockChangedAck, Play, Clientbound, cb::BLOCK_CHANGED_ACK);

/// Block break progress.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockDestruction {
    /// Breaker entity id.
    #[mc(varint)]
    pub id: i32,
    /// Position.
    pub pos: BlockPos,
    /// Progress from zero to nine, other values clear it.
    pub progress: u8,
}
packet!(BlockDestruction, Play, Clientbound, cb::BLOCK_DESTRUCTION);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockEntityData {
    /// Position.
    pub pos: BlockPos,
    /// Block entity type id.
    #[mc(varint)]
    pub kind: i32,
    /// Compound data.
    pub tag: Tag,
}
packet!(BlockEntityData, Play, Clientbound, cb::BLOCK_ENTITY_DATA);

/// Block event such as a chest lid.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockEvent {
    /// Position.
    pub pos: BlockPos,
    /// First parameter.
    pub b0: u8,
    /// Second parameter.
    pub b1: u8,
    /// Block id.
    #[mc(varint)]
    pub block: i32,
}
packet!(BlockEvent, Play, Clientbound, cb::BLOCK_EVENT);

/// Single block change.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockUpdate {
    /// Position.
    pub pos: BlockPos,
    /// Block state id.
    #[mc(varint)]
    pub state: i32,
}
packet!(BlockUpdate, Play, Clientbound, cb::BLOCK_UPDATE);

/// Difficulty and lock state.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChangeDifficulty {
    /// Difficulty id from peaceful to hard.
    #[mc(varint)]
    pub difficulty: i32,
    /// Difficulty is locked.
    pub locked: bool,
}
packet!(ChangeDifficulty, Play, Clientbound, cb::CHANGE_DIFFICULTY);

/// Biome data of one chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkBiomeData {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
    /// Biome palettes of all sections.
    pub buffer: ByteArray,
}

impl Encode for ChunkBiomeData {
    fn encode(&self, w: &mut Vec<u8>) {
        let v = (self.x as u32 as i64) | ((self.z as u32 as i64) << 32);
        v.encode(w);
        self.buffer.encode(w);
    }
}

impl Decode for ChunkBiomeData {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = i64::decode(r)?;
        let n = read_len(r, 2_097_152)?;
        let buffer = ByteArray(crate::take(r, n)?.to_vec());
        Ok(Self {
            x: v as i32,
            z: (v >> 32) as i32,
            buffer,
        })
    }
}

/// Biomes for several chunks.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChunksBiomes {
    /// Chunk entries.
    pub chunks: Vec<ChunkBiomeData>,
}
packet!(ChunksBiomes, Play, Clientbound, cb::CHUNKS_BIOMES);

/// Weighted block particle of an explosion.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ExplosionBlockParticle {
    pub particle: Particle,
    pub scaling: f32,
    pub speed: f32,
    #[mc(varint)]
    pub weight: i32,
}

/// Explosion.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Explode {
    pub center: WorldVec3,
    pub radius: f32,
    /// Number of affected blocks.
    pub block_count: i32,
    /// Knockback applied to the receiving player.
    pub player_knockback: Option<WorldVec3>,
    /// Main particle.
    pub particle: Particle,
    pub sound: SoundEvent,
    pub block_particles: Vec<ExplosionBlockParticle>,
    /// Play the sound.
    pub play_sound: bool,
}
packet!(Explode, Play, Clientbound, cb::EXPLODE);

/// World border setup.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct InitializeBorder {
    pub center_x: f64,
    pub center_z: f64,
    /// Current size.
    pub old_size: f64,
    /// Target size.
    pub new_size: f64,
    /// Milliseconds to reach the target size.
    #[mc(varlong)]
    pub lerp_time: i64,
    #[mc(varint)]
    pub absolute_max_size: i32,
    /// Warning distance in blocks.
    #[mc(varint)]
    pub warning_blocks: i32,
    /// Warning time in seconds.
    #[mc(varint)]
    pub warning_time: i32,
}
packet!(InitializeBorder, Play, Clientbound, cb::INITIALIZE_BORDER);

/// World event such as a sound or particles.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LevelEvent {
    /// Event type.
    pub kind: i32,
    /// Position.
    pub pos: BlockPos,
    /// Event data.
    pub data: i32,
    /// Heard from any distance.
    pub global: bool,
}
packet!(LevelEvent, Play, Clientbound, cb::LEVEL_EVENT);

/// Spawns particles.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LevelParticles {
    pub particle: Particle,
    /// Ignore the particle limiter.
    pub override_limiter: bool,
    /// Show at any distance.
    pub always_show: bool,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// X spread.
    pub x_dist: f32,
    /// Y spread.
    pub y_dist: f32,
    /// Z spread.
    pub z_dist: f32,
    pub x_max_speed: f32,
    pub y_max_speed: f32,
    pub z_max_speed: f32,
    /// Particle count.
    #[mc(varint)]
    pub count: i32,
    /// Randomization, zero default, one alternative, two alternative with speed.
    #[mc(varint)]
    pub randomization: i32,
}
packet!(LevelParticles, Play, Clientbound, cb::LEVEL_PARTICLES);

/// Light update of one chunk.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LightUpdate {
    /// Chunk X.
    #[mc(varint)]
    pub x: i32,
    /// Chunk Z.
    #[mc(varint)]
    pub z: i32,
    /// Light data.
    pub light: LightData,
}
packet!(LightUpdate, Play, Clientbound, cb::LIGHT_UPDATE);

/// Opens the sign editor.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct OpenSignEditor {
    /// Position.
    pub pos: BlockPos,
    /// Side id, zero back and one front.
    #[mc(varint)]
    pub side: i32,
}
packet!(OpenSignEditor, Play, Clientbound, cb::OPEN_SIGN_EDITOR);

/// One changed block inside a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionBlockChange {
    /// Packed local position from x shifted 8, z shifted 4 and y.
    pub local: u16,
    /// Block state id.
    pub state: i32,
}

impl Encode for SectionBlockChange {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varlong(w, (self.state as i64) << 12 | (self.local & 0xFFF) as i64);
    }
}

impl Decode for SectionBlockChange {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = read_varlong(r)?;
        Ok(Self {
            local: (v & 0xFFF) as u16,
            state: (v >> 12) as i32,
        })
    }
}

/// Several block changes in one section.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SectionBlocksUpdate {
    /// Packed section position.
    pub section: i64,
    pub changes: Vec<SectionBlockChange>,
}
packet!(
    SectionBlocksUpdate,
    Play,
    Clientbound,
    cb::SECTION_BLOCKS_UPDATE
);

/// Border center.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBorderCenter {
    pub x: f64,
    pub z: f64,
}
packet!(SetBorderCenter, Play, Clientbound, cb::SET_BORDER_CENTER);

/// Border size change over time.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBorderLerpSize {
    /// Current size.
    pub old_size: f64,
    /// Target size.
    pub new_size: f64,
    /// Milliseconds.
    #[mc(varlong)]
    pub lerp_time: i64,
}
packet!(
    SetBorderLerpSize,
    Play,
    Clientbound,
    cb::SET_BORDER_LERP_SIZE
);

/// Border size.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBorderSize {
    pub size: f64,
}
packet!(SetBorderSize, Play, Clientbound, cb::SET_BORDER_SIZE);

/// Border warning time.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBorderWarningDelay {
    /// Seconds.
    #[mc(varint)]
    pub delay: i32,
}
packet!(
    SetBorderWarningDelay,
    Play,
    Clientbound,
    cb::SET_BORDER_WARNING_DELAY
);

/// Border warning distance.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBorderWarningDistance {
    /// Blocks.
    #[mc(varint)]
    pub distance: i32,
}
packet!(
    SetBorderWarningDistance,
    Play,
    Clientbound,
    cb::SET_BORDER_WARNING_DISTANCE
);

/// State of one world clock.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ClockUpdate {
    /// World clock registry id.
    #[mc(varint)]
    pub clock: i32,
    #[mc(varlong)]
    pub total_ticks: i64,
    pub partial_tick: f32,
    pub rate: f32,
}

/// Game time and clock states.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetTime {
    pub game_time: i64,
    /// Clock updates.
    pub clocks: Vec<ClockUpdate>,
}
packet!(SetTime, Play, Clientbound, cb::SET_TIME);

/// Sound at a position.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Sound {
    pub sound: SoundEvent,
    /// Sound source id.
    #[mc(varint)]
    pub source: i32,
    /// X times eight.
    pub x: i32,
    /// Y times eight.
    pub y: i32,
    /// Z times eight.
    pub z: i32,
    pub volume: f32,
    pub pitch: f32,
    /// Random seed.
    pub seed: i64,
}
packet!(Sound, Play, Clientbound, cb::SOUND);

/// Sound following an entity.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SoundEntity {
    pub sound: SoundEvent,
    /// Sound source id.
    #[mc(varint)]
    pub source: i32,
    /// Entity id.
    #[mc(varint)]
    pub id: i32,
    pub volume: f32,
    pub pitch: f32,
    /// Random seed.
    pub seed: i64,
}
packet!(SoundEntity, Play, Clientbound, cb::SOUND_ENTITY);

/// Stops sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct StopSound {
    /// Sound source id.
    pub source: Option<i32>,
    /// Sound name.
    pub name: Option<String>,
}

impl Encode for StopSound {
    fn encode(&self, w: &mut Vec<u8>) {
        w.push(self.source.is_some() as u8 | (self.name.is_some() as u8) << 1);
        if let Some(s) = self.source {
            write_varint(w, s);
        }
        if let Some(n) = &self.name {
            n.encode(w);
        }
    }
}

impl Decode for StopSound {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let flags = u8::decode(r)?;
        let source = if flags & 1 != 0 {
            Some(read_varint(r)?)
        } else {
            None
        };
        let name = if flags & 2 != 0 {
            Some(String::decode(r)?)
        } else {
            None
        };
        Ok(Self { source, name })
    }
}
packet!(StopSound, Play, Clientbound, cb::STOP_SOUND);

/// Reply to a tag query.
#[derive(Debug, Clone, PartialEq)]
pub struct TagQuery {
    pub transaction_id: i32,
    /// Compound data or nothing.
    pub tag: Option<Tag>,
}

impl Encode for TagQuery {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.transaction_id);
        magnetite_nbt::write_network(w, self.tag.as_ref());
    }
}

impl Decode for TagQuery {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            transaction_id: read_varint(r)?,
            tag: magnetite_nbt::read_network(r)?,
        })
    }
}
packet!(TagQuery, Play, Clientbound, cb::TAG_QUERY);

/// Tick rate and freeze state.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TickingState {
    /// Ticks per second.
    pub tick_rate: f32,
    pub frozen: bool,
}
packet!(TickingState, Play, Clientbound, cb::TICKING_STATE);

/// Frozen ticks to run.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TickingStep {
    #[mc(varint)]
    pub steps: i32,
}
packet!(TickingStep, Play, Clientbound, cb::TICKING_STEP);

/// Asks for block entity data.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BlockEntityTagQuery {
    #[mc(varint)]
    pub transaction_id: i32,
    /// Position.
    pub pos: BlockPos,
}
packet!(
    BlockEntityTagQuery,
    Play,
    Serverbound,
    sb::BLOCK_ENTITY_TAG_QUERY
);

/// Changes the difficulty.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChangeDifficultyIn {
    /// Difficulty id.
    #[mc(varint)]
    pub difficulty: i32,
}
packet!(ChangeDifficultyIn, Play, Serverbound, sb::CHANGE_DIFFICULTY);

/// Generates jigsaw structure levels.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct JigsawGenerate {
    /// Position.
    pub pos: BlockPos,
    #[mc(varint)]
    pub levels: i32,
    /// Keep jigsaw blocks.
    pub keep_jigsaws: bool,
}
packet!(JigsawGenerate, Play, Serverbound, sb::JIGSAW_GENERATE);

/// Locks the difficulty.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LockDifficulty {
    pub locked: bool,
}
packet!(LockDifficulty, Play, Serverbound, sb::LOCK_DIFFICULTY);

/// Digging and item actions on a block.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerAction {
    /// Action id.
    #[mc(varint)]
    pub action: i32,
    /// Position.
    pub pos: BlockPos,
    /// Face id.
    pub face: u8,
    /// Sequence number.
    #[mc(varint)]
    pub sequence: i32,
}
packet!(PlayerAction, Play, Serverbound, sb::PLAYER_ACTION);

/// Beacon effects.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetBeacon {
    /// Primary mob effect id.
    pub primary: Option<VarInt>,
    /// Secondary mob effect id.
    pub secondary: Option<VarInt>,
}
packet!(SetBeacon, Play, Serverbound, sb::SET_BEACON);

/// Command block settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCommandBlock {
    /// Position.
    pub pos: BlockPos,
    pub command: String,
    /// Mode id, sequence auto or redstone.
    #[mc(varint)]
    pub mode: i32,
    /// Flags, one track output, two conditional, four automatic.
    pub flags: u8,
}
packet!(SetCommandBlock, Play, Serverbound, sb::SET_COMMAND_BLOCK);

/// Command minecart settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetCommandMinecart {
    /// Entity id.
    #[mc(varint)]
    pub entity: i32,
    pub command: String,
    pub track_output: bool,
}
packet!(
    SetCommandMinecart,
    Play,
    Serverbound,
    sb::SET_COMMAND_MINECART
);

/// Jigsaw block settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetJigsawBlock {
    /// Position.
    pub pos: BlockPos,
    pub name: String,
    pub target: String,
    pub pool: String,
    pub final_state: String,
    /// Joint name, rollable or aligned.
    pub joint: String,
    #[mc(varint)]
    pub selection_priority: i32,
    #[mc(varint)]
    pub placement_priority: i32,
}
packet!(SetJigsawBlock, Play, Serverbound, sb::SET_JIGSAW_BLOCK);

/// Structure block settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetStructureBlock {
    /// Position.
    pub pos: BlockPos,
    /// Update type id.
    #[mc(varint)]
    pub update_type: i32,
    /// Mode id.
    #[mc(varint)]
    pub mode: i32,
    /// Structure name.
    pub name: String,
    pub offset: ByteVec3,
    pub size: ByteVec3,
    /// Mirror id.
    #[mc(varint)]
    pub mirror: i32,
    /// Rotation id.
    #[mc(varint)]
    pub rotation: i32,
    /// Metadata.
    #[mc(max = 128)]
    pub data: String,
    pub integrity: f32,
    #[mc(varlong)]
    pub seed: i64,
    /// Flags, one ignore entities, two show air, four show box, eight strict.
    pub flags: u8,
}
packet!(
    SetStructureBlock,
    Play,
    Serverbound,
    sb::SET_STRUCTURE_BLOCK
);

/// Test block settings.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetTestBlock {
    /// Position.
    pub pos: BlockPos,
    /// Mode id.
    #[mc(varint)]
    pub mode: i32,
    pub message: String,
}
packet!(SetTestBlock, Play, Serverbound, sb::SET_TEST_BLOCK);

/// Edited sign text.
#[derive(Debug, Clone, PartialEq)]
pub struct SignUpdate {
    /// Position.
    pub pos: BlockPos,
    /// Four lines.
    pub lines: [String; 4],
    /// Side id, zero back and one front.
    pub side: i32,
}

impl Encode for SignUpdate {
    fn encode(&self, w: &mut Vec<u8>) {
        self.pos.encode(w);
        self.lines.iter().for_each(|l| l.encode(w));
        write_varint(w, self.side);
    }
}

impl Decode for SignUpdate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let pos = BlockPos::decode(r)?;
        let mut lines: [String; 4] = Default::default();
        for l in &mut lines {
            *l = read_string(r, 384)?;
        }
        Ok(Self {
            pos,
            lines,
            side: read_varint(r)?,
        })
    }
}
packet!(SignUpdate, Play, Serverbound, sb::SIGN_UPDATE);

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TestInstanceData {
    /// Test id.
    pub test: Option<String>,
    pub size: VarVec3,
    /// Rotation id.
    #[mc(varint)]
    pub rotation: i32,
    pub ignore_entities: bool,
    /// Status id, cleared running or finished.
    #[mc(varint)]
    pub status: i32,
    pub error_message: Option<Component>,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TestInstanceBlockAction {
    /// Position.
    pub pos: BlockPos,
    /// Action id from init to run.
    #[mc(varint)]
    pub action: i32,
    pub data: TestInstanceData,
}
packet!(
    TestInstanceBlockAction,
    Play,
    Serverbound,
    sb::TEST_INSTANCE_BLOCK_ACTION
);

/// Uses an item on a block.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UseItemOn {
    /// Hand id.
    #[mc(varint)]
    pub hand: i32,
    /// Block position.
    pub pos: BlockPos,
    /// Face id.
    #[mc(varint)]
    pub face: i32,
    /// Click offset X.
    pub click_x: f32,
    /// Click offset Y.
    pub click_y: f32,
    /// Click offset Z.
    pub click_z: f32,
    /// Inside the block.
    pub inside: bool,
    /// Hit the world border.
    pub world_border: bool,
    /// Sequence number.
    #[mc(varint)]
    pub sequence: i32,
}
packet!(UseItemOn, Play, Serverbound, sb::USE_ITEM_ON);

fn sound(name: &str) -> SoundEvent {
    SoundEvent::Reference(magnetite_data::registries::SOUND_EVENT.id(name).unwrap() as i32)
}

fn particle(name: &str) -> Particle {
    Particle::simple(magnetite_data::registries::PARTICLE_TYPE.id(name).unwrap() as i32)
}

fn state(name: &str) -> i32 {
    magnetite_data::blocks::default_state(name).unwrap() as i32
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let pos = BlockPos {
        x: 10,
        y: 64,
        z: -20,
    };
    let stone = state("stone");
    add(
        out,
        "play/add_transient_block",
        AddTransientBlock { pos, state: stone },
    );
    add(
        out,
        "play/block_changed_ack",
        BlockChangedAck { sequence: 12 },
    );
    add(
        out,
        "play/block_destruction",
        BlockDestruction {
            id: 42,
            pos,
            progress: 5,
        },
    );
    let sign = magnetite_data::registries::BLOCK_ENTITY_TYPE
        .id("minecraft:sign")
        .unwrap() as i32;
    let mut c = Compound::new();
    c.insert("is_waxed".into(), Tag::Byte(0));
    add(
        out,
        "play/block_entity_data",
        BlockEntityData {
            pos,
            kind: sign,
            tag: Tag::Compound(c),
        },
    );
    let chest = magnetite_data::registries::BLOCK
        .id("minecraft:chest")
        .unwrap() as i32;
    add(
        out,
        "play/block_event",
        BlockEvent {
            pos,
            b0: 1,
            b1: 1,
            block: chest,
        },
    );
    add(out, "play/block_update", BlockUpdate { pos, state: stone });
    add(
        out,
        "play/change_difficulty",
        ChangeDifficulty {
            difficulty: 2,
            locked: true,
        },
    );
    add(
        out,
        "play/chunks_biomes",
        ChunksBiomes {
            chunks: vec![
                ChunkBiomeData {
                    x: -2,
                    z: 5,
                    buffer: ByteArray([0, 1].repeat(24)),
                },
                ChunkBiomeData {
                    x: 0,
                    z: 0,
                    buffer: ByteArray([0, 0].repeat(24)),
                },
            ],
        },
    );
    add(
        out,
        "play/chunks_biomes_empty",
        ChunksBiomes { chunks: vec![] },
    );
    let explode = Explode {
        center: WorldVec3 {
            x: 1.5,
            y: 70.0,
            z: -3.5,
        },
        radius: 4.0,
        block_count: 12,
        player_knockback: None,
        particle: particle("minecraft:explosion"),
        sound: sound("minecraft:entity.generic.explode"),
        block_particles: vec![],
        play_sound: true,
    };
    add(out, "play/explode", explode.clone());
    add(
        out,
        "play/explode_full",
        Explode {
            player_knockback: Some(WorldVec3 {
                x: 0.5,
                y: 0.25,
                z: -0.5,
            }),
            sound: SoundEvent::Direct(SoundDef {
                id: "minecraft:entity.generic.explode".into(),
                fixed_range: Some(16.0),
            }),
            block_particles: vec![
                ExplosionBlockParticle {
                    particle: particle("minecraft:poof"),
                    scaling: 1.0,
                    speed: 0.5,
                    weight: 3,
                },
                ExplosionBlockParticle {
                    particle: particle("minecraft:smoke"),
                    scaling: 0.5,
                    speed: 1.0,
                    weight: 1,
                },
            ],
            ..explode
        },
    );
    add(
        out,
        "play/initialize_border",
        InitializeBorder {
            center_x: 0.0,
            center_z: 0.0,
            old_size: 60_000_000.0,
            new_size: 100.0,
            lerp_time: 5000,
            absolute_max_size: 29_999_984,
            warning_blocks: 5,
            warning_time: 15,
        },
    );
    add(
        out,
        "play/level_event",
        LevelEvent {
            kind: 1010,
            pos,
            data: 0,
            global: false,
        },
    );
    let lp = LevelParticles {
        particle: particle("minecraft:flame"),
        override_limiter: false,
        always_show: true,
        x: 1.5,
        y: 65.0,
        z: 2.5,
        x_dist: 0.1,
        y_dist: 0.2,
        z_dist: 0.3,
        x_max_speed: 0.01,
        y_max_speed: 0.02,
        z_max_speed: 0.03,
        count: 10,
        randomization: 0,
    };
    add(out, "play/level_particles", lp.clone());
    add(
        out,
        "play/level_particles_alt",
        LevelParticles {
            randomization: 2,
            ..lp
        },
    );
    add(
        out,
        "play/light_update",
        LightUpdate {
            x: -4,
            z: 9,
            light: LightData {
                sky_mask: BitMask::from_u64(0b110),
                empty_block_mask: BitMask::from_u64(1),
                sky: vec![ByteArray(vec![0xff; 2048]), ByteArray(vec![0x0f; 2048])],
                ..Default::default()
            },
        },
    );
    add(
        out,
        "play/open_sign_editor",
        OpenSignEditor { pos, side: 1 },
    );
    add(
        out,
        "play/section_blocks_update",
        SectionBlocksUpdate {
            section: pack_section_pos(0, 4, -2),
            changes: vec![
                SectionBlockChange {
                    local: 0x123,
                    state: stone,
                },
                SectionBlockChange {
                    local: 0xfff,
                    state: 0,
                },
            ],
        },
    );
    add(
        out,
        "play/set_border_center",
        SetBorderCenter { x: 100.5, z: -50.5 },
    );
    add(
        out,
        "play/set_border_lerp_size",
        SetBorderLerpSize {
            old_size: 100.0,
            new_size: 50.0,
            lerp_time: 100_000,
        },
    );
    add(out, "play/set_border_size", SetBorderSize { size: 1000.0 });
    add(
        out,
        "play/set_border_warning_delay",
        SetBorderWarningDelay { delay: 15 },
    );
    add(
        out,
        "play/set_border_warning_distance",
        SetBorderWarningDistance { distance: 5 },
    );
    let clock = magnetite_data::network::registry("minecraft:world_clock")
        .unwrap()
        .id_of("minecraft:overworld")
        .unwrap() as i32;
    add(
        out,
        "play/set_time",
        SetTime {
            game_time: 123_456,
            clocks: vec![ClockUpdate {
                clock,
                total_ticks: 6000,
                partial_tick: 0.5,
                rate: 1.0,
            }],
        },
    );
    add(
        out,
        "play/set_time_empty",
        SetTime {
            game_time: 0,
            clocks: vec![],
        },
    );
    let snd = Sound {
        sound: sound("minecraft:entity.player.levelup"),
        source: sound_source::PLAYERS,
        x: 80,
        y: 520,
        z: -160,
        volume: 1.0,
        pitch: 1.5,
        seed: 987_654_321,
    };
    add(out, "play/sound", snd.clone());
    add(
        out,
        "play/sound_inline",
        Sound {
            sound: SoundEvent::Direct(SoundDef {
                id: "minecraft:custom.sound".into(),
                fixed_range: None,
            }),
            ..snd
        },
    );
    add(
        out,
        "play/sound_entity",
        SoundEntity {
            sound: sound("minecraft:entity.player.levelup"),
            source: sound_source::NEUTRAL,
            id: 42,
            volume: 0.5,
            pitch: 1.0,
            seed: -5,
        },
    );
    add(
        out,
        "play/stop_sound_all",
        StopSound {
            source: None,
            name: None,
        },
    );
    add(
        out,
        "play/stop_sound_source",
        StopSound {
            source: Some(sound_source::MUSIC),
            name: None,
        },
    );
    add(
        out,
        "play/stop_sound_name",
        StopSound {
            source: None,
            name: Some("minecraft:entity.player.levelup".into()),
        },
    );
    add(
        out,
        "play/stop_sound_both",
        StopSound {
            source: Some(sound_source::BLOCKS),
            name: Some("minecraft:block.stone.break".into()),
        },
    );
    let mut c = Compound::new();
    c.insert("id".into(), Tag::String("minecraft:chest".into()));
    add(
        out,
        "play/tag_query",
        TagQuery {
            transaction_id: 3,
            tag: Some(Tag::Compound(c)),
        },
    );
    add(
        out,
        "play/tag_query_none",
        TagQuery {
            transaction_id: 4,
            tag: None,
        },
    );
    add(
        out,
        "play/ticking_state",
        TickingState {
            tick_rate: 20.0,
            frozen: false,
        },
    );
    add(out, "play/ticking_step", TickingStep { steps: 5 });

    add(
        out,
        "play/block_entity_tag_query",
        BlockEntityTagQuery {
            transaction_id: 7,
            pos,
        },
    );
    add(
        out,
        "play/change_difficulty_in",
        ChangeDifficultyIn { difficulty: 3 },
    );
    add(
        out,
        "play/jigsaw_generate",
        JigsawGenerate {
            pos,
            levels: 7,
            keep_jigsaws: true,
        },
    );
    add(out, "play/lock_difficulty", LockDifficulty { locked: true });
    add(
        out,
        "play/player_action",
        PlayerAction {
            action: player_action_kind::START_DESTROY_BLOCK,
            pos,
            face: block_face_id::UP as u8,
            sequence: 1,
        },
    );
    add(
        out,
        "play/player_action_drop",
        PlayerAction {
            action: player_action_kind::DROP_ITEM,
            pos: BlockPos::default(),
            face: block_face_id::DOWN as u8,
            sequence: 0,
        },
    );
    let speed = magnetite_data::registries::MOB_EFFECT
        .id("minecraft:speed")
        .unwrap() as i32;
    let haste = magnetite_data::registries::MOB_EFFECT
        .id("minecraft:haste")
        .unwrap() as i32;
    add(
        out,
        "play/set_beacon",
        SetBeacon {
            primary: Some(VarInt(speed)),
            secondary: Some(VarInt(haste)),
        },
    );
    add(
        out,
        "play/set_beacon_none",
        SetBeacon {
            primary: None,
            secondary: None,
        },
    );
    add(
        out,
        "play/set_command_block",
        SetCommandBlock {
            pos,
            command: "say hi".into(),
            mode: 1,
            flags: 5,
        },
    );
    add(
        out,
        "play/set_command_minecart",
        SetCommandMinecart {
            entity: 42,
            command: "say hi".into(),
            track_output: true,
        },
    );
    add(
        out,
        "play/set_jigsaw_block",
        SetJigsawBlock {
            pos,
            name: "minecraft:empty".into(),
            target: "minecraft:empty".into(),
            pool: "minecraft:village/plains/houses".into(),
            final_state: "minecraft:air".into(),
            joint: "rollable".into(),
            selection_priority: 2,
            placement_priority: -1,
        },
    );
    add(
        out,
        "play/set_structure_block",
        SetStructureBlock {
            pos,
            update_type: 1,
            mode: 0,
            name: "minecraft:house".into(),
            offset: ByteVec3 { x: -3, y: 0, z: 4 },
            size: ByteVec3 { x: 10, y: 8, z: 12 },
            mirror: 1,
            rotation: 2,
            data: "".into(),
            integrity: 0.75,
            seed: 123_456_789,
            flags: 3,
        },
    );
    add(
        out,
        "play/set_test_block",
        SetTestBlock {
            pos,
            mode: 1,
            message: "hello".into(),
        },
    );
    add(
        out,
        "play/sign_update",
        SignUpdate {
            pos,
            lines: ["a".into(), "b".into(), "".into(), "d".into()],
            side: 1,
        },
    );
    add(
        out,
        "play/test_instance_block_action",
        TestInstanceBlockAction {
            pos,
            action: 2,
            data: TestInstanceData {
                test: Some("minecraft:example".into()),
                size: VarVec3 { x: 5, y: 5, z: 5 },
                rotation: 1,
                ignore_entities: false,
                status: 0,
                error_message: None,
            },
        },
    );
    add(
        out,
        "play/test_instance_block_action_err",
        TestInstanceBlockAction {
            pos,
            action: 6,
            data: TestInstanceData {
                test: None,
                size: VarVec3 { x: 1, y: 2, z: 3 },
                rotation: 0,
                ignore_entities: true,
                status: 2,
                error_message: Some(Component::text("failed")),
            },
        },
    );
    add(
        out,
        "play/use_item_on",
        UseItemOn {
            hand: 0,
            pos,
            face: block_face_id::UP,
            click_x: 0.5,
            click_y: 1.0,
            click_z: 0.25,
            inside: false,
            world_border: false,
            sequence: 9,
        },
    );
    add(
        out,
        "play/use_item_on_offhand",
        UseItemOn {
            hand: 1,
            pos,
            face: block_face_id::EAST,
            click_x: 0.0,
            click_y: 0.5,
            click_z: 1.0,
            inside: true,
            world_border: true,
            sequence: 10,
        },
    );
}
