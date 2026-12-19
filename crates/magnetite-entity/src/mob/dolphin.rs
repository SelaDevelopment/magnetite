// What dolphins do. They breathe, leap, escort swimmers and lead them to treasure.

use super::goals::reduced;
use super::nav;
use super::random_pos::{self, Ground, direction_within};
use crate::damage_source::hit_cause;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer};
use crate::entity_events::cause;
use crate::gameevent::containing;
use crate::math::{Vec3, mth};
use crate::potion::{EffectApply, EffectSpec};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::dolphin::{GOT_FISH, MOISTNESS_LEVEL};
use magnetite_protocol::types::MetaValue;

const LOW_AIR: i32 = 140;
const LEAD_AIR: i32 = 100;
const WET: i32 = 2400;
const HAPPY: i8 = 38;
const SEEN_FROM: f64 = 10.0;
const ESCORT_SPEED: f64 = 4.0;
const LEAD_SPEED: f64 = 1.3;
const ARRIVED: f64 = 4.0;
const LEAP_STEPS: [i32; 6] = [0, 1, 4, 5, 6, 7];

/// The treasure a dolphin leads to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Treasure {
    /// Nothing looked for yet.
    #[default]
    Unknown,
    /// The search is on its way.
    Searching,
    /// Where it lies.
    At([i32; 3]),
    /// There is none close by.
    Missing,
}

/// Goals only dolphins have.
#[derive(Debug, Clone)]
pub(crate) enum DolphinGoal {
    /// Comes up for air.
    Breathe,
    /// Finds back into the water.
    FindWater,
    /// Leads to treasure after a fish.
    Lead { stuck: bool },
    /// Swims along with a swimming player.
    Escort { player: Option<i32> },
    /// Leaps out of the water.
    Leap { breached: bool },
    /// Follows a player that steers a boat or a nautilus.
    Follow {
        nautilus: bool,
        pilot: Option<i32>,
        ahead: bool,
        recalc: i32,
    },
}

