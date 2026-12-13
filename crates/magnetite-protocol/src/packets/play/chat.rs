// Chat, commands, titles, boss bars, scoreboards and tab list packets.

use crate::samples::{Sample, add};
use crate::types::command::*;
use crate::types::{ByteArray, Holder, VarInt};
use crate::{
    Decode, DecodeError, DecodeResult, Encode, packet, read_bytes, read_len, read_varint, take,
    write_bytes, write_varint,
};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_nbt::Tag;
use magnetite_text::Component;
use uuid::Uuid;

/// Length of a message signature.
pub const SIGNATURE_BYTES: usize = 256;

/// Message signature of fixed length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSignature(pub [u8; SIGNATURE_BYTES]);

impl Encode for MessageSignature {
    fn encode(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&self.0);
    }
}

impl Decode for MessageSignature {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self(take(r, SIGNATURE_BYTES)?.try_into().unwrap()))
    }
}

/// Signature sent as a cache id or in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackedSignature {
    /// Index into the signature cache.
    Cached(i32),
    /// Full signature.
    Full(Box<MessageSignature>),
}

impl Encode for PackedSignature {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Cached(id) => write_varint(w, id + 1),
            Self::Full(sig) => {
                write_varint(w, 0);
                sig.encode(w);
            }
        }
    }
}

impl Decode for PackedSignature {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::Full(Box::new(MessageSignature::decode(r)?))),
            n => Ok(Self::Cached(n - 1)),
        }
    }
}

/// Packed list of last seen signatures with at most twenty entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackedLastSeen(pub Vec<PackedSignature>);

impl Encode for PackedLastSeen {
    fn encode(&self, w: &mut Vec<u8>) {
        self.0.encode(w);
    }
}

impl Decode for PackedLastSeen {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let n = read_len(r, 20)?;
        (0..n)
            .map(|_| PackedSignature::decode(r))
            .collect::<DecodeResult<_>>()
            .map(Self)
    }
}

/// Signed message body in packed form.
#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
pub struct PackedMessageBody {
    /// Message text.
    #[mc(max = 256)]
    pub content: String,
    /// Timestamp in epoch milliseconds.
    pub timestamp: i64,
    pub salt: i64,
    /// Last seen messages.
    pub last_seen: PackedLastSeen,
}

/// Which parts of a message the filter hides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatFilterMask {
    /// Nothing hidden.
    PassThrough,
    /// Everything hidden.
    FullyFiltered,
    /// Hidden characters as little endian bit set bytes.
    Partial(Vec<u8>),
}

impl Encode for ChatFilterMask {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::PassThrough => write_varint(w, 0),
            Self::FullyFiltered => write_varint(w, 1),
            Self::Partial(bits) => {
                write_varint(w, 2);
                // Java bit sets drop trailing zero bytes.
                let n = bits.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
                write_bytes(w, &bits[..n]);
            }
        }
    }
}

impl Decode for ChatFilterMask {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            1 => Ok(Self::FullyFiltered),
            2 => Ok(Self::Partial(read_bytes(r, r.len())?)),
            _ => Ok(Self::PassThrough),
        }
    }
}

/// Acknowledgement of received messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSeenUpdate {
    /// Offset of acknowledged messages.
    pub offset: i32,
    /// Twenty acknowledged bits, lowest bit first.
    pub acknowledged: u32,
    /// Checksum of the last seen list or zero to skip.
    pub checksum: i8,
}

impl Encode for LastSeenUpdate {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.offset);
        w.extend_from_slice(&self.acknowledged.to_le_bytes()[..3]);
        self.checksum.encode(w);
    }
}

impl Decode for LastSeenUpdate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let offset = read_varint(r)?;
        let b = take(r, 3)?;
        let acknowledged = u32::from_le_bytes([b[0], b[1], b[2], 0]);
        if acknowledged >> 20 != 0 {
            return Err(DecodeError::Invalid("acknowledged bits"));
        }
        Ok(Self {
            offset,
            acknowledged,
            checksum: i8::decode(r)?,
        })
    }
}

/// Chat decoration parameter ids.
pub mod chat_param {
    /// Sender name.
    pub const SENDER: i32 = 0;
    /// Target name.
    pub const TARGET: i32 = 1;
    /// Message content.
    pub const CONTENT: i32 = 2;
}

/// How a chat message is formatted.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatDecoration {
    pub translation_key: String,
    /// Parameter ids in order.
    pub parameters: Vec<VarInt>,
    /// Style as an NBT compound.
    pub style: Tag,
}

impl Encode for ChatDecoration {
    fn encode(&self, w: &mut Vec<u8>) {
        self.translation_key.encode(w);
        self.parameters.encode(w);
        self.style.encode(w);
    }
}

impl Decode for ChatDecoration {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            translation_key: String::decode(r)?,
            parameters: Vec::decode(r)?,
            style: Tag::decode(r)?,
        })
    }
}

