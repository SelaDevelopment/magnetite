// Long leaps of goats and frogs.

use super::breeze::jump_for_angle;
use super::control::in_block_tag;
use super::goat::LEAP;
use super::nav;
use super::path::{self, PathKind};
use super::random_pos::bottom_center;
use crate::entity::{Effect, Entity, Level};
use crate::math::Vec3;
use crate::size::pose;
use magnetite_data::blocks::{self, Fluid};

/// Ticks a mob crouches before it leaps.
pub(super) const CROUCH: u32 = 40;
/// Ticks a mob flies at most.
const AIR_TIME: u32 = 100;
/// Ticks a mob looks for a place to leap to.
pub(super) const LEAP_TRIES: i32 = 20;
/// Paths a mob checks in one tick.
const MOST_PATHS: i32 = 12;
// Places it walks to within this many blocks need no leap.
const SHORT_WAY: f32 = 8.0;
/// Strength of a leap for each jump strength.
const LEAP_POWER: f64 = 3.5714288;
/// Angles of a leap in degrees.
const ANGLES: [i32; 4] = [65, 70, 75, 80];

/// How a kind of mob leaps.
#[derive(Debug)]
struct Style {
    // Ticks between two leaps.
    pause: (i32, i32),
    // Blocks it leaps to the side and up at most.
    reach: (i32, i32),
    // Blocks it likes to land on.
    likes: Option<&'static str>,
    // It waits until its walk is over.
    waits: bool,
    // Sound of its landing.
    landing: &'static str,
}

static GOAT: Style = Style {
    pause: (600, 1200),
    reach: (5, 5),
    likes: None,
    waits: true,
    landing: "minecraft:entity.goat.step",
};

static FROG: Style = Style {
    pause: (100, 140),
    reach: (4, 2),
    likes: Some("minecraft:frog_prefer_jump_to"),
    waits: false,
    landing: "minecraft:entity.frog.step",
};

impl Style {
    fn pause<P>(&self, e: &mut Entity<P>) -> u32 {
        e.rng.int_between(self.pause.0, self.pause.1) as u32
    }

    // True for a place it may land on.
    fn lands<P>(&self, e: &Entity<P>, level: &impl Level, p: [i32; 3]) -> bool {
        let usual = || nav::stable(e, level, p) && !nav::has_malus(e, level, p);
        let Some(likes) = self.likes else {
            return usual();
        };
        let at = |up: i32| level.block(p[0], p[1] + up, p[2]);
        if (-1..=1).any(|up| blocks::fluid(at(up)) != Fluid::None) {
            return false;
        }
        if in_block_tag(at(0), likes) || in_block_tag(at(-1), likes) {
            return true;
        }
        let drops = |y: i32| path::kind_at(level, e.dim, [p[0], y, p[2]]) == PathKind::DropDown;
        if drops(p[1]) || blocks::is_air_state(at(0)) && drops(p[1] - 1) {
            return true;
        }
        blocks::is_solid_render(at(-1)) && !nav::has_malus(e, level, p)
    }
}

/// A mob that gets ready to leap.
#[derive(Debug, Clone)]
pub(crate) struct Leap {
    style: &'static Style,
    // Age from which it leaps again.
    pub(super) ready: Option<u32>,
    from: Vec3,
    spots: Vec<([i32; 3], i32)>,
    // The first place a picky frog passed over.
    later: Option<[i32; 3]>,
    picky: bool,
    tries: i32,
    // Speed of the leap and the place it goes to.
    pub(super) jump: Option<(Vec3, Vec3)>,
    since: u32,
    pub(super) aloft: bool,
}

impl Leap {
    fn new(style: &'static Style) -> Self {
        Self {
            style,
            ready: None,
            from: Vec3::ZERO,
            spots: Vec::new(),
            later: None,
            picky: false,
            tries: 0,
            jump: None,
            since: 0,
            aloft: false,
        }
    }

    pub(super) fn goat() -> Self {
        Self::new(&GOAT)
    }

    pub(super) fn frog() -> Self {
        Self::new(&FROG)
    }

