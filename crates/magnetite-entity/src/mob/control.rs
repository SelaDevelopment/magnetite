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
}

/// Vanilla MoveControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct MoveControl {
    pub op: Op,
    pub wanted: Vec3,
    pub speed_mod: f64,
}

impl MoveControl {
    pub fn set_wanted(&mut self, pos: Vec3, speed: f64) {
        self.wanted = pos;
        self.speed_mod = speed;
        if self.op != Op::Jumping {
            self.op = Op::MoveTo;
        }
    }
}

pub(crate) fn rotlerp(a: f32, b: f32, max: f32) -> f32 {
    let diff = mth::wrap_degrees(b - a).clamp(-max, max);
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
    walk_tick(e, level);
}

/// Steering of mobs that walk.
pub(crate) fn walk_tick<P>(e: &mut Entity<P>, level: &impl Level) {
    let mc = e.m().move_ctl.clone();
    let base_speed = e.m().movement_speed();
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
        Op::Wait => e.m().zza = 0.0,
    }
}

/// Vanilla LookControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct LookControl {
    pub wanted: Vec3,
    pub y_max: f32,
    pub x_max: f32,
    pub cooldown: i32,
}

impl LookControl {
    pub fn set_look_at(&mut self, pos: Vec3) {
        // Mob head turn speed and max head pitch.
        self.look_at_by(pos, 10.0, 40.0);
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
    let fox = e.kind.name == "minecraft:fox";
    if fox && e.fox_flag(super::fox::SLEEPS) {
        return;
    }
    if !fox || !e.fox_aims() {
        e.pitch = 0.0;
    }
    let lc = e.m().look.clone();
    if lc.cooldown > 0 {
        e.m().look.cooldown -= 1;
        let xd = lc.wanted.x - e.pos.x;
        let zd = lc.wanted.z - e.pos.z;
        if zd.abs() > 9.999999747378752e-6 || xd.abs() > 9.999999747378752e-6 {
            let y = (zd.atan2(xd) * 57.2957763671875) as f32 - 90.0;
            e.head_yaw = mth::rotate_towards(e.head_yaw, y, lc.y_max);
        }
        let yd = lc.wanted.y - (e.pos.y + e.eye_height());
        let sd = (xd * xd + zd * zd).sqrt();
        if yd.abs() > 9.999999747378752e-6 || sd.abs() > 9.999999747378752e-6 {
            let x = -(yd.atan2(sd) * 57.2957763671875) as f32;
            e.pitch = mth::rotate_towards(e.pitch, x, lc.x_max);
        }
    } else {
        e.head_yaw = mth::rotate_towards(e.head_yaw, e.body_yaw, 10.0);
    }
    if !e.m().nav.is_done() {
        e.head_yaw = mth::rotate_if_necessary(e.head_yaw, e.body_yaw, 75.0);
    }
    if e.kind.name == "minecraft:panda" && e.panda_sits() {
        e.pitch = 0.0;
    }
}

/// Vanilla BodyRotationControl.
#[derive(Debug, Clone, Default)]
pub(crate) struct BodyRotation {
    head_stable_time: i32,
    last_stable_head: f32,
}

impl BodyRotation {
    pub fn tick<P>(&mut self, e: &mut Entity<P>, moving: bool) {
        let most = if e.kind.name == "minecraft:goat" {
            15.0
        } else {
            75.0
        };
        if moving {
            e.body_yaw = e.yaw;
            e.head_yaw = mth::rotate_if_necessary(e.head_yaw, e.body_yaw, most);
            self.last_stable_head = e.head_yaw;
            self.head_stable_time = 0;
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
