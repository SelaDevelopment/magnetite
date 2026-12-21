// How frogs catch prey, croak and get around.

use super::goals::{live_target, reduced};
use super::kinds::Behaviour;
use super::nav;
use super::random_pos::bottom_center;
use super::spells::sturdy_top;
use super::targets::{living, may_fight, sees};
use crate::entity::{Effect, Entity, GameOp, Level, NearEntity, NearPlayer, kind_name};
use crate::entity_events::reason;
use crate::ext::in_entity_tag;
use crate::gameevent::containing;
use crate::math::Vec3;
use crate::size::pose;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::{abstract_cube_mob, frog};
use magnetite_protocol::types::MetaValue;

/// How far a frog sees its prey.
const SIGHT: f64 = 10.0;
/// How close prey must be for the tongue.
const TONGUE: f64 = 1.75;
/// Ticks a hunt takes at most.
const HUNT_TIME: u32 = 100;
/// Ticks a frog croaks.
const CROAK: i32 = 60;
/// Ticks between two searches for land.
const LAND_PAUSE: u64 = 60;
/// Ticks a frog leaves prey alone that it cannot reach.
const LOST_TIME: u64 = 100;

/// Prey a frog cannot reach.
#[derive(Debug, Clone, Default)]
pub struct Lost {
    prey: Vec<i32>,
    until: u64,
}

/// How far a frog is with its meal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Meal {
    /// On the way to its prey.
    Near,
    /// The tongue holds the prey.
    Catch,
    /// It swallows.
    Swallow,
    /// Nothing is left.
    Done,
}

/// Goals only frogs have.
#[derive(Debug)]
pub(crate) enum FrogGoal {
    /// Looks for small slimes.
    Prey { next: i32 },
    /// Catches prey with its tongue.
    Tongue { meal: Meal, time: i32, since: u32 },
    /// Swims to land.
    Land { to: Vec3, speed: f64, next: u64 },
    /// Hops around or croaks or rests.
    Idle {
        to: Vec3,
        speed: f64,
        left: i32,
        quiet: Option<u32>,
    },
}

impl FrogGoal {
    pub(super) fn tongue() -> Self {
        Self::Tongue {
            meal: Meal::Done,
            time: 0,
            since: 0,
        }
    }

    pub(super) fn land() -> Self {
        Self::Land {
            to: Vec3::ZERO,
            speed: 1.0,
            next: 0,
        }
    }

