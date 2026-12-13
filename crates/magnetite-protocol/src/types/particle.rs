use super::ItemStackTemplate;
use crate::{Decode, DecodeError, DecodeResult, Encode, read_varint, write_varint};

/// A particle type with its options.
#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    /// Particle type registry id.
    pub kind: i32,
    /// Options for the types that carry them.
    pub options: ParticleOptions,
}

/// Where a vibration particle flies to.
#[derive(Debug, Clone, PartialEq)]
pub enum PositionSource {
    /// A block position.
    Block(super::BlockPos),
    Entity {
        /// Entity id.
        id: i32,
        /// Height offset.
        y_offset: f32,
    },
}

/// Options of a particle, by wire shape.
#[derive(Debug, Clone, PartialEq)]
pub enum ParticleOptions {
    /// No options.
    None,
    /// Block state id.
    BlockState(i32),
    /// Dust color and scale.
    Dust {
        color: i32,
        scale: f32,
    },
    /// Dust that changes color.
    DustTransition {
        /// Start color.
        from: i32,
        /// End color.
        to: i32,
        scale: f32,
    },
    /// Spell color and power.
    Spell {
        color: i32,
        power: f32,
    },
    /// Color only.
    Color(i32),
    /// Geyser water blocks.
    Geyser(i32),
    GeyserBase {
        water_blocks: i32,
        burst_impulse_base: f32,
    },
    /// One float, the dragon breath power, the current radius or the bubble pop chance.
    Power(f32),
    Item(ItemStackTemplate),
    /// Sculk charge roll.
    SculkCharge(f32),
    /// Shriek delay.
    Shriek(i32),
    /// Trail toward a point.
    Trail {
        /// Target X.
        x: f64,
        /// Target Y.
        y: f64,
        /// Target Z.
        z: f64,
        color: i32,
        /// Duration in ticks.
        duration: i32,
    },
    /// Vibration toward a source.
    Vibration {
        /// Destination.
        source: PositionSource,
        /// Arrival in ticks.
        arrival_ticks: i32,
    },
}

impl Particle {
    /// A particle type without options.
    pub fn simple(kind: i32) -> Self {
        Self {
            kind,
            options: ParticleOptions::None,
        }
    }

    /// A particle by name and options.
    pub fn named(name: &str, options: ParticleOptions) -> Self {
        let kind = magnetite_data::registries::PARTICLE_TYPE
            .id(name)
            .unwrap_or_else(|| panic!("unknown particle {name}")) as i32;
        Self { kind, options }
    }
}

impl Encode for PositionSource {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Block(p) => {
                write_varint(w, 0);
                p.encode(w);
            }
            Self::Entity { id, y_offset } => {
                write_varint(w, 1);
                write_varint(w, *id);
                y_offset.encode(w);
            }
        }
    }
}

impl Decode for PositionSource {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::Block(Decode::decode(r)?)),
            1 => Ok(Self::Entity {
                id: read_varint(r)?,
                y_offset: f32::decode(r)?,
            }),
            _ => Err(DecodeError::Invalid("position source type")),
        }
    }
}

impl Encode for ParticleOptions {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::None => {}
            Self::BlockState(s) | Self::Shriek(s) => write_varint(w, *s),
            Self::Dust { color, scale } => {
                color.encode(w);
                scale.encode(w);
            }
            Self::DustTransition { from, to, scale } => {
                from.encode(w);
                to.encode(w);
                scale.encode(w);
            }
            Self::Spell { color, power } => {
                color.encode(w);
                power.encode(w);
            }
            Self::Color(c) | Self::Geyser(c) => c.encode(w),
            Self::GeyserBase {
                water_blocks,
                burst_impulse_base,
            } => {
                water_blocks.encode(w);
                burst_impulse_base.encode(w);
            }
            Self::Power(v) | Self::SculkCharge(v) => v.encode(w),
            Self::Item(i) => i.encode(w),
            Self::Trail {
                x,
                y,
                z,
                color,
                duration,
            } => {
                x.encode(w);
                y.encode(w);
                z.encode(w);
                color.encode(w);
                write_varint(w, *duration);
            }
            Self::Vibration {
                source,
                arrival_ticks,
            } => {
                source.encode(w);
                write_varint(w, *arrival_ticks);
            }
        }
    }
}

impl ParticleOptions {
    fn decode_for(name: &str, r: &mut &[u8]) -> DecodeResult<Self> {
        let n = name.strip_prefix("minecraft:").unwrap_or(name);
        Ok(match n {
            "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
                Self::BlockState(read_varint(r)?)
            }
            "dust" => Self::Dust {
                color: i32::decode(r)?,
                scale: f32::decode(r)?,
            },
            "dust_color_transition" => Self::DustTransition {
                from: i32::decode(r)?,
                to: i32::decode(r)?,
                scale: f32::decode(r)?,
            },
            "effect" | "instant_effect" => Self::Spell {
                color: i32::decode(r)?,
                power: f32::decode(r)?,
            },
            "entity_effect" | "tinted_leaves" | "flash" => Self::Color(i32::decode(r)?),
            "geyser" | "geyser_plume" => Self::Geyser(i32::decode(r)?),
            "geyser_base" | "geyser_poof" => Self::GeyserBase {
                water_blocks: i32::decode(r)?,
                burst_impulse_base: f32::decode(r)?,
            },
            "dragon_breath" | "current_down" | "bubble_column_up" => Self::Power(f32::decode(r)?),
            "item" => Self::Item(ItemStackTemplate::decode(r)?),
            "sculk_charge" => Self::SculkCharge(f32::decode(r)?),
            "shriek" => Self::Shriek(read_varint(r)?),
            "trail" => Self::Trail {
                x: f64::decode(r)?,
                y: f64::decode(r)?,
                z: f64::decode(r)?,
                color: i32::decode(r)?,
                duration: read_varint(r)?,
            },
            "vibration" => Self::Vibration {
                source: PositionSource::decode(r)?,
                arrival_ticks: read_varint(r)?,
            },
            _ => Self::None,
        })
    }
}

impl Encode for Particle {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.kind);
        self.options.encode(w);
    }
}

impl Decode for Particle {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let kind = read_varint(r)?;
        let name = u32::try_from(kind)
            .ok()
            .and_then(|k| magnetite_data::registries::PARTICLE_TYPE.name(k))
            .ok_or(DecodeError::Invalid("unknown particle type"))?;
        Ok(Self {
            kind,
            options: ParticleOptions::decode_for(name, r)?,
        })
    }
}
