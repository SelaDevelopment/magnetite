// The creaking, frozen while watched, bound to its creaking heart, like Creaking and CreakingAi.

use super::nav;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer};
use crate::gameevent::GameEvent;
use crate::math::{Vec3, mth};
use crate::physics::clip_blocks_for;
use magnetite_data::entity_data::creaking;
use magnetite_protocol::types::{BlockPos, MetaValue};

const ATTACK_INTERVAL: i32 = 40;
const ACTIVATION_RANGE_SQ: f64 = 144.0;
/// Death ticks a creaking twitches before it crumbles, like TWITCH_DEATH_DURATION.
const TWITCH_DEATH_TICKS: i32 = 45;

/// State of a creaking brain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CreakingBrain {
    attack_target: Option<i32>,
    walk: Option<(Vec3, f64)>,
    look_target: Option<i32>,
    look_wait: i32,
    idle_wait: i32,
    attack_cooling: i32,
    invulnerable: i32,
    stuck: i32,
}

impl<P> Entity<P> {
    fn creaking(&mut self) -> &mut CreakingBrain {
        self.m()
            .x
            .creaking
            .get_or_insert_with(|| Box::new(CreakingBrain::default()))
    }

    fn creaking_flag(&self, index: u8) -> bool {
        matches!(self.meta.get(index), Some(MetaValue::Boolean(true)))
    }

    /// Home heart of a creaking, none for a creaking that roams free.
    pub fn creaking_home(&self) -> Option<[i32; 3]> {
        match self.meta.get(creaking::HOME_POS.index) {
            Some(MetaValue::OptionalBlockPos(Some(p))) => Some([p.x, p.y, p.z]),
            _ => None,
        }
    }

