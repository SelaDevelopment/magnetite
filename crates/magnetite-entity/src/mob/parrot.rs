// Parrots copying the voices of mobs nearby.

use crate::entity::{Effect, Entity, Level, NearEntity};
use crate::math::{Aabb, Rng, Vec3};
use crate::sound::sound_packet;

/// Mob types a parrot imitates with the voice it uses.
const VOICES: [(&str, &str); 42] = [
    ("blaze", "blaze"),
    ("bogged", "bogged"),
    ("breeze", "breeze"),
    ("camel_husk", "camel_husk"),
    ("cave_spider", "spider"),
    ("creaking", "creaking"),
    ("creeper", "creeper"),
    ("drowned", "drowned"),
    ("elder_guardian", "elder_guardian"),
    ("ender_dragon", "ender_dragon"),
    ("endermite", "endermite"),
    ("evoker", "evoker"),
    ("frostbite", "frostbite"),
    ("ghast", "ghast"),
    ("guardian", "guardian"),
    ("hoglin", "hoglin"),
    ("husk", "husk"),
    ("illusioner", "illusioner"),
    ("magma_cube", "magma_cube"),
    ("parched", "parched"),
    ("phantom", "phantom"),
    ("piglin", "piglin"),
    ("piglin_brute", "piglin_brute"),
    ("pillager", "pillager"),
    ("ravager", "ravager"),
    ("shulker", "shulker"),
    ("silverfish", "silverfish"),
    ("skeleton", "skeleton"),
    ("slime", "slime"),
    ("spider", "spider"),
    ("stray", "stray"),
    ("vex", "vex"),
    ("vindicator", "vindicator"),
    ("warden", "warden"),
    ("witch", "witch"),
    ("wither", "wither"),
    ("wither_skeleton", "wither_skeleton"),
    ("zoglin", "zoglin"),
    ("zombie", "zombie"),
    ("zombie_horse", "zombie_horse"),
    ("zombie_nautilus", "zombie_nautilus"),
    ("zombie_villager", "zombie_villager"),
];

/// The imitation sound of a mob type a parrot copies.
pub fn imitation_of(kind: &str) -> Option<String> {
    let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
    VOICES
        .iter()
        .find(|(k, _)| *k == short)
        .map(|(_, v)| format!("minecraft:entity.parrot.imitate.{v}"))
}

/// Parrot voice pitch.
pub fn parrot_pitch(rng: &mut Rng) -> f32 {
    (rng.next_float() - rng.next_float()) * 0.2 + 1.0
}

/// The ambient sound of a parrot.
pub fn parrot_ambient(difficulty: u8, rng: &mut Rng) -> String {
    if difficulty != 0 && rng.next_int(1000) == 0 {
        let i = rng.next_int(VOICES.len() as i32) as usize;
        return format!("minecraft:entity.parrot.imitate.{}", VOICES[i].1);
    }
    "minecraft:entity.parrot.ambient".to_owned()
}

/// Plays the voice of a random mob near a body at its position.
pub fn imitate_nearby_mobs(
    level: &impl Level,
    alive_and_loud: bool,
    body: Aabb,
    pos: Vec3,
    source: i32,
    rng: &mut Rng,
    fx: &mut Vec<Effect>,
) -> bool {
    if !alive_and_loud || rng.next_int(2) != 0 {
        return false;
    }
    let area = body.inflate(20.0, 20.0, 20.0);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    let voices: Vec<(NearEntity, String)> = near
        .into_iter()
        .filter(|n| n.bbox().intersects(&area) && !level.silent(n.id))
        .filter_map(|n| {
            let kind = magnetite_data::entities::by_id(n.kind)?;
            Some((n, imitation_of(kind.name)?))
        })
        .collect();
    if voices.is_empty() {
        return false;
    }
    let i = rng.next_int(voices.len() as i32) as usize;
    let pitch = parrot_pitch(rng);
    let seed = rng.next_long();
    if let Some(packet) = sound_packet(&voices[i].1, source, pos, 0.7, pitch, seed) {
        fx.push(Effect::Sound { pos, packet });
    }
    true
}

impl<P> Entity<P> {
    // A parrot copies a mob nearby now and then with the level random.
    pub(super) fn parrot_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let loud = self.is_alive() && !self.is_silent();
        let (body, pos) = (self.bbox(), self.pos);
        let mut roll = |rng: &mut Rng| {
            if rng.next_int(400) == 0 {
                imitate_nearby_mobs(level, loud, body, pos, crate::sound::NEUTRAL, rng, fx);
            }
        };
        match level.level_rng() {
            Some(r) => roll(&mut r.borrow_mut()),
            None => roll(&mut self.rng),
        }
    }

    // The ambient sound of a parrot drawn with the level random.
    pub(super) fn parrot_ambient_sound(&mut self, level: &impl Level) -> String {
        let difficulty = level.difficulty();
        match level.level_rng() {
            Some(r) => parrot_ambient(difficulty, &mut r.borrow_mut()),
            None => parrot_ambient(difficulty, &mut self.rng),
        }
    }
}

#[cfg(test)]
mod tests {}
