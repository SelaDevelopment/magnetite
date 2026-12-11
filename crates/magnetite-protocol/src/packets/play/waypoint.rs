// Waypoint packets.

use super::VarVec3i;
use crate::samples::{Sample, add};
use crate::{Decode, DecodeError, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::clientbound as cb;
use uuid::Uuid;

/// Waypoint owner.
#[derive(Debug, Clone, PartialEq)]
pub enum WaypointId {
    /// Entity or player.
    Uuid(Uuid),
    /// Named waypoint.
    Name(String),
}

impl Encode for WaypointId {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Uuid(u) => {
                w.push(1);
                u.encode(w);
            }
            Self::Name(n) => {
                w.push(0);
                n.encode(w);
            }
        }
    }
}

impl Decode for WaypointId {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(if bool::decode(r)? {
            Self::Uuid(Uuid::decode(r)?)
        } else {
            Self::Name(String::decode(r)?)
        })
    }
}

/// Waypoint tint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
pub struct WaypointColor {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct WaypointIcon {
    /// Style asset id.
    pub style: String,
    /// Tint, none for the default.
    pub color: Option<WaypointColor>,
}

/// Where a waypoint is.
#[derive(Debug, Clone, PartialEq)]
pub enum WaypointData {
    /// Unknown position.
    Empty,
    /// Block position.
    Position(VarVec3i),
    Chunk {
        /// Chunk X.
        x: i32,
        /// Chunk Z.
        z: i32,
    },
    /// Direction in radians.
    Azimuth(f32),
}

/// Waypoint as sent to the locator bar.
#[derive(Debug, Clone, PartialEq)]
pub struct WaypointInfo {
    /// Owner.
    pub id: WaypointId,
    pub icon: WaypointIcon,
    /// Position data.
    pub data: WaypointData,
}

impl Encode for WaypointInfo {
    fn encode(&self, w: &mut Vec<u8>) {
        self.id.encode(w);
        self.icon.encode(w);
        match &self.data {
            WaypointData::Empty => write_varint(w, 0),
            WaypointData::Position(p) => {
                write_varint(w, 1);
                p.encode(w);
            }
            WaypointData::Chunk { x, z } => {
                write_varint(w, 2);
                write_varint(w, *x);
                write_varint(w, *z);
            }
            WaypointData::Azimuth(a) => {
                write_varint(w, 3);
                a.encode(w);
            }
        }
    }
}

impl Decode for WaypointInfo {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = WaypointId::decode(r)?;
        let icon = WaypointIcon::decode(r)?;
        let data = match read_varint(r)? {
            0 => WaypointData::Empty,
            1 => WaypointData::Position(VarVec3i::decode(r)?),
            2 => WaypointData::Chunk {
                x: read_varint(r)?,
                z: read_varint(r)?,
            },
            3 => WaypointData::Azimuth(f32::decode(r)?),
            _ => return Err(DecodeError::Invalid("waypoint type")),
        };
        Ok(Self { id, icon, data })
    }
}

/// Starts, stops or updates tracking of a waypoint.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TrackedWaypoint {
    /// 0 track, 1 untrack, 2 update.
    #[mc(varint)]
    pub operation: i32,
    pub waypoint: WaypointInfo,
}
packet!(TrackedWaypoint, Play, Clientbound, cb::WAYPOINT);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    let id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    let icon = WaypointIcon {
        style: "minecraft:default".into(),
        color: None,
    };
    let tinted = WaypointIcon {
        style: "minecraft:bowtie".into(),
        color: Some(WaypointColor {
            r: 255,
            g: 128,
            b: 0,
        }),
    };
    add(
        out,
        "play/waypoint_untrack",
        TrackedWaypoint {
            operation: 1,
            waypoint: WaypointInfo {
                id: WaypointId::Uuid(id),
                icon: icon.clone(),
                data: WaypointData::Empty,
            },
        },
    );
    add(
        out,
        "play/waypoint",
        TrackedWaypoint {
            operation: 0,
            waypoint: WaypointInfo {
                id: WaypointId::Uuid(id),
                icon: tinted.clone(),
                data: WaypointData::Position(VarVec3i {
                    x: 100,
                    y: 64,
                    z: -300,
                }),
            },
        },
    );
    add(
        out,
        "play/waypoint_chunk",
        TrackedWaypoint {
            operation: 2,
            waypoint: WaypointInfo {
                id: WaypointId::Name("home".into()),
                icon: icon.clone(),
                data: WaypointData::Chunk { x: -4, z: 9 },
            },
        },
    );
    add(
        out,
        "play/waypoint_azimuth",
        TrackedWaypoint {
            operation: 2,
            waypoint: WaypointInfo {
                id: WaypointId::Uuid(id),
                icon: tinted,
                data: WaypointData::Azimuth(1.25),
            },
        },
    );
}
