// How ghasts, blazes, vexes and phantoms fly around and fight.

use super::control::Op;
use super::goals::{line_of_sight, live_target, reduced};
use super::kinds::Behaviour;
use super::targets::may_fight;
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer};
use crate::entity_events::reason;
use crate::gameevent::containing;
use crate::math::{Aabb, Axis, Vec3, mth};
use crate::physics::clip_box;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::dims::type_of;

/// Squared distance a ghast sees and shoots.
const GHAST_SIGHT: f64 = 4096.0;
/// Event of a ghast that takes aim.
const GHAST_WARNS: i32 = 1015;
/// Event of a ghast that shoots.
const GHAST_SHOOTS: i32 = 1016;
/// Event of a blaze that shoots.
const BLAZE_SHOOTS: i32 = 1018;
/// Event of a phantom that bites.
const PHANTOM_BITES: i32 = 1039;

/// Where a phantom glides.
#[derive(Debug, Clone, Default)]
pub struct Glide {
    /// Point it heads for.
    pub(super) to: Vec3,
    /// It dives at its target.
    pub(super) dives: bool,
}

/// How a blaze keeps above its target.
#[derive(Debug, Clone)]
pub struct Hover {
    /// Ticks until it picks another height.
    pub(super) next: i32,
    /// How far the eyes of the target may be above its own.
    pub(super) height: f32,
}

impl Default for Hover {
    fn default() -> Self {
        Self {
            next: 0,
            height: 0.5,
        }
    }
}

/// What a mob in the sky does.
#[derive(Debug)]
pub(crate) enum SkyGoal {
    /// A ghast floats around.
    Float,
    /// A ghast faces where it goes or whom it fights.
    Face,
    /// A ghast shoots fireballs.
    Shoot { charge: i32 },
    /// A blaze hits or shoots three times.
    Burn { step: i32, wait: i32, unseen: i32 },
    /// A vex charges.
    Charge,
    /// A vex darts around its place.
    Roam,
    /// A phantom plans its dives.
    Plan { next: i32 },
    /// A phantom dives.
    Dive { look: u64, scared: bool },
    /// A phantom circles.
    Circle {
        angle: f32,
        distance: f32,
        height: f32,
        clockwise: f32,
    },
}