impl DolphinGoal {
    pub(crate) fn follow(nautilus: bool) -> Self {
        Self::Follow {
            nautilus,
            pilot: None,
            ahead: false,
            recalc: 0,
        }
    }

    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Breathe => "breath_air",
            Self::FindWater => "try_find_liquid",
            Self::Lead { .. } => "dolphin_swim_to_treasure",
            Self::Escort { .. } => "dolphin_swim_with_player",
            Self::Leap { .. } => "dolphin_jump",
            Self::Follow { .. } => "follow_player_ridden_entity",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Breathe => "BreathAirGoal",
            Self::FindWater => "TryFindLiquidGoal",
            Self::Lead { .. } => "DolphinSwimToTreasureGoal",
            Self::Escort { .. } => "DolphinSwimWithPlayerGoal",
            Self::Leap { .. } => "DolphinJumpGoal",
            Self::Follow { .. } => "FollowPlayerRiddenEntityGoal",
        }
    }

    /// True when no other goal may take over.
    pub(crate) fn firm(&self) -> bool {
        matches!(self, Self::Breathe | Self::Lead { .. } | Self::Leap { .. })
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Breathe => e.air_supply() < LOW_AIR,
            Self::FindWater => e.on_ground && !water_source(level, e.block_pos()),
            Self::Lead { .. } => e.got_fish() && e.air_supply() >= LEAD_AIR,
            Self::Escort { player } => {
                let me = e.mob().and_then(|m| m.x.target);
                *player = level
                    .nearest_player(e.pos, SEEN_FROM)
                    .filter(|p| level.swimming(p.id) && me != Some(p.id))
                    .map(|p| p.id);
                player.is_some()
            }
            Self::Leap { .. } => e.rng.next_int(reduced(10)) == 0 && may_leap(e, level),
            Self::Follow {
                nautilus, pilot, ..
            } => {
                pilot.is_some_and(|id| level.pilot(id).is_some_and(|p| p.moving))
                    || find_pilot(e, level, *nautilus, true).is_some()
            }
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Breathe => e.air_supply() < LOW_AIR,
            Self::FindWater => false,
            Self::Lead { stuck } => {
                !*stuck
                    && e.air_supply() >= LEAD_AIR
                    && match e.m().x.treasure {
                        Treasure::Searching => true,
                        Treasure::At(p) => !arrived(e, p),
                        Treasure::Unknown | Treasure::Missing => false,
                    }
            }
            Self::Escort { player } => player
                .filter(|&id| level.swimming(id))
                .and_then(|id| level.player(id))
                .is_some_and(|p| p.pos.distance_sqr(e.pos) < 256.0),
            Self::Leap { .. } => {
                let y = e.vel.y;
                let level_out =
                    y * y < 0.03 && e.pitch != 0.0 && e.pitch.abs() < 10.0 && e.in_water;
                !level_out && !e.on_ground
            }
            Self::Follow { pilot, .. } => pilot
                .and_then(|id| level.pilot(id))
                .is_some_and(|p| p.moving),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Breathe => {
                e.m().nav.stop();
                find_air(e, level);
            }
            Self::FindWater => {
                let [x, y, z] = e.block_pos();
                let found = (z - 2..=z + 2)
                    .flat_map(|z| (y - 2..=y).map(move |y| (y, z)))
                    .flat_map(|(y, z)| (x - 2..=x + 2).map(move |x| [x, y, z]))
                    .find(|&p| water_source(level, p));
                if let Some(p) = found {
                    let to = Vec3::from_array(p.map(f64::from));
                    e.m().move_ctl.set_wanted(to, 1.0);
                }
            }
            Self::Lead { stuck } => {
                *stuck = false;
                e.m().nav.stop();
                e.m().x.treasure = Treasure::Searching;
                fx.push(Effect::Game(GameOp::FindTreasure(e.id)));
            }
            Self::Escort { player } => grace(e, *player, fx),
            Self::Leap { .. } => {
                let (dx, dz) = facing(e.yaw);
                e.vel = e.vel + Vec3::new(f64::from(dx) * 0.6, 0.7, f64::from(dz) * 0.6);
                e.m().nav.stop();
            }
            Self::Follow {
                nautilus,
                pilot,
                ahead,
                recalc,
            } => {
                *pilot = find_pilot(e, level, *nautilus, false);
                (*ahead, *recalc) = (false, 0);
            }
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Breathe => {
                find_air(e, level);
                e.push_along(level, 0.02, fx);
            }
            Self::FindWater => {}
            Self::Lead { stuck } => lead(e, level, stuck, fx),
            Self::Escort { player } => {
                let Some(p) = player.and_then(|id| level.player(id)) else {
                    return;
                };
                look_at(e, &p);
                if p.pos.distance_sqr(e.pos) < 6.25 {
                    e.m().nav.stop();
                } else {
                    nav::chase(e, level, &p, ESCORT_SPEED);
                }
                if level.swimming(p.id) && e.rng.next_int(6) == 0 {
                    grace(e, Some(p.id), fx);
                }
            }
            Self::Leap { breached } => {
                let before = *breached;
                if !before {
                    *breached = water(level, e.block_pos());
                }
                if *breached && !before {
                    e.play_sound("minecraft:entity.dolphin.jump", 1.0, 1.0, fx);
                }
                let v = e.vel;
                if v.y * v.y < 0.03 && e.pitch != 0.0 {
                    e.pitch -= 0.2 * mth::wrap_degrees(e.pitch);
                } else if v.length() > 1.0e-5 {
                    let flat = v.horizontal_distance_sqr().sqrt();
                    e.pitch = (-v.y).atan2(flat).to_degrees() as f32;
                }
            }
            Self::Follow {
                pilot,
                ahead,
                recalc,
                ..
            } => {
                e.push_along(level, if *ahead { 0.01 } else { 0.015 }, fx);
                *recalc -= 1;
                let Some(p) = pilot.and_then(|id| level.pilot(id)) else {
                    return;
                };
                if *recalc > 0 {
                    return;
                }
                *recalc = reduced(10);
                let far = p.pos.distance_sqr(e.pos).sqrt();
                let (dx, dz) = facing(p.yaw);
                let steps = if *ahead { 10 } else { -1 };
                let [x, y, z] = containing(p.pos.to_array());
                let to = [x + dx * steps, y - 1, z + dz * steps];
                nav::move_to(e, level, Vec3::from_array(to.map(f64::from)), 1.0);
                if *ahead && far > 12.0 || !*ahead && far < 4.0 {
                    *ahead = !*ahead;
                    *recalc = 0;
                }
            }
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        match self {
            Self::FindWater | Self::Breathe => {}
            Self::Lead { stuck } => {
                let done = match e.m().x.treasure {
                    Treasure::At(p) => arrived(e, p) || *stuck,
                    _ => true,
                };
                if done {
                    e.set_got_fish(false);
                }
            }
            Self::Escort { player } => {
                *player = None;
                e.m().nav.stop();
            }
            Self::Leap { .. } => e.pitch = 0.0,
            Self::Follow { pilot, .. } => *pilot = None,
        }
    }
}

