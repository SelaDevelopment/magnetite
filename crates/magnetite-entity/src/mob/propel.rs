// How flying and swimming mobs steer and move.

use super::control::{Op, rotlerp};
use crate::entity::{Effect, Entity, Level};
use crate::math::{Vec3, mth};
use magnetite_data::entity_data::entity;
use magnetite_protocol::types::MetaValue;

/// How a mob gets around.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum Gait {
    /// Walks.
    #[default]
    Walk,
    /// Pushes itself along every few ticks.
    Drift {
        /// Ticks until the next push.
        pause: i32,
    },
    /// Darts straight through walls.
    Dart,
    /// Glides around a point.
    Swoop {
        /// How fast it glides.
        speed: f32,
    },
    /// Flaps its way along a path.
    Flap {
        /// Most degrees it tilts in a tick.
        turn: f32,
        /// Stays in the air without a path.
        hovers: bool,
    },
    /// Swims with its whole body.
    Fish,
    /// Swims smoothly and crawls on land.
    Dive {
        /// Share of its speed in water.
        water: f32,
        /// Share of its speed on land.
        land: f32,
        /// Rises a little on its own.
        floats: bool,
    },
    /// Swims in waves behind its spikes.
    Guard,
}

/// How a kind of mob gets around.
pub(super) fn gait_of(name: &str) -> Gait {
    match name {
        "ghast" => Gait::Drift { pause: 0 },
        "vex" => Gait::Dart,
        "phantom" => Gait::Swoop { speed: 0.1 },
        "parrot" | "wither" => Gait::Flap {
            turn: 10.0,
            hovers: false,
        },
        "bee" | "allay" => Gait::Flap {
            turn: 20.0,
            hovers: true,
        },
        "cod" | "salmon" | "tropical_fish" | "pufferfish" => Gait::Fish,
        "dolphin" | "tadpole" | "frog" => Gait::Dive {
            water: 0.02,
            land: 0.1,
            floats: true,
        },
        "axolotl" => Gait::Dive {
            water: 0.1,
            land: 0.5,
            floats: false,
        },
        "nautilus" | "zombie_nautilus" => Gait::Dive {
            water: 0.011,
            land: 0.0,
            floats: true,
        },
        "guardian" | "elder_guardian" => Gait::Guard,
        _ => Gait::Walk,
    }
}

