use super::path::{self, PathKind};
use crate::entity::{Entity, Level};
use crate::math::{Vec3, mth};
use magnetite_data::blocks;

/// Movement control state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Op {
    /// Standing still.
    #[default]
    Wait,
    /// Walking toward the wanted position.
    MoveTo,
    /// Jumping toward the wanted position.
    Jumping,
    /// Stepping sideways without turning.
    Strafe,
}

/// Part of its speed a mob steps sideways with.
const STRAFE_SPEED: f64 = 0.25;

/// Vanilla MoveControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct MoveControl {
    pub op: Op,
    pub wanted: Vec3,
    pub speed_mod: f64,
    /// How much it steps forward and to its left.
    pub aside: [f32; 2],
}

impl MoveControl {
    /// Steps forward and to the left for a tick. Negative numbers go the other way.
    pub fn strafe(&mut self, forward: f32, left: f32) {
        self.op = Op::Strafe;
        self.aside = [forward, left];
        self.speed_mod = STRAFE_SPEED;
    }

    pub fn set_wanted(&mut self, pos: Vec3, speed: f64) {
        self.wanted = pos;
        self.speed_mod = speed;
        if self.op != Op::Jumping {
            self.op = Op::MoveTo;
        }
    }
}

pub(crate) fn rotlerp(a: f32, b: f32, max: f32) -> f32 {
    let diff = mth::clamp(mth::wrap_degrees(b - a), -max, max);
    let mut r = a + diff;
    if r < 0.0 {
        r += 360.0;
    } else if r > 360.0 {
        r -= 360.0;
    }
    r
}

pub(crate) fn in_block_tag(state: u32, tag: &str) -> bool {
    let Some(b) = blocks::block_of_state(state) else {
        return false;
    };
    let Some(id) = magnetite_data::registries::BLOCK.id(b.name) else {
        return false;
    };
    magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get(tag))
        .is_some_and(|ids| ids.contains(&(id as i32)))
}

pub(crate) fn move_tick<P>(e: &mut Entity<P>, level: &impl Level) {
    if e.kind.name == "minecraft:turtle" {
        super::turtle::move_tick(e);
        return;
    }
    if e.kind.name == "minecraft:drowned" {
        super::drowned::move_tick(e, level);
        return;
    }
    // A panda that rests or rolls does not walk.
    if e.kind.name == "minecraft:panda" && !e.panda_can_act() {
        e.m().zza = 0.0;
        return;
    }
    if e.is_camel() && e.m().move_ctl.op == Op::MoveTo && e.leash.is_none() {
        e.camel_gets_up(level);
    }
    walk_tick(e, level);
}

/// Steering of mobs that walk.
pub(crate) fn walk_tick<P>(e: &mut Entity<P>, level: &impl Level) {
    let mc = e.m().move_ctl.clone();
    let base_speed = e.m().movement_speed();
    e.m().xxa = 0.0;
    match mc.op {
        Op::MoveTo => {
            e.m().move_ctl.op = Op::Wait;
            let xd = mc.wanted.x - e.pos.x;
            let zd = mc.wanted.z - e.pos.z;
            let yd = mc.wanted.y - e.pos.y;
            if xd * xd + yd * yd + zd * zd < 2.500000277905201e-7 {
                e.m().zza = 0.0;
                return;
            }
            let target = (zd.atan2(xd) * 57.2957763671875) as f32 - 90.0;
            e.yaw = rotlerp(e.yaw, target, 90.0);
            let speed = (mc.speed_mod * base_speed) as f32;
            let m = e.m();
            m.speed = speed;
            m.zza = speed;
            let p = [
                mth::floor(e.pos.x),
                mth::floor(e.pos.y),
                mth::floor(e.pos.z),
            ];
            let state = level.block(p[0], p[1], p[2]);
            let boxes = blocks::collision_boxes(state);
            let top = boxes.iter().map(|b| b[4]).fold(f64::MIN, f64::max);
            let step = e.m().step_height() as f64;
            let width = e.size().width.max(1.0) as f64;
            let blocked_here = !boxes.is_empty()
                && e.pos.y < top + p[1] as f64
                && !in_block_tag(state, "minecraft:doors")
                && !in_block_tag(state, "minecraft:fences");
            if yd > step && xd * xd + zd * zd < width || blocked_here {
                let m = e.m();
                m.jump_requested = true;
                m.move_ctl.op = Op::Jumping;
            }
        }
        Op::Jumping => {
            let speed = (mc.speed_mod * base_speed) as f32;
            let m = e.m();
            m.speed = speed;
            m.zza = speed;
            if e.on_ground || e.in_water || e.in_lava {
                e.m().move_ctl.op = Op::Wait;
            }
        }
        Op::Strafe => {
            e.m().move_ctl.op = Op::Wait;
            let speed = (mc.speed_mod * base_speed) as f32;
            let [forward, left] = free_step(e, level, mc.aside, speed);
            let m = e.m();
            m.speed = speed;
            m.zza = forward;
            m.xxa = left;
        }
        Op::Wait => e.m().zza = 0.0,
    }
}

