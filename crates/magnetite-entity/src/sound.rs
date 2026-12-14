use crate::math::Vec3;
use magnetite_data::registries::SOUND_EVENT;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::Holder;
use std::sync::Arc;

/// Sound source for neutral mobs and items.
pub const NEUTRAL: i32 = 6;
/// Sound source for ambient sounds.
pub const AMBIENT: i32 = 8;
/// Sound source for players.
pub const PLAYERS: i32 = 7;
/// Sound source id of records and horns.
pub const RECORDS: i32 = 2;

/// Registry id of a sound event, with or without the namespace.
pub fn sound_id(name: &str) -> Option<i32> {
    SOUND_EVENT.id(name).map(|i| i as i32)
}

/// Encoded sound packet at a position, or None for an unknown sound.
pub fn sound_packet(
    name: &str,
    source: i32,
    pos: Vec3,
    volume: f32,
    pitch: f32,
    seed: i64,
) -> Option<Arc<Vec<u8>>> {
    let id = sound_id(name)?;
    let p = Sound {
        sound: Holder::Reference(id),
        source,
        x: (pos.x * 8.0) as i32,
        y: (pos.y * 8.0) as i32,
        z: (pos.z * 8.0) as i32,
        volume,
        pitch,
        seed,
    };
    Some(Arc::new(p.to_bytes()))
}