impl SkyGoal {
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Float => "random_float_around",
            Self::Face => "ghast_look",
            Self::Shoot { .. } => "ghast_shoot_fireball",
            Self::Burn { .. } => "blaze_attack",
            Self::Charge => "vex_charge_attack",
            Self::Roam => "vex_random_move",
            Self::Plan { .. } => "phantom_attack_strategy",
            Self::Dive { .. } => "phantom_sweep_attack",
            Self::Circle { .. } => "phantom_circle_around_anchor",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Float => "RandomFloatAroundGoal",
            Self::Face => "GhastLookGoal",
            Self::Shoot { .. } => "GhastShootFireballGoal",
            Self::Burn { .. } => "BlazeAttackGoal",
            Self::Charge => "VexChargeAttackGoal",
            Self::Roam => "VexRandomMoveGoal",
            Self::Plan { .. } => "PhantomAttackStrategyGoal",
            Self::Dive { .. } => "PhantomSweepAttackGoal",
            Self::Circle { .. } => "PhantomCircleAroundAnchorGoal",
        }
    }

    pub(crate) fn every_tick(&self) -> bool {
        matches!(
            self,
            Self::Face | Self::Shoot { .. } | Self::Burn { .. } | Self::Charge
        )
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Float => {
                let ctl = e.m().move_ctl.clone();
                ctl.op != Op::MoveTo || !(1.0..=3600.0).contains(&ctl.wanted.distance_sqr(e.pos))
            }
            Self::Face => true,
            Self::Shoot { .. } => e.m().x.target.is_some(),
            Self::Burn { .. } => {
                let prey = live_target(e, level);
                prey.is_some_and(|t| may_fight(e, level, t.id))
            }
            Self::Charge => {
                let Some(t) = live_target(e, level) else {
                    return false;
                };
                !e.has_wanted()
                    && e.rng.next_int(reduced(7)) == 0
                    && e.pos.distance_sqr(t.pos) > 4.0
            }
            Self::Roam => !e.has_wanted() && e.rng.next_int(reduced(7)) == 0,
            Self::Plan { .. } => e.dive_target(level),
            Self::Dive { .. } => e.m().x.target.is_some() && e.glide_state().dives,
            Self::Circle { .. } => e.m().x.target.is_none() || !e.glide_state().dives,
        }
    }

    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Float | Self::Roam => false,
            Self::Charge => e.has_wanted() && e.vex_charges() && live_target(e, level).is_some(),
            Self::Dive { scared, .. } => {
                !*scared && live_target(e, level).is_some() && e.glide_state().dives
            }
            _ => self.can_use(e, level),
        }
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Float => {
                let to = e.float_spot();
                e.m().move_ctl.set_wanted(to, 1.0);
            }
            Self::Shoot { charge } => *charge = 0,
            Self::Burn { step, .. } => *step = 0,
            Self::Charge => {
                if let Some(t) = live_target(e, level) {
                    e.m().move_ctl.set_wanted(eyes(&t), 1.0);
                }
                e.set_vex_charging(true);
                e.play_sound("minecraft:entity.vex.charge", 1.0, 1.0, fx);
            }
            Self::Plan { next } => {
                *next = reduced(10);
                e.glide_state().dives = false;
                e.anchor_above_target(level);
            }
            Self::Circle {
                angle,
                distance,
                height,
                clockwise,
            } => {
                *distance = 5.0 + e.rng.next_float() * 10.0;
                *height = -4.0 + e.rng.next_float() * 9.0;
                *clockwise = if e.rng.next_bool() { 1.0 } else { -1.0 };
                e.circle_around(angle, *distance, *height, *clockwise);
            }
            Self::Face | Self::Roam | Self::Dive { .. } => {}
        }
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Shoot { .. } => e.set_ghast_charging(false),
            Self::Burn { unseen, .. } => {
                e.set_blaze_charged(false);
                *unseen = 0;
            }
            Self::Charge => e.set_vex_charging(false),
            Self::Plan { .. } => {
                if let Some(a) = e.phantom_anchor() {
                    let up = 10 + e.rng.next_int(20);
                    let top = top_of(level, e.dim, a[0], a[2]);
                    e.set_phantom_anchor([a[0], top + up, a[2]]);
                }
            }
            Self::Dive { .. } => {
                e.set_target(level, None, reason::FORGOT_TARGET);
                e.glide_state().dives = false;
            }
            _ => {}
        }
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Float => {}
            Self::Face => e.face_flight(level),
            Self::Shoot { charge } => shoot(charge, e, level, fx),
            Self::Burn { step, wait, unseen } => burn((step, wait, unseen), e, level, fx),
            Self::Charge => {
                let Some(t) = live_target(e, level) else {
                    return;
                };
                if e.bbox().intersects(&body(level, &t)) {
                    bite(e, &t, fx);
                    e.set_vex_charging(false);
                } else if e.pos.distance_sqr(t.pos) < 9.0 {
                    e.m().move_ctl.set_wanted(eyes(&t), 1.0);
                }
            }
            Self::Roam => e.roam_around(level),
            Self::Plan { next } => {
                if e.glide_state().dives {
                    return;
                }
                *next -= 1;
                if *next <= 0 {
                    e.glide_state().dives = true;
                    e.anchor_above_target(level);
                    *next = reduced((8 + e.rng.next_int(4)) * 20);
                    let pitch = 0.95 + e.rng.next_float() * 0.1;
                    e.play_sound("minecraft:entity.phantom.swoop", 10.0, pitch, fx);
                }
            }
            Self::Dive { look, scared } => {
                let now = u64::from(e.age);
                if now > *look {
                    *look = now + 20;
                    *scared = e.cats_near(level, fx);
                }
                let Some(t) = live_target(e, level).filter(|_| !*scared) else {
                    return;
                };
                let body = body(level, &t);
                let mid = (body.min.y + body.max.y) / 2.0;
                e.glide_state().to = Vec3::new(t.pos.x, mid, t.pos.z);
                let reach = 0.20000000298023224;
                if e.bbox().inflate(reach, reach, reach).intersects(&body) {
                    e.glide_state().dives = false;
                    if line_of_sight(e, level, &t) {
                        bite(e, &t, fx);
                        e.level_event(PHANTOM_BITES, fx);
                    }
                } else if e.horizontal_collision || e.hurt_recently() {
                    e.glide_state().dives = false;
                }
            }
            Self::Circle {
                angle,
                distance,
                height,
                clockwise,
            } => {
                if e.rng.next_int(reduced(350)) == 0 {
                    *height = -4.0 + e.rng.next_float() * 9.0;
                }
                if e.rng.next_int(reduced(250)) == 0 {
                    *distance += 1.0;
                    if *distance > 15.0 {
                        *distance = 5.0;
                        *clockwise = -*clockwise;
                    }
                }
                if e.rng.next_int(reduced(450)) == 0 {
                    *angle = e.rng.next_float() * 2.0 * std::f32::consts::PI;
                    e.circle_around(angle, *distance, *height, *clockwise);
                }
                if e.glide_state().to.distance_sqr(e.pos) < 4.0 {
                    e.circle_around(angle, *distance, *height, *clockwise);
                }
                let [x, y, z] = e.block_pos();
                let full = |y: i32| !blocks::is_air_state(level.block(x, y, z));
                if e.glide_state().to.y < e.pos.y && full(y - 1) {
                    *height = height.max(1.0);
                    e.circle_around(angle, *distance, *height, *clockwise);
                }
                if e.glide_state().to.y > e.pos.y && full(y + 1) {
                    *height = height.min(-1.0);
                    e.circle_around(angle, *distance, *height, *clockwise);
                }
            }
        }
    }
}