/// Inline chat type definition.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChatTypeDef {
    /// Chat decoration.
    pub chat: ChatDecoration,
    /// Narration decoration.
    pub narration: ChatDecoration,
}

/// Chat type bound to a sender and optional target.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct BoundChatType {
    /// Chat type registry reference or inline value.
    pub chat_type: Holder<ChatTypeDef>,
    /// Sender name.
    pub name: Component,
    pub target_name: Option<Component>,
}

/// Number format of a score.
#[derive(Debug, Clone, PartialEq)]
pub enum ScoreNumberFormat {
    /// Score is hidden.
    Blank,
    /// Score is styled with an NBT compound.
    Styled(Tag),
    /// Score is replaced by fixed text.
    Fixed(Component),
}

impl Encode for ScoreNumberFormat {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Blank => write_varint(w, 0),
            Self::Styled(style) => {
                write_varint(w, 1);
                style.encode(w);
            }
            Self::Fixed(c) => {
                write_varint(w, 2);
                c.encode(w);
            }
        }
    }
}

impl Decode for ScoreNumberFormat {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::Blank),
            1 => Ok(Self::Styled(Tag::decode(r)?)),
            2 => Ok(Self::Fixed(Component::decode(r)?)),
            _ => Err(DecodeError::Invalid("number format")),
        }
    }
}

/// One boss bar operation, its color and overlay ids being the vanilla enum ordinals.
#[derive(Debug, Clone, PartialEq)]
pub enum BossEventOp {
    /// Adds a bar.
    Add {
        /// Title.
        name: Component,
        /// Progress from zero to one.
        progress: f32,
        /// Color ordinal.
        color: i32,
        /// Overlay ordinal.
        overlay: i32,
        /// Flag bits for darken, music and fog.
        flags: u8,
    },
    /// Removes the bar.
    Remove,
    /// Sets progress.
    UpdateProgress(f32),
    /// Sets the title.
    UpdateName(Component),
    /// Sets color and overlay.
    UpdateStyle {
        /// Color ordinal.
        color: i32,
        /// Overlay ordinal.
        overlay: i32,
    },
    /// Sets flag bits.
    UpdateProperties(u8),
}

/// Boss bar update.
#[derive(Debug, Clone, PartialEq)]
pub struct BossEvent {
    /// Bar id.
    pub id: Uuid,
    /// Operation.
    pub op: BossEventOp,
}
packet!(BossEvent, Play, Clientbound, cb::BOSS_EVENT);

impl Encode for BossEvent {
    fn encode(&self, w: &mut Vec<u8>) {
        self.id.encode(w);
        match &self.op {
            BossEventOp::Add {
                name,
                progress,
                color,
                overlay,
                flags,
            } => {
                write_varint(w, 0);
                name.encode(w);
                progress.encode(w);
                write_varint(w, *color);
                write_varint(w, *overlay);
                flags.encode(w);
            }
            BossEventOp::Remove => write_varint(w, 1),
            BossEventOp::UpdateProgress(p) => {
                write_varint(w, 2);
                p.encode(w);
            }
            BossEventOp::UpdateName(n) => {
                write_varint(w, 3);
                n.encode(w);
            }
            BossEventOp::UpdateStyle { color, overlay } => {
                write_varint(w, 4);
                write_varint(w, *color);
                write_varint(w, *overlay);
            }
            BossEventOp::UpdateProperties(f) => {
                write_varint(w, 5);
                f.encode(w);
            }
        }
    }
}

impl Decode for BossEvent {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = Uuid::decode(r)?;
        let op = match read_varint(r)? {
            0 => BossEventOp::Add {
                name: Component::decode(r)?,
                progress: f32::decode(r)?,
                color: read_varint(r)?,
                overlay: read_varint(r)?,
                flags: u8::decode(r)?,
            },
            1 => BossEventOp::Remove,
            2 => BossEventOp::UpdateProgress(f32::decode(r)?),
            3 => BossEventOp::UpdateName(Component::decode(r)?),
            4 => BossEventOp::UpdateStyle {
                color: read_varint(r)?,
                overlay: read_varint(r)?,
            },
            5 => BossEventOp::UpdateProperties(u8::decode(r)?),
            _ => return Err(DecodeError::Invalid("boss event operation")),
        };
        Ok(Self { id, op })
    }
}

/// Clears the title.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ClearTitles {
    /// Also reset fade times.
    pub reset_times: bool,
}
packet!(ClearTitles, Play, Clientbound, cb::CLEAR_TITLES);

/// One command suggestion.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SuggestionEntry {
    /// Suggested text.
    pub text: String,
    pub tooltip: Option<Component>,
}

/// Command suggestions for a request.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CommandSuggestions {
    /// Request id.
    #[mc(varint)]
    pub id: i32,
    /// Start of the replaced range.
    #[mc(varint)]
    pub start: i32,
    /// Length of the replaced range.
    #[mc(varint)]
    pub length: i32,
    pub suggestions: Vec<SuggestionEntry>,
}
packet!(
    CommandSuggestions,
    Play,
    Clientbound,
    cb::COMMAND_SUGGESTIONS
);