// Degrees toward a direction on the ground.
fn heading(d: Vec3) -> f32 {
    (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0
}

// Degrees that face along a movement.
fn facing(d: Vec3) -> f32 {
    -(d.x.atan2(d.z) as f32) * 57.295776
}

const CLOSE: f64 = 2.500000277905201e-7;
const TINY: f64 = 9.999999747378752e-6;

impl<P> Entity<P> {
    /// What a mob does with its body before it thinks.
    pub(super) fn lift(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.flop(fx);
        let name = self.m().x.name;
        match name {
            "wither" => self.wither_hover(level),
            "vex" => self.weightless(true),
            "blaze" if !self.on_ground && self.vel.y < 0.0 => self.vel.y *= 0.6,
            _ => {}
        }
    }

    /// Pushes a mob along the way it moves.
    pub(super) fn push_along(&mut self, level: &impl Level, speed: f32, fx: &mut Vec<Effect>) {
        let m = self.m();
        let input = Vec3::new(f64::from(m.xxa), f64::from(m.yya), f64::from(m.zza));
        let step = self.m().step_height();
        self.vel = self.vel + super::living::input_vector(input, speed, self.yaw);
        let (moved, _) = self.move_self(level, self.vel, step, true);
        self.movement_events(level, moved.movement, fx);
    }

    /// Steers a mob that flies or swims. False for a mob that walks.
    pub(super) fn steer_body(&mut self, level: &impl Level) -> bool {
        match self.m().x.gait {
            Gait::Walk => return false,
            Gait::Drift { pause } => self.steer_drift(level, pause),
            Gait::Dart => self.steer_dart(level),
            Gait::Swoop { speed } => self.steer_swoop(speed),
            Gait::Flap { turn, hovers } => self.steer_flap(turn, hovers),
            Gait::Fish => self.steer_fish(level),
            Gait::Dive {
                water,
                land,
                floats,
            } => self.steer_dive(water, land, floats),
            Gait::Guard => self.steer_guard(),
        }
        true
    }

    /// Lifts gravity off a mob or gives it back.
    pub(super) fn weightless(&mut self, on: bool) {
        if self.no_gravity != on {
            self.no_gravity = on;
            let index = entity::DATA_NO_GRAVITY.index;
            self.meta.set(index, MetaValue::Boolean(on));
        }
    }

    // Sets the speed of a mob and its push forward.
    fn set_pace(&mut self, speed: f32) {
        let m = self.m();
        m.speed = speed;
        m.zza = speed;
    }

    /// How fast it flies.
    pub(super) fn flying_speed(&self) -> f64 {
        let own = self.mob().and_then(|m| m.attrs.as_ref());
        own.map(|a| a.value("flying_speed"))
            .or_else(|| self.kind.attribute("flying_speed"))
            .unwrap_or(0.4)
    }

    // A push toward the wanted place every few ticks.
    fn steer_drift(&mut self, level: &impl Level, pause: i32) {
        if self.m().move_ctl.op != Op::MoveTo {
            return;
        }
        if pause > 0 {
            self.m().x.gait = Gait::Drift { pause: pause - 1 };
            return;
        }
        let pause = pause - 1 + self.rng.next_int(5) + 2;
        self.m().x.gait = Gait::Drift { pause };
        let way = self.m().move_ctl.wanted - self.pos;
        if self.drifts_free(level, way) {
            let push = self.flying_speed() * 5.0 / 3.0;
            self.vel = self.vel + way.normalize() * push;
        } else {
            self.m().move_ctl.op = Op::Wait;
        }
    }

    fn steer_dart(&mut self, level: &impl Level) {
        let mc = self.m().move_ctl.clone();
        if mc.op != Op::MoveTo {
            return;
        }
        let way = mc.wanted - self.pos;
        let length = way.length();
        let size = self.size();
        let average = f64::from(size.width * 2.0 + size.height) / 3.0;
        if length < average {
            self.m().move_ctl.op = Op::Wait;
            self.vel = self.vel * 0.5;
            return;
        }
        self.vel = self.vel + way * (mc.speed_mod * 0.05 / length);
        let prey = self.m().x.target;
        let prey = prey.and_then(|id| level.player(id).or_else(|| level.living(id)));
        self.yaw = facing(prey.map_or(self.vel, |p| p.pos - self.pos));
        self.body_yaw = self.yaw;
    }

    fn steer_swoop(&mut self, mut speed: f32) {
        if self.horizontal_collision {
            self.yaw += 180.0;
            speed = 0.1;
        }
        let Some(to) = self.swoop_point() else {
            return;
        };
        let mut way = to - self.pos;
        let mut flat = way.horizontal_distance_sqr().sqrt();
        if flat > TINY {
            let scale = 1.0 - (way.y * 0.699999988079071).abs() / flat;
            way.x *= scale;
            way.z *= scale;
            flat = way.horizontal_distance_sqr().sqrt();
            let whole = way.length();
            let before = self.yaw;
            let angle = way.z.atan2(way.x) as f32;
            let a = mth::wrap_degrees(self.yaw + 90.0);
            let b = mth::wrap_degrees(angle * 57.295776);
            self.yaw = mth::rotate_towards(a, b, 4.0) - 90.0;
            self.body_yaw = self.yaw;
            speed = if mth::wrap_degrees(self.yaw - before).abs() < 3.0 {
                approach(speed, 1.8, 0.005 * (1.8 / speed))
            } else {
                approach(speed, 0.2, 0.025)
            };
            let tilt = (way.y.atan2(flat) * 57.2957763671875) as f32;
            self.pitch = tilt;
            let turn = f64::from((self.yaw + 90.0) * mth::DEG_TO_RAD);
            let (cos, sin) = (f64::from(mth::cos(turn)), f64::from(mth::sin(turn)));
            let rise = f64::from(mth::sin(f64::from(tilt * mth::DEG_TO_RAD)));
            let pace = f64::from(speed);
            let wanted = Vec3::new(
                pace * cos * (way.x / whole).abs(),
                pace * rise * (way.y / whole).abs(),
                pace * sin * (way.z / whole).abs(),
            );
            self.vel = self.vel + (wanted - self.vel) * 0.2;
        }
        self.m().x.gait = Gait::Swoop { speed };
    }

    fn steer_flap(&mut self, turn: f32, hovers: bool) {
        let mc = self.m().move_ctl.clone();
        if mc.op != Op::MoveTo {
            if !hovers {
                self.weightless(false);
            }
            let m = self.m();
            (m.yya, m.zza) = (0.0, 0.0);
            return;
        }
        self.m().move_ctl.op = Op::Wait;
        self.weightless(true);
        let way = mc.wanted - self.pos;
        if way.length_sqr() < CLOSE {
            let m = self.m();
            (m.yya, m.zza) = (0.0, 0.0);
            return;
        }
        self.yaw = rotlerp(self.yaw, heading(way), 90.0);
        let pace = if self.on_ground {
            self.m().movement_speed()
        } else {
            self.flying_speed()
        };
        let speed = (mc.speed_mod * pace) as f32;
        self.set_pace(speed);
        let flat = way.horizontal_distance_sqr().sqrt();
        if way.y.abs() > TINY || flat > TINY {
            let tilt = -(way.y.atan2(flat) * 57.2957763671875) as f32;
            self.pitch = rotlerp(self.pitch, tilt, turn);
            self.m().yya = if way.y > 0.0 { speed } else { -speed };
        }
    }

    fn steer_fish(&mut self, level: &impl Level) {
        if self.eyes_in_water(level) {
            self.vel.y += 0.005;
        }
        let mc = self.m().move_ctl.clone();
        if mc.op != Op::MoveTo || self.m().nav.is_done() {
            self.set_pace(0.0);
            return;
        }
        let wanted = (mc.speed_mod * self.m().movement_speed()) as f32;
        let now = self.m().speed;
        let speed = now + 0.125 * (wanted - now);
        self.set_pace(speed);
        let way = mc.wanted - self.pos;
        if way.y != 0.0 {
            self.vel.y += f64::from(speed) * (way.y / way.length()) * 0.1;
        }
        if way.x != 0.0 || way.z != 0.0 {
            self.yaw = rotlerp(self.yaw, heading(way), 90.0);
            self.body_yaw = self.yaw;
        }
    }

    fn steer_dive(&mut self, water: f32, land: f32, floats: bool) {
        if floats && self.in_water {
            self.vel.y += 0.005;
        }
        let mc = self.m().move_ctl.clone();
        if mc.op != Op::MoveTo || self.m().nav.is_done() {
            self.set_pace(0.0);
            let m = self.m();
            (m.xxa, m.yya) = (0.0, 0.0);
            return;
        }
        let way = mc.wanted - self.pos;
        if way.length_sqr() < CLOSE {
            self.m().zza = 0.0;
            return;
        }
        let turn = heading(way);
        self.yaw = rotlerp(self.yaw, turn, 10.0);
        (self.body_yaw, self.head_yaw) = (self.yaw, self.yaw);
        let speed = (mc.speed_mod * self.m().movement_speed()) as f32;
        if !self.in_water {
            let left = mth::wrap_degrees(self.yaw - turn).abs();
            let slow = 1.0 - ((left - 10.0) / 50.0).clamp(0.0, 1.0);
            self.set_pace(speed * land * slow);
            return;
        }
        self.set_pace(speed * water);
        let flat = way.horizontal_distance_sqr().sqrt();
        if way.y.abs() > TINY || flat > TINY {
            let tilt = -((way.y.atan2(flat) * 57.2957763671875) as f32);
            let tilt = mth::wrap_degrees(tilt).clamp(-85.0, 85.0);
            self.pitch = mth::rotate_towards(self.pitch, tilt, 5.0);
        }
        let tilt = f64::from(self.pitch * mth::DEG_TO_RAD);
        let m = self.m();
        m.zza = mth::cos(tilt) * speed;
        m.yya = -mth::sin(tilt) * speed;
    }

    fn steer_guard(&mut self) {
        let mc = self.m().move_ctl.clone();
        if mc.op != Op::MoveTo || self.m().nav.is_done() {
            self.set_pace(0.0);
            self.guardian_moves(false);
            return;
        }
        let way = mc.wanted - self.pos;
        let length = way.length().max(TINY);
        let d = way * (1.0 / length);
        self.yaw = rotlerp(self.yaw, heading(way), 90.0);
        self.body_yaw = self.yaw;
        let wanted = (mc.speed_mod * self.m().movement_speed()) as f32;
        let now = self.m().speed;
        let speed = now + 0.125 * (wanted - now);
        self.set_pace(speed);
        let beat = f64::from(self.age as i32 + self.id);
        let push = (beat * 0.5).sin() * 0.05;
        let turn = f64::from(self.yaw * mth::DEG_TO_RAD);
        let (sin, cos) = turn.sin_cos();
        let rise = (beat * 0.75).sin() * 0.05;
        let up = rise * (sin + cos) * 0.25 + f64::from(speed) * d.y * 0.1;
        self.vel = self.vel + Vec3::new(push * cos, up, push * sin);
        let eye = self.pos.y + self.eye_height();
        let look = Vec3::new(
            self.pos.x + d.x * 2.0,
            eye + d.y / length,
            self.pos.z + d.z * 2.0,
        );
        let ctl = &self.m().look;
        let old = if ctl.cooldown > 0 { ctl.wanted } else { look };
        self.m().look.set_look_at(old + (look - old) * 0.125);
        self.guardian_moves(true);
    }

    /// Moves a mob that flies or swims. False when it moves as a walking mob does.
    pub(super) fn propel(
        &mut self,
        level: &impl Level,
        input: Vec3,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let allay = self.m().x.name == "allay";
        let gait = self.m().x.gait;
        match gait {
            Gait::Drift { .. } => self.glide(level, input, 0.02, tick, fx),
            Gait::Swoop { .. } => self.glide(level, input, 0.2, tick, fx),
            Gait::Flap { .. } if allay => {
                let speed = self.m().speed;
                self.glide(level, input, speed, tick, fx);
            }
            Gait::Fish if self.in_water => self.stroke(level, input, 0.01, tick, fx),
            Gait::Guard if self.in_water => self.stroke(level, input, 0.1, tick, fx),
            Gait::Dive { .. } if self.in_water => {
                // A tadpole swims as other fish do.
                let speed = match self.m().x.name {
                    "tadpole" => 0.01,
                    _ => self.m().speed,
                };
                self.stroke(level, input, speed, tick, fx);
            }
            _ => return false,
        }
        true
    }

    // Moves through the air without gravity.
    fn glide(
        &mut self,
        level: &impl Level,
        input: Vec3,
        air: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        let (speed, drag) = if self.in_water {
            (0.02, 0.800000011920929)
        } else if self.in_lava {
            (0.02, 0.5)
        } else {
            (air, 0.9100000262260437)
        };
        self.vel = self.vel + super::living::input_vector(input, speed, self.yaw);
        self.living_move(level, tick, fx);
        self.vel = self.vel * drag;
    }

    // Moves through water.
    fn stroke(
        &mut self,
        level: &impl Level,
        input: Vec3,
        speed: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        self.vel = self.vel + super::living::input_vector(input, speed, self.yaw);
        self.living_move(level, tick, fx);
        self.vel = self.vel * 0.9;
        let sinks = match self.m().x.name {
            "axolotl" | "frog" | "nautilus" | "zombie_nautilus" => false,
            "guardian" | "elder_guardian" => !self.guardian_moving(),
            _ => true,
        };
        if sinks && self.m().x.target.is_none() {
            self.vel.y -= 0.005;
        }
    }
}

/// True for mobs that never fall hard.
pub(crate) fn lands_softly(name: &str) -> bool {
    matches!(
        name,
        "allay" | "bat" | "bee" | "ghast" | "parrot" | "phantom"
    )
}

// Moves a value toward another by at most so much.
fn approach(now: f32, to: f32, by: f32) -> f32 {
    let by = by.abs();
    if now < to {
        mth::clamp(now + by, now, to)
    } else {
        mth::clamp(now - by, to, now)
    }
}

#[cfg(test)]
#[path = "propel_tests.rs"]
mod tests;
