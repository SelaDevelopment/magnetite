// Goals, steering and swimming of drowned, like the vanilla Drowned.

use super::control::{self, Op, rotlerp};
use super::grief::{MoveTo, Walk};
use super::nav;
use super::random_pos::{self, Ground, HALF_PI, bottom_center};
use crate::entity::{Entity, Level};
use crate::gameevent::containing;
use crate::math::Vec3;
use magnetite_data::blocks;

// Shared flag bit of a swimming entity.
const SWIMMING: u8 = 4;

// DrownedGoToBeachGoal, a move to block goal over a short way.
const BEACH: Walk = Walk {
    speed: 1.0,
    range: 8,
    vertical: 2,
    accepted: 1.0,
    repath: 40,
};

// Goal ticks are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

/// Goals of a drowned beyond fighting, like its inner goal classes.
pub(crate) enum DrownedGoal {
    /// Heads for nearby water by day, like DrownedGoToWaterGoal.
    GoToWater {
        /// The water block it walks to.
        wanted: Vec3,
    },
    /// Walks ashore at night, like DrownedGoToBeachGoal.
    GoToBeach(MoveTo),
    /// Swims up to the surface at night, like DrownedSwimUpGoal.
    SwimUp {
        /// No way up was found.
        stuck: bool,
    },
    /// Strolls on land and in water, like RandomStrollGoal.
    Stroll {
        /// Where it goes.
        wanted: Vec3,
    },
}

impl DrownedGoal {
    /// The goals with their priority and whether they walk, in vanilla order.
    pub(crate) fn all() -> [(i32, bool, Self); 4] {
        let wanted = Vec3::ZERO;
        [
            (1, true, DrownedGoal::GoToWater { wanted }),
            (5, true, DrownedGoal::GoToBeach(MoveTo::default())),
            (6, false, DrownedGoal::SwimUp { stuck: false }),
            (7, true, DrownedGoal::Stroll { wanted }),
        ]
    }

    /// Move to block goals tick every tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, DrownedGoal::GoToBeach(_))
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            DrownedGoal::GoToWater { .. } => "drowned_go_to_water",
            DrownedGoal::GoToBeach(_) => "drowned_go_to_beach",
            DrownedGoal::SwimUp { .. } => "drowned_swim_up",
            DrownedGoal::Stroll { .. } => "random_stroll",
        }
    }

    /// The vanilla class name, for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            DrownedGoal::GoToWater { .. } => "DrownedGoToWaterGoal",
            DrownedGoal::GoToBeach(_) => "DrownedGoToBeachGoal",
            DrownedGoal::SwimUp { .. } => "DrownedSwimUpGoal",
            DrownedGoal::Stroll { .. } => "RandomStrollGoal",
        }
    }
}

/// True by day where the sun moves, like Level isBrightOutside.
pub(crate) fn bright_outside(dim: u8, level: &impl Level) -> bool {
    level.is_day() && !magnetite_data::dims::type_of(dim).fixed_time
}

/// True when a drowned may hunt an entity, by day only one in the water, like okTarget.
pub(crate) fn ok_target(dim: u8, level: &impl Level, target: i32) -> bool {
    !bright_outside(dim, level) || level.in_water(target)
}

/// True unless a drowned lost its target to the daylight.
pub(crate) fn may_attack<P>(e: &Entity<P>, level: &impl Level) -> bool {
    e.kind.name != "minecraft:drowned"
        || e.mob()
            .and_then(|m| m.x.target)
            .is_some_and(|t| ok_target(e.dim, level, t))
}

// Two blocks of air above a full top face, like DrownedGoToBeachGoal isValidTarget.
fn beach_valid(level: &impl Level, p: [i32; 3]) -> bool {
    blocks::is_air_state(level.block(p[0], p[1] + 1, p[2]))
        && blocks::is_air_state(level.block(p[0], p[1] + 2, p[2]))
        && super::spells::sturdy_top(level.block(p[0], p[1], p[2]))
}