fn eyes(t: &NearPlayer) -> Vec3 {
    Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z)
}

// The box of a target.
fn body(level: &impl Level, t: &NearPlayer) -> Aabb {
    let seen = level.entity(t.id).map(|n| n.bbox());
    seen.unwrap_or_else(|| Aabb::new(t.pos, eyes(t)))
}

// The game deals the hit with the held weapon.
fn bite<P>(e: &mut Entity<P>, t: &NearPlayer, fx: &mut Vec<Effect>) {
    e.sync_gear();
    let damage = e.m().x.attack;
    fx.push(Effect::Game(GameOp::Melee {
        attacker: e.id,
        target: t.id,
        damage,
    }));
}

// The y above the highest block or fluid of a column.
fn top_of(level: &impl Level, dim: u8, x: i32, z: i32) -> i32 {
    let ty = type_of(dim);
    let blocking = |y: &i32| {
        let s = level.block(x, *y, z);
        blocks::is_solid(s) || blocks::fluid(s) != Fluid::None
    };
    (ty.min_y..=ty.max_y())
        .rev()
        .find(blocking)
        .map_or(ty.min_y, |y| y + 1)
}

fn shoot<P>(charge: &mut i32, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let Some(t) = live_target(e, level) else {
        return;
    };
    if t.pos.distance_sqr(e.pos) < GHAST_SIGHT && line_of_sight(e, level, &t) {
        *charge += 1;
        if *charge == 10 {
            e.level_event(GHAST_WARNS, fx);
        }
        if *charge == 20 {
            let view = mth::view_vector(e.yaw, e.pitch);
            let mid = e.pos.y + f64::from(e.size().height) * 0.5 + 0.5;
            let from = Vec3::new(e.pos.x + view.x * 4.0, mid, e.pos.z + view.z * 4.0);
            let body = body(level, &t);
            let at = Vec3::new(t.pos.x, (body.min.y + body.max.y) / 2.0, t.pos.z);
            e.level_event(GHAST_SHOOTS, fx);
            e.spit_fire("minecraft:fireball", from, at - from, fx);
            *charge = -40;
        }
    } else if *charge > 0 {
        *charge -= 1;
    }
    e.set_ghast_charging(*charge > 10);
}