fn look_at<P>(e: &mut Entity<P>, p: &NearPlayer) {
    let eyes = p.pos + Vec3::new(0.0, p.eye_height, 0.0);
    e.m().look.look_at_by(eyes, 21.0, 1.0);
}

fn water(level: &impl Level, p: [i32; 3]) -> bool {
    blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Water
}

fn water_source(level: &impl Level, p: [i32; 3]) -> bool {
    let state = level.block(p[0], p[1], p[2]);
    blocks::fluid(state) == Fluid::Water && blocks::fluid_property(state, "source") == Some(1)
}

// The step in front of a yaw.
fn facing(yaw: f32) -> (i32, i32) {
    match mth::floor(f64::from(yaw) / 90.0 + 0.5) & 3 {
        0 => (0, 1),
        1 => (-1, 0),
        2 => (0, -1),
        _ => (1, 0),
    }
}

// Deep water ahead with open air above it.
fn may_leap<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let (dx, dz) = facing(e.yaw);
    let [x, y, z] = e.block_pos();
    LEAP_STEPS.iter().all(|i| {
        let (x, z) = (x + dx * i, z + dz * i);
        let below = level.block(x, y, z);
        let blocked = super::control::in_block_tag(below, "minecraft:blocks_dolphin_jump");
        blocks::fluid(below) == Fluid::Water
            && !blocked
            && [1, 2]
                .iter()
                .all(|up| blocks::is_air_state(level.block(x, y + up, z)))
    })
}

// Swims up to the first block that gives air.
fn find_air<P>(e: &mut Entity<P>, level: &impl Level) {
    const COLUMNS: [(i32, i32); 5] = [(0, 0), (0, -1), (1, 0), (0, 1), (-1, 0)];
    let [x, y, z] = e.block_pos();
    let gives_air = |p: &[i32; 3]| {
        let state = level.block(p[0], p[1], p[2]);
        let bubbles =
            blocks::block_of_state(state).is_some_and(|b| b.name == "minecraft:bubble_column");
        bubbles || blocks::fluid(state) == Fluid::None && !nav::blocked(state)
    };
    let found = COLUMNS
        .iter()
        .flat_map(|(dx, dz)| (y..=y + 8).map(move |y| [x + dx, y, z + dz]))
        .find(gives_air);
    let [x, y, z] = found.unwrap_or([x, y + 8, z]);
    nav::move_to(
        e,
        level,
        Vec3::from_array([x, y + 1, z].map(f64::from)),
        1.0,
    );
}

fn arrived<P>(e: &Entity<P>, p: [i32; 3]) -> bool {
    let at = [p[0], containing(e.pos.to_array())[1], p[2]];
    Vec3::from_array(at.map(|c| f64::from(c) + 0.5)).distance_sqr(e.pos) < ARRIVED * ARRIVED
}

// A place in the direction of the treasure.
fn spot_toward<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    (h, v): (i32, i32),
    to: Vec3,
    angle: f64,
) -> Option<Vec3> {
    let dir = to - e.pos;
    random_pos::pick(
        e,
        level,
        Ground::Solid,
        f64::from(h),
        |r| direction_within(r, (0.0, f64::from(h)), v, dir, angle),
        |_| 0.0,
    )
}