    /// True when it may leap now.
    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let frog = self.style.likes.is_some();
        if frog && (e.in_water || e.pregnant() || e.m().x.target.is_some()) {
            return false;
        }
        let pause = self.style.pause(e);
        let ready = *self.ready.get_or_insert(e.age + pause);
        if e.age < ready || self.style.waits && !e.m().nav.is_done() {
            return false;
        }
        let p = e.block_pos();
        let here = blocks::block_of_state(level.block(p[0], p[1], p[2]));
        let sticky = here.is_some_and(|b| b.name == "minecraft:honey_block");
        if !e.on_ground || e.in_water || e.in_lava || sticky || !e.m().nav.is_done() {
            self.ready = Some(e.age + pause / 2);
            return false;
        }
        true
    }

    /// True while it looks for a place or crouches or flies.
    pub(super) fn can_continue<P>(&self, e: &Entity<P>) -> bool {
        if self.aloft {
            return !e.on_ground && e.age.saturating_sub(self.since) <= CROUCH + AIR_TIME;
        }
        let ready = self.jump.is_some() || !self.spots.is_empty();
        ready && self.tries > 0 && e.pos == self.from && !e.in_water
    }

    /// Lists the places around.
    pub(super) fn start<P>(&mut self, e: &mut Entity<P>) {
        let (wide, high) = self.style.reach;
        self.from = e.pos;
        self.tries = LEAP_TRIES;
        self.jump = None;
        self.aloft = false;
        let here = e.block_pos();
        self.later = None;
        self.picky = self.style.likes.is_some() && e.rng.next_float() < 0.5;
        let (wide, high) = (-wide..=wide, -high..=high);
        let around = wide.clone().flat_map(|z| {
            let wide = wide.clone();
            high.clone()
                .flat_map(move |y| wide.clone().map(move |x| [x, y, z]))
        });
        self.spots = around
            .filter(|d| d[0] != 0 || d[2] != 0)
            .map(|d| {
                let weight = d.iter().map(|v| v * v).sum();
                ([here[0] + d[0], here[1] + d[1], here[2] + d[2]], weight)
            })
            .collect();
    }

    /// Lands or gives up.
    pub(super) fn stop<P>(&mut self, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
        let pause = self.style.pause(e);
        self.ready = Some(e.age + if self.aloft { pause } else { pause / 2 });
        self.spots.clear();
        self.jump = None;
        if std::mem::take(&mut self.aloft) {
            if e.on_ground {
                e.vel = e
                    .vel
                    .multiply(0.10000000149011612, 1.0, 0.10000000149011612);
                e.play_sound(self.style.landing, 2.0, 1.0, fx);
            }
            e.m().x.leaps = false;
            e.take_pose(pose::STANDING);
        }
    }

    /// Looks for a place and leaps to it.
    pub(super) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.aloft {
            return;
        }
        let Some((speed, to)) = self.jump else {
            self.tries -= 1;
            self.jump = self.pick(e, level);
            self.since = e.age;
            return;
        };
        e.m().look.look_at_by(to, 45.0, 90.0);
        if e.age - self.since < CROUCH {
            return;
        }
        e.yaw = e.body_yaw;
        let boost = 0.1 * f64::from(e.mob_effect_level("jump_boost"));
        let length = speed.length();
        e.vel = speed * ((length + boost) / length);
        e.needs_sync = true;
        e.m().x.leaps = true;
        self.aloft = true;
        e.take_pose(pose::LONG_JUMPING);
        let sound = match self.style.likes {
            Some(_) => "minecraft:entity.frog.long_jump",
            None => e.goat_sound(LEAP),
        };
        e.play_sound(sound, 1.0, 1.0, fx);
    }

    // Draws a place. Those far away come up more often.
    fn draw<P>(&mut self, e: &mut Entity<P>) -> Option<[i32; 3]> {
        let total: i32 = self.spots.iter().map(|s| s.1).sum();
        if total <= 0 {
            return None;
        }
        let mut left = e.rng.next_int(total);
        let drawn = self.spots.iter().position(|s| {
            left -= s.1;
            left < 0
        })?;
        Some(self.spots.swap_remove(drawn).0)
    }

    // Draws a place. A picky frog leaves places it likes less for later.
    fn next_place<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> Option<[i32; 3]> {
        let Some(likes) = self.style.likes.filter(|_| self.picky) else {
            return self.draw(e);
        };
        while let Some(p) = self.draw(e) {
            if in_block_tag(level.block(p[0], p[1] - 1, p[2]), likes) {
                return Some(p);
            }
            self.later.get_or_insert(p);
        }
        self.later.take()
    }

    // Draws places until it can leap to one but not walk there.
    fn pick<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> Option<(Vec3, Vec3)> {
        let mut paths = 0;
        while paths < MOST_PATHS && !self.spots.is_empty() {
            let p = self.next_place(e, level)?;
            if !self.style.lands(e, level, p) {
                continue;
            }
            let to = bottom_center(p) + Vec3::new(0.0, 0.5, 0.0);
            let Some(speed) = leap_speed(e, level, to) else {
                continue;
            };
            paths += 1;
            let way = nav::plan_within(e, level, p, None, 0, SHORT_WAY);
            if !way.is_some_and(|w| w.reached) {
                return Some((speed, to));
            }
        }
        None
    }
}

// The speed that carries a mob to a place along a free way.
fn leap_speed<P>(e: &mut Entity<P>, level: &impl Level, to: Vec3) -> Option<Vec3> {
    let mut angles = ANGLES;
    for i in (1..angles.len()).rev() {
        angles.swap(i, e.rng.next_int(i as i32 + 1) as usize);
    }
    let max = (e.m().jump_strength * LEAP_POWER) as f32;
    let gravity = e.m().gravity;
    angles.into_iter().find_map(|angle| {
        let speed = jump_for_angle(e.pos, to, max, angle, gravity)?;
        flies_freely(e, level, speed, to).then_some(speed)
    })
}

// True when no block is in the way of a leap.
fn flies_freely<P>(e: &Entity<P>, level: &impl Level, speed: Vec3, to: Vec3) -> bool {
    let size = e.size_in(pose::LONG_JUMPING);
    let gravity = e.mob().map_or(0.08, |m| m.gravity);
    let across = |v: Vec3| v.horizontal_distance_sqr().sqrt();
    let real = speed * (1.0 / 0.949999988079071);
    let ticks = (across(to - e.pos) - 0.5) / across(real);
    let steps = (ticks * 4.0).ceil().max(1.0) as i32;
    (1..steps).all(|i| {
        let t = ticks * f64::from(i) / f64::from(steps);
        let drop = Vec3::new(0.0, gravity * t * t * 0.5, 0.0);
        e.no_collision(level, &size.at(e.pos + real * t - drop))
    })
}
