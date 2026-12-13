// The breeze brain, its wind charge shots, long jumps and slides, like BreezeAi.

use super::nav;
use crate::entity::{Effect, Entity, Level, NearPlayer};
use crate::math::{Vec3, mth};
use crate::physics::{Shaper, clip_blocks_for};
use magnetite_data::entity_data::entity;
use magnetite_protocol::types::MetaValue;

const STANDING: i32 = 0;
const LONG_JUMPING: i32 = 6;
const SLIDING: i32 = 15;
const SHOOTING: i32 = 16;
const INHALING: i32 = 17;
const JUMP_ANGLES: [i32; 5] = [40, 55, 60, 75, 80];

/// A brain memory that may expire, like MemorySlot with a time to live.
type Mem = Option<i32>;

fn tick_mem(m: &mut Mem) {
    if let Some(t) = m {
        if *t <= 0 {
            *m = None;
        } else {
            *t -= 1;
        }
    }
}

/// State of a breeze brain, its memories and running behaviours.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BreezeBrain {
    attack_target: Option<i32>,
    nearest: Option<i32>,
    hurt_by: Option<i32>,
    walk: Option<(Vec3, f64)>,
    shoot: Mem,
    shoot_cooldown: Mem,
    shoot_charging: Mem,
    shoot_recovering: Mem,
    jump_cooldown: Mem,
    jump_inhaling: Mem,
    jump_target: Option<[i32; 3]>,
    leaving_water: bool,
    attackable_count: i32,
    sensor_wait: i32,
    shoot_end: Option<u64>,
    jump_end: Option<u64>,
    sink_end: Option<u64>,
    sink_cooldown: i32,
    idle_end: Option<u64>,
    pose: i32,
    sound_tick: i32,
    /// Flies without friction during a long jump.
    pub discard_friction: bool,
}

impl BreezeBrain {
    /// The attack target and the jump target, for the breeze debug value.
    pub fn debug_targets(&self) -> (Option<i32>, Option<[i32; 3]>) {
        (self.attack_target, self.jump_target)
    }
}

// Players and iron golems are the only things a breeze attacks, like Breeze canAttack.
fn attackable_kind(kind: u32) -> bool {
    matches!(
        crate::entity::kind_name(kind),
        "minecraft:player" | "minecraft:iron_golem"
    )
}

impl<P> Entity<P> {
    fn breeze(&mut self) -> &mut BreezeBrain {
        self.m()
            .x
            .breeze
            .get_or_insert_with(|| Box::new(BreezeBrain::default()))
    }

    /// True while a breeze flies a long jump without friction.
    pub(crate) fn breeze_discards_friction(&self) -> bool {
        self.mob()
            .and_then(|m| m.x.breeze.as_ref())
            .is_some_and(|b| b.discard_friction)
    }

    fn breeze_pose(&mut self, pose: i32) {
        if self.breeze().pose == pose {
            return;
        }
        self.breeze().pose = pose;
        self.meta
            .set(entity::DATA_POSE.index, MetaValue::Pose(pose));
    }

    fn firing_y(&self) -> f64 {
        self.pos.y + self.kind.height as f64 / 2.0 + 0.30000001192092896
    }

    fn breeze_target(&self, level: &impl Level, id: i32) -> Option<NearPlayer> {
        let t = level.player(id).or_else(|| level.living(id))?;
        let kind = level.kind_of(id)?;
        (t.attackable && attackable_kind(kind)).then_some(t)
    }

    // Line of sight from the feet within the test range, like BreezeUtil hasLineOfSight.
    fn breeze_los(&mut self, level: &impl Level, to: Vec3) -> bool {
        let from = self.pos;
        let range = self.m().follow_range.max(50.0);
        to.distance_sqr(from) <= range * range && self.clip(level, from, to).is_none()
    }