fn lead<P>(e: &mut Entity<P>, level: &impl Level, stuck: &mut bool, fx: &mut Vec<Effect>) {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_8};
    let Treasure::At(p) = e.m().x.treasure else {
        return;
    };
    let goal = e
        .m()
        .nav
        .wanted()
        .filter(|_| !e.mob().is_none_or(|m| m.nav.is_done()));
    let close = |p: [i32; 3]| {
        let middle = Vec3::from_array(p.map(|c| f64::from(c) + 0.5));
        middle.distance_sqr(e.pos) < 144.0
    };
    if !goal.is_none_or(close) {
        return;
    }
    let to = Vec3::from_array(p.map(|c| f64::from(c) + 0.5));
    let mut next = spot_toward(e, level, (16, 1), to, FRAC_PI_8)
        .or_else(|| spot_toward(e, level, (8, 4), to, FRAC_PI_2));
    let wet = |p: Vec3| {
        let p = containing(p.to_array());
        water(level, p) && !nav::blocked(level.block(p[0], p[1], p[2]))
    };
    if next.is_some_and(|p| !wet(p)) {
        next = spot_toward(e, level, (8, 5), to, FRAC_PI_2);
    }
    let Some(next) = next else {
        *stuck = true;
        return;
    };
    e.m().look.look_at_by(next, 21.0, 1.0);
    nav::move_to(e, level, next, LEAD_SPEED);
    if e.rng.next_int(reduced(80)) == 0 {
        e.broadcast_event(HAPPY, fx);
    }
}

// The swimmer moves faster for a while.
fn grace<P>(e: &Entity<P>, player: Option<i32>, fx: &mut Vec<Effect>) {
    let (Some(target), Some(spec)) = (player, EffectSpec::named("dolphins_grace", 0, 100)) else {
        return;
    };
    fx.push(Effect::MobEffect(EffectApply {
        target,
        spec,
        scale: 1.0,
        source: Some(e.id),
        origin: Some(e.id),
        cause: cause::DOLPHIN,
    }));
}

// The player that steers something close by.
fn find_pilot<P>(e: &Entity<P>, level: &impl Level, nautilus: bool, moving: bool) -> Option<i32> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(5.0, 5.0, 5.0), &mut near);
    near.into_iter().find_map(|n| {
        let name = magnetite_data::entities::by_id(n.kind)?.name;
        let fits = if nautilus {
            name.ends_with("nautilus")
        } else {
            name.ends_with("_boat") || name.ends_with("_raft")
        };
        let id = fits.then(|| level.driver(n.id)).flatten()?;
        let p = level.pilot(id)?;
        (!moving || p.moving).then_some(id)
    })
}

impl<P> Entity<P> {
    /// True while a dolphin wants to lead to treasure for a fish.
    pub fn got_fish(&self) -> bool {
        matches!(
            self.meta.get(GOT_FISH.index),
            Some(MetaValue::Boolean(true))
        )
    }

    /// Sets whether a dolphin got a fish.
    pub fn set_got_fish(&mut self, on: bool) {
        self.meta.set(GOT_FISH.index, MetaValue::Boolean(on));
    }

    /// The search for the treasure of a dolphin ended.
    pub fn treasure_found(&mut self, at: Option<[i32; 3]>, fx: &mut Vec<Effect>) {
        if self.mob().map(|m| m.x.treasure) != Some(Treasure::Searching) {
            return;
        }
        self.m().x.treasure = at.map_or(Treasure::Missing, Treasure::At);
        if at.is_some() {
            self.broadcast_event(HAPPY, fx);
        }
    }

    /// Wets or dries a dolphin. One on land flops about.
    pub(crate) fn tick_dolphin(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.in_water_or_rain(level) {
            self.meta.set(MOISTNESS_LEVEL.index, MetaValue::Int(WET));
            return;
        }
        let left = match self.meta.get(MOISTNESS_LEVEL.index) {
            Some(MetaValue::Int(v)) => v - 1,
            _ => WET - 1,
        };
        self.meta.set(MOISTNESS_LEVEL.index, MetaValue::Int(left));
        if left <= 0 {
            let dry = DamageSource::plain("minecraft:dry_out").with_cause(hit_cause::DRYOUT);
            self.hurt(&dry, 1.0, level.tick(), fx);
        }
        if self.on_ground {
            let mut push = || f64::from((self.rng.next_float() * 2.0 - 1.0) * 0.2);
            let (x, z) = (push(), push());
            self.vel = self.vel + Vec3::new(x, 0.5, z);
            self.yaw = self.rng.next_float() * 360.0;
            self.on_ground = false;
            self.needs_sync = true;
        }
    }
}

#[cfg(test)]
#[path = "dolphin_tests.rs"]
mod tests;
