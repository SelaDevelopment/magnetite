use crate::math::Vec3;
use magnetite_data::registries::SOUND_EVENT;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{Holder, SoundDef, SoundEvent};
use std::sync::Arc;

/// Sound source for neutral mobs and items.
pub const NEUTRAL: i32 = 6;
/// Sound source for monsters.
pub const HOSTILE: i32 = 5;
/// Sound category of blocks.
pub const BLOCKS: i32 = 4;
/// Sound source for ambient sounds.
pub const AMBIENT: i32 = 8;
/// Sound source for players.
pub const PLAYERS: i32 = 7;
/// Sound source id of records and horns.
pub const RECORDS: i32 = 2;

/// Registry id of a sound event.
pub fn sound_id(name: &str) -> Option<i32> {
    SOUND_EVENT.id(name).map(|i| i as i32)
}

/// Sound of the registry or a custom one of a resource pack.
pub fn any_sound(name: &str) -> SoundEvent {
    match sound_id(name) {
        Some(id) => Holder::Reference(id),
        None => Holder::Direct(SoundDef {
            id: name.to_owned(),
            fixed_range: None,
        }),
    }
}

/// Encoded sound packet at a position.
pub fn sound_packet(
    name: &str,
    source: i32,
    pos: Vec3,
    volume: f32,
    pitch: f32,
    seed: i64,
) -> Option<Arc<Vec<u8>>> {
    let sound = Holder::Reference(sound_id(name)?);
    Some(packet_of(sound, source, pos, volume, pitch, seed))
}

/// Encoded packet of a sound that may be a custom one.
pub fn packet_of(
    sound: SoundEvent,
    source: i32,
    pos: Vec3,
    volume: f32,
    pitch: f32,
    seed: i64,
) -> Arc<Vec<u8>> {
    let p = Sound {
        sound,
        source,
        x: (pos.x * 8.0) as i32,
        y: (pos.y * 8.0) as i32,
        z: (pos.z * 8.0) as i32,
        volume,
        pitch,
        seed,
    };
    Arc::new(p.to_bytes())
}
