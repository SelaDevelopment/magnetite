// Animals that travel together and what they do to one another.

use super::goals::{go, halt, reduced};
use super::path::PathKind;
use super::random_pos::{bottom_center, direction};
use super::{Species, nav};
use crate::entity::{Effect, Entity, GameOp, Level, kind_name};
use crate::gameevent::containing;
use crate::math::Vec3;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities;
use magnetite_data::entity_data::entity;
use magnetite_protocol::types::MetaValue;

/// Speed of a llama in a caravan.
const CARAVAN_SPEED: f64 = 2.0999999046325684;
/// Speed up to which a llama that falls behind hurries more.
const CARAVAN_RUSH: f64 = 3.0;
/// Llamas in a caravan at most.
const CARAVAN_LIMIT: i32 = 8;
/// Squared distance at which a llama loses the one ahead.
const LOST: f64 = 676.0;
/// Distance a llama keeps to the one ahead.
const GAP: f64 = 2.0;
/// Squared distance a fish stays within of its leader.
const SCHOOL_REACH: f64 = 121.0;
/// How far a fish looks for others.
const SCHOOL_RANGE: f64 = 8.0;

/// Links of a llama or a fish to others of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Links {
    /// The llama ahead in the caravan or the leader of the school.
    pub ahead: Option<i32>,
    /// The llama behind in the caravan.
    pub behind: Option<i32>,
    /// Fish in the school it leads with itself.
    pub size: i32,
}

impl Default for Links {
    fn default() -> Self {
        Self {
            ahead: None,
            behind: None,
            size: 1,
        }
    }
}

/// What others of its kind see of a traveller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traveller {
    /// Its links.
    pub links: Links,
    /// Who holds its lead.
    pub leash: Option<i32>,
}

/// What animals do to one another and to players.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HerdOp {
    /// A sneeze scares a panda.
    Startle(i32),
    /// A parrot lands on the shoulder of its owner.
    Perch {
        /// The parrot.
        parrot: i32,
        /// Its owner.
        owner: i32,
    },
    /// The parrots on the shoulders of a player fly off.
    FlyOff(i32),
    /// An animal goes after another one of its kind.
    Join {
        /// Who follows.
        mob: i32,
        /// Who leads.
        leader: i32,
    },
    /// An animal stops to go after its leader.
    Leave(i32),
    /// A goat runs into somebody.
    Ram {
        /// The goat.
        goat: i32,
        /// Who it runs into.
        victim: i32,
        /// Damage of the hit.
        damage: f32,
        /// Strength of the push.
        power: f32,
        /// Direction of the push in degrees.
        yaw: f32,
    },
}

/// Goals of animals that go after others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum HerdGoal {
    /// A llama walks behind another one on a lead.
    Caravan {
        speed: f64,
        /// Checks left before it gives up.
        patience: i32,
        /// The llama it lines up behind.
        next: i32,
    },
    /// A fish swims after the leader of its school.
    School {
        /// Checks until it looks for a school.
        wait: Option<i32>,
        /// Ticks until it heads for the leader again.
        delay: i32,
    },
    /// A fish without a leader swims around.
    Swim { to: Vec3 },
    /// A parrot follows another mob.
    FollowMob {
        mob: Option<i32>,
        /// Ticks until it plans a path again.
        delay: i32,
    },
    /// A parrot lands on the shoulder of its owner.
    Shoulder,
}

impl HerdGoal {
    pub(super) fn caravan() -> Self {
        HerdGoal::Caravan {
            speed: CARAVAN_SPEED,
            patience: 0,
            next: -1,
        }
    }

    pub(super) fn school() -> Self {
        HerdGoal::School {
            wait: None,
            delay: 0,
        }
    }

    pub(super) fn swim() -> Self {
        HerdGoal::Swim { to: Vec3::ZERO }
    }

