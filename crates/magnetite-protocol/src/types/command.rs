// Command tree nodes and argument parser properties for the commands packet.

use crate::{
    Decode, DecodeError, DecodeResult, Encode, read_len, read_string, read_varint, write_varint,
};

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
    Bool = 0, GameProfile = 7, BlockPos = 8, ColumnPos = 9, Vec3 = 10, Vec2 = 11,
    BlockState = 12, BlockPredicate = 13, ItemStack = 14, ItemPredicate = 15,
    TeamColor = 16, HexColor = 17, Component = 18, Style = 19, Message = 20,
    NbtCompoundTag = 21, NbtTag = 22, NbtPath = 23, Objective = 24, ObjectiveCriteria = 25,
    Operation = 26, Particle = 27, Angle = 28, Rotation = 29, ScoreboardSlot = 30,
    Swizzle = 32, Team = 33, ItemSlot = 34, ItemSlots = 35, ResourceLocation = 36,
    Function = 37, EntityAnchor = 38, IntRange = 39, FloatRange = 40, Dimension = 41,
    Gamemode = 42, TemplateMirror = 49, TemplateRotation = 50, Heightmap = 51,
    LootTable = 52, LootPredicate = 53, LootModifier = 54, ContextFloatProvider = 55,
    ContextIntProvider = 56, SlotSource = 57, Dialog = 58, Feature = 59,
    SwingAnimation = 60, Uuid = 61,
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
    /// Time with a minimum in ticks.
    Time {
        /// Minimum.
        min: i32,
    },
    /// Resource or tag of a registry.
    ResourceOrTag(String),
    /// Resource or tag key of a registry.
    ResourceOrTagKey(String),
    /// Resource of a registry.
    Resource(String),
    /// Resource key of a registry.
    ResourceKey(String),
    /// Resource selector of a registry.
    ResourceSelector(String),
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
            Self::Float { .. } => 1,
            Self::Double { .. } => 2,
            Self::Integer { .. } => 3,
            Self::Long { .. } => 4,
            Self::String(_) => 5,
            Self::Entity { .. } => 6,
            Self::ScoreHolder { .. } => 31,
            Self::Time { .. } => 43,
            Self::ResourceOrTag(_) => 44,
            Self::ResourceOrTagKey(_) => 45,
            Self::Resource(_) => 46,
            Self::ResourceKey(_) => 47,
            Self::ResourceSelector(_) => 48,
        }
    }
}

impl Encode for ArgumentParser {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.id());
        match self {
            Self::Plain(_) => {}
            Self::Float { min, max } => write_bounds(w, min, max),
            Self::Double { min, max } => write_bounds(w, min, max),
            Self::Integer { min, max } => write_bounds(w, min, max),
            Self::Long { min, max } => write_bounds(w, min, max),
            Self::String(k) => write_varint(w, *k as i32),
            Self::Entity {
                single,
                players_only,
            } => w.push(*single as u8 | (*players_only as u8) << 1),
            Self::ScoreHolder { multiple } => w.push(*multiple as u8),
            Self::Time { min } => min.encode(w),
            Self::ResourceOrTag(s)
            | Self::ResourceOrTagKey(s)
            | Self::Resource(s)
            | Self::ResourceKey(s)
            | Self::ResourceSelector(s) => s.encode(w),
        }
    }
}

impl Decode for ArgumentParser {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = read_varint(r)?;
        Ok(match id {
            1 => {
                let (min, max) = read_bounds(r)?;
                Self::Float { min, max }
            }
            2 => {
                let (min, max) = read_bounds(r)?;
                Self::Double { min, max }
            }
            3 => {
                let (min, max) = read_bounds(r)?;
                Self::Integer { min, max }
            }
            4 => {
                let (min, max) = read_bounds(r)?;
                Self::Long { min, max }
            }
            5 => Self::String(match read_varint(r)? {
                0 => StringKind::SingleWord,
                1 => StringKind::QuotablePhrase,
                2 => StringKind::GreedyPhrase,
                _ => return Err(DecodeError::Invalid("string kind")),
            }),
            6 => {
                let f = u8::decode(r)?;
                Self::Entity {
                    single: f & 1 != 0,
                    players_only: f & 2 != 0,
                }
            }
            31 => Self::ScoreHolder {
                multiple: u8::decode(r)? & 1 != 0,
            },
            43 => Self::Time {
                min: i32::decode(r)?,
            },
            44 => Self::ResourceOrTag(String::decode(r)?),
            45 => Self::ResourceOrTagKey(String::decode(r)?),
            46 => Self::Resource(String::decode(r)?),
            47 => Self::ResourceKey(String::decode(r)?),
            48 => Self::ResourceSelector(String::decode(r)?),
            n => Self::Plain(
                PlainParser::from_id(n).ok_or(DecodeError::Invalid("argument parser id"))?,
            ),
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
        /// Custom suggestion provider id.
        suggestions: Option<String>,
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
                    Some(read_string(r, 32767)?)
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
        assert_eq!(reg.len(), PlainParser::ALL.len() + 13);
        for p in PlainParser::ALL {
            assert_eq!(PlainParser::from_id(p.id()), Some(*p));
            assert!(reg.name(p.id() as u32).is_some());
        }
        let ids = [
            ("brigadier:float", 1),
            ("brigadier:double", 2),
            ("brigadier:integer", 3),
            ("brigadier:long", 4),
            ("brigadier:string", 5),
            ("minecraft:entity", 6),
            ("minecraft:score_holder", 31),
            ("minecraft:time", 43),
            ("minecraft:resource_or_tag", 44),
            ("minecraft:resource_or_tag_key", 45),
            ("minecraft:resource", 46),
            ("minecraft:resource_key", 47),
            ("minecraft:resource_selector", 48),
        ];
        for (n, id) in ids {
            assert_eq!(reg.id(n), Some(id), "{n}");
        }
    }
}