// A step to a place it cannot stand on turns into one straight ahead.
fn free_step<P>(e: &Entity<P>, level: &impl Level, aside: [f32; 2], speed: f32) -> [f32; 2] {
    let [forward, left] = aside;
    let part = speed / forward.hypot(left).max(1.0);
    let (sin, cos) = e.yaw.to_radians().sin_cos();
    let x = (left * cos - forward * sin) * part;
    let z = (forward * cos + left * sin) * part;
    let to = [
        mth::floor(e.pos.x + f64::from(x)),
        mth::floor(e.pos.y),
        mth::floor(e.pos.z + f64::from(z)),
    ];
    if path::kind_at(level, e.dim, to) == PathKind::Walkable {
        aside
    } else {
        [1.0, 0.0]
    }
}

/// Vanilla LookControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct LookControl {
    pub wanted: Vec3,
    pub y_max: f32,
    pub x_max: f32,
    pub cooldown: i32,
    /// Most degrees of turn and tilt a tick of its type.
    pub usual: (f32, f32),
    /// What caught the eye of a mob with a brain.
    pub interest: Option<super::idle::Interest>,
}

impl LookControl {
    /// The look control of a type of mob.
    pub fn of(name: &str) -> Self {
        let turn = match name {
            "frog" => 35.0,
            "breeze" => 25.0,
            _ => 10.0,
        };
        let tilt = match name {
            "axolotl" | "dolphin" => 1.0,
            "slime" | "magma_cube" | "sulfur_cube" => 0.0,
            "guardian" | "elder_guardian" | "shulker" => 180.0,
            _ => 40.0,
        };
        Self {
            usual: (turn, tilt),
            ..Self::default()
        }
    }

    pub fn set_look_at(&mut self, pos: Vec3) {
        let (turn, tilt) = self.usual;
        self.look_at_by(pos, turn, tilt);
    }

    /// Looks at a point with at most so many degrees of turn and tilt a tick.
    pub fn look_at_by(&mut self, pos: Vec3, y_max: f32, x_max: f32) {
        self.wanted = pos;
        self.y_max = y_max;
        self.x_max = x_max;
        self.cooldown = 2;
    }
}

pub(crate) fn look_tick<P>(e: &mut Entity<P>) {
    let name = e.m().x.name;
    let keeps_tilt = match name {
        "phantom" => return,
        "fox" if e.fox_flag(super::fox::SLEEPS) => return,
        "bee" if e.angry_now() => return,
        "dolphin" | "tadpole" | "nautilus" | "zombie_nautilus" => return look_afloat(e, 10.0),
        "axolotl" => return look_afloat(e, 20.0),
        "fox" => e.fox_aims(),
        "bee" => e.bee_pollinates(),
        "frog" => e.m().x.target.is_some(),
        _ => false,
    };
    if name == "wolf" {
        let tilt = if e.is_sitting() { 20.0 } else { 40.0 };
        e.m().look.usual.1 = tilt;
    }
    if !keeps_tilt {
        e.pitch = 0.0;
    }
    let lc = e.m().look.clone();
    if lc.cooldown > 0 {
        e.m().look.cooldown -= 1;
        let (turn, tilt) = aims(e, lc.wanted);
        if let Some(turn) = turn {
            e.head_yaw = mth::rotate_towards(e.head_yaw, turn, lc.y_max);
        }
        if let Some(tilt) = tilt {
            e.pitch = mth::rotate_towards(e.pitch, tilt, lc.x_max);
        }
    } else {
        e.head_yaw = mth::rotate_towards(e.head_yaw, e.body_yaw, 10.0);
    }
    if !e.m().nav.is_done() {
        let most = head_turn(e);
        e.head_yaw = mth::rotate_if_necessary(e.head_yaw, e.body_yaw, most);
    }
    if e.kind.name == "minecraft:panda" && e.panda_sits() {
        e.pitch = 0.0;
    }
}

