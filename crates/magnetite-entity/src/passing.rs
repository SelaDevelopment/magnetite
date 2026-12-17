// What a body leaves behind when it dies.

use crate::entity::DamageSource;
use crate::math::Vec3;
use crate::sound::sound_packet;
use magnetite_protocol::types::ItemStack;
use std::sync::Arc;

/// The sound of a dying body.
#[derive(Debug, Clone, PartialEq)]
pub struct DeathCry {
    /// Whether it plays at all.
    pub wanted: bool,
    /// None for a body without a voice.
    pub sound: Option<String>,
    /// Sound source id or minus one for none.
    pub source: i32,
    /// Loudness.
    pub volume: f32,
    /// Pitch.
    pub pitch: f32,
}

impl DeathCry {
    /// The encoded sound at a place.
    pub fn packet(&self, pos: Vec3, seed: i64) -> Option<Arc<Vec<u8>>> {
        let heard = self.wanted && self.source >= 0;
        let name = self.sound.as_deref().filter(|_| heard)?;
        sound_packet(name, self.source, pos, self.volume, self.pitch, seed)
    }
}

/// A death as plugins see it. Listeners may change all of it.
#[derive(Debug, Clone)]
pub struct Passing {
    /// Items that drop.
    pub drops: Vec<ItemStack>,
    /// Experience that drops.
    pub xp: i32,
    /// Sound it plays.
    pub cry: DeathCry,
    /// Health of a body that a listener saves.
    pub revive: f64,
    /// True when a listener cancelled the death.
    pub saved: bool,
}

/// What a dead mob still has to give.
#[derive(Debug)]
pub(crate) struct Estate {
    pub drops: Vec<ItemStack>,
    /// Worn things that are part of the drops.
    pub gear: Vec<usize>,
    pub xp: i32,
    /// Experience of its kind without a plugin.
    pub worth: i32,
    /// Who killed the mob.
    pub killer: Option<i32>,
}

/// The second sound of a hit by thorns.
pub fn thorns_sound(src: &DamageSource, source: i32, pos: Vec3, seed: i64) -> Option<Arc<Vec<u8>>> {
    if !src.by_thorns() {
        return None;
    }
    sound_packet("minecraft:enchant.thorns.hit", source, pos, 1.0, 1.0, seed)
}