/// Command tree.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct Commands {
    pub nodes: Vec<CommandNode>,
    /// Index of the root node.
    #[mc(varint)]
    pub root: i32,
}
packet!(Commands, Play, Clientbound, cb::COMMANDS);

/// Changes the custom chat completions, with action ids add zero, remove one and set two.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CustomChatCompletions {
    /// Action id.
    #[mc(varint)]
    pub action: i32,
    pub entries: Vec<String>,
}
packet!(
    CustomChatCompletions,
    Play,
    Clientbound,
    cb::CUSTOM_CHAT_COMPLETIONS
);

/// Deletes a chat message.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DeleteChat {
    /// Signature of the message.
    pub signature: PackedSignature,
}
packet!(DeleteChat, Play, Clientbound, cb::DELETE_CHAT);

/// Chat message without a signature.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct DisguisedChat {
    pub message: Component,
    pub chat_type: BoundChatType,
}
packet!(DisguisedChat, Play, Clientbound, cb::DISGUISED_CHAT);

/// Signed player chat message.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PlayerChat {
    /// Global message index.
    #[mc(varint)]
    pub global_index: i32,
    pub sender: Uuid,
    /// Index in the sender chain.
    #[mc(varint)]
    pub index: i32,
    pub signature: Option<MessageSignature>,
    /// Signed body.
    pub body: PackedMessageBody,
    pub unsigned_content: Option<Component>,
    pub filter_mask: ChatFilterMask,
    pub chat_type: BoundChatType,
}
packet!(PlayerChat, Play, Clientbound, cb::PLAYER_CHAT);

/// Resets a score.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ResetScore {
    /// Score owner.
    pub owner: String,
    /// Objective or all objectives.
    pub objective: Option<String>,
}
packet!(ResetScore, Play, Clientbound, cb::RESET_SCORE);

/// Server list data shown in game.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ServerData {
    /// Message of the day.
    pub motd: Component,
    /// PNG icon.
    pub icon: Option<ByteArray>,
}
packet!(ServerData, Play, Clientbound, cb::SERVER_DATA);

/// Action bar text.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetActionBarText {
    pub text: Component,
}
packet!(SetActionBarText, Play, Clientbound, cb::SET_ACTION_BAR_TEXT);

/// Shows an objective in a display slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetDisplayObjective {
    /// Display slot id.
    #[mc(varint)]
    pub slot: i32,
    /// Objective name or empty to clear.
    pub objective: String,
}
packet!(
    SetDisplayObjective,
    Play,
    Clientbound,
    cb::SET_DISPLAY_OBJECTIVE
);

/// Objective display data sent when adding or changing.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ObjectiveInfo {
    pub display_name: Component,
    /// Render type ordinal with integer zero and hearts one.
    #[mc(varint)]
    pub render_type: i32,
    /// Score number format.
    pub number_format: Option<ScoreNumberFormat>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectiveMethod {
    /// Adds an objective.
    Add(ObjectiveInfo),
    /// Removes the objective.
    Remove,
    /// Changes the objective.
    Change(ObjectiveInfo),
}

/// Adds, removes or changes an objective.
#[derive(Debug, Clone, PartialEq)]
pub struct SetObjective {
    /// Objective name.
    pub name: String,
    pub method: ObjectiveMethod,
}
packet!(SetObjective, Play, Clientbound, cb::SET_OBJECTIVE);

impl Encode for SetObjective {
    fn encode(&self, w: &mut Vec<u8>) {
        self.name.encode(w);
        match &self.method {
            ObjectiveMethod::Add(i) => {
                0u8.encode(w);
                i.encode(w);
            }
            ObjectiveMethod::Remove => 1u8.encode(w),
            ObjectiveMethod::Change(i) => {
                2u8.encode(w);
                i.encode(w);
            }
        }
    }
}

impl Decode for SetObjective {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let name = String::decode(r)?;
        let method = match u8::decode(r)? {
            0 => ObjectiveMethod::Add(ObjectiveInfo::decode(r)?),
            1 => ObjectiveMethod::Remove,
            2 => ObjectiveMethod::Change(ObjectiveInfo::decode(r)?),
            _ => return Err(DecodeError::Invalid("objective method")),
        };
        Ok(Self { name, method })
    }
}

/// Team display parameters.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TeamParams {
    pub display_name: Component,
    /// Player prefix.
    pub prefix: Component,
    /// Player suffix.
    pub suffix: Component,
    /// Name tag visibility id.
    #[mc(varint)]
    pub name_tag_visibility: i32,
    /// Collision rule id.
    #[mc(varint)]
    pub collision_rule: i32,
    /// Team color id.
    pub color: Option<VarInt>,
    /// Option flag bits.
    pub options: i8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TeamMethod {
    /// Creates a team with players.
    Add(TeamParams, Vec<String>),
    /// Removes the team.
    Remove,
    /// Changes team parameters.
    Change(TeamParams),
    /// Adds players.
    Join(Vec<String>),
    /// Removes players.
    Leave(Vec<String>),
}