    // Nearest attackable entity in sight, like BreezeAttackEntitySensor.
    fn breeze_sense(&mut self, level: &impl Level) {
        let wait = self.breeze().sensor_wait - 1;
        self.breeze().sensor_wait = wait;
        if wait > 0 {
            return;
        }
        self.breeze().sensor_wait = 20;
        let range = self.m().follow_range;
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(range, range, range), &mut near);
        let pos = self.pos;
        near.retain(|n| n.alive && n.attackable && attackable_kind(n.kind) && n.id != self.id);
        near.sort_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)));
        let eye = Vec3::new(pos.x, pos.y + self.eye_height(), pos.z);
        let found = near.into_iter().find(|n| {
            let h = height_of(n.kind);
            let to = Vec3::new(n.pos.x, n.pos.y + h * 0.85, n.pos.z);
            n.pos.distance_sqr(pos) <= range * range && self.clip(level, eye, to).is_none()
        });
        self.breeze().nearest = found.map(|n| n.id);
        let hurt = self
            .m()
            .last_damage
            .filter(|(_, at)| level.tick().saturating_sub(*at) <= 40)
            .and_then(|(s, _)| s.attacker);
        self.breeze().hurt_by = hurt;
    }

    fn breeze_memories(&mut self) {
        let b = self.breeze();
        for m in [
            &mut b.shoot,
            &mut b.shoot_cooldown,
            &mut b.shoot_charging,
            &mut b.shoot_recovering,
            &mut b.jump_cooldown,
            &mut b.jump_inhaling,
        ] {
            tick_mem(m);
        }
    }

    /// One tick of the breeze brain, like Breeze customServerAiStep with BreezeAi.
    pub(crate) fn breeze_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let now = level.tick();
        self.breeze_memories();
        self.breeze_sense(level);
        // Core, swim and look at the target.
        let threshold = self.eye_height();
        if self.water_height > threshold && self.rng.next_float() < 0.8 {
            self.m().jump_requested = true;
        }
        let fight = self.breeze().attack_target.is_some() && self.breeze().walk.is_none();
        if fight {
            self.breeze_fight(level, now, fx);
        } else {
            self.breeze_idle(level, now, fx);
        }
        self.breeze_running(level, now, fx);
        self.breeze_sounds(fx);
    }

    fn breeze_idle(&mut self, level: &impl Level, now: u64, fx: &mut Vec<Effect>) {
        if self.breeze().attack_target.is_none() {
            let pick = self.breeze().nearest.or(self.breeze().hurt_by);
            if let Some(t) = pick.filter(|&t| self.breeze_target(level, t).is_some()) {
                let reason = crate::entity_events::closest(level, t);
                if let Some(now) = crate::entity_events::target(self, level, None, Some(t), reason)
                {
                    self.breeze().attack_target = now;
                    self.breeze().attackable_count = 100;
                }
            }
        }
        // Slide to a walk target, like SlideToTargetSink.
        if self.breeze().sink_end.is_none() && self.breeze().walk.is_some() {
            let cd = self.breeze().sink_cooldown;
            if cd > 0 {
                self.breeze().sink_cooldown = cd - 1;
            } else if let Some((to, speed)) = self.breeze().walk {
                let here = self.block_here();
                let goal = [mth::floor(to.x), mth::floor(to.y), mth::floor(to.z)];
                let manhattan = (0..3).map(|i| (here[i] - goal[i]).abs()).sum::<i32>();
                if manhattan > 1 && nav::move_to(self, level, to, speed) {
                    let len = 20 + self.rng.next_int(21);
                    self.breeze().sink_end = Some(now + len as u64);
                    self.play_sound("minecraft:entity.breeze.slide", 1.0, 1.0, fx);
                    self.breeze_pose(SLIDING);
                } else {
                    self.breeze().walk = None;
                }
            }
        }
        // Rest or stroll, like RunOne of DoNothing and RandomStroll.
        if self.breeze().idle_end.is_none() && self.breeze().walk.is_none() {
            if self.rng.next_int(3) == 0 {
                let len = 20 + self.rng.next_int(81);
                self.breeze().idle_end = Some(now + len as u64);
            } else if let Some(p) = nav::random_pos(self, level, 10, 7, true) {
                self.breeze().walk = Some((p, 0.6));
                self.breeze().idle_end = Some(now);
            }
        }
    }

    fn block_here(&self) -> [i32; 3] {
        [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ]
    }

    fn breeze_fight(&mut self, level: &impl Level, now: u64, fx: &mut Vec<Effect>) {
        // Forget a target out of reach for a hundred ticks, like StopAttackingIfTargetInvalid.
        let Some(tid) = self.breeze().attack_target else {
            return;
        };
        let range = self.m().follow_range;
        let target = self.breeze_target(level, tid);
        let valid = target.is_some_and(|t| t.pos.distance_sqr(self.pos) <= range * range);
        if valid {
            self.breeze().attackable_count = 100;
        } else {
            self.breeze().attackable_count -= 1;
        }
        if target.is_none() || self.breeze().attackable_count < 0 {
            let old = self.breeze().attack_target;
            let unknown = crate::entity_events::reason::UNKNOWN;
            if crate::entity_events::target(self, level, old, None, unknown).is_some() {
                self.breeze().attack_target = None;
            }
            return;
        }
        let Some(t) = target else {
            return;
        };
        // Shoot.
        let b = self.breeze();
        let shoot_ready = b.shoot_end.is_none()
            && b.shoot_cooldown.is_none()
            && b.shoot_charging.is_none()
            && b.shoot_recovering.is_none()
            && b.shoot.is_some()
            && b.walk.is_none()
            && b.jump_target.is_none();
        if shoot_ready && self.breeze().pose == STANDING {
            if self.pos.distance_sqr(t.pos) < 256.0 {
                self.breeze().shoot_end = Some(now + 20);
                self.breeze_pose(SHOOTING);
                self.breeze().shoot_charging = Some(15);
                self.play_sound("minecraft:entity.breeze.inhale", 1.0, 1.0, fx);
            } else {
                self.breeze().shoot = None;
            }
        }
        // Long jump.
        let b = self.breeze();
        if b.jump_end.is_none()
            && b.jump_cooldown.is_none()
            && b.shoot.is_none()
            && b.walk.is_none()
            && self.long_jump_ready(level, &t)
        {
            self.breeze().jump_end = Some(now + 200);
            if self.breeze().jump_inhaling.is_none() {
                self.breeze().jump_inhaling = Some(10);
            }
            self.breeze_pose(INHALING);
            self.play_sound("minecraft:entity.breeze.charge", 1.0, 1.0, fx);
            if let Some(j) = self.breeze().jump_target {
                self.look_at_point(Vec3::new(
                    j[0] as f64 + 0.5,
                    j[1] as f64 + 0.5,
                    j[2] as f64 + 0.5,
                ));
            }
        }
        // Shoot when stuck.
        let stuck = self.vehicle.is_some() || self.in_water || self.has_mob_effect("levitation");
        let b = self.breeze();
        if b.jump_inhaling.is_none()
            && b.jump_target.is_none()
            && b.walk.is_none()
            && b.shoot.is_none()
            && stuck
        {
            self.breeze().shoot = Some(60);
        }
        // Slide around the target.
        let grounded = self.on_ground && !self.in_water;
        let b = self.breeze();
        if b.walk.is_none()
            && b.jump_cooldown.is_none()
            && b.shoot.is_none()
            && grounded
            && b.pose == STANDING
        {
            self.breeze_slide(level, &t);
        }
    }

    fn look_at_point(&mut self, at: Vec3) {
        let eye = Vec3::new(self.pos.x, self.pos.y + self.eye_height(), self.pos.z);
        let d = at - eye;
        let h = d.horizontal_distance_sqr().sqrt();
        self.yaw = mth::wrap_degrees((d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0);
        self.pitch = mth::wrap_degrees(-(d.y.atan2(h) * 57.2957763671875) as f32);
        self.head_yaw = self.yaw;
    }

    // Vanilla Slide start, a walk target near or behind the target.
    fn breeze_slide(&mut self, level: &impl Level, t: &NearPlayer) {
        let center = Vec3::new(
            mth::floor(self.pos.x) as f64 + 0.5,
            mth::floor(self.pos.y) as f64 + 0.5,
            mth::floor(self.pos.z) as f64 + 0.5,
        );
        let inner = {
            let d = t.pos - center;
            d.horizontal_distance_sqr() < 16.0 && d.y.abs() < 10.0
        };
        let mut to = None;
        if inner {
            let mine = t.pos.distance_sqr(self.pos);
            for _ in 0..10 {
                let Some(p) = nav::random_pos(self, level, 5, 5, false) else {
                    break;
                };
                if t.pos.distance_sqr(p) > mine && self.breeze_los(level, p) {
                    to = Some(p);
                    break;
                }
            }
        }
        let to = match to {
            Some(p) => p,
            None => {
                if self.rng.next_bool() {
                    self.point_behind(level, t)
                } else {
                    let d = t.pos - self.pos;
                    let dist = d.length() - mth_lerp(self.rng.next_double(), 8.0, 4.0);
                    self.pos + d.normalize() * dist
                }
            }
        };
        let cell = Vec3::new(to.x.floor() + 0.5, to.y.floor(), to.z.floor() + 0.5);
        self.breeze().walk = Some((cell, 0.6));
    }

    fn point_behind(&mut self, level: &impl Level, t: &NearPlayer) -> Vec3 {
        let head = level.look_of(t.id).map_or(0.0, |l| l.0);
        let angle = head + 180.0 + self.rng.next_gaussian() as f32 * 90.0 / 2.0;
        let r = mth_lerp(self.rng.next_float() as f64, 4.0, 8.0);
        t.pos + mth::view_vector(angle, 0.0) * r
    }

    // Vanilla LongJump canRun, picks a landing spot behind the target.
    fn long_jump_ready(&mut self, level: &impl Level, t: &NearPlayer) -> bool {
        if !self.on_ground && !self.in_water {
            return false;
        }
        if self.water_height > self.eye_height() || self.in_lava {
            return false;
        }
        if self.breeze().jump_target.is_some() {
            return true;
        }
        let range = self.m().follow_range;
        if t.pos.distance_sqr(self.pos) > range * range {
            self.breeze().attack_target = None;
            return false;
        }
        if t.pos.distance_sqr(self.pos).sqrt() - 4.0 <= 0.0 {
            return false;
        }
        let here = self.block_here();
        if magnetite_block_is(
            level.block(here[0], here[1], here[2]),
            "minecraft:honey_block",
        ) {
            return false;
        }
        for i in 1..=4 {
            let s = level.block(here[0], here[1] + i, here[2]);
            let water = magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::Water;
            if !magnetite_data::blocks::is_air_state(s) && !water {
                return false;
            }
        }
        let behind = self.point_behind(level, t);
        let Some(land) = snap_to_surface(level, behind, &self.shaper()) else {
            return false;
        };
        let below = level.block(land[0], land[1] - 1, land[2]);
        if nav_dangerous(below) {
            return false;
        }
        let c = Vec3::new(
            land[0] as f64 + 0.5,
            land[1] as f64 + 0.5,
            land[2] as f64 + 0.5,
        );
        let up = c + Vec3::new(0.0, 4.0, 0.0);
        if !self.breeze_los(level, c) && !self.breeze_los(level, up) {
            return false;
        }
        self.breeze().jump_target = Some(land);
        true
    }

    // Vanilla LongJump calculateOptimalJumpVector.
    fn jump_vector(&mut self, target: Vec3) -> Option<Vec3> {
        let mut angles = JUMP_ANGLES.to_vec();
        for i in (1..angles.len()).rev() {
            let j = self.rng.next_int(i as i32 + 1) as usize;
            angles.swap(i, j);
        }
        let max = 0.058333334f32 * self.m().follow_range as f32;
        let g = self.m().gravity;
        for angle in angles {
            if let Some(v) = jump_for_angle(self.pos, target, max, angle, g) {
                return Some(v);
            }
        }
        None
    }

    // Ticks or stops the running behaviours.
    fn breeze_running(&mut self, level: &impl Level, now: u64, fx: &mut Vec<Effect>) {
        // Shoot.
        if let Some(end) = self.breeze().shoot_end {
            let target = self
                .breeze()
                .attack_target
                .and_then(|t| self.breeze_target(level, t));
            let keep = now <= end && target.is_some() && self.breeze().shoot.is_some();
            if keep {
                let t = target.expect("target checked");
                self.look_at_point(t.pos);
                let b = self.breeze();
                if b.shoot_charging.is_none() && b.shoot_recovering.is_none() {
                    self.breeze().shoot_recovering = Some(4);
                    self.shoot_wind_charge(level, &t, fx);
                }
            } else {
                if self.breeze().pose == SHOOTING {
                    self.breeze_pose(STANDING);
                }
                let b = self.breeze();
                b.shoot_end = None;
                b.shoot_cooldown = Some(10);
                b.shoot = None;
            }
        }
        // Long jump.
        if let Some(end) = self.breeze().jump_end {
            let pose = self.breeze().pose;
            let keep = now <= end && pose != STANDING && self.breeze().jump_cooldown.is_none();
            if keep {
                self.long_jump_tick(fx);
            } else {
                if matches!(pose, LONG_JUMPING | INHALING) {
                    self.breeze_pose(STANDING);
                }
                let b = self.breeze();
                b.jump_end = None;
                b.jump_target = None;
                b.jump_inhaling = None;
                b.leaving_water = false;
            }
        }
        // Slide sink.
        if let Some(end) = self.breeze().sink_end {
            let reached = self.breeze().walk.is_none_or(|(to, _)| {
                let here = self.block_here();
                let goal = [mth::floor(to.x), mth::floor(to.y), mth::floor(to.z)];
                (0..3).map(|i| (here[i] - goal[i]).abs()).sum::<i32>() <= 1
            });
            if now > end || self.m().nav.is_done() || reached {
                self.m().nav.stop();
                let b = self.breeze();
                b.sink_end = None;
                b.walk = None;
                self.breeze_pose(STANDING);
                if self.breeze().attack_target.is_some() {
                    self.breeze().shoot = Some(60);
                }
            }
        }
        if self.breeze().idle_end.is_some_and(|e| now > e) {
            self.breeze().idle_end = None;
        }
    }

    fn long_jump_tick(&mut self, fx: &mut Vec<Effect>) {
        if !self.in_water {
            self.breeze().leaving_water = false;
        }
        let pose = self.breeze().pose;
        if self.breeze().jump_inhaling.is_none() && pose == INHALING {
            let target = self.breeze().jump_target;
            let v = target.and_then(|j| {
                self.jump_vector(Vec3::new(j[0] as f64 + 0.5, j[1] as f64, j[2] as f64 + 0.5))
            });
            let Some(v) = v else {
                self.breeze_pose(STANDING);
                return;
            };
            if self.in_water {
                self.breeze().leaving_water = true;
            }
            self.play_sound("minecraft:entity.breeze.jump", 1.0, 1.0, fx);
            self.breeze_pose(LONG_JUMPING);
            self.yaw = self.body_yaw;
            self.breeze().discard_friction = true;
            self.vel = v;
            self.needs_sync = true;
            self.sync_velocity = true;
        } else if pose == LONG_JUMPING
            && (self.on_ground || self.in_water && !self.breeze().leaving_water)
        {
            self.play_sound("minecraft:entity.breeze.land", 1.0, 1.0, fx);
            self.breeze_pose(STANDING);
            self.breeze().discard_friction = false;
            let hurt = self.breeze().hurt_by.is_some();
            let b = self.breeze();
            b.jump_cooldown = Some(if hurt { 2 } else { 10 });
            b.shoot = Some(100);
        }
    }

    // Vanilla Shoot tick, a breeze wind charge aimed at the target.
    fn shoot_wind_charge(&mut self, level: &impl Level, t: &NearPlayer, fx: &mut Vec<Effect>) {
        let riding = level.player_motion(t.id).is_some_and(|(_, r)| r);
        let h = height_of(level.kind_of(t.id).unwrap_or(0));
        let dx = t.pos.x - self.pos.x;
        let dy = t.pos.y + h * if riding { 0.8 } else { 0.3 } - self.firing_y();
        let dz = t.pos.z - self.pos.z;
        let unc = 5 - level.difficulty() as i32 * 4;
        let mut rng = crate::entity::entity_rng();
        let vel = crate::missile::shoot_velocity(&mut rng, Vec3::new(dx, dy, dz), 0.7, unc as f32);
        let at = Vec3::new(self.pos.x, self.firing_y(), self.pos.z);
        let charge = crate::missile::new_wind_charge(0, at, vel, Some(self.id), false, true, rng);
        fx.push(Effect::Spawn(Box::new(charge)));
        self.play_sound("minecraft:entity.breeze.shoot", 1.5, 1.0, fx);
    }

    // The whirl sound at random intervals and the ambient sound by ground contact.
    fn breeze_sounds(&mut self, fx: &mut Vec<Effect>) {
        let t = self.breeze().sound_tick;
        let next = if t == 0 {
            1 + self.rng.next_int(80)
        } else {
            t - 1
        };
        self.breeze().sound_tick = next;
        if next == 0 {
            let pitch = 0.7 + 0.4 * self.rng.next_float();
            let volume = 0.8 + 0.2 * self.rng.next_float();
            self.play_sound("minecraft:entity.breeze.whirl", volume, pitch, fx);
        }
        let quiet = self.breeze().attack_target.is_some() && self.on_ground;
        let ambient = if quiet {
            ""
        } else if self.on_ground {
            "minecraft:entity.breeze.idle_ground"
        } else {
            "minecraft:entity.breeze.idle_air"
        };
        if self.m().sounds.ambient != ambient {
            self.m().sounds.ambient = ambient.to_owned();
        }
    }
}