// One of ten random blocks around that holds water, like getWaterPos.
fn water_near<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let at = containing(e.pos.to_array());
    for _ in 0..10 {
        let x = at[0] + e.rng.next_int(20) - 10;
        let y = at[1] + 2 - e.rng.next_int(8);
        let z = at[2] + e.rng.next_int(20) - 10;
        let water = blocks::block_of_state(level.block(x, y, z))
            .is_some_and(|b| b.name == "minecraft:water");
        if water {
            return Some(bottom_center([x, y, z]));
        }
    }
    None
}

// Deep in the water at night, like DrownedSwimUpGoal canUse.
fn may_swim_up<P>(e: &Entity<P>, level: &impl Level) -> bool {
    e.in_water && e.pos.y < f64::from(level.sea_level() - 2) && !bright_outside(e.dim, level)
}

/// Vanilla canUse of a drowned goal.
pub(crate) fn can_use<P>(g: &mut DrownedGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        DrownedGoal::GoToWater { wanted } => {
            if e.in_water || !bright_outside(e.dim, level) {
                return false;
            }
            let Some(p) = water_near(e, level) else {
                return false;
            };
            *wanted = p;
            true
        }
        DrownedGoal::GoToBeach(walk) => {
            walk.can_use(e, &BEACH, |p| beach_valid(level, p))
                && !bright_outside(e.dim, level)
                && e.in_water
                && e.pos.y >= f64::from(level.sea_level() - 3)
        }
        DrownedGoal::SwimUp { .. } => may_swim_up(e, level),
        DrownedGoal::Stroll { wanted } => {
            if e.m().no_action_time >= 100 || e.rng.next_int(reduced(120)) != 0 {
                return false;
            }
            let found = random_pos::pick(
                e,
                level,
                Ground::Amphibious,
                |r| Some(random_pos::direction(r, 10, 7)),
                |p| random_pos::monster_value(level, p),
            );
            let Some(p) = found else {
                return false;
            };
            *wanted = p;
            true
        }
    }
}

/// Vanilla canContinueToUse of a drowned goal.
pub(crate) fn can_continue<P>(g: &mut DrownedGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        DrownedGoal::GoToWater { .. } | DrownedGoal::Stroll { .. } => !e.m().nav.is_done(),
        DrownedGoal::GoToBeach(walk) => walk.can_continue(beach_valid(level, walk.target())),
        DrownedGoal::SwimUp { stuck } => !*stuck && may_swim_up(e, level),
    }
}

/// Vanilla start of a drowned goal.
pub(crate) fn start<P>(g: &mut DrownedGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        DrownedGoal::GoToWater { wanted } | DrownedGoal::Stroll { wanted } => {
            nav::move_to(e, level, *wanted, 1.0);
        }
        DrownedGoal::GoToBeach(walk) => {
            e.set_searching_for_land(false);
            walk.start(e, level, &BEACH);
        }
        DrownedGoal::SwimUp { stuck } => {
            e.set_searching_for_land(true);
            *stuck = false;
        }
    }
}

/// Vanilla stop of a drowned goal.
pub(crate) fn stop<P>(g: &mut DrownedGoal, e: &mut Entity<P>) {
    match g {
        DrownedGoal::SwimUp { .. } => e.set_searching_for_land(false),
        DrownedGoal::Stroll { .. } => e.m().nav.stop(),
        DrownedGoal::GoToWater { .. } | DrownedGoal::GoToBeach(_) => {}
    }
}

/// Vanilla tick of a drowned goal.
pub(crate) fn tick<P>(g: &mut DrownedGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        DrownedGoal::GoToBeach(walk) => walk.tick(e, level, &BEACH),
        DrownedGoal::SwimUp { stuck } => {
            let surface = f64::from(level.sea_level() - 1);
            if e.pos.y >= surface || !e.m().nav.is_done() && !close_to_next_pos(e) {
                return;
            }
            let up = Vec3::new(0.0, surface - e.pos.y, 0.0);
            let next = random_pos::pick(
                e,
                level,
                Ground::Amphibious,
                |r| random_pos::direction_within(r, (0.0, 4.0), 8, up, HALF_PI),
                |p| random_pos::monster_value(level, p),
            );
            match next {
                Some(p) => {
                    nav::move_to(e, level, p, 1.0);
                }
                None => *stuck = true,
            }
        }
        DrownedGoal::GoToWater { .. } | DrownedGoal::Stroll { .. } => {}
    }
}

