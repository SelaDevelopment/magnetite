// Command tree nodes and argument parser properties for the commands packet.

use crate::{
    Decode, DecodeError, DecodeResult, Encode, read_len, read_string, read_varint, write_varint,
};
use magnetite_text::Component;

// Argument parsers that carry no properties, with registry ids.
macro_rules! plain_parsers {
    ($($name:ident = $id:expr),* $(,)?) => {
        /// Argument parsers with no properties.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum PlainParser {
            $(
                $name,
            )*
        }

        impl PlainParser {
            /// Every plain parser.
            pub const ALL: &'static [PlainParser] = &[$(PlainParser::$name),*];

            /// Registry id of the parser.
            pub fn id(self) -> i32 {
                match self { $(PlainParser::$name => $id),* }
            }

            /// Looks a parser up by registry id.
            pub fn from_id(id: i32) -> Option<Self> {
                match id { $($id => Some(PlainParser::$name),)* _ => None }
            }
        }
    };
}

plain_parsers! {
    Angle = 0, BlockPos = 1, BlockPredicate = 2, BlockState = 3, Bool = 4, ColumnPos = 5,
    Component = 6, Dialog = 9, Dimension = 10, EntityAnchor = 13, Feature = 14,
    FloatRange = 16, Function = 17, GameProfile = 18, Gamemode = 19, Heightmap = 21,
    HexColor = 22, IntRange = 23, ItemPredicate = 25, ItemSlot = 26, ItemSlots = 27,
    ItemStack = 28, Message = 33, NbtCompoundTag = 34, NbtPath = 35, NbtTag = 36,
    Objective = 37, ObjectiveCriteria = 38, Operation = 39, Particle = 40,
    ResourceLocation = 44, Rotation = 47, ScoreboardSlot = 49, Style = 51,
    SwingAnimation = 52, Swizzle = 53, Team = 54, TeamColor = 55, TemplateMirror = 56,
    TemplateRotation = 57, Uuid = 59,
}

/// Kind of string argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringKind {
    /// One word.
    SingleWord,
    /// Word or quoted phrase.
    QuotablePhrase,
    /// Rest of the line.
    GreedyPhrase,
}

impl StringKind {
    fn id(self) -> i32 {
        match self {
            Self::SingleWord => 62,
            Self::QuotablePhrase => 42,
            Self::GreedyPhrase => 20,
        }
    }
}

/// Coordinate arguments made of decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordKind {
    /// Horizontal x and z.
    Vec2,
    /// Full x, y and z.
    Vec3,
}

impl CoordKind {
    /// Number of coordinates.
    pub fn dims(self) -> usize {
        match self {
            Self::Vec2 => 2,
            Self::Vec3 => 3,
        }
    }

    fn id(self) -> i32 {
        match self {
            Self::Vec2 => 60,
            Self::Vec3 => 61,
        }
    }
}

/// Arguments that name or inline a data driven value checked against a loot context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextKind {
    /// Loot table.
    LootTable,
    /// Predicate.
    LootPredicate,
    /// Item modifier.
    LootModifier,
    /// Float provider.
    ContextFloatProvider,
    /// Int provider.
    ContextIntProvider,
    /// Slot source.
    SlotSource,
}

impl ContextKind {
    fn id(self) -> i32 {
        match self {
            Self::LootTable => 32,
            Self::LootPredicate => 31,
            Self::LootModifier => 30,
            Self::ContextFloatProvider => 7,
            Self::ContextIntProvider => 8,
            Self::SlotSource => 50,
        }
    }
}