fn height_of(kind: u32) -> f64 {
    magnetite_data::entities::by_id(kind).map_or(1.8, |k| k.height as f64)
}

fn mth_lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn magnetite_block_is(state: u32, name: &str) -> bool {
    magnetite_data::blocks::block_of_state(state).is_some_and(|b| b.name == name)
}

fn nav_dangerous(state: u32) -> bool {
    magnetite_data::blocks::fluid(state) == magnetite_data::blocks::Fluid::Lava
        || magnetite_data::blocks::block_of_state(state).is_some_and(|b| {
            matches!(
                b.name,
                "minecraft:fire"
                    | "minecraft:soul_fire"
                    | "minecraft:cactus"
                    | "minecraft:magma_block"
                    | "minecraft:sweet_berry_bush"
                    | "minecraft:wither_rose"
                    | "minecraft:powder_snow"
            )
        })
}

// Landing block above the first surface ten blocks down or up, like LongJump snapToSurface.
fn snap_to_surface(level: &impl Level, p: Vec3, s: &Shaper) -> Option<[i32; 3]> {
    let down = p - Vec3::new(0.0, 10.0, 0.0);
    if let Some(t) = clip_blocks_for(level, p, down, s) {
        let hit = p + (down - p) * t;
        return Some([mth::floor(hit.x), mth::floor(hit.y) + 1, mth::floor(hit.z)]);
    }
    let up = p + Vec3::new(0.0, 10.0, 0.0);
    let t = clip_blocks_for(level, p, up, s)?;
    let hit = p + (up - p) * t;
    Some([mth::floor(hit.x), mth::floor(hit.y) + 1, mth::floor(hit.z)])
}