    pub(super) fn idle() -> Self {
        Self::Idle {
            to: Vec3::ZERO,
            speed: 1.0,
            left: 0,
            quiet: None,
        }
    }

    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Prey { .. } => "nearest_attackable",
            Self::Tongue { .. } => "melee_attack",
            Self::Land { .. } => "try_find_land",
            Self::Idle { .. } => "random_stroll",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Prey { .. } => "StartAttacking",
            Self::Tongue { .. } => "ShootTongue",
            Self::Land { .. } => "TryFindLand",
            Self::Idle { .. } => "RandomStroll",
        }
    }

    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, Self::Tongue { .. })
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Prey { next } => {
                if e.m().x.target.is_some() && live_target(e, level).is_none() {
                    e.set_target(level, None, reason::FORGOT_TARGET);
                }
                *next -= 1;
                if *next > 0 || e.m().x.target.is_some() || e.courts(level) {
                    return false;
                }
                *next = reduced(20);
                if let Some(id) = e.frog_prey(level) {
                    e.set_target(level, Some(id), reason::CLOSEST_ENTITY);
                }
                false
            }
            Self::Tongue { .. } => {
                let Some(t) = live_target(e, level) else {
                    return false;
                };
                if !e.m().nav.is_done() {
                    return false;
                }
                let reachable = e.reaches_prey(level, &t);
                if !reachable {
                    e.set_target(level, None, reason::FORGOT_TARGET);
                    e.give_up_on(t.id, level.tick());
                }
                reachable && e.pose() != pose::CROAKING && edible(level, t.id)
            }
            Self::Land { to, speed, next } => {
                let here = e.block_pos();
                let wet = blocks::fluid(level.block(here[0], here[1], here[2])) == Fluid::Water;
                if e.m().x.target.is_some() || !e.m().nav.is_done() || !wet {
                    return false;
                }
                let now = level.tick();
                let waits = now < *next;
                *next = now + LAND_PAUSE;
                if waits {
                    return false;
                }
                let range = if e.in_water { 8 } else { 6 };
                *speed = if e.in_water { 1.5 } else { 1.0 };
                let found = dry_land(level, here, range);
                found.inspect(|p| *to = bottom_center(*p)).is_some()
            }
            Self::Idle {
                to,
                speed,
                left,
                quiet,
            } => {
                // A croak ends for everyone to see before the next one starts.
                if !e.m().nav.is_done() || *quiet == Some(e.age) {
                    return false;
                }
                *left = 0;
                match e.frog_whim(level) {
                    Whim::Go(p, pace) => {
                        (*to, *speed) = (p, pace);
                        true
                    }
                    Whim::Croak => {
                        *left = reduced(CROAK);
                        true
                    }
                    Whim::Rest => false,
                }
            }
        }
    }

    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Prey { .. } => false,
            Self::Tongue { meal, since, .. } => {
                let busy = *meal != Meal::Done && e.age.saturating_sub(*since) <= HUNT_TIME;
                let held = *meal == Meal::Swallow && e.m().x.target.is_some();
                busy && (held || live_target(e, level).is_some())
            }
            Self::Land { .. } => !e.m().nav.is_done(),
            Self::Idle { left, .. } if e.pose() == pose::CROAKING => *left > 0,
            Self::Idle { .. } => !e.m().nav.is_done(),
        }
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Prey { .. } => {}
            Self::Tongue { meal, time, since } => {
                (*meal, *time, *since) = (Meal::Near, 10, e.age);
                if let Some(t) = live_target(e, level) {
                    e.m().look.set_look_at(eyes(&t));
                    e.stretch_tongue(Some(t.id));
                    nav::keep_to(e, level, t.pos, Some(t.id), 2.0);
                }
            }
            Self::Land { to, speed, .. } => {
                e.m().look.set_look_at(*to);
                nav::move_to(e, level, *to, *speed);
            }
            Self::Idle { left, .. } if *left > 0 => e.take_pose(pose::CROAKING),
            Self::Idle { to, speed, .. } => {
                nav::keep_to(e, level, *to, None, *speed);
            }
        }
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Prey { .. } => {}
            Self::Tongue { meal, .. } => {
                *meal = Meal::Done;
                e.set_target(level, None, reason::FORGOT_TARGET);
                e.stretch_tongue(None);
                e.take_pose(pose::STANDING);
            }
            Self::Land { .. } => e.m().nav.stop(),
            Self::Idle { quiet, .. } if e.pose() == pose::CROAKING => {
                *quiet = Some(e.age);
                e.take_pose(pose::STANDING);
            }
            Self::Idle { .. } => e.m().nav.stop(),
        }
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Self::Tongue { meal, time, .. } = self else {
            if let Self::Idle { left, .. } = self {
                *left -= 1;
            }
            return;
        };
        match meal {
            Meal::Near => {
                let Some(t) = live_target(e, level) else {
                    return;
                };
                e.stretch_tongue(Some(t.id));
                if t.pos.distance_sqr(e.pos) < TONGUE * TONGUE {
                    e.play_sound("minecraft:entity.frog.tongue", 2.0, 1.0, fx);
                    e.take_pose(pose::USING_TONGUE);
                    fx.push(e.tongue_op(t.id, None));
                    (*meal, *time) = (Meal::Catch, 0);
                } else if *time <= 0 {
                    *time = 10;
                    nav::keep_to(e, level, t.pos, Some(t.id), 2.0);
                } else {
                    *time -= 1;
                }
            }
            Meal::Catch => {
                *time += 1;
                if *time > 6 {
                    *meal = Meal::Swallow;
                    e.play_sound("minecraft:entity.frog.eat", 2.0, 1.0, fx);
                    if let Some(prey) = e.m().x.target {
                        e.sync_gear();
                        let bite = e.m().x.attack;
                        fx.push(e.tongue_op(prey, Some(bite)));
                    }
                }
            }
            Meal::Swallow if *time >= 10 => *meal = Meal::Done,
            Meal::Swallow => *time += 1,
            Meal::Done => {}
        }
    }
}

/// What a frog does when nothing else is on.
enum Whim {
    /// Goes to a place.
    Go(Vec3, f64),
    /// Croaks.
    Croak,
    /// Sits there.
    Rest,
}

fn eyes(t: &NearPlayer) -> Vec3 {
    Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z)
}

// True for something a frog can swallow.
fn edible(level: &impl Level, id: i32) -> bool {
    let Some(kind) = level.kind_of(id) else {
        return false;
    };
    let size = level.meta_of(id, abstract_cube_mob::ID_SIZE.index);
    let big = kind_name(kind).ends_with("cube") || kind_name(kind).ends_with("slime");
    let big = big && matches!(size, Some(MetaValue::Int(n)) if n != 1);
    !big && in_entity_tag(kind, "minecraft:frog_food")
}