    pub(super) fn follow_mob() -> Self {
        HerdGoal::FollowMob {
            mob: None,
            delay: 0,
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            HerdGoal::Caravan { .. } => "llama_follow_caravan",
            HerdGoal::School { .. } => "schoolable_fish_follow_flock_leader",
            HerdGoal::Swim { .. } => "fish_swim",
            HerdGoal::FollowMob { .. } => "follow_mob",
            HerdGoal::Shoulder => "parrot_land_on_owners_shoulder",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            HerdGoal::Caravan { .. } => "LlamaFollowCaravanGoal",
            HerdGoal::School { .. } => "FollowFlockLeaderGoal",
            HerdGoal::Swim { .. } => "FishSwimGoal",
            HerdGoal::FollowMob { .. } => "FollowMobGoal",
            HerdGoal::Shoulder => "LandOnOwnersShoulderGoal",
        }
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            HerdGoal::Caravan { next, .. } => {
                let free = e.leash.is_none() && e.links().ahead.is_none();
                let Some(ahead) = free.then(|| caravan_end(e, level)).flatten() else {
                    return false;
                };
                *next = ahead;
                true
            }
            HerdGoal::School { wait, .. } => {
                if e.links().size > 1 {
                    return false;
                }
                if e.follows_leader(level) {
                    return true;
                }
                let left = wait.unwrap_or_else(|| school_pause(e));
                if left > 0 {
                    *wait = Some(left - 1);
                    return false;
                }
                *wait = Some(school_pause(e));
                true
            }
            HerdGoal::Swim { to } => {
                let rests = e.m().no_action_time >= 100 || e.rng.next_int(reduced(40)) != 0;
                let spot = (!rests && !e.follows_leader(level)).then(|| swim_spot(e, level));
                let Some(spot) = spot.flatten() else {
                    return false;
                };
                *to = spot;
                true
            }
            HerdGoal::FollowMob { mob, .. } => {
                *mob = company(e, level);
                mob.is_some()
            }
            HerdGoal::Shoulder => ready_to_land(e, level),
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            HerdGoal::Caravan {
                speed, patience, ..
            } => {
                let ahead = e.links().ahead.and_then(|id| level.entity(id));
                let Some(ahead) = ahead.filter(|n| n.alive && led(e, level)) else {
                    return false;
                };
                if ahead.pos.distance_sqr(e.pos) > LOST {
                    if *speed <= CARAVAN_RUSH {
                        *speed *= 1.2;
                        *patience = reduced(40);
                        return true;
                    }
                    if *patience == 0 {
                        return false;
                    }
                }
                *patience = (*patience - 1).max(0);
                true
            }
            HerdGoal::School { .. } => {
                let leader = e.links().ahead.and_then(|id| level.entity(id));
                leader.is_some_and(|l| l.alive && l.pos.distance_sqr(e.pos) <= SCHOOL_REACH)
            }
            HerdGoal::Swim { .. } => e.m().x.fly_to.is_some(),
            HerdGoal::FollowMob { mob, .. } => {
                let other = mob.and_then(|id| level.entity(id));
                !e.m().nav.is_done() && other.is_some_and(|n| n.pos.distance_sqr(e.pos) > 9.0)
            }
            HerdGoal::Shoulder => ready_to_land(e, level),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            HerdGoal::Caravan { next, .. } => {
                // The link stands before the next check asks for it.
                fx.push(Effect::Game(GameOp::Herd(HerdOp::Join {
                    mob: e.id,
                    leader: *next,
                })));
            }
            HerdGoal::School { delay, .. } => {
                *delay = 0;
                if !e.follows_leader(level) {
                    gather(e, level, fx);
                }
            }
            HerdGoal::Swim { to } => go(e, level, *to, 1.0),
            HerdGoal::FollowMob { mob, delay } => {
                *delay = 0;
                e.m().nav.set_cost(PathKind::Water, Some(0.0));
                // The path is there before the next check asks for it.
                follow(e, level, *mob, delay);
            }
            HerdGoal::Shoulder => {}
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
        match self {
            HerdGoal::Caravan { speed, .. } => {
                *speed = CARAVAN_SPEED;
                fx.push(Effect::Game(GameOp::Herd(HerdOp::Leave(e.id))));
            }
            HerdGoal::School { .. } => {
                fx.push(Effect::Game(GameOp::Herd(HerdOp::Leave(e.id))));
            }
            HerdGoal::Swim { .. } => halt(e),
            HerdGoal::FollowMob { mob, .. } => {
                *mob = None;
                halt(e);
                e.m().nav.set_cost(PathKind::Water, None);
            }
            HerdGoal::Shoulder => {}
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            HerdGoal::Caravan { speed, .. } => {
                let Some(ahead) = e.links().ahead.and_then(|id| level.entity(id)) else {
                    return;
                };
                // A llama tied to a fence stays there.
                let holder = e.leash.and_then(|id| level.kind_of(id));
                if holder.is_some_and(|k| kind_name(k) == "minecraft:leash_knot") {
                    return;
                }
                let way = ahead.pos - e.pos;
                let to = e.pos + way.normalize() * (way.length() - GAP).max(0.0);
                nav::move_to(e, level, to, *speed);
            }
            HerdGoal::School { delay, .. } => {
                *delay -= 1;
                if *delay > 0 {
                    return;
                }
                *delay = reduced(10);
                if let Some(l) = e.links().ahead.and_then(|id| level.entity(id)) {
                    go(e, level, l.pos, 1.0);
                }
            }
            HerdGoal::Swim { .. } => {}
            HerdGoal::FollowMob { mob, delay } => follow(e, level, *mob, delay),
            HerdGoal::Shoulder => {
                let owner = e.m().x.owner.and_then(|id| level.entity(id));
                let Some(owner) = owner.filter(|_| !e.is_sitting() && e.leash.is_none()) else {
                    return;
                };
                if e.bbox().intersects(&owner.bbox()) {
                    fx.push(Effect::Game(GameOp::Herd(HerdOp::Perch {
                        parrot: e.id,
                        owner: owner.id,
                    })));
                }
            }
        }
    }
}