/// Team update.
#[derive(Debug, Clone, PartialEq)]
pub struct SetPlayerTeam {
    /// Team name.
    pub name: String,
    pub method: TeamMethod,
}
packet!(SetPlayerTeam, Play, Clientbound, cb::SET_PLAYER_TEAM);

impl Encode for SetPlayerTeam {
    fn encode(&self, w: &mut Vec<u8>) {
        self.name.encode(w);
        match &self.method {
            TeamMethod::Add(p, players) => {
                0u8.encode(w);
                p.encode(w);
                players.encode(w);
            }
            TeamMethod::Remove => 1u8.encode(w),
            TeamMethod::Change(p) => {
                2u8.encode(w);
                p.encode(w);
            }
            TeamMethod::Join(players) => {
                3u8.encode(w);
                players.encode(w);
            }
            TeamMethod::Leave(players) => {
                4u8.encode(w);
                players.encode(w);
            }
        }
    }
}

impl Decode for SetPlayerTeam {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let name = String::decode(r)?;
        let method = match u8::decode(r)? {
            0 => TeamMethod::Add(TeamParams::decode(r)?, Vec::decode(r)?),
            1 => TeamMethod::Remove,
            2 => TeamMethod::Change(TeamParams::decode(r)?),
            3 => TeamMethod::Join(Vec::decode(r)?),
            4 => TeamMethod::Leave(Vec::decode(r)?),
            _ => return Err(DecodeError::Invalid("team method")),
        };
        Ok(Self { name, method })
    }
}

/// Sets a score.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetScore {
    /// Score owner.
    pub owner: String,
    /// Objective name.
    pub objective: String,
    /// Value.
    #[mc(varint)]
    pub score: i32,
    /// Display override.
    pub display: Option<Component>,
    pub number_format: Option<ScoreNumberFormat>,
}
packet!(SetScore, Play, Clientbound, cb::SET_SCORE);

/// Subtitle text.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetSubtitleText {
    pub text: Component,
}
packet!(SetSubtitleText, Play, Clientbound, cb::SET_SUBTITLE_TEXT);

/// Title text.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetTitleText {
    pub text: Component,
}
packet!(SetTitleText, Play, Clientbound, cb::SET_TITLE_TEXT);

/// Title timing in ticks.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SetTitlesAnimation {
    pub fade_in: i32,
    pub stay: i32,
    pub fade_out: i32,
}
packet!(
    SetTitlesAnimation,
    Play,
    Clientbound,
    cb::SET_TITLES_ANIMATION
);

/// Tab list header and footer.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TabList {
    pub header: Component,
    pub footer: Component,
}
packet!(TabList, Play, Clientbound, cb::TAB_LIST);

/// Chat message from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChatIn {
    /// Message text.
    #[mc(max = 256)]
    pub message: String,
    /// Timestamp in epoch milliseconds.
    pub timestamp: i64,
    pub salt: i64,
    pub signature: Option<MessageSignature>,
    /// Last seen update.
    pub last_seen: LastSeenUpdate,
}
packet!(ChatIn, Play, Serverbound, sb::CHAT);

/// Unsigned command from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChatCommandIn {
    /// Command without the slash.
    pub command: String,
}
packet!(ChatCommandIn, Play, Serverbound, sb::CHAT_COMMAND);

/// Acknowledges received chat messages.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChatAck {
    /// Number of acknowledged messages.
    #[mc(varint)]
    pub offset: i32,
}
packet!(ChatAck, Play, Serverbound, sb::CHAT_ACK);

/// Signature of one command argument.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ArgumentSignature {
    /// Argument name.
    #[mc(max = 16)]
    pub name: String,
    pub signature: MessageSignature,
}

/// Argument signatures with at most eight entries.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArgumentSignatures(pub Vec<ArgumentSignature>);

impl Encode for ArgumentSignatures {
    fn encode(&self, w: &mut Vec<u8>) {
        self.0.encode(w);
    }
}

impl Decode for ArgumentSignatures {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let n = read_len(r, 8)?;
        (0..n)
            .map(|_| ArgumentSignature::decode(r))
            .collect::<DecodeResult<_>>()
            .map(Self)
    }
}

/// Signed command from the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ChatCommandSigned {
    /// Command without the slash.
    pub command: String,
    /// Timestamp in epoch milliseconds.
    pub timestamp: i64,
    pub salt: i64,
    /// Argument signatures.
    pub arguments: ArgumentSignatures,
    /// Last seen update.
    pub last_seen: LastSeenUpdate,
}
packet!(
    ChatCommandSigned,
    Play,
    Serverbound,
    sb::CHAT_COMMAND_SIGNED
);