fn burn<P>(
    (step, wait, unseen): (&mut i32, &mut i32, &mut i32),
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    *wait -= 1;
    let Some(t) = live_target(e, level) else {
        return;
    };
    let sees = line_of_sight(e, level, &t);
    *unseen = if sees { 0 } else { *unseen + 1 };
    let gap = e.pos.distance_sqr(t.pos);
    let range = e.mob_attribute("follow_range").map_or(48.0, |(_, v)| v);
    if gap < 4.0 {
        if !sees {
            return;
        }
        if *wait <= 0 {
            *wait = 20;
            bite(e, &t, fx);
        }
        e.m().move_ctl.set_wanted(t.pos, 1.0);
    } else if gap < range * range && sees {
        let body = body(level, &t);
        let mid = e.pos.y + f64::from(e.size().height) * 0.5;
        let way = Vec3::new(
            t.pos.x - e.pos.x,
            (body.min.y + body.max.y) / 2.0 - mid,
            t.pos.z - e.pos.z,
        );
        if *wait <= 0 {
            *step += 1;
            *wait = match *step {
                1 => 60,
                2..=4 => 6,
                _ => 100,
            };
            if *step == 1 {
                e.set_blaze_charged(true);
            } else if *step > 4 {
                *step = 0;
                e.set_blaze_charged(false);
            }
            if *step > 1 {
                let spread = 2.297 * gap.sqrt().sqrt() * 0.5;
                e.level_event(BLAZE_SHOOTS, fx);
                let x = e.rng.triangle(way.x, spread);
                let z = e.rng.triangle(way.z, spread);
                let from = Vec3::new(e.pos.x, mid + 0.5, e.pos.z);
                e.spit_fire("minecraft:small_fireball", from, Vec3::new(x, way.y, z), fx);
            }
        }
        e.m().look.look_at_by(eyes(&t), 10.0, 10.0);
    } else if *unseen < 5 {
        e.m().move_ctl.set_wanted(t.pos, 1.0);
    }
}

impl<P> Entity<P> {
    // True while its body heads for a place.
    fn has_wanted(&mut self) -> bool {
        self.m().move_ctl.op == Op::MoveTo
    }

    // True when a phantom may dive at its target.
    fn dive_target(&mut self, level: &impl Level) -> bool {
        let target = self.m().x.target;
        target.is_some_and(|id| may_fight(self, level, id))
    }

    // The next point on the circle of a phantom.
    fn circle_around(&mut self, angle: &mut f32, distance: f32, height: f32, clockwise: f32) {
        let here = self.block_pos();
        let anchor = self.phantom_anchor().unwrap_or_else(|| {
            self.set_phantom_anchor(here);
            here
        });
        *angle += clockwise * 15.0 * mth::DEG_TO_RAD;
        let turn = f64::from(*angle);
        self.glide_state().to = Vec3::new(
            f64::from(anchor[0]) + f64::from(distance * mth::cos(turn)),
            f64::from(anchor[1]) + f64::from(-4.0 + height),
            f64::from(anchor[2]) + f64::from(distance * mth::sin(turn)),
        );
    }

    // A phantom circles high above its target.
    fn anchor_above_target(&mut self, level: &impl Level) {
        if self.phantom_anchor().is_none() {
            return;
        }
        let Some(t) = live_target(self, level) else {
            return;
        };
        let mut a = containing(t.pos.to_array());
        a[1] += 20 + self.rng.next_int(20);
        if a[1] < level.sea_level() {
            a[1] = level.sea_level() + 1;
        }
        self.set_phantom_anchor(a);
    }

    /// The point a phantom heads for.
    pub(super) fn swoop_point(&mut self) -> Option<Vec3> {
        match self.m().x.behaviour.as_deref()? {
            Behaviour::Phantom(g) => Some(g.to),
            _ => None,
        }
    }

