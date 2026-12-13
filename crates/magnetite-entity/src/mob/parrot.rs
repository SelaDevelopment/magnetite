// Parrots copying the voices of mobs nearby, like Parrot imitateNearbyMobs and getAmbient.

use crate::entity::{Effect, Entity, Level, NearEntity};
use crate::math::{Aabb, Rng, Vec3};
use crate::sound::sound_packet;

/// Mob types a parrot imitates with the voice it uses, in the vanilla order.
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

/// The imitation sound of a mob type a parrot copies, none for the others.
pub fn imitation_of(kind: &str) -> Option<String> {
    let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
    VOICES
        .iter()
        .find(|(k, _)| *k == short)
        .map(|(_, v)| format!("minecraft:entity.parrot.imitate.{v}"))
}

/// Parrot voice pitch, like Parrot getPitch.
pub fn parrot_pitch(rng: &mut Rng) -> f32 {
    (rng.next_float() - rng.next_float()) * 0.2 + 1.0
}

/// The ambient sound of a parrot, now and then a mob voice outside peaceful, like Parrot getAmbient.
pub fn parrot_ambient(difficulty: u8, rng: &mut Rng) -> String {
    if difficulty != 0 && rng.next_int(1000) == 0 {
        let i = rng.next_int(VOICES.len() as i32) as usize;
        return format!("minecraft:entity.parrot.imitate.{}", VOICES[i].1);
    }
    "minecraft:entity.parrot.ambient".to_owned()
}

/// Plays the voice of a random mob near a body at its position, true when one was heard, like imitateNearbyMobs.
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
        .filter(|n| touches(n, &area) && !level.silent(n.id))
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

// True when the body of an entity found nearby reaches into an area.
fn touches(n: &NearEntity, area: &Aabb) -> bool {
    let Some(k) = magnetite_data::entities::by_id(n.kind) else {
        return false;
    };
    let half = f64::from(k.width) / 2.0;
    let body = Aabb::new(
        Vec3::new(n.pos.x - half, n.pos.y, n.pos.z - half),
        Vec3::new(
            n.pos.x + half,
            n.pos.y + f64::from(k.height),
            n.pos.z + half,
        ),
    );
    body.intersects(area)
}

impl<P> Entity<P> {
    // A parrot copies a mob nearby now and then with the level random, like the start of Parrot aiStep.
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

    // The ambient sound of a parrot drawn with the level random, like Parrot getAmbientSound.
    pub(super) fn parrot_ambient_sound(&mut self, level: &impl Level) -> String {
        let difficulty = level.difficulty();
        match level.level_rng() {
            Some(r) => parrot_ambient(difficulty, &mut r.borrow_mut()),
            None => parrot_ambient(difficulty, &mut self.rng),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::tests::TestWorld;

    // A world with some entities around, one of them silent.
    struct Near {
        world: TestWorld,
        list: Vec<NearEntity>,
        quiet: i32,
    }

    impl crate::physics::BlockView for Near {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            crate::physics::BlockView::block(&self.world, x, y, z)
        }
    }

    impl Level for Near {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, _: i32) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
            out.extend(self.list.iter().copied());
        }
        fn silent(&self, id: i32) -> bool {
            id == self.quiet
        }
    }

    fn near(kind: &str, id: i32, x: f64) -> NearEntity {
        NearEntity {
            id,
            kind: magnetite_data::entities::by_name(kind).unwrap().id,
            pos: Vec3::new(x, 0.0, 0.0),
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        }
    }

    fn heard(level: &Near) -> usize {
        let mut rng = Rng::new(9);
        let body = Aabb::of_entity(Vec3::ZERO, 0.5, 0.9);
        (0..400)
            .filter(|_| {
                let mut fx = Vec::new();
                let done = imitate_nearby_mobs(level, true, body, Vec3::ZERO, 6, &mut rng, &mut fx);
                assert_eq!(done, !fx.is_empty());
                done
            })
            .count()
    }

    #[test]
    fn parrots_copy_loud_mobs_within_twenty_blocks_half_the_time() {
        assert_eq!(
            imitation_of("minecraft:zombie").as_deref(),
            Some("minecraft:entity.parrot.imitate.zombie")
        );
        assert_eq!(imitation_of("minecraft:cow"), None);
        let mut level = Near {
            world: TestWorld::default(),
            list: vec![near("zombie", 2, 10.0), near("cow", 3, 2.0)],
            quiet: 0,
        };
        let n = heard(&level);
        assert!(
            (150..250).contains(&n),
            "about half the calls copy the zombie, got {n}"
        );
        level.quiet = 2;
        assert_eq!(heard(&level), 0, "a silent zombie gives nothing to copy");
        level.quiet = 0;
        level.list = vec![near("zombie", 2, 25.0)];
        assert_eq!(heard(&level), 0, "too far away");
        let mut rng = Rng::new(1);
        assert!(
            (0..5000).all(|_| parrot_ambient(0, &mut rng) == "minecraft:entity.parrot.ambient")
        );
    }
}