/// Chat session public key.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatSessionUpdate {
    pub session_id: Uuid,
    /// Key expiry in epoch milliseconds.
    pub expires_at: i64,
    /// Encoded public key up to 512 bytes.
    pub public_key: Vec<u8>,
    /// Key signature up to 4096 bytes.
    pub key_signature: Vec<u8>,
}
packet!(
    ChatSessionUpdate,
    Play,
    Serverbound,
    sb::CHAT_SESSION_UPDATE
);

impl Encode for ChatSessionUpdate {
    fn encode(&self, w: &mut Vec<u8>) {
        self.session_id.encode(w);
        self.expires_at.encode(w);
        write_bytes(w, &self.public_key);
        write_bytes(w, &self.key_signature);
    }
}

impl Decode for ChatSessionUpdate {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            session_id: Uuid::decode(r)?,
            expires_at: i64::decode(r)?,
            public_key: read_bytes(r, 512)?,
            key_signature: read_bytes(r, 4096)?,
        })
    }
}

/// Asks for command suggestions.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct CommandSuggestion {
    /// Request id.
    #[mc(varint)]
    pub id: i32,
    /// Command text.
    #[mc(max = 32500)]
    pub command: String,
}
packet!(CommandSuggestion, Play, Serverbound, sb::COMMAND_SUGGESTION);