/// Argument parser with its network properties.
#[derive(Debug, Clone, PartialEq)]
pub enum ArgumentParser {
    /// Parser without properties.
    Plain(PlainParser),
    /// Float with optional bounds.
    Float {
        /// Minimum.
        min: Option<f32>,
        /// Maximum.
        max: Option<f32>,
    },
    /// Double with optional bounds.
    Double {
        /// Minimum.
        min: Option<f64>,
        /// Maximum.
        max: Option<f64>,
    },
    /// Integer with optional bounds.
    Integer {
        /// Minimum.
        min: Option<i32>,
        /// Maximum.
        max: Option<i32>,
    },
    /// Long with optional bounds.
    Long {
        /// Minimum.
        min: Option<i64>,
        /// Maximum.
        max: Option<i64>,
    },
    String(StringKind),
    /// Entity selector.
    Entity {
        /// Only one entity allowed.
        single: bool,
        /// Only players allowed.
        players_only: bool,
    },
    ScoreHolder {
        /// Several holders allowed.
        multiple: bool,
    },
    /// Time in ticks with optional bounds.
    Time {
        /// Minimum.
        min: Option<i32>,
        /// Maximum.
        max: Option<i32>,
    },
    /// Resource or tag of a registry.
    ResourceOrTag(String),
    /// Resource of a registry.
    Resource(String),
    /// Resource selector of a registry.
    ResourceSelector(String),
    /// Decimal coordinates.
    Coords {
        /// Two or three coordinates.
        kind: CoordKind,
        /// Whole numbers point at the block center.
        auto_center: bool,
    },
    /// Data driven value with the loot context it is checked against.
    Contextual {
        /// What the value is.
        kind: ContextKind,
        /// Context key set registry id.
        context: i32,
    },
    /// Text matching a regular expression.
    Pattern {
        /// The expression.
        pattern: String,
        /// Error shown when the text does not match, boxed to keep the parser small.
        error: Option<Box<Component>>,
    },
}

fn write_bounds<T: Encode>(w: &mut Vec<u8>, min: &Option<T>, max: &Option<T>) {
    w.push(min.is_some() as u8 | (max.is_some() as u8) << 1);
    if let Some(v) = min {
        v.encode(w);
    }
    if let Some(v) = max {
        v.encode(w);
    }
}

fn read_bounds<T: Decode>(r: &mut &[u8]) -> DecodeResult<(Option<T>, Option<T>)> {
    let flags = u8::decode(r)?;
    let min = if flags & 1 != 0 {
        Some(T::decode(r)?)
    } else {
        None
    };
    let max = if flags & 2 != 0 {
        Some(T::decode(r)?)
    } else {
        None
    };
    Ok((min, max))
}

impl ArgumentParser {
    /// Registry id of the parser.
    pub fn id(&self) -> i32 {
        match self {
            Self::Plain(p) => p.id(),
            Self::Float { .. } => 15,
            Self::Double { .. } => 11,
            Self::Integer { .. } => 24,
            Self::Long { .. } => 29,
            Self::String(k) => k.id(),
            Self::Entity { .. } => 12,
            Self::ScoreHolder { .. } => 48,
            Self::Time { .. } => 58,
            Self::ResourceOrTag(_) => 45,
            Self::Resource(_) => 43,
            Self::ResourceSelector(_) => 46,
            Self::Coords { kind, .. } => kind.id(),
            Self::Contextual { kind, .. } => kind.id(),
            Self::Pattern { .. } => 41,
        }
    }
}

impl Encode for ArgumentParser {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id());
        match self {
            Self::Plain(_) | Self::String(_) => {}
            Self::Float { min, max } => write_bounds(w, min, max),
            Self::Double { min, max } => write_bounds(w, min, max),
            Self::Integer { min, max } => write_bounds(w, min, max),
            Self::Long { min, max } => write_bounds(w, min, max),
            Self::Entity {
                single,
                players_only,
            } => w.push(*single as u8 | (*players_only as u8) << 1),
            Self::ScoreHolder { multiple } => multiple.encode(w),
            Self::Time { min, max } => write_bounds(w, min, max),
            Self::ResourceOrTag(s) | Self::Resource(s) | Self::ResourceSelector(s) => s.encode(w),
            Self::Coords { auto_center, .. } => auto_center.encode(w),
            Self::Contextual { context, .. } => write_varint(w, *context),
            Self::Pattern { pattern, error } => {
                pattern.encode(w);
                error.encode(w);
            }
        }
    }
}

