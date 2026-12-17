// Goals of the feuds of piglins and hoglins.

use super::feud::{HOGLIN, PIGLIN, SMELL};
use super::nav;
use super::targets::living;
use crate::entity::{Entity, Level, NearPlayer};
use crate::entity_events::{closest, reason};
use crate::math::Vec3;

/// Walking speed of piglins at rest.
pub(super) const STROLL: f64 = 0.6;
/// Walking speed of hoglins at rest.
pub(super) const GRAZE: f64 = 0.4;
/// Distance at which a piglin looks at a player with something it loves.
const ENVY: f64 = 14.0;
/// One in this many ticks a brute thinks of its home.
const HOMESICK: i32 = 120;

/// Goals of the feuds.
#[derive(Debug, Clone)]
pub(crate) enum FeudGoal {
    /// Goes for the enemy that matters most.
    Fight {
        /// Whom the last check found.
        found: Option<i32>,
    },
    /// Runs from what scares it.
    Flee {
        /// Where it runs.
        to: Vec3,
    },
    /// Walks away from blocks it hates.
    Shun {
        /// Where it walks.
        to: Vec3,
    },
    /// A hoglin at rest keeps away from piglins.
    Shy {
        /// Where it walks.
        to: Vec3,
    },
    /// Celebrates where the enemy fell.
    Party,
    /// Looks at a player that holds something it loves.
    Envy,
    /// A young piglin runs to a young hoglin it wants to ride.
    Pony,
    /// A brute stays around its home.
    Home {
        /// Where it walks.
        to: Vec3,
    },
}

impl FeudGoal {
    /// The key of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            FeudGoal::Fight { .. } => "nearest_attackable",
            FeudGoal::Flee { .. } | FeudGoal::Shun { .. } | FeudGoal::Shy { .. } => "avoid_entity",
            FeudGoal::Party => "move_to_block",
            FeudGoal::Envy => "look_at_player",
            FeudGoal::Home { .. } => "move_towards_restriction",
            FeudGoal::Pony => "move_towards_target",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            FeudGoal::Fight { .. } => "NearestAttackableTargetGoal",
            FeudGoal::Flee { .. } | FeudGoal::Shun { .. } | FeudGoal::Shy { .. } => {
                "AvoidEntityGoal"
            }
            FeudGoal::Party => "MoveToBlockGoal",
            FeudGoal::Envy => "LookAtPlayerGoal",
            FeudGoal::Home { .. } => "MoveTowardsRestrictionGoal",
            FeudGoal::Pony => "MoveTowardsTargetGoal",
        }
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            FeudGoal::Fight { found } => {
                let piglin = e.kind.name == PIGLIN;
                // Only a fresh grudge stops a hoglin that runs.
                let flees = e.scared() && (piglin || !e.resents());
                let idle = !(flees || e.admiring() || piglin && e.is_young());
                *found = if idle { e.enemy(level) } else { None };
                found.is_some()
            }
            FeudGoal::Flee { to } => {
                let Some(s) = e.feud().and_then(|f| f.scare) else {
                    return false;
                };
                let near = if e.kind.name == HOGLIN { 15.0 } else { 12.0 };
                no_enemy(e) && away(e, level, s.at, near, to)
            }
            FeudGoal::Shun { to } => {
                let hated = e.feud().and_then(|f| f.seen.repellent);
                no_enemy(e) && hated.is_some_and(|at| away(e, level, at, f64::from(SMELL), to))
            }
            FeudGoal::Shy { to } => {
                if !e.at_ease() || e.is_young() || !e.m().nav.is_done() {
                    return false;
                }
                let piglin = e.feud().and_then(|f| f.seen.piglins.first().copied());
                let at = piglin.and_then(|id| living(level, id)).map(|t| t.pos);
                at.is_some_and(|at| away(e, level, at, 8.0, to))
            }
            FeudGoal::Party => no_enemy(e) && misses_party(e),
            FeudGoal::Envy => envied(e, level).is_some(),
            FeudGoal::Pony => e.wanted_ride(level).is_some(),
            FeudGoal::Home { to } => {
                if !e.at_ease() || e.rng.next_int(super::goals::reduced(HOMESICK)) != 0 {
                    return false;
                }
                let spot = e.way_home(level);
                if let Some(spot) = spot {
                    *to = spot;
                }
                spot.is_some()
            }
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            FeudGoal::Fight { .. } => {
                let target = e.m().x.target;
                target.is_some() && e.enemy(level) == target
            }
            FeudGoal::Flee { to } => {
                let Some(s) = e.feud().and_then(|f| f.scare) else {
                    return false;
                };
                // It turns when the threat gets in its way.
                let ahead = (*to - e.pos).dot(s.at - e.pos) > 0.0;
                !e.m().nav.is_done() && !ahead
            }
            FeudGoal::Shun { .. } | FeudGoal::Shy { .. } | FeudGoal::Home { .. } => {
                !e.m().nav.is_done() && no_enemy(e)
            }
            FeudGoal::Party => !e.m().nav.is_done() && no_enemy(e) && misses_party(e),
            FeudGoal::Envy => envied(e, level).is_some(),
            FeudGoal::Pony => e.wanted_ride(level).is_some(),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            FeudGoal::Fight { found } => {
                if let Some(id) = found.take() {
                    e.set_target(level, Some(id), closest(level, id));
                }
            }
            FeudGoal::Flee { to } => {
                let speed = if e.kind.name == HOGLIN { 1.3 } else { 1.0 };
                nav::move_to(e, level, *to, speed);
            }
            FeudGoal::Shun { to } => {
                nav::move_to(e, level, *to, 1.0);
            }
            FeudGoal::Shy { to } => {
                nav::move_to(e, level, *to, GRAZE);
            }
            FeudGoal::Home { to } => {
                nav::move_to(e, level, *to, STROLL);
            }
            FeudGoal::Party => {
                let Some((at, _, speed)) = party(e) else {
                    return;
                };
                let x = f64::from(e.rng.next_int(3) - 1) + 0.5;
                let z = f64::from(e.rng.next_int(3) - 1) + 0.5;
                nav::move_to(e, level, at + Vec3::new(x, 0.0, z), speed);
            }
            FeudGoal::Envy | FeudGoal::Pony => {}
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            FeudGoal::Fight { .. } => {
                if e.m().x.target.is_some() {
                    e.set_target(level, None, reason::FORGOT_TARGET);
                }
            }
            FeudGoal::Envy => {}
            _ => e.m().nav.stop(),
        }
    }

    /// One tick of the goal.
    pub(crate) fn tick<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            FeudGoal::Envy => {
                if let Some(p) = envied(e, level) {
                    let eye = p.pos + Vec3::new(0.0, p.eye_height, 0.0);
                    e.m().look.set_look_at(eye);
                }
            }
            FeudGoal::Pony => e.run_to_ride(level),
            _ => {}
        }
    }
}