    // Faces the way it flies or a target close by.
    fn face_flight(&mut self, level: &impl Level) {
        let way = match live_target(self, level) {
            None => self.vel,
            Some(t) if t.pos.distance_sqr(self.pos) < GHAST_SIGHT => t.pos - self.pos,
            Some(_) => return,
        };
        self.yaw = -(way.x.atan2(way.z) as f32) * 57.295776;
        self.body_yaw = self.yaw;
    }

    // A place in the air around a ghast.
    fn float_spot(&mut self) -> Vec3 {
        let mut r = || f64::from(self.rng.next_float() * 2.0 - 1.0) * 16.0;
        let (x, y, z) = (r(), r(), r());
        self.pos + Vec3::new(x, y, z)
    }

    // A vex looks for air around its place.
    fn roam_around(&mut self, level: &impl Level) {
        let home = self.vex_bound().unwrap_or_else(|| self.block_pos());
        for _ in 0..3 {
            let x = home[0] + self.rng.next_int(15) - 7;
            let y = home[1] + self.rng.next_int(11) - 5;
            let z = home[2] + self.rng.next_int(15) - 7;
            if blocks::is_air_state(level.block(x, y, z)) {
                let to = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
                let to = to + Vec3::new(0.5, 0.5, 0.5);
                let m = self.m();
                m.move_ctl.set_wanted(to, 0.25);
                if m.x.target.is_none() {
                    m.look.look_at_by(to, 180.0, 20.0);
                }
                return;
            }
        }
    }

    /// True when nothing blocks the box of a ghast on its way.
    pub(super) fn drifts_free(&self, level: &impl Level, way: Vec3) -> bool {
        let here = self.bbox();
        let axis = [Axis::X, Axis::Y, Axis::Z]
            .into_iter()
            .max_by(|a, b| way.axis(*a).abs().total_cmp(&way.axis(*b).abs()))
            .unwrap_or(Axis::X);
        let d = way.axis(axis);
        if d == 0.0 {
            return true;
        }
        let center = (here.min + here.max) * 0.5;
        let half = (here.max - here.min) * 0.5;
        let whole = here.expand_towards(way);
        let (a, b) = axis.others();
        for i in mth::floor(whole.min(axis))..=mth::floor(whole.max(axis)) {
            // The part of the way on which the box is in this layer.
            let i = f64::from(i);
            let t0 = (i - here.max(axis)) / d;
            let t1 = (i + 1.0 - here.min(axis)) / d;
            let (t0, t1) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
            let (t0, t1) = (t0.clamp(0.0, 1.0), t1.clamp(0.0, 1.0));
            let span = |s: Axis| {
                let (p, q) = (way.axis(s) * t0, way.axis(s) * t1);
                let low = here.min(s) + p.min(q);
                let high = here.max(s) + p.max(q);
                mth::floor(low)..=mth::floor(high)
            };
            for j in span(a) {
                for k in span(b) {
                    let cell = Vec3::ZERO
                        .with_axis(axis, i)
                        .with_axis(a, f64::from(j))
                        .with_axis(b, f64::from(k));
                    let unit = Aabb::new(cell, cell + Vec3::new(1.0, 1.0, 1.0));
                    if here.intersects(&unit) {
                        continue;
                    }
                    let [x, y, z] = containing(cell.to_array());
                    let state = level.block(x, y, z);
                    let base = Vec3::from_array([x, y, z].map(f64::from));
                    let hits = blocks::collision_boxes(state).iter().any(|s| {
                        let low = base + Vec3::new(s[0], s[1], s[2]);
                        let high = base + Vec3::new(s[3], s[4], s[5]);
                        let grown = Aabb::new(low, high).inflate(half.x, half.y, half.z);
                        clip_box(center, center + way, &grown).is_some()
                    });
                    if hits {
                        return false;
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "sky_tests.rs"]
mod tests;