impl Decode for ArgumentParser {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        let contextual = |kind, r: &mut &[u8]| -> DecodeResult<Self> {
            Ok(Self::Contextual {
                kind,
                context: read_varint(r)?,
            })
        };
        Ok(match id {
            15 => {
                let (min, max) = read_bounds(r)?;
                Self::Float { min, max }
            }
            11 => {
                let (min, max) = read_bounds(r)?;
                Self::Double { min, max }
            }
            24 => {
                let (min, max) = read_bounds(r)?;
                Self::Integer { min, max }
            }
            29 => {
                let (min, max) = read_bounds(r)?;
                Self::Long { min, max }
            }
            62 => Self::String(StringKind::SingleWord),
            42 => Self::String(StringKind::QuotablePhrase),
            20 => Self::String(StringKind::GreedyPhrase),
            12 => {
                let f = u8::decode(r)?;
                Self::Entity {
                    single: f & 1 != 0,
                    players_only: f & 2 != 0,
                }
            }
            48 => Self::ScoreHolder {
                multiple: bool::decode(r)?,
            },
            58 => {
                let (min, max) = read_bounds(r)?;
                Self::Time { min, max }
            }
            45 => Self::ResourceOrTag(String::decode(r)?),
            43 => Self::Resource(String::decode(r)?),
            46 => Self::ResourceSelector(String::decode(r)?),
            60 | 61 => Self::Coords {
                kind: if id == 60 {
                    CoordKind::Vec2
                } else {
                    CoordKind::Vec3
                },
                auto_center: bool::decode(r)?,
            },
            32 => contextual(ContextKind::LootTable, r)?,
            31 => contextual(ContextKind::LootPredicate, r)?,
            30 => contextual(ContextKind::LootModifier, r)?,
            7 => contextual(ContextKind::ContextFloatProvider, r)?,
            8 => contextual(ContextKind::ContextIntProvider, r)?,
            50 => contextual(ContextKind::SlotSource, r)?,
            41 => Self::Pattern {
                pattern: String::decode(r)?,
                error: Option::<Box<Component>>::decode(r)?,
            },
            n => Self::Plain(
                PlainParser::from_id(n).ok_or(DecodeError::Invalid("argument parser id"))?,
            ),
        })
    }
}

/// Suggestions an argument gets on the client, from its own data or by asking the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomSuggestion {
    /// The client asks the server.
    AskServer,
    /// Sounds the client knows.
    AvailableSounds,
    /// Entity types a player can summon.
    SummonableEntities,
    /// Post effect shaders.
    PostEffects,
    /// Fixed words.
    Literal(Vec<String>),
}

impl CustomSuggestion {
    /// The suggestion type a registry name stands for, none for literal words or an unknown name.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "minecraft:ask_server" => Self::AskServer,
            "minecraft:available_sounds" => Self::AvailableSounds,
            "minecraft:summonable_entities" => Self::SummonableEntities,
            "minecraft:post_effects" => Self::PostEffects,
            _ => return None,
        })
    }

    fn id(&self) -> i32 {
        match self {
            Self::AskServer => 0,
            Self::AvailableSounds => 1,
            Self::SummonableEntities => 2,
            Self::PostEffects => 3,
            Self::Literal(_) => 4,
        }
    }
}

impl Encode for CustomSuggestion {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id());
        if let Self::Literal(words) = self {
            words.encode(w);
        }
    }
}

impl Decode for CustomSuggestion {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(match read_varint(r)? {
            0 => Self::AskServer,
            1 => Self::AvailableSounds,
            2 => Self::SummonableEntities,
            3 => Self::PostEffects,
            4 => Self::Literal(Vec::<String>::decode(r)?),
            _ => return Err(DecodeError::Invalid("suggestion type")),
        })
    }
}

/// What a command node matches.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandNodeKind {
    /// Tree root.
    Root,
    /// Fixed word.
    Literal(String),
    /// Parsed argument.
    Argument {
        /// Argument name.
        name: String,
        /// Parser and properties.
        parser: ArgumentParser,
        /// Suggestions the client shows, none for the parser's own.
        suggestions: Option<CustomSuggestion>,
    },
}

/// One node of the command tree.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandNode {
    /// Command can run here.
    pub executable: bool,
    /// Needs permission.
    pub restricted: bool,
    /// Child node indices.
    pub children: Vec<i32>,
    /// Redirect target index.
    pub redirect: Option<i32>,
    /// Node type and data.
    pub kind: CommandNodeKind,
}

impl CommandNode {
    /// Plain node of a kind with no children.
    pub fn new(kind: CommandNodeKind) -> Self {
        Self {
            executable: false,
            restricted: false,
            children: Vec::new(),
            redirect: None,
            kind,
        }
    }
}

impl Encode for CommandNode {
    fn encode(&self, w: &mut Vec<u8>) {
        let (ty, custom) = match &self.kind {
            CommandNodeKind::Root => (0u8, false),
            CommandNodeKind::Literal(_) => (1, false),
            CommandNodeKind::Argument { suggestions, .. } => (2, suggestions.is_some()),
        };
        let flags = ty
            | (self.executable as u8) << 2
            | (self.redirect.is_some() as u8) << 3
            | (custom as u8) << 4
            | (self.restricted as u8) << 5;
        w.push(flags);
        write_varint(w, self.children.len() as i32);
        for c in &self.children {
            write_varint(w, *c);
        }
        if let Some(r) = self.redirect {
            write_varint(w, r);
        }
        match &self.kind {
            CommandNodeKind::Root => {}
            CommandNodeKind::Literal(s) => s.encode(w),
            CommandNodeKind::Argument {
                name,
                parser,
                suggestions,
            } => {
                name.encode(w);
                parser.encode(w);
                if let Some(s) = suggestions {
                    s.encode(w);
                }
            }
        }
    }
}