fn no_enemy<P>(e: &Entity<P>) -> bool {
    e.mob().is_some_and(|m| m.x.target.is_none())
}

// Finds a spot away from a point that is too close.
fn away<P>(e: &mut Entity<P>, level: &impl Level, from: Vec3, near: f64, to: &mut Vec3) -> bool {
    if e.pos.distance_sqr(from) >= near * near {
        return false;
    }
    let spot = (0..10).find_map(|_| super::random_pos::land_away(e, level, (0.0, 16.0), 7, from));
    if let Some(spot) = spot {
        *to = spot;
    }
    spot.is_some()
}

// Where it celebrates with how close it goes and how fast.
fn party<P>(e: &Entity<P>) -> Option<(Vec3, f64, f64)> {
    let f = e.feud()?;
    let (at, _) = f.party.filter(|_| f.scare.is_none())?;
    Some(if f.dances {
        (at, 4.0, STROLL)
    } else {
        (at, 2.0, 1.0)
    })
}

// True while it is still on its way to the party.
fn misses_party<P>(e: &Entity<P>) -> bool {
    let p = crate::gameevent::containing(e.pos.to_array());
    let here = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    party(e).is_some_and(|(at, near, _)| here.distance_sqr(at) >= near * near)
}

// The player a piglin envies.
fn envied<P>(e: &Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    if !no_enemy(e) || e.scared() || e.admiring() {
        return None;
    }
    let p = level.player(e.feud()?.seen.tempter?)?;
    (p.pos.distance_sqr(e.pos) <= ENVY * ENVY).then_some(p)
}