// Vanilla LongJumpUtil calculateJumpVectorForAngle without the collision check.
fn jump_for_angle(from: Vec3, target: Vec3, max: f32, angle: i32, g: f64) -> Option<Vec3> {
    let plane = Vec3::new(target.x - from.x, 0.0, target.z - from.z).normalize() * 0.5;
    let aim = target - plane;
    let d = aim - from;
    let rad = (angle as f32 * std::f32::consts::PI / 180.0) as f64;
    let xz = d.z.atan2(d.x);
    let r2 = d.horizontal_distance_sqr();
    let r = r2.sqrt();
    let y = d.y;
    let sin2 = (2.0 * rad).sin();
    let cos_sq = rad.cos().powi(2);
    let v0sq = r2 * g / (r * sin2 - 2.0 * y * cos_sq);
    if v0sq < 0.0 {
        return None;
    }
    let v0 = v0sq.sqrt();
    if v0 > max as f64 {
        return None;
    }
    let v0r = v0 * rad.cos();
    let v0y = v0 * rad.sin();
    Some(Vec3::new(v0r * xz.cos(), v0y, v0r * xz.sin()) * 0.949999988079071)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_vector_lands_near_the_target() {
        let from = Vec3::new(0.0, 0.0, 0.0);
        let to = Vec3::new(8.0, 0.0, 0.0);
        let v = jump_for_angle(from, to, 1.4, 55, 0.08).expect("a jump");
        assert!(v.x > 0.0 && v.y > 0.0 && v.z.abs() < 1.0e-9);
        assert!(jump_for_angle(from, Vec3::new(60.0, 0.0, 0.0), 1.4, 40, 0.08).is_none());
    }
}