// Checks before a fish looks for a school.
fn school_pause<P>(e: &mut Entity<P>) -> i32 {
    reduced(200 + e.rng.next_int(200) % 20)
}

/// Fish in a school at most.
pub fn most_in_school(kind: &str) -> i32 {
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "salmon" => 5,
        "cod" | "tropical_fish" => 8,
        _ => 4,
    }
}

/// True for fish that swim in schools.
pub fn schools(kind: &str) -> bool {
    matches!(
        kind,
        "minecraft:cod" | "minecraft:salmon" | "minecraft:tropical_fish"
    )
}

/// True for animals that walk in a caravan.
pub fn caravans(kind: &str) -> bool {
    matches!(kind, "minecraft:llama" | "minecraft:trader_llama")
}

// The last llama of a caravan or a llama on a lead to line up behind.
fn caravan_end<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(9.0, 4.0, 9.0), &mut near);
    let llamas: Vec<_> = near
        .into_iter()
        .filter(|n| n.id != e.id && caravans(kind_name(n.kind)))
        .filter_map(|n| Some((n, level.traveller(n.id)?)))
        .filter(|(_, t)| t.links.behind.is_none())
        .collect();
    let closest = |wanted: &dyn Fn(&Traveller) -> bool| {
        llamas
            .iter()
            .filter(|(_, t)| wanted(t))
            .map(|(n, t)| (n.pos.distance_sqr(e.pos), n.id, t))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let (far, id, t) =
        closest(&|t| t.links.ahead.is_some()).or_else(|| closest(&|t| t.leash.is_some()))?;
    let leads = t.leash.is_some() || first_is_led(level, t, 1);
    (far >= GAP * GAP && leads).then_some(id)
}

// True when a llama further ahead is on a lead.
fn first_is_led(level: &impl Level, of: &Traveller, from: i32) -> bool {
    let mut at = *of;
    for _ in from..=CARAVAN_LIMIT {
        let Some(next) = at.links.ahead.and_then(|id| level.traveller(id)) else {
            return false;
        };
        if next.leash.is_some() {
            return true;
        }
        at = next;
    }
    false
}

fn led<P>(e: &Entity<P>, level: &impl Level) -> bool {
    first_is_led(level, &e.traveller(), 0)
}

// A fish asks those around it to swim with one leader.
fn gather<P>(e: &Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let most = most_in_school(e.kind.name);
    let mut near = Vec::new();
    let area = e.bbox().inflate(SCHOOL_RANGE, SCHOOL_RANGE, SCHOOL_RANGE);
    level.entities_near(&area, &mut near);
    let mut open = None;
    let mut loners = vec![e.id];
    for n in near {
        if n.kind != e.kind.id || n.id == e.id || !n.alive {
            continue;
        }
        let Some(t) = level.traveller(n.id) else {
            continue;
        };
        if t.links.size > 1 && t.links.size < most {
            open = open.or(Some((n.id, t.links.size)));
        } else if t.links.size == 1 && t.links.ahead.is_none() {
            loners.push(n.id);
        }
    }
    let (leader, size) = open.unwrap_or((e.id, 1));
    let room = (most - size).max(0) as usize;
    for mob in loners.into_iter().take(room).filter(|id| *id != leader) {
        fx.push(Effect::Game(GameOp::Herd(HerdOp::Join { mob, leader })));
    }
}

// A random place in the water around.
fn swim_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    (0..10).find_map(|_| {
        let d = direction(&mut e.rng, 10, 7);
        let at = e.pos + Vec3::new(f64::from(d[0]), f64::from(d[1]), f64::from(d[2]));
        let p = containing(at.to_array());
        let state = level.block(p[0], p[1], p[2]);
        let wet = blocks::fluid(state) == Fluid::Water && !nav::blocked(state);
        wet.then(|| bottom_center(p))
    })
}