fn sig(seed: u8) -> MessageSignature {
    let mut b = [0u8; SIGNATURE_BYTES];
    for (i, v) in b.iter_mut().enumerate() {
        *v = (i as u8).wrapping_mul(7).wrapping_add(seed);
    }
    MessageSignature(b)
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

const PUBLIC_KEY_HEX: &str = "30820122300d06092a864886f70d01010105000382010f003082010a0282010100fbe96d286e5b3c484aa38e3e4563f90eeb51f33637fc89043d359ca51f4f07384e0b5cb49bba78b9d325bec13d8a98782e2927a5a08e4d3b7b1b3b392470646cd5f8c12ddf1b633d2f425317a3c3bf5ebf7ddaabe0d94638ffb3a15a63cba23100b931b38024c800a1ce910d7658823f16b5367fa3515e981eccccc8383a45f9c9b0b21bbdeba421681c7ff8d53a7c3ee6f80debfd29848df084499d4724bfa408f23fb1b2b8df3bd0857a8ff2c576aa28dfe172ad8c85915967091c7b99c7898974bbfb19f8e2dcddd1f024e590506c2fec06c1e16c37d26bbac9041463e4d4160436d19879b725ef27f18ff3a8097f31e519f920542f287e1f9ac12928cb6f0203010001";

fn text(s: &str) -> Component {
    Component::text(s)
}

fn style(color: &str) -> Tag {
    let mut c = magnetite_nbt::Compound::new();
    c.insert("color".into(), Tag::String(color.into()));
    Tag::Compound(c)
}

fn empty_style() -> Tag {
    Tag::Compound(magnetite_nbt::Compound::new())
}

fn decoration(key: &str, params: &[i32], style: Tag) -> ChatDecoration {
    ChatDecoration {
        translation_key: key.into(),
        parameters: params.iter().map(|p| VarInt(*p)).collect(),
        style,
    }
}

fn bound(reference: bool) -> BoundChatType {
    let chat_type = if reference {
        let id = magnetite_data::network::registry("minecraft:chat_type")
            .unwrap()
            .id_of("minecraft:chat")
            .unwrap();
        Holder::Reference(id as i32)
    } else {
        Holder::Direct(ChatTypeDef {
            chat: decoration(
                "chat.type.text",
                &[chat_param::SENDER, chat_param::CONTENT],
                empty_style(),
            ),
            narration: decoration(
                "chat.type.text.narrate",
                &[chat_param::SENDER, chat_param::TARGET, chat_param::CONTENT],
                style("gray"),
            ),
        })
    };
    BoundChatType {
        chat_type,
        name: text("Steve"),
        target_name: if reference { None } else { Some(text("Alex")) },
    }
}

fn node(kind: CommandNodeKind) -> CommandNode {
    CommandNode::new(kind)
}

fn arg_node(
    name: &str,
    parser: ArgumentParser,
    suggestions: Option<CustomSuggestion>,
) -> CommandNode {
    let mut n = node(CommandNodeKind::Argument {
        name: name.into(),
        parser,
        suggestions,
    });
    n.executable = true;
    n
}

fn command_tree() -> Commands {
    use ArgumentParser as P;
    let mut args: Vec<CommandNode> = Vec::new();
    let reg = |s: &str| s.to_string();
    let parsers: Vec<(String, ArgumentParser, Option<CustomSuggestion>)> = vec![
        (
            "float_none".into(),
            P::Float {
                min: None,
                max: None,
            },
            None,
        ),
        (
            "float_min".into(),
            P::Float {
                min: Some(-1.5),
                max: None,
            },
            None,
        ),
        (
            "float_max".into(),
            P::Float {
                min: None,
                max: Some(100.0),
            },
            None,
        ),
        (
            "float_both".into(),
            P::Float {
                min: Some(0.0),
                max: Some(1.0),
            },
            None,
        ),
        (
            "double_none".into(),
            P::Double {
                min: None,
                max: None,
            },
            None,
        ),
        (
            "double_both".into(),
            P::Double {
                min: Some(-2.5),
                max: Some(1e6),
            },
            None,
        ),
        (
            "integer_none".into(),
            P::Integer {
                min: None,
                max: None,
            },
            None,
        ),
        (
            "integer_min".into(),
            P::Integer {
                min: Some(1),
                max: None,
            },
            None,
        ),
        (
            "integer_max".into(),
            P::Integer {
                min: None,
                max: Some(255),
            },
            None,
        ),
        (
            "integer_both".into(),
            P::Integer {
                min: Some(-10),
                max: Some(10),
            },
            None,
        ),
        (
            "long_none".into(),
            P::Long {
                min: None,
                max: None,
            },
            None,
        ),
        (
            "long_both".into(),
            P::Long {
                min: Some(-5_000_000_000),
                max: Some(5_000_000_000),
            },
            None,
        ),
        (
            "string_word".into(),
            P::String(StringKind::SingleWord),
            None,
        ),
        (
            "string_phrase".into(),
            P::String(StringKind::QuotablePhrase),
            Some(CustomSuggestion::AskServer),
        ),
        (
            "string_greedy".into(),
            P::String(StringKind::GreedyPhrase),
            None,
        ),
        (
            "entity_multi".into(),
            P::Entity {
                single: false,
                players_only: false,
            },
            None,
        ),
        (
            "entity_single".into(),
            P::Entity {
                single: true,
                players_only: false,
            },
            None,
        ),
        (
            "entity_players".into(),
            P::Entity {
                single: false,
                players_only: true,
            },
            None,
        ),
        (
            "entity_single_player".into(),
            P::Entity {
                single: true,
                players_only: true,
            },
            None,
        ),
        (
            "holder_single".into(),
            P::ScoreHolder { multiple: false },
            None,
        ),
        (
            "holder_multi".into(),
            P::ScoreHolder { multiple: true },
            None,
        ),
        (
            "time".into(),
            P::Time {
                min: Some(0),
                max: None,
            },
            None,
        ),
        (
            "time_bounded".into(),
            P::Time {
                min: Some(20),
                max: Some(1200),
            },
            Some(CustomSuggestion::Literal(vec!["1t".into(), "1s".into()])),
        ),
        (
            "sound".into(),
            P::Resource(reg("minecraft:sound_event")),
            Some(CustomSuggestion::AvailableSounds),
        ),
        (
            "vec2".into(),
            P::Coords {
                kind: CoordKind::Vec2,
                auto_center: true,
            },
            None,
        ),
        (
            "vec3_exact".into(),
            P::Coords {
                kind: CoordKind::Vec3,
                auto_center: false,
            },
            Some(CustomSuggestion::SummonableEntities),
        ),
        (
            "loot_table".into(),
            P::Contextual {
                kind: ContextKind::LootTable,
                context: 2,
            },
            None,
        ),
        (
            "int_provider".into(),
            P::Contextual {
                kind: ContextKind::ContextIntProvider,
                context: 8,
            },
            Some(CustomSuggestion::PostEffects),
        ),
        (
            "pattern".into(),
            P::Pattern {
                pattern: "[a-z_]+".into(),
                error: Some(Box::new(text("Lower case only"))),
            },
            None,
        ),
        (
            "resource_or_tag".into(),
            P::ResourceOrTag(reg("minecraft:item")),
            None,
        ),
        (
            "resource".into(),
            P::Resource(reg("minecraft:enchantment")),
            None,
        ),
        (
            "resource_selector".into(),
            P::ResourceSelector(reg("minecraft:structure")),
            None,
        ),
    ];
    for (name, p, s) in parsers {
        args.push(arg_node(&name, p, s));
    }
    for p in PlainParser::ALL {
        let name = format!("{p:?}").to_lowercase();
        args.push(arg_node(&name, ArgumentParser::Plain(*p), None));
    }
    // Node 0 is the root, node 1 a literal holding every argument, node 2 a redirect.
    let mut root = node(CommandNodeKind::Root);
    root.children = vec![1, 2];
    let mut lit = node(CommandNodeKind::Literal("test".into()));
    lit.children = (3..3 + args.len() as i32).collect();
    lit.restricted = true;
    let mut redir = node(CommandNodeKind::Literal("alias".into()));
    redir.redirect = Some(1);
    let mut nodes = vec![root, lit, redir];
    nodes.extend(args);
    Commands { nodes, root: 0 }
}

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let id = Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    let boss = [
        (
            "add",
            BossEventOp::Add {
                name: text("Dragon"),
                progress: 0.75,
                color: 2,
                overlay: 4,
                flags: 5,
            },
        ),
        ("remove", BossEventOp::Remove),
        ("progress", BossEventOp::UpdateProgress(0.25)),
        ("name", BossEventOp::UpdateName(text("Wither"))),
        (
            "style",
            BossEventOp::UpdateStyle {
                color: 6,
                overlay: 1,
            },
        ),
        ("properties", BossEventOp::UpdateProperties(7)),
    ];
    for (n, op) in boss {
        add(out, &format!("play/boss_event_{n}"), BossEvent { id, op });
    }

    add(out, "play/clear_titles", ClearTitles { reset_times: true });
    add(
        out,
        "play/clear_titles_keep",
        ClearTitles { reset_times: false },
    );

    add(
        out,
        "play/command_suggestions",
        CommandSuggestions {
            id: 3,
            start: 1,
            length: 4,
            suggestions: vec![
                SuggestionEntry {
                    text: "give".into(),
                    tooltip: None,
                },
                SuggestionEntry {
                    text: "gamemode".into(),
                    tooltip: Some(text("Changes game mode")),
                },
            ],
        },
    );
    add(
        out,
        "play/command_suggestions_empty",
        CommandSuggestions {
            id: 0,
            start: 0,
            length: 0,
            suggestions: vec![],
        },
    );

    add(out, "play/commands", command_tree());
    add(
        out,
        "play/commands_root_only",
        Commands {
            nodes: vec![node(CommandNodeKind::Root)],
            root: 0,
        },
    );

    for (n, action) in [("add", 0), ("remove", 1), ("set", 2)] {
        add(
            out,
            &format!("play/custom_chat_completions_{n}"),
            CustomChatCompletions {
                action,
                entries: vec!["alpha".into(), "beta".into()],
            },
        );
    }

    add(
        out,
        "play/delete_chat",
        DeleteChat {
            signature: PackedSignature::Cached(5),
        },
    );
    add(
        out,
        "play/delete_chat_full",
        DeleteChat {
            signature: PackedSignature::Full(Box::new(sig(1))),
        },
    );

    add(
        out,
        "play/disguised_chat",
        DisguisedChat {
            message: text("hello"),
            chat_type: bound(true),
        },
    );
    add(
        out,
        "play/disguised_chat_direct",
        DisguisedChat {
            message: text("hello again"),
            chat_type: bound(false),
        },
    );

    let body = PackedMessageBody {
        content: "hello world".into(),
        timestamp: 1_700_000_000_000,
        salt: -1234567890123,
        last_seen: PackedLastSeen(vec![
            PackedSignature::Cached(0),
            PackedSignature::Cached(7),
            PackedSignature::Full(Box::new(sig(9))),
        ]),
    };
    add(
        out,
        "play/player_chat",
        PlayerChat {
            global_index: 12,
            sender: id,
            index: 3,
            signature: Some(sig(2)),
            body: body.clone(),
            unsigned_content: None,
            filter_mask: ChatFilterMask::PassThrough,
            chat_type: bound(true),
        },
    );
    add(
        out,
        "play/player_chat_filtered",
        PlayerChat {
            global_index: 13,
            sender: id,
            index: 4,
            signature: None,
            body: PackedMessageBody {
                last_seen: PackedLastSeen::default(),
                ..body.clone()
            },
            unsigned_content: Some(text("hello world")),
            filter_mask: ChatFilterMask::FullyFiltered,
            chat_type: bound(false),
        },
    );
    add(
        out,
        "play/player_chat_partial",
        PlayerChat {
            global_index: 300,
            sender: id,
            index: 200,
            signature: Some(sig(3)),
            body,
            unsigned_content: Some(text("h###o world")),
            filter_mask: ChatFilterMask::Partial(vec![0b0001_1110, 0x01]),
            chat_type: bound(true),
        },
    );

    add(
        out,
        "play/reset_score",
        ResetScore {
            owner: "Steve".into(),
            objective: Some("kills".into()),
        },
    );
    add(
        out,
        "play/reset_score_all",
        ResetScore {
            owner: "Steve".into(),
            objective: None,
        },
    );

    add(
        out,
        "play/server_data",
        ServerData {
            motd: text("A Magnetite server"),
            icon: Some(ByteArray(vec![0x89, 0x50, 0x4e, 0x47, 1, 2, 3])),
        },
    );
    add(
        out,
        "play/server_data_no_icon",
        ServerData {
            motd: text("Plain"),
            icon: None,
        },
    );

    add(
        out,
        "play/set_action_bar_text",
        SetActionBarText {
            text: text("Action"),
        },
    );
    for slot in [0, 1, 2, 3, 18] {
        add(
            out,
            &format!("play/set_display_objective_{slot}"),
            SetDisplayObjective {
                slot,
                objective: if slot == 18 {
                    String::new()
                } else {
                    "kills".into()
                },
            },
        );
    }

    let formats = [
        ("none", None),
        ("blank", Some(ScoreNumberFormat::Blank)),
        ("styled", Some(ScoreNumberFormat::Styled(style("red")))),
        ("fixed", Some(ScoreNumberFormat::Fixed(text("many")))),
    ];
    for (n, nf) in formats.iter().cloned() {
        add(
            out,
            &format!("play/set_objective_add_{n}"),
            SetObjective {
                name: "kills".into(),
                method: ObjectiveMethod::Add(ObjectiveInfo {
                    display_name: text("Kills"),
                    render_type: 0,
                    number_format: nf.clone(),
                }),
            },
        );
        add(
            out,
            &format!("play/set_score_{n}"),
            SetScore {
                owner: "Steve".into(),
                objective: "kills".into(),
                score: 42,
                display: if nf.is_some() {
                    Some(text("Steve!"))
                } else {
                    None
                },
                number_format: nf,
            },
        );
    }
    add(
        out,
        "play/set_objective_remove",
        SetObjective {
            name: "kills".into(),
            method: ObjectiveMethod::Remove,
        },
    );
    add(
        out,
        "play/set_objective_change",
        SetObjective {
            name: "health".into(),
            method: ObjectiveMethod::Change(ObjectiveInfo {
                display_name: text("Health"),
                render_type: 1,
                number_format: Some(ScoreNumberFormat::Blank),
            }),
        },
    );

    let params = TeamParams {
        display_name: text("Red team"),
        prefix: text("[R] "),
        suffix: text(""),
        name_tag_visibility: 2,
        collision_rule: 3,
        color: Some(VarInt(12)),
        options: 3,
    };
    let players = vec!["Steve".to_string(), "Alex".to_string()];
    add(
        out,
        "play/set_player_team_add",
        SetPlayerTeam {
            name: "red".into(),
            method: TeamMethod::Add(params.clone(), players.clone()),
        },
    );
    add(
        out,
        "play/set_player_team_remove",
        SetPlayerTeam {
            name: "red".into(),
            method: TeamMethod::Remove,
        },
    );
    add(
        out,
        "play/set_player_team_change",
        SetPlayerTeam {
            name: "red".into(),
            method: TeamMethod::Change(TeamParams {
                color: None,
                ..params
            }),
        },
    );
    add(
        out,
        "play/set_player_team_join",
        SetPlayerTeam {
            name: "red".into(),
            method: TeamMethod::Join(players.clone()),
        },
    );
    add(
        out,
        "play/set_player_team_leave",
        SetPlayerTeam {
            name: "red".into(),
            method: TeamMethod::Leave(vec!["Alex".into()]),
        },
    );

    add(
        out,
        "play/set_subtitle_text",
        SetSubtitleText {
            text: text("Subtitle"),
        },
    );
    add(
        out,
        "play/set_title_text",
        SetTitleText {
            text: text("Title"),
        },
    );
    add(
        out,
        "play/set_titles_animation",
        SetTitlesAnimation {
            fade_in: 10,
            stay: 70,
            fade_out: 20,
        },
    );
    add(
        out,
        "play/tab_list",
        TabList {
            header: text("Header"),
            footer: text("Footer"),
        },
    );

    let last_seen = LastSeenUpdate {
        offset: 2,
        acknowledged: 0b1010_0000_0000_0001_0101,
        checksum: -7,
    };
    add(
        out,
        "play/chat_typed",
        ChatIn {
            message: "hello".into(),
            timestamp: 1_700_000_000_000,
            salt: 99,
            signature: Some(sig(4)),
            last_seen: last_seen.clone(),
        },
    );
    add(
        out,
        "play/chat_typed_unsigned",
        ChatIn {
            message: "unsigned".into(),
            timestamp: 1_700_000_000_001,
            salt: 0,
            signature: None,
            last_seen: LastSeenUpdate {
                offset: 0,
                acknowledged: 0,
                checksum: 0,
            },
        },
    );
    add(
        out,
        "play/chat_command_typed",
        ChatCommandIn {
            command: "tps".into(),
        },
    );
    add(out, "play/chat_ack", ChatAck { offset: 5 });
    add(
        out,
        "play/chat_command_signed",
        ChatCommandSigned {
            command: "msg Alex hi".into(),
            timestamp: 1_700_000_000_002,
            salt: 77,
            arguments: ArgumentSignatures(vec![ArgumentSignature {
                name: "message".into(),
                signature: sig(5),
            }]),
            last_seen: last_seen.clone(),
        },
    );
    add(
        out,
        "play/chat_command_signed_none",
        ChatCommandSigned {
            command: "say hi".into(),
            timestamp: 1_700_000_000_003,
            salt: 0,
            arguments: ArgumentSignatures::default(),
            last_seen,
        },
    );
    add(
        out,
        "play/chat_session_update",
        ChatSessionUpdate {
            session_id: id,
            expires_at: 1_800_000_000_000,
            public_key: hex(PUBLIC_KEY_HEX),
            key_signature: vec![9; 256],
        },
    );
    add(
        out,
        "play/command_suggestion",
        CommandSuggestion {
            id: 1,
            command: "/gam".into(),
        },
    );
}
