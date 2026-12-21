// Enderman and shulker teleports with their game events.

use super::shulker::STEPS;
use crate::birth::SpawnReason;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::gameevent::{GameEvent, containing};
use crate::math::{Aabb, Vec3, mth};
use crate::mob_hooks::{self, escape};
use crate::physics::Shaper;
use crate::size::Size;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::shulker;
use magnetite_protocol::types::MetaValue;

/// Level event of the particles a shulker leaves on its way.
const SHULKER_TRAIL: i32 = 2016;
/// Level event of the particles an enderman leaves on its way.
const ENDERMAN_TRAIL: i32 = 2018;

fn tag_has(state: u32, tag: &str) -> bool {
    super::control::in_block_tag(state, tag)
}

/// Packs the way between two blocks for the particles of a teleport.
pub fn trail(from: [i32; 3], to: [i32; 3]) -> i32 {
    let [x, y, z] = std::array::from_fn(|i| (to[i] - from[i]).clamp(-127, 127) + 127);
    x << 16 | y << 8 | z
}

/// Where a random teleport to a point ends and the ground there. None without room.
pub fn random_landing(
    level: &impl Level,
    size: Size,
    dim: u8,
    to: Vec3,
    avoid: &str,
) -> Option<(Vec3, u32)> {
    let to = level.border().map_or(to, |b| b.clamp(to));
    let [x, mut y, z] = containing(to.to_array());
    if !level.has_chunk_at(x, z) {
        return None;
    }
    let lowest = magnetite_data::dims::type_of(dim).min_y;
    let mut feet = to.y;
    let ground = loop {
        if y <= lowest {
            return None;
        }
        y -= 1;
        let s = level.block(x, y, z);
        if tag_has(s, "minecraft:entities_can_teleport_to") {
            break s;
        }
        feet -= 1.0;
    };
    let at = Vec3::new(to.x, feet, to.z);
    let body = size.at(at);
    let bad = tag_has(ground, avoid) || !has_room(level, &Shaper::NONE, at, &body);
    (!bad && !box_has(level, &body, avoid)).then_some((at, ground))
}

/// True when a body fits at a place without touching blocks or fluids or solid entities.
pub(super) fn has_room(level: &impl Level, who: &Shaper, at: Vec3, body: &Aabb) -> bool {
    if level.border().is_some_and(|b| b.stops(at.x, at.z, body)) {
        return false;
    }
    let mut others = Vec::new();
    level.solids(body, who, &mut others);
    others.is_empty() && box_clear(level, body)
}