// The first mob of another type around that it can see.
fn company<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    const INVISIBLE: i8 = 1 << 5;
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(7.0, 7.0, 7.0), &mut near);
    let hidden = |id: i32| {
        let flags = level.meta_of(id, entity::DATA_SHARED_FLAGS_ID.index);
        matches!(flags, Some(MetaValue::Byte(b)) if b & INVISIBLE != 0)
    };
    near.into_iter()
        .find(|n| {
            n.alive
                && n.kind != e.kind.id
                && entities::by_id(n.kind).is_some_and(|k| Species::of(k).is_some())
                && kind_name(n.kind) != "minecraft:mannequin"
                && !hidden(n.id)
        })
        .map(|n| n.id)
}

// A parrot keeps close to the mob it follows.
fn follow<P>(e: &mut Entity<P>, level: &impl Level, mob: Option<i32>, delay: &mut i32) {
    const CLOSE: f64 = 3.0;
    let other = mob.and_then(|id| level.entity(id));
    let Some(other) = other.filter(|_| e.leash.is_none()) else {
        return;
    };
    let eyes = Vec3::new(0.0, f64::from(other.size.eye), 0.0);
    e.m().look.set_look_at(other.pos + eyes);
    *delay -= 1;
    if *delay > 0 {
        return;
    }
    *delay = reduced(10);
    let far = other.pos.distance_sqr(e.pos);
    if far > CLOSE * CLOSE {
        nav::head_for(e, level, other.pos, Some(other.id), 1.0);
        return;
    }
    halt(e);
    if far <= CLOSE {
        let away = e.pos - other.pos;
        let to = e.pos + Vec3::new(away.x, 0.0, away.z);
        nav::move_to(e, level, to, 1.0);
    }
}

// True when the owner of a parrot can carry it.
fn ready_to_land<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    // Ticks before a parrot lands on a shoulder again.
    const PAUSE: u32 = 100;
    let m = e.m();
    let owner = m.x.owner.filter(|_| !m.x.sitting);
    e.age > PAUSE && owner.is_some_and(|id| level.carries_parrots(id))
}

impl<P> Entity<P> {
    /// Links of this animal to others of its kind.
    pub fn links(&self) -> Links {
        self.mob()
            .and_then(|m| m.x.links.as_deref().copied())
            .unwrap_or_default()
    }

    /// Changes the links of this animal.
    pub fn set_links(&mut self, links: Links) {
        if let Some(m) = self.mob_mut() {
            m.x.links = (links != Links::default()).then(|| Box::new(links));
        }
    }

    /// What others of its kind see of it.
    pub fn traveller(&self) -> Traveller {
        Traveller {
            links: self.links(),
            leash: self.leash,
        }
    }

    /// True for a fish with a living leader.
    pub(super) fn follows_leader(&self, level: &impl Level) -> bool {
        let leader = self.links().ahead.and_then(|id| level.entity(id));
        leader.is_some_and(|l| l.alive)
    }

    /// A leader on its own for long leads no school.
    pub(super) fn tick_school(&mut self, level: &impl Level) {
        let mut links = self.links();
        if links.size <= 1 || self.rng.next_int(200) != 1 {
            return;
        }
        let mut near = Vec::new();
        let area = self
            .bbox()
            .inflate(SCHOOL_RANGE, SCHOOL_RANGE, SCHOOL_RANGE);
        level.entities_near(&area, &mut near);
        let alone = !near
            .iter()
            .any(|n| n.id != self.id && n.kind == self.kind.id);
        if alone {
            links.size = 1;
            self.set_links(links);
        }
    }
}

impl<P> Entity<P> {
    /// A stranded fish hops about.
    pub(super) fn flop(&mut self, fx: &mut Vec<Effect>) {
        let sound = match self.m().x.name {
            "cod" => "minecraft:entity.cod.flop",
            "salmon" => "minecraft:entity.salmon.flop",
            "tropical_fish" => "minecraft:entity.tropical_fish.flop",
            "pufferfish" => "minecraft:entity.puffer_fish.flop",
            "tadpole" => "minecraft:entity.tadpole.flop",
            _ => return,
        };
        if self.in_water || !self.on_ground {
            return;
        }
        let x = f64::from(self.rng.next_float() * 2.0 - 1.0) * 0.05;
        let z = f64::from(self.rng.next_float() * 2.0 - 1.0) * 0.05;
        self.vel = self.vel + Vec3::new(x, 0.4000000059604645, z);
        self.on_ground = false;
        self.needs_sync = true;
        self.speak(sound, fx);
    }
}

#[cfg(test)]
#[path = "herd_tests.rs"]
mod tests;