impl Decode for CommandNode {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let flags = u8::decode(r)?;
        let n = read_len(r, r.len())?;
        let children = (0..n)
            .map(|_| read_varint(r))
            .collect::<DecodeResult<Vec<_>>>()?;
        let redirect = if flags & 8 != 0 {
            Some(read_varint(r)?)
        } else {
            None
        };
        let kind = match flags & 3 {
            0 => CommandNodeKind::Root,
            1 => CommandNodeKind::Literal(read_string(r, 32767)?),
            2 => CommandNodeKind::Argument {
                name: read_string(r, 32767)?,
                parser: ArgumentParser::decode(r)?,
                suggestions: if flags & 16 != 0 {
                    Some(CustomSuggestion::decode(r)?)
                } else {
                    None
                },
            },
            _ => return Err(DecodeError::Invalid("command node type")),
        };
        Ok(Self {
            executable: flags & 4 != 0,
            restricted: flags & 32 != 0,
            children,
            redirect,
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_ids_match_registry() {
        let reg = &magnetite_data::registries::COMMAND_ARGUMENT_TYPE;
        assert_eq!(reg.len(), PlainParser::ALL.len() + 22);
        for p in PlainParser::ALL {
            assert_eq!(PlainParser::from_id(p.id()), Some(*p));
            assert!(reg.name(p.id() as u32).is_some());
        }
        let ids = [
            ("minecraft:float", 15),
            ("minecraft:double", 11),
            ("minecraft:integer", 24),
            ("minecraft:long", 29),
            ("minecraft:word", 62),
            ("minecraft:quoted_string", 42),
            ("minecraft:greedy_string", 20),
            ("minecraft:entity", 12),
            ("minecraft:score_holder", 48),
            ("minecraft:time", 58),
            ("minecraft:resource_or_tag", 45),
            ("minecraft:resource", 43),
            ("minecraft:resource_selector", 46),
            ("minecraft:vec2", 60),
            ("minecraft:vec3", 61),
            ("minecraft:loot_table", 32),
            ("minecraft:loot_predicate", 31),
            ("minecraft:loot_modifier", 30),
            ("minecraft:context_float_provider", 7),
            ("minecraft:context_int_provider", 8),
            ("minecraft:slot_source", 50),
            ("minecraft:pattern", 41),
        ];
        for (n, id) in ids {
            assert_eq!(reg.id(n), Some(id), "{n}");
        }
    }

    #[test]
    fn suggestion_ids_match_registry() {
        let reg = &magnetite_data::registries::COMMAND_SUGGESTION_TYPE;
        assert_eq!(reg.len(), 5);
        for (name, s) in [
            ("minecraft:ask_server", CustomSuggestion::AskServer),
            (
                "minecraft:available_sounds",
                CustomSuggestion::AvailableSounds,
            ),
            (
                "minecraft:summonable_entities",
                CustomSuggestion::SummonableEntities,
            ),
            ("minecraft:post_effects", CustomSuggestion::PostEffects),
            ("minecraft:literal", CustomSuggestion::Literal(Vec::new())),
        ] {
            assert_eq!(reg.id(name), Some(s.id() as u32), "{name}");
        }
    }

    #[test]
    fn parsers_round_trip() {
        let all = [
            ArgumentParser::Time {
                min: Some(1),
                max: None,
            },
            ArgumentParser::Coords {
                kind: CoordKind::Vec2,
                auto_center: true,
            },
            ArgumentParser::Contextual {
                kind: ContextKind::SlotSource,
                context: 5,
            },
            ArgumentParser::Pattern {
                pattern: "[a-z]+".into(),
                error: None,
            },
            ArgumentParser::String(StringKind::QuotablePhrase),
            ArgumentParser::ScoreHolder { multiple: true },
        ];
        for p in all {
            let mut w = Vec::new();
            p.encode(&mut w);
            assert_eq!(ArgumentParser::decode(&mut w.as_slice()).unwrap(), p);
        }
    }
}
