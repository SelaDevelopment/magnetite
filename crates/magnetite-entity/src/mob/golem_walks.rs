// How iron golems walk to their target and around their village.

use super::nav;
use super::random_pos::{self, Ground, HALF_PI, bottom_center};
use super::targets::living;
use crate::entity::{Entity, Level, kind_name};
use crate::gameevent::containing;
use crate::math::Vec3;

/// Speed on the way to a target.
const TO_TARGET: f64 = 0.9;
/// Speed of every other walk.
const CALM: f64 = 0.6;
/// How far away a target may be.
const WITHIN: f64 = 32.0;
/// Sections around that belong to the village.
const SECTIONS: i32 = 2;

/// A walk of an iron golem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum GolemWalk {
    /// Up to its target.
    ToTarget { target: i32, to: Vec3 },
    /// Back to the village it left.
    Home { to: Vec3 },
    /// Through its village.
    Village { to: Vec3 },
}

impl GolemWalk {
    pub(crate) fn to_target() -> Self {
        GolemWalk::ToTarget {
            target: -1,
            to: Vec3::ZERO,
        }
    }

    pub(crate) fn home() -> Self {
        GolemWalk::Home { to: Vec3::ZERO }
    }

    pub(crate) fn village() -> Self {
        GolemWalk::Village { to: Vec3::ZERO }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            GolemWalk::ToTarget { .. } => "move_towards",
            GolemWalk::Home { .. } => "move_back_to_village",
            GolemWalk::Village { .. } => "golem_random_stroll_in_village",
        }
    }

    /// The vanilla class name.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            GolemWalk::ToTarget { .. } => "MoveTowardsTargetGoal",
            GolemWalk::Home { .. } => "MoveBackToVillageGoal",
            GolemWalk::Village { .. } => "GolemRandomStrollInVillageGoal",
        }
    }
}

// The section of a block.
fn section(p: [i32; 3]) -> [i32; 3] {
    p.map(|v| v >> 4)
}

// The middle of a section.
fn middle(s: [i32; 3]) -> [i32; 3] {
    s.map(|v| (v << 4) + 8)
}

// Squared distance of two blocks.
fn apart(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).pow(2)).sum()
}

// Dry land roughly toward a place.
fn land_toward<P>(e: &mut Entity<P>, level: &impl Level, to: Vec3) -> Option<Vec3> {
    let dir = to - e.pos;
    random_pos::pick(
        e,
        level,
        Ground::Land,
        10.0,
        |r| random_pos::direction_within(r, (0.0, 10.0), 7, dir, HALF_PI),
        |_| 0.0,
    )
}

// A villager around that misses a golem.
fn toward_villager<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(32.0, 32.0, 32.0), &mut near);
    near.retain(|n| {
        kind_name(n.kind) == "minecraft:villager"
            && level.villager(n.id).is_some_and(|v| v.wants_golem)
    });
    if near.is_empty() {
        return None;
    }
    let pick = near[e.rng.next_int(near.len() as i32) as usize].pos;
    land_toward(e, level, pick)
}

// A claimed point in a random section of the village.
fn toward_point<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let here = section(containing(e.pos.to_array()));
    let mut found = Vec::new();
    level.village_sections(here, SECTIONS, &mut found);
    if found.is_empty() {
        return None;
    }
    let part = found[e.rng.next_int(found.len() as i32) as usize];
    found.clear();
    level.village_points(middle(part), 8, &mut found);
    if found.is_empty() {
        return None;
    }
    let point = found[e.rng.next_int(found.len() as i32) as usize];
    land_toward(e, level, bottom_center(point))
}

/// Vanilla canUse of a golem walk.
pub(crate) fn can_use<P>(g: &mut GolemWalk, e: &mut Entity<P>, level: &impl Level) -> bool {
    let spot = match g {
        GolemWalk::ToTarget { target, .. } => {
            let Some(t) = super::goals::live_target(e, level) else {
                return false;
            };
            if t.pos.distance_sqr(e.pos) > WITHIN * WITHIN {
                return false;
            }
            *target = t.id;
            let dir = t.pos - e.pos;
            e.spot_toward(level, 16, 7, dir)
        }
        GolemWalk::Home { .. } => {
            if e.rng.next_int(super::goals::reduced(10)) != 0 {
                return false;
            }
            let here = section(containing(e.pos.to_array()));
            let mut villages = Vec::new();
            level.village_sections(here, SECTIONS, &mut villages);
            if villages.contains(&here) {
                return false;
            }
            let Some(to) = villages.into_iter().min_by_key(|v| apart(*v, here)) else {
                return false;
            };
            let dir = bottom_center(middle(to)) - e.pos;
            e.spot_toward(level, 10, 7, dir)
        }
        GolemWalk::Village { .. } => {
            if e.rng.next_int(super::goals::reduced(240)) != 0 {
                return false;
            }
            let purpose = e.rng.next_float() >= 0.3;
            let found = if !purpose {
                None
            } else if e.rng.next_float() < 0.7 {
                toward_villager(e, level).or_else(|| toward_point(e, level))
            } else {
                toward_point(e, level).or_else(|| toward_villager(e, level))
            };
            found.or_else(|| nav::random_pos(e, level, 10, 7, true))
        }
    };
    let Some(spot) = spot else {
        return false;
    };
    match g {
        GolemWalk::ToTarget { to, .. } | GolemWalk::Home { to } | GolemWalk::Village { to } => {
            *to = spot;
        }
    }
    true
}

/// Vanilla canContinueToUse of a golem walk.
pub(crate) fn can_continue<P>(g: &GolemWalk, e: &mut Entity<P>, level: &impl Level) -> bool {
    if e.m().nav.is_done() {
        return false;
    }
    match g {
        GolemWalk::ToTarget { target, .. } => {
            living(level, *target).is_some_and(|t| t.pos.distance_sqr(e.pos) < WITHIN * WITHIN)
        }
        _ => true,
    }
}

/// Vanilla start of a golem walk.
pub(crate) fn start<P>(g: &GolemWalk, e: &mut Entity<P>, level: &impl Level) {
    let (to, speed) = match g {
        GolemWalk::ToTarget { to, .. } => (*to, TO_TARGET),
        GolemWalk::Home { to } | GolemWalk::Village { to } => (*to, CALM),
    };
    nav::move_to(e, level, to, speed);
}

/// Vanilla stop of a golem walk.
pub(crate) fn stop<P>(g: &GolemWalk, e: &mut Entity<P>) {
    if !matches!(g, GolemWalk::ToTarget { .. }) {
        e.m().nav.stop();
    }
}