// The turn and tilt that face a point.
fn aims<P>(e: &Entity<P>, at: Vec3) -> (Option<f32>, Option<f32>) {
    const TINY: f64 = 9.999999747378752e-6;
    let way = at - e.pos - Vec3::new(0.0, e.eye_height(), 0.0);
    let flat = (way.x * way.x + way.z * way.z).sqrt();
    let turns = way.z.abs() > TINY || way.x.abs() > TINY;
    let tilts = way.y.abs() > TINY || flat > TINY;
    let turn = || (way.z.atan2(way.x) * 57.2957763671875) as f32 - 90.0;
    let tilt = || -(way.y.atan2(flat) * 57.2957763671875) as f32;
    (turns.then(turn), tilts.then(tilt))
}

// Swimmers turn their body after their head.
fn look_afloat<P>(e: &mut Entity<P>, most: f32) {
    let lc = e.m().look.clone();
    if lc.cooldown > 0 {
        e.m().look.cooldown -= 1;
        let (turn, tilt) = aims(e, lc.wanted);
        if let Some(turn) = turn {
            e.head_yaw = mth::rotate_towards(e.head_yaw, turn + 20.0, lc.y_max);
        }
        if let Some(tilt) = tilt {
            e.pitch = mth::rotate_towards(e.pitch, tilt + 10.0, lc.x_max);
        }
    } else {
        if e.m().nav.is_done() {
            e.pitch = mth::rotate_towards(e.pitch, 0.0, 5.0);
        }
        e.head_yaw = mth::rotate_towards(e.head_yaw, e.body_yaw, lc.y_max);
    }
    let off = mth::wrap_degrees(e.head_yaw - e.body_yaw);
    if off < -most {
        e.body_yaw -= 4.0;
    } else if off > most {
        e.body_yaw += 4.0;
    }
}

impl<P> Entity<P> {
    /// Turns the head back until the neck reaches it.
    pub(crate) fn head_follows_body(&mut self) {
        let most = head_turn(self);
        self.head_yaw = mth::rotate_if_necessary(self.head_yaw, self.body_yaw, most);
    }
}

/// How far a mob turns its head from its body.
pub(super) fn head_turn<P>(e: &Entity<P>) -> f32 {
    match e.mob().map_or("", |m| m.x.name) {
        "armadillo" if e.armadillo_scared() => 0.0,
        "armadillo" => 32.0,
        "axolotl" | "dolphin" => 1.0,
        "camel" | "camel_husk" | "breeze" => 30.0,
        "frog" => 5.0,
        "goat" => 15.0,
        "sniffer" => 50.0,
        "ravager" => 45.0,
        "shulker" => 180.0,
        _ => 75.0,
    }
}

/// Vanilla BodyRotationControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct BodyRotation {
    head_stable_time: i32,
    last_stable_head: f32,
}

impl BodyRotation {
    /// Turns the body after the head unless it carries another mob.
    pub fn tick<P>(&mut self, e: &mut Entity<P>, moving: bool, carries: bool) {
        let most = head_turn(e);
        if moving {
            e.body_yaw = e.yaw;
            e.head_yaw = mth::rotate_if_necessary(e.head_yaw, e.body_yaw, most);
            self.last_stable_head = e.head_yaw;
            self.head_stable_time = 0;
        } else if carries {
        } else if (e.head_yaw - self.last_stable_head).abs() > 15.0 {
            self.head_stable_time = 0;
            self.last_stable_head = e.head_yaw;
            e.body_yaw = mth::rotate_if_necessary(e.body_yaw, e.head_yaw, most);
        } else {
            self.head_stable_time += 1;
            if self.head_stable_time > 10 {
                let frac = ((self.head_stable_time - 10) as f32 / 10.0).clamp(0.0, 1.0);
                let remaining = most * (1.0 - frac);
                e.body_yaw = mth::rotate_if_necessary(e.body_yaw, e.head_yaw, remaining);
            }
        }
    }
}