    /// Binds a creaking to a heart, like setTransient.
    pub fn set_creaking_home(&mut self, pos: [i32; 3]) {
        self.meta.set(
            creaking::HOME_POS.index,
            MetaValue::OptionalBlockPos(Some(BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            })),
        );
    }

    /// True while a creaking may move, false while a player watches it.
    pub fn creaking_can_move(&self) -> bool {
        !matches!(
            self.meta.get(creaking::CAN_MOVE.index),
            Some(MetaValue::Boolean(false))
        )
    }

    fn creaking_active(&self) -> bool {
        self.creaking_flag(creaking::IS_ACTIVE.index)
    }

    /// Damage reaction of a creaking bound to a heart, true when it was handled here.
    pub(crate) fn creaking_hurt(
        &mut self,
        src: &DamageSource,
        fx: &mut Vec<Effect>,
    ) -> Option<bool> {
        let home = self.creaking_home()?;
        if src.is("minecraft:bypasses_invulnerability") {
            return None;
        }
        if self.creaking().invulnerable > 0 || self.m().is_dead_or_dying() {
            return Some(false);
        }
        if src.attacker.is_none() {
            return Some(false);
        }
        self.creaking().invulnerable = 8;
        self.broadcast_event(66, fx);
        self.game_event(GameEvent::EntityAction, fx);
        if src.by_player {
            fx.push(Effect::Game(GameOp::CreakingHurt { heart: home }));
        }
        let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
        self.play_sound("minecraft:entity.creaking.sway", 1.0, pitch, fx);
        Some(true)
    }

    // A player looks at the creaking, like isLookingAtMe at the eye, body and feet heights.
    fn watched_by(&self, level: &impl Level, p: &NearPlayer) -> bool {
        let Some((yaw, pitch)) = level.look_of(p.id) else {
            return false;
        };
        let look = mth::view_vector(yaw, pitch).normalize();
        let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
        let my_eye = self.pos.y + self.eye_height();
        for h in [my_eye, self.pos.y + 0.5, (my_eye + self.pos.y) / 2.0] {
            let to = Vec3::new(self.pos.x, h, self.pos.z);
            let dir = (to - eye).normalize();
            let dot = look.x * dir.x + look.y * dir.y + look.z * dir.z;
            if dot > 0.5 && clip_blocks_for(level, eye, to, &level.shaper(p.id)).is_none() {
                return true;
            }
        }
        false
    }

    fn creaking_sound(&mut self, name: &str, fx: &mut Vec<Effect>) {
        let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
        self.play_sound(name, 1.0, pitch, fx);
    }

    // Vanilla checkCanMove with activation and deactivation.
    fn creaking_check_move(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let range = self.m().follow_range;
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(range, range, range), &mut near);
        let players: Vec<NearPlayer> = near
            .iter()
            .filter(|n| n.is_player && n.alive && n.pos.distance_sqr(self.pos) <= range * range)
            .filter_map(|n| level.player(n.id))
            .collect();
        let active = self.creaking_active();
        if players.is_empty() {
            if active {
                self.creaking_deactivate(fx);
            }
            return true;
        }
        let mut potential = false;
        for p in &players {
            if !p.attackable {
                continue;
            }
            potential = true;
            if (!active || !level.disguised(p.id)) && self.watched_by(level, p) {
                if active {
                    return false;
                }
                if p.pos.distance_sqr(self.pos) < ACTIVATION_RANGE_SQ {
                    self.creaking().attack_target = Some(p.id);
                    self.game_event(GameEvent::EntityAction, fx);
                    self.creaking_sound("minecraft:entity.creaking.activate", fx);
                    self.meta
                        .set(creaking::IS_ACTIVE.index, MetaValue::Boolean(true));
                    return false;
                }
            }
        }
        if !potential && active {
            self.creaking_deactivate(fx);
        }
        true
    }

    fn creaking_deactivate(&mut self, fx: &mut Vec<Effect>) {
        self.creaking().attack_target = None;
        self.game_event(GameEvent::EntityAction, fx);
        self.creaking_sound("minecraft:entity.creaking.deactivate", fx);
        self.meta
            .set(creaking::IS_ACTIVE.index, MetaValue::Boolean(false));
    }

    /// One creaking tick before its brain, the heart check and freezing, like tick and aiStep.
    pub(crate) fn creaking_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if let Some(home) = self.creaking_home()
            && level.heart_protector(home) != Some(self.uuid)
        {
            self.set_health(0.0);
            return;
        }
        {
            let b = self.creaking();
            b.invulnerable = (b.invulnerable - 1).max(0);
            b.attack_cooling = (b.attack_cooling - 1).max(0);
        }
        if self.creaking_home().is_some() && self.creaking_player_stuck(level) {
            self.creaking_tear_down(fx);
            return;
        }
        let could = self.creaking_can_move();
        let can = self.creaking_check_move(level, fx);
        if can != could {
            self.game_event(GameEvent::EntityAction, fx);
            if can {
                self.creaking_sound("minecraft:entity.creaking.unfreeze", fx);
            } else {
                let m = self.m();
                m.nav.stop();
                m.zza = 0.0;
                m.speed = 0.0;
                self.vel = Vec3::new(0.0, self.vel.y, 0.0);
                self.creaking_sound("minecraft:entity.creaking.freeze", fx);
            }
        }
        self.meta
            .set(creaking::CAN_MOVE.index, MetaValue::Boolean(can));
        self.m().sounds.ambient = if self.creaking_active() {
            String::new()
        } else {
            "minecraft:entity.creaking.ambient".to_owned()
        };
        if !can {
            let m = self.m();
            m.nav.stop();
            m.zza = 0.0;
            m.jump_requested = false;
            return;
        }
        if self.water_height > self.fluid_jump_threshold() && self.rng.next_float() < 0.8 {
            self.m().jump_requested = true;
        }
        match self.creaking().attack_target {
            Some(t) => self.creaking_fight(level, t, fx),
            None => self.creaking_idle(level),
        }
        self.creaking_walk(level);
    }

    fn creaking_fight(&mut self, level: &impl Level, t: i32, fx: &mut Vec<Effect>) {
        let eye = Vec3::new(self.pos.x, self.pos.y + self.eye_height(), self.pos.z);
        let target = level.player(t).filter(|p| {
            let to = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
            p.attackable && self.clip(level, eye, to).is_none()
        });
        // A target no longer seen and attackable is dropped, like StopAttackingIfTargetInvalid.
        let Some(p) = target else {
            let unknown = crate::entity_events::reason::UNKNOWN;
            if crate::entity_events::target(self, level, Some(t), None, unknown).is_some() {
                self.creaking().attack_target = None;
            }
            return;
        };
        let look = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
        self.m().look.set_look_at(look);
        let reach = self
            .bbox()
            .inflate(0.8284271247461903, 0.0, 0.8284271247461903);
        let pbox = crate::math::Aabb::of_entity(p.pos, 0.6, 1.8);
        if reach.intersects(&pbox) {
            self.creaking().walk = None;
            if self.creaking().attack_cooling <= 0 {
                self.creaking().attack_cooling = ATTACK_INTERVAL;
                self.swing_and_hit(p.id, fx);
            }
        } else {
            self.creaking().walk = Some((p.pos, 1.0));
        }
    }

    fn swing_and_hit(&mut self, target: i32, fx: &mut Vec<Effect>) {
        super::goals::swing_for_attack(self, fx);
        self.broadcast_event(4, fx);
        self.creaking_sound("minecraft:entity.creaking.attack", fx);
        let dmg = self.m().x.attack;
        fx.push(Effect::Hurt {
            target,
            src: DamageSource::mob_attack(self.id, self.pos),
            amount: dmg,
        });
    }

    fn creaking_idle(&mut self, level: &impl Level) {
        // Look at a nearby player now and then.
        let wait = self.creaking().look_wait - 1;
        self.creaking().look_wait = wait;
        if wait <= 0 {
            self.creaking().look_wait = 30 + self.rng.next_int(31);
            self.creaking().look_target = level.nearest_player(self.pos, 8.0).map(|p| p.id);
        }
        if let Some(p) = self.creaking().look_target.and_then(|id| level.player(id)) {
            self.m()
                .look
                .set_look_at(Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z));
        }
        // Stroll, walk to the looked at player or wait, like the idle RunOne.
        if self.creaking().walk.is_some() {
            return;
        }
        let wait = self.creaking().idle_wait - 1;
        self.creaking().idle_wait = wait;
        if wait > 0 {
            return;
        }
        match self.rng.next_int(5) {
            0 | 1 => {
                if let Some(p) = nav::random_pos(self, level, 10, 7, true) {
                    self.creaking().walk = Some((p, 0.3));
                }
                self.creaking().idle_wait = 1;
            }
            2 | 3 => {
                let to = self.creaking().look_target.and_then(|id| level.player(id));
                if let Some(p) = to {
                    self.creaking().walk = Some((p.pos, 0.3));
                }
                self.creaking().idle_wait = 1;
            }
            _ => self.creaking().idle_wait = 30 + self.rng.next_int(31),
        }
    }

    // Vanilla MoveToTargetSink for the creaking walk target.
    fn creaking_walk(&mut self, level: &impl Level) {
        let Some((at, speed)) = self.creaking().walk else {
            return;
        };
        let home = self.creaking_home();
        if home.is_some_and(|h| {
            let d = Vec3::new(h[0] as f64, h[1] as f64, h[2] as f64);
            d.distance_sqr(at) > 1024.0 && d.distance_sqr(at) >= d.distance_sqr(self.pos)
        }) {
            self.creaking().walk = None;
            return;
        }
        if at.distance_sqr(self.pos) <= 2.0 {
            self.creaking().walk = None;
            self.m().nav.stop();
            return;
        }
        if (self.m().nav.is_done() || self.age.is_multiple_of(10))
            && !nav::move_to(self, level, at, speed)
        {
            self.creaking().walk = None;
        }
    }

    // Crumbles away at once into wood and heart bits, like Creaking tearDown.
    fn creaking_tear_down(&mut self, fx: &mut Vec<Effect>) {
        let b = self.bbox();
        let center = (b.min + b.max) * 0.5;
        let spread = (b.max - b.min) * 0.3;
        let wood = magnetite_data::blocks::default_state("pale_oak_wood").unwrap_or(0);
        crumble(wood, center, spread, 100, fx);
        // An awake heart, like the second particle burst of tearDown.
        let heart = magnetite_data::blocks::by_name("creaking_heart")
            .and_then(|b| b.state_with(&[("creaking_heart_state", "awake")]))
            .unwrap_or(0);
        crumble(heart, center, spread, 10, fx);
        self.creaking_sound("minecraft:entity.creaking.death", fx);
        self.remove(fx);
    }

    /// True while a heart bound creaking twitches to death, like isTearingDown.
    pub fn creaking_tearing_down(&self) -> bool {
        self.kind.name == "minecraft:creaking"
            && self.creaking_home().is_some()
            && self.creaking_flag(creaking::IS_TEARING_DOWN.index)
    }

    /// The heart broke by hand or blast so it dies twitching. False when it cannot die that way.
    pub fn creaking_twitch(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        if self.kind.name != "minecraft:creaking"
            || self.removed
            || self.creaking_home().is_none()
            || self.m().dead
        {
            return false;
        }
        // A player cause takes the blame for the loot, like blameSourceForDamage.
        if src.by_player {
            self.m().hurt_by_player_time = 100;
        }
        self.die(src, fx);
        self.creaking_sound("minecraft:entity.creaking.twitch", fx);
        self.meta
            .set(creaking::IS_TEARING_DOWN.index, MetaValue::Boolean(true));
        self.set_health(0.0);
        true
    }

    /// One death tick of a twitching creaking, it crumbles after the twitch, like tickDeath.
    pub fn creaking_twitch_tick(&mut self, fx: &mut Vec<Effect>) {
        let m = self.m();
        m.death_time += 1;
        if m.death_time > TWITCH_DEATH_TICKS && !self.removed {
            self.creaking_tear_down(fx);
        }
    }

    /// True when the eyes of a player sit inside a creaking for a few checks, like playerIsStuckInYou.
    fn creaking_player_stuck(&mut self, level: &impl Level) -> bool {
        let b = self.bbox();
        let inside = level.nearest_player(self.pos, 4.0).is_some_and(|p| {
            let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
            eye.x >= b.min.x
                && eye.x <= b.max.x
                && eye.y >= b.min.y
                && eye.y <= b.max.y
                && eye.z >= b.min.z
                && eye.z <= b.max.z
        });
        if inside {
            self.creaking().stuck += 1;
            self.creaking().stuck > 4
        } else {
            self.creaking().stuck = 0;
            false
        }
    }
}

// A puff of crumbling block bits around a point.
fn crumble(state: u32, at: Vec3, spread: Vec3, count: i32, fx: &mut Vec<Effect>) {
    use magnetite_protocol::Packet;
    use magnetite_protocol::types::{Particle, ParticleOptions};
    let packet = magnetite_protocol::packets::play::LevelParticles {
        particle: Particle::named(
            "minecraft:block_crumble",
            ParticleOptions::BlockState(state as i32),
        ),
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: spread.x as f32,
        y_dist: spread.y as f32,
        z_dist: spread.z as f32,
        x_max_speed: 0.0,
        y_max_speed: 0.0,
        z_max_speed: 0.0,
        count,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: std::sync::Arc::new(packet.to_bytes()),
    });
}

#[cfg(test)]
#[path = "creaking_tests.rs"]
mod tests;