// The closest dry block to stand on.
fn dry_land(level: &impl Level, here: [i32; 3], range: i32) -> Option<[i32; 3]> {
    let mut best: Option<(i32, [i32; 3])> = None;
    let around = -range..=range;
    for (x, z) in around
        .clone()
        .flat_map(|x| around.clone().map(move |z| (x, z)))
        .filter(|at| *at != (0, 0))
    {
        for y in around.clone() {
            let far = x.abs() + y.abs() + z.abs();
            if best.is_some_and(|b| b.0 <= far) {
                continue;
            }
            let p = [here[0] + x, here[1] + y, here[2] + z];
            let state = level.block(p[0], p[1], p[2]);
            let free = blocks::fluid(state) == Fluid::None && !nav::blocked(state);
            if free && sturdy_top(level.block(p[0], p[1] - 1, p[2])) {
                best = Some((far, p));
            }
        }
    }
    best.map(|b| b.1)
}

impl<P> Entity<P> {
    fn lost_prey(&mut self) -> Option<&mut Lost> {
        match self.m().x.behaviour.as_deref_mut() {
            Some(Behaviour::Frog(l)) => Some(l),
            _ => None,
        }
    }

    // Leaves prey alone for a while.
    fn give_up_on(&mut self, id: i32, now: u64) {
        if let Some(l) = self.lost_prey() {
            if now >= l.until {
                l.prey.clear();
            }
            if !l.prey.contains(&id) {
                if l.prey.len() == 5 {
                    l.prey.remove(0);
                }
                l.prey.push(id);
            }
            l.until = now + LOST_TIME;
        }
    }

    // The closest thing it can eat.
    fn frog_prey(&mut self, level: &impl Level) -> Option<i32> {
        let now = level.tick();
        let lost = self.lost_prey().filter(|l| now < l.until);
        let lost = lost.map(|l| l.prey.clone()).unwrap_or_default();
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(SIGHT, SIGHT, SIGHT), &mut near);
        let far = |n: &NearEntity| n.pos.distance_sqr(self.pos);
        near.retain(|n| {
            let food = n.alive && n.id != self.id && far(n) < SIGHT * SIGHT;
            food && !lost.contains(&n.id) && edible(level, n.id)
        });
        near.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let fits = |n: &NearEntity| {
            let seen = living(level, n.id).is_some_and(|t| sees(self, level, &t));
            seen && may_fight(self, level, n.id)
        };
        near.into_iter().find(fits).map(|n| n.id)
    }

    // True when a way ends close to its prey.
    fn reaches_prey(&mut self, level: &impl Level, t: &NearPlayer) -> bool {
        let at = containing(t.pos.to_array());
        let path = nav::plan_for(self, level, at, Some(t.id), 0);
        path.is_some_and(|p| {
            let gap = |n: &[i32; 3]| (0..3).map(|i| (n[i] - p.target[i]).abs()).sum::<i32>();
            p.nodes.last().is_some_and(|n| f64::from(gap(n)) < TONGUE)
        })
    }

    fn stretch_tongue(&mut self, to: Option<i32>) {
        let index = frog::DATA_TONGUE_TARGET_ID.index;
        self.meta.set(index, MetaValue::OptionalUnsignedInt(to));
    }

    fn tongue_op(&self, prey: i32, bite: Option<f32>) -> Effect {
        let frog = self.id;
        Effect::Game(GameOp::Tongue { frog, prey, bite })
    }

    // What it feels like doing next.
    fn frog_whim(&mut self, level: &impl Level) -> Whim {
        if self.in_water {
            if let Some(p) = self.swim_target(level) {
                return Whim::Go(p, 0.75);
            }
            let land = nav::random_pos(self, level, 10, 7, false);
            return land.map_or(Whim::Rest, |p| Whim::Go(p, 1.0));
        }
        let mut parts = if self.pregnant() {
            vec![(2, 0), (1, 1), (2, 2), (1, 3)]
        } else {
            vec![(1, 0), (1, 1), (3, 2), (2, 3)]
        };
        while !parts.is_empty() {
            let whim = match self.draw_part(&mut parts) {
                0 => nav::random_pos(self, level, 10, 7, false),
                1 => self.looked_at().filter(|p| p.distance_sqr(self.pos) > 9.0),
                2 if self.pose() == pose::STANDING && !self.in_lava => return Whim::Croak,
                _ => return Whim::Rest,
            };
            if let Some(p) = whim {
                return Whim::Go(p, 1.0);
            }
        }
        Whim::Rest
    }
}

#[cfg(test)]
#[path = "frog_acts_tests.rs"]
mod tests;