fn box_clear(level: &impl Level, b: &Aabb) -> bool {
    let (x0, x1) = (b.min.x.floor() as i32, (b.max.x - 1.0e-7).floor() as i32);
    let (y0, y1) = (b.min.y.floor() as i32, (b.max.y - 1.0e-7).floor() as i32);
    let (z0, z1) = (b.min.z.floor() as i32, (b.max.z - 1.0e-7).floor() as i32);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let s = level.block(x, y, z);
                if blocks::fluid(s) != Fluid::None {
                    return false;
                }
                for c in blocks::collision_boxes(s) {
                    let o = [x as f64, y as f64, z as f64];
                    let hit = Aabb::new(
                        Vec3::new(o[0] + c[0], o[1] + c[1], o[2] + c[2]),
                        Vec3::new(o[0] + c[3], o[1] + c[4], o[2] + c[5]),
                    );
                    if hit.intersects(b) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

// True when any block in a box is in a block tag.
fn box_has(level: &impl Level, b: &Aabb, tag: &str) -> bool {
    let (x0, x1) = (b.min.x.floor() as i32, b.max.x.floor() as i32);
    let (y0, y1) = (b.min.y.floor() as i32, b.max.y.floor() as i32);
    let (z0, z1) = (b.min.z.floor() as i32, b.max.z.floor() as i32);
    (x0..=x1).any(|x| (y0..=y1).any(|y| (z0..=z1).any(|z| tag_has(level.block(x, y, z), tag))))
}

impl<P> Entity<P> {
    /// Notes damage an enderman answers with a teleport.
    pub(crate) fn enderman_hurt_note(&mut self, src: &DamageSource) -> bool {
        let rides = self.vehicle.is_some();
        // Only the clean water of a thrown potion hurts it.
        if let Some(water) = src.note.potion {
            if !rides {
                self.m().x.teleports = 64;
            }
            return !water;
        }
        if rides {
            return false;
        }
        if src.is("minecraft:is_projectile") {
            self.m().x.teleports = 64;
            return true;
        }
        // Harm without an attacker makes it blink away nine times in ten.
        if src.attacker.is_none() && self.rng.next_int(10) != 0 {
            self.m().x.teleports = 1;
        }
        false
    }

    /// Notes damage a shulker may answer with a teleport.
    pub(crate) fn shulker_hurt_note(&mut self, src: &DamageSource) {
        let m = self.m();
        if m.health < m.max_health * 0.5 && self.rng.next_int(4) == 0 {
            self.m().x.teleports = 1;
        } else if src.note.bullet && self.peek() != 0 {
            let m = self.m();
            m.x.teleports = 1;
            m.x.duplicates = true;
        }
    }

    // A shulker that got away from a bullet may leave another one behind.
    fn shulker_duplicate(&mut self, level: &impl Level, old: Vec3, fx: &mut Vec<Effect>) {
        let area = self.size().at(old).inflate(8.0, 8.0, 8.0);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        let others = near
            .iter()
            .filter(|n| n.id != self.id && n.kind == self.kind.id && n.alive)
            .filter(|n| n.bbox().intersects(&area))
            .count();
        let here = usize::from(self.bbox().intersects(&area));
        if self.rng.next_float() < ((others + here) as f32 - 1.0) / 5.0 {
            return;
        }
        let Some(mut child) = super::new_mob(0, self.kind, old, crate::entity::entity_rng()) else {
            return;
        };
        let color = shulker::DATA_COLOR_ID.index;
        if let Some(c) = self.meta.get(color) {
            child.meta.init(color, c.clone());
        }
        child.birth.reason = SpawnReason::Breeding;
        if let Some(child) = mob_hooks::shulker_duplicate(self, child) {
            fx.push(Effect::Spawn(Box::new(child)));
        }
    }

    /// Vanilla Enderman teleport to a random point.
    pub fn enderman_teleport(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        if self.vehicle.is_some() || !self.is_alive() {
            return false;
        }
        let x = self.pos.x + (self.rng.next_double() - 0.5) * 64.0;
        let y = self.pos.y + (self.rng.next_int(64) - 32) as f64;
        let z = self.pos.z + (self.rng.next_double() - 0.5) * 64.0;
        self.enderman_teleport_to(level, x, y, z, fx)
    }

    /// A jump of about sixteen blocks toward a point.
    pub fn enderman_teleport_towards(
        &mut self,
        level: &impl Level,
        to: Vec3,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.vehicle.is_some() || !self.is_alive() {
            return false;
        }
        let mid = self.pos.y + f64::from(self.size().height) * 0.5;
        let dir = Vec3::new(self.pos.x - to.x, mid - to.y, self.pos.z - to.z).normalize();
        let x = self.pos.x + (self.rng.next_double() - 0.5) * 8.0 - dir.x * 16.0;
        let y = self.pos.y + (self.rng.next_int(16) - 8) as f64 - dir.y * 16.0;
        let z = self.pos.z + (self.rng.next_double() - 0.5) * 8.0 - dir.z * 16.0;
        self.enderman_teleport_to(level, x, y, z, fx)
    }

    // Vanilla Enderman teleport to a point.
    fn enderman_teleport_to(
        &mut self,
        level: &impl Level,
        x: f64,
        y: f64,
        z: f64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let old = self.pos;
        let avoid = "minecraft:enderman_does_not_teleport_to";
        let to = Vec3::new(x, y, z);
        let Some((at, ground)) = random_landing(level, self.size(), self.dim, to, avoid) else {
            return false;
        };
        // Never onto water.
        if blocks::fluid(ground) == Fluid::Water {
            return false;
        }
        // Plugins see both places and may move the target.
        let from = [old.x, old.y, old.z, 0.0, 0.0];
        let Some(to) = crate::entity_events::teleport(
            crate::entity_events::Who::of(self),
            from,
            [at.x, at.y, at.z, 0.0, 0.0],
        ) else {
            return false;
        };
        self.pos = Vec3::new(to[0], to[1], to[2]);
        self.start_way();
        self.needs_sync = true;
        self.m().nav.stop();
        self.broadcast_event(46, fx);
        self.game_event_at(GameEvent::Teleport, old.to_array(), None, fx);
        if !self.is_silent() {
            let here = containing(old.to_array());
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: ENDERMAN_TRAIL,
                pos: here,
                data: trail(here, containing(self.pos.to_array())),
            }));
        }
        let packet = crate::sound::sound_packet(
            "minecraft:entity.enderman.teleport",
            5,
            old,
            1.0,
            1.0,
            self.rng.next_long(),
        );
        if let Some(packet) = packet {
            fx.push(Effect::Sound { pos: old, packet });
        }
        self.play_sound("minecraft:entity.enderman.teleport", 1.0, 1.0, fx);
        true
    }

    // A free cell next to a solid face.
    pub(super) fn shulker_teleport(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        if self.m().x.no_ai || !self.is_alive() {
            return false;
        }
        let old = containing(self.pos.to_array());
        for _ in 0..5 {
            let t = [
                old[0] + self.rng.next_int(17) - 8,
                old[1] + self.rng.next_int(17) - 8,
                old[2] + self.rng.next_int(17) - 8,
            ];
            if t[1] <= magnetite_data::dims::type_of(self.dim).min_y
                || !level.within_border(t[0], t[2])
                || !blocks::is_air_state(level.block(t[0], t[1], t[2]))
            {
                continue;
            }
            let cell = Aabb::new(
                Vec3::new(t[0] as f64, t[1] as f64, t[2] as f64),
                Vec3::new(t[0] as f64 + 1.0, t[1] as f64 + 1.0, t[2] as f64 + 1.0),
            )
            .deflate(1.0e-6);
            if !has_room(level, &self.shaper(), self.pos, &cell) {
                continue;
            }
            let Some(face) = self.cling_side(level, t) else {
                continue;
            };
            let d = STEPS[usize::from(face)];
            let against = level.block(t[0] + d[0], t[1] + d[1], t[2] + d[2]);
            if tag_has(against, "minecraft:shulker_does_not_teleport_to") {
                continue;
            }
            // Plugins see the block corner with the old rotation and may pick another block.
            let (yaw, pitch) = (f64::from(self.yaw), f64::from(self.pitch));
            let from = [self.pos.x, self.pos.y, self.pos.z, yaw, pitch];
            let to = [t[0] as f64, t[1] as f64, t[2] as f64, yaw, pitch];
            let Some(to) =
                crate::entity_events::teleport(crate::entity_events::Who::of(self), from, to)
            else {
                return false;
            };
            let t = [to[0].floor(), to[1].floor(), to[2].floor()];
            self.play_sound("minecraft:entity.shulker.teleport", 1.0, 1.0, fx);
            self.pos = Vec3::new(t[0] + 0.5, t[1], t[2] + 0.5);
            self.start_way();
            self.needs_sync = true;
            self.game_event_at(GameEvent::Teleport, crate::gameevent::center(old), None, fx);
            let now = containing(self.pos.to_array());
            let [x, y, z] = std::array::from_fn(|i| (now[i] - old[i] + 8) & 0xff);
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: SHULKER_TRAIL,
                pos: old,
                data: x << 16 | y << 8 | z,
            }));
            self.set_attach_face(face);
            self.m().x.shell.cell = Some(now);
            self.meta
                .set(shulker::DATA_PEEK_ID.index, MetaValue::Byte(0));
            self.set_target(level, None, crate::entity_events::reason::UNKNOWN);
            return true;
        }
        false
    }

    /// Teleports an enderman or shulker owes from damage.
    pub(crate) fn owed_teleports(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let name = self.m().x.name;
        let tries = std::mem::take(&mut self.m().x.teleports);
        match name {
            "enderman" if tries > 0 => {
                let why = if tries > 1 {
                    escape::INDIRECT
                } else {
                    escape::CRITICAL_HIT
                };
                if mob_hooks::enderman_escape(self, why) {
                    return;
                }
                for _ in 0..tries {
                    if self.enderman_teleport(level, fx) {
                        break;
                    }
                }
            }
            "shulker" if tries > 0 => {
                let old = self.pos;
                let duplicates = std::mem::take(&mut self.m().x.duplicates);
                if self.shulker_teleport(level, fx) && duplicates {
                    self.shulker_duplicate(level, old, fx);
                }
            }
            _ => {}
        }
    }

    /// Teleports an enderman or shulker asked for.
    pub(crate) fn teleport_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.owed_teleports(level, fx);
        if self.m().x.name != "enderman" {
            return;
        }
        self.enderman_rage();
        let p = containing(self.pos.to_array());
        let eye = mth::floor(self.pos.y + self.eye_height());
        let bright = level.brightness(p[0], eye, p[2]);
        if level.is_day()
            && self.age >= self.m().x.provoked + 600
            && bright > 0.5
            && level.sees_sky(p[0], p[1], p[2])
            && self.rng.next_float() * 30.0 < (bright - 0.4) * 2.0
            && !mob_hooks::enderman_escape(self, escape::RUNAWAY)
        {
            self.set_target(level, None, crate::entity_events::reason::UNKNOWN);
            self.enderman_teleport(level, fx);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::entity::{DamageSource, Effect, spawned};
    use crate::gameevent::GameEvent;
    use crate::math::{Rng, Vec3};
    use crate::physics::tests::TestWorld;

    fn mob(name: &str) -> crate::entity::Entity<()> {
        let kind = magnetite_data::entities::by_name(name).unwrap();
        let mut e =
            spawned(super::super::new_mob(1, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(9)).unwrap());
        e.on_ground = true;
        e
    }

    #[test]
    fn arrows_make_an_enderman_teleport_instead_of_hurting() {
        let world = TestWorld::default();
        let mut e = mob("enderman");
        let mut fx = Vec::new();
        let arrow = DamageSource::projectile("minecraft:arrow", Some(5), true, Vec3::ZERO);
        assert!(!e.hurt(&arrow, 6.0, 1, &mut fx));
        let before = e.pos;
        e.tick_mob(&world, &mut fx);
        assert_ne!(e.pos, before, "the enderman moved away");
        let teleported = fx.iter().any(|f| {
            matches!(f, Effect::GameEvent(g) if g.event == GameEvent::Teleport && g.pos == before.to_array())
        });
        assert!(teleported, "the teleport event sits at the old spot");
    }

    #[test]
    fn only_clean_water_of_a_thrown_potion_hurts_an_enderman() {
        let world = TestWorld::default();
        let splash = |water: bool, rides: bool| {
            let mut e = mob("enderman");
            e.vehicle = rides.then_some(77);
            let mut src = DamageSource::projectile("minecraft:magic", Some(5), true, Vec3::ZERO);
            src.note.potion = Some(water);
            let mut fx = Vec::new();
            let hurt = e.hurt(&src, 1.0, 1, &mut fx);
            let before = e.pos;
            e.tick_mob(&world, &mut fx);
            (hurt, e.pos.distance_sqr(before) > 4.0)
        };
        assert_eq!(splash(true, false), (true, true));
        assert_eq!(splash(false, false), (false, true));
        assert_eq!(splash(false, true), (false, false), "a rider stays");
    }

    #[test]
    fn walking_mobs_step_with_sounds() {
        let world = TestWorld::default();
        let mut e = mob("zombie");
        let mut fx = Vec::new();
        for _ in 0..12 {
            e.movement_events(&world, Vec3::new(0.3, 0.0, 0.0), &mut fx);
            e.pos.x += 0.3;
        }
        let steps = fx
            .iter()
            .filter(|f| matches!(f, Effect::GameEvent(g) if g.event == GameEvent::Step))
            .count();
        let sounds = fx
            .iter()
            .filter(|f| matches!(f, Effect::Sound { .. }))
            .count();
        assert!(steps >= 1, "a zombie walking two blocks steps");
        assert_eq!(steps, sounds, "each step plays the zombie step sound");
    }
}