// Within two blocks of where the path leads, like closeToNextPos.
fn close_to_next_pos<P>(e: &mut Entity<P>) -> bool {
    let pos = e.pos;
    e.m().nav.wanted().is_some_and(|p| {
        let to = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        pos.distance_sqr(to) < 4.0
    })
}

/// Drowned steering, swimming freely toward land or prey, like DrownedMoveControl.
pub(crate) fn move_tick<P>(e: &mut Entity<P>, level: &impl Level) {
    if !e.in_water || !e.drowned_wants_to_swim(level) {
        if !e.on_ground {
            e.vel.y -= 0.008;
        }
        control::walk_tick(e, level);
        return;
    }
    let target = e.m().x.target;
    let above = target
        .and_then(|t| level.player(t).or_else(|| level.living(t)))
        .is_some_and(|t| t.pos.y > e.pos.y);
    if above || e.searching_for_land() {
        e.vel.y += 0.002;
    }
    let ctl = e.m().move_ctl.clone();
    if ctl.op != Op::MoveTo || e.m().nav.is_done() {
        set_speed(e, 0.0);
        return;
    }
    let d = ctl.wanted - e.pos;
    let dist = d.length();
    if dist == 0.0 {
        return;
    }
    let turn = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
    e.yaw = rotlerp(e.yaw, turn, 90.0);
    e.body_yaw = e.yaw;
    let wanted = (ctl.speed_mod * e.m().movement_speed()) as f32;
    let old = e.m().speed;
    let speed = old + 0.125 * (wanted - old);
    set_speed(e, speed);
    let s = f64::from(speed);
    e.vel = e.vel + Vec3::new(s * d.x * 0.005, s * d.y / dist * 0.1, s * d.z * 0.005);
}

fn set_speed<P>(e: &mut Entity<P>, speed: f32) {
    let m = e.m();
    m.speed = speed;
    m.zza = speed;
}

impl<P> Entity<P> {
    /// True while a drowned looks for the surface, like isSearchingForLand.
    pub(crate) fn searching_for_land(&self) -> bool {
        self.mob()
            .and_then(|m| m.x.behaviour.as_deref())
            .is_some_and(|b| matches!(b, super::kinds::Behaviour::Drowned { searching: true }))
    }

    fn set_searching_for_land(&mut self, on: bool) {
        if let Some(super::kinds::Behaviour::Drowned { searching }) =
            self.m().x.behaviour.as_deref_mut()
        {
            *searching = on;
        }
    }

    /// True while a drowned swims freely, toward land or prey in the water, like wantsToSwim.
    pub(crate) fn drowned_wants_to_swim(&self, level: &impl Level) -> bool {
        self.searching_for_land()
            || self
                .mob()
                .and_then(|m| m.x.target)
                .is_some_and(|t| level.in_water(t))
    }

    /// True when a drowned glides under water instead of walking through it, like travelInWater.
    pub(crate) fn drowned_swims(&self, level: &impl Level) -> bool {
        self.in_water
            && self.kind.name == "minecraft:drowned"
            && self.drowned_wants_to_swim(level)
            && self.eyes_in_water(level)
    }

    /// Shows the swimming pose while a drowned swims freely, like Drowned updateSwimming.
    pub(crate) fn drowned_update_swimming(&mut self, level: &impl Level) {
        if self.kind.name == "minecraft:drowned" {
            let on = !self.m().x.no_ai && self.drowned_swims(level);
            if self.shared_flag(SWIMMING) != on {
                self.set_shared_flag(SWIMMING, on);
            }
        }
    }
}

#[cfg(test)]
#[path = "drowned_tests.rs"]
mod tests;
