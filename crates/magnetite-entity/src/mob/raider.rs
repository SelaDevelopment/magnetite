// Goals of raiders that fight for a raid or walk in a patrol.

use super::equip::{HEAD, ominous_banner};
use super::goals::{LOOK, MOVE, live_target, reduced};
use super::nav;
use super::random_pos::{self, Ground, HALF_PI, bottom_center};
use crate::birth::SpawnReason;
use crate::entity::{Effect, Entity, GameOp, Level, RaiderFacts};
use crate::gameevent::{center, containing};
use crate::math::Vec3;
use magnetite_data::entity_data::raider::IS_CELEBRATING;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;

/// Saved key of a patrol captain.
const LEADER: &str = "PatrolLeader";
/// Saved key of a raider that walks in a patrol.
const PATROLLING: &str = "Patrolling";
/// Saved key of the block a patrol walks to.
const PATROL_TARGET: &str = "patrol_target";
/// Saved key of a raider that may join raids.
const JOINS: &str = "CanJoinRaid";
/// Saved key of the wave a raider came with.
const WAVE: &str = "Wave";
/// How many raiders lead when they spawn on their own.
const LEADER_ODDS: f32 = 0.06;
/// Drop chance of the banner of a captain.
const BANNER_DROP: f32 = 2.0;
/// Idle ticks after which a raider joins no raid.
const TOO_IDLE: i32 = 2400;
/// Distance a raider on patrol attacks from.
const GROUND: f64 = 10.0;
/// Blocks around that hear the call of a raider.
const SHOUT: f64 = 8.0;
/// Blocks around that belong to a patrol or a raid party.
const PARTY: f64 = 16.0;
/// Ticks between two calls for more raiders.
const RECRUIT_EVERY: u32 = 20;
/// Speed on the way to a raid.
const TO_RAID: f64 = 1.0;
/// Speed through a village.
const THROUGH: f64 = 1.05;
/// Blocks around that are searched for a bed.
const BED_RANGE: i32 = 48;
/// Speed in a patrol.
const PATROL: f64 = 0.7;
/// Speed of a patrol captain.
const CAPTAIN: f64 = 0.595;
/// Ticks a patrol waits after it found no way.
const PATROL_PAUSE: i64 = 200;
/// How far away the next target of a patrol lies at most.
const PATROL_RANGE: i32 = 500;
/// Half of the spread to a bed.
const NARROW: f64 = 0.3141592741012573;

/// What a raider knows about its raid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InRaid {
    /// Middle of the raid.
    pub center: [i32; 3],
    /// Its chunks are loaded.
    pub active: bool,
    /// Somebody won.
    pub over: bool,
    /// The village lost.
    pub lost: bool,
}

/// A goal of raiders.
#[derive(Debug)]
pub(crate) enum RaiderGoal {
    /// Watches a target from afar on patrol.
    HoldGround,
    /// Walks to the village under attack.
    ToRaid {
        /// Age at which it calls for more raiders again.
        recruit_at: u32,
    },
    /// Walks from bed to bed in the village.
    ThroughVillage {
        /// Bed it walks to.
        bed: [i32; 3],
        /// Beds it has been to.
        visited: Vec<[i32; 3]>,
        /// It found no way.
        stuck: bool,
    },
    /// Cheers after the village lost.
    Celebrate,
    /// Follows the captain of the patrol far away.
    Patrol {
        /// Game time it may walk again.
        wait_until: i64,
    },
    /// Opens a wooden door in its way.
    OpenDoor {
        /// Upper or lower half of the door.
        door: [i32; 3],
    },
}

/// The raider goals of a type with their priority and flags.
pub(super) fn goals_for(name: &str) -> Vec<(i32, u8, RaiderGoal)> {
    if !is_raider(name) {
        return Vec::new();
    }
    let walk = RaiderGoal::ThroughVillage {
        bed: [0; 3],
        visited: Vec::new(),
        stuck: false,
    };
    let mut out = vec![
        (4, MOVE, RaiderGoal::Patrol { wait_until: -1 }),
        (3, MOVE, RaiderGoal::ToRaid { recruit_at: 0 }),
        (4, MOVE, walk),
        (5, MOVE, RaiderGoal::Celebrate),
    ];
    match name {
        "pillager" => out.push((2, MOVE | LOOK, RaiderGoal::HoldGround)),
        "vindicator" => {
            out.push((3, 0, RaiderGoal::OpenDoor { door: [0; 3] }));
            out.push((4, MOVE | LOOK, RaiderGoal::HoldGround));
        }
        _ => {}
    }
    out
}

/// True for every mob that fights in raids.
pub fn is_raider(name: &str) -> bool {
    matches!(name, "witch" | "ravager") || may_lead(name)
}

/// True for raiders that may lead a wave or a patrol.
pub fn may_lead(name: &str) -> bool {
    matches!(name, "pillager" | "vindicator" | "evoker" | "illusioner")
}

fn block_at<P>(e: &Entity<P>) -> [i32; 3] {
    containing(e.pos.to_array())
}

// The middle of a block lies within a distance.
fn near_middle(p: [i32; 3], to: Vec3, dist: f64) -> bool {
    Vec3::from_array(center(p)).distance_sqr(to) < dist * dist
}

// The block lies in or right next to a village.
fn in_village<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let mut near = Vec::new();
    level.village_sections(block_at(e).map(|v| v >> 4), 1, &mut near);
    !near.is_empty()
}

// The raid of a raider while it runs.
fn running_raid<P>(e: &mut Entity<P>) -> Option<InRaid> {
    e.m().x.raid.filter(|r| r.active && !r.over)
}

// A random spot toward a place.
fn spot_toward<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    (h, v): (i32, i32),
    to: Vec3,
    spread: f64,
) -> Option<Vec3> {
    let dir = to - e.pos;
    let range = (0.0, f64::from(h));
    let calm = e.m().x.name == "pillager";
    random_pos::pick(
        e,
        level,
        Ground::Solid,
        range.1,
        |r| random_pos::direction_within(r, range, v, dir, spread),
        |p| {
            if calm {
                0.0
            } else {
                random_pos::monster_value(level, p)
            }
        },
    )
}

// Other raiders in a box around with what they do.
fn raiders_around<P>(e: &Entity<P>, level: &impl Level, range: f64) -> Vec<(i32, RaiderFacts)> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(range, range, range), &mut near);
    near.into_iter()
        .filter(|n| n.id != e.id && n.alive)
        .filter_map(|n| Some((n.id, level.raider(n.id)?)))
        .collect()
}

// Raiders within the reach of a shout take on the target.
fn shout<P>(e: &mut Entity<P>, level: &impl Level, angry: bool, fx: &mut Vec<Effect>) {
    let Some(target) = e.m().x.target else {
        return;
    };
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(SHOUT, SHOUT, SHOUT), &mut near);
    for n in near {
        let hears = n.id != e.id && n.alive && n.pos.distance_sqr(e.pos) <= SHOUT * SHOUT;
        if hears && level.raider(n.id).is_some() {
            let op = GameOp::Rally {
                mob: n.id,
                target,
                angry,
            };
            fx.push(Effect::Game(op));
        }
    }
}

// Height a mob stands at in a column.
fn ground<P>(e: &Entity<P>, level: &impl Level, x: i32, z: i32) -> [i32; 3] {
    let y = level.walk_height(x, z).unwrap_or_else(|| block_at(e)[1]);
    [x, y, z]
}

fn corner(p: [i32; 3]) -> Vec3 {
    Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

fn set_celebrating<P>(e: &mut Entity<P>, on: bool) {
    e.meta.set(IS_CELEBRATING.index, MetaValue::Boolean(on));
}

impl RaiderGoal {
    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            RaiderGoal::HoldGround => "illager_hold_ground_attack",
            RaiderGoal::ToRaid { .. } => "raider_pathfind_to_raid",
            RaiderGoal::ThroughVillage { .. } => "raider_move_through_village",
            RaiderGoal::Celebrate => "raider_celebration",
            RaiderGoal::Patrol { .. } => "raider_long_distance_patrol",
            RaiderGoal::OpenDoor { .. } => "raider_open_door",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            RaiderGoal::HoldGround => "HoldGroundAttackGoal",
            RaiderGoal::ToRaid { .. } => "PathfindToRaidGoal",
            RaiderGoal::ThroughVillage { .. } => "RaiderMoveThroughVillageGoal",
            RaiderGoal::Celebrate => "RaiderCelebration",
            RaiderGoal::Patrol { .. } => "LongDistancePatrolGoal",
            RaiderGoal::OpenDoor { .. } => "RaiderOpenDoorGoal",
        }
    }

    /// True for goals that run every tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, RaiderGoal::HoldGround | RaiderGoal::OpenDoor { .. })
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            RaiderGoal::HoldGround => holds_ground(e, level),
            RaiderGoal::ToRaid { .. } => {
                e.m().x.target.is_none()
                    && !e.m().x.led
                    && running_raid(e).is_some()
                    && !in_village(e, level)
            }
            RaiderGoal::ThroughVillage { bed, visited, .. } => {
                if visited.len() > 2 {
                    visited.remove(0);
                }
                if running_raid(e).is_none() || e.m().x.target.is_some() {
                    return false;
                }
                let mut beds = Vec::new();
                level.pois_near(block_at(e), BED_RANGE, &mut beds);
                beds.retain(|b| b.kind.name == "minecraft:home" && !visited.contains(&b.pos));
                if beds.is_empty() {
                    return false;
                }
                *bed = beds[e.rng.next_int(beds.len() as i32) as usize].pos;
                true
            }
            RaiderGoal::Celebrate => {
                e.is_alive() && e.m().x.target.is_none() && e.m().x.raid.is_some_and(|r| r.lost)
            }
            RaiderGoal::Patrol { wait_until } => {
                e.patrolling()
                    && e.m().x.target.is_none()
                    && !e.m().x.led
                    && e.patrol_target().is_some()
                    && level.game_time() >= *wait_until
            }
            RaiderGoal::OpenDoor { door } => {
                let Some(found) = super::village_walk::door_ahead(e, level) else {
                    return false;
                };
                *door = found;
                e.m().x.raid.is_some_and(|r| r.active)
            }
        }
    }

    /// True while the goal goes on.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            RaiderGoal::ToRaid { .. } => running_raid(e).is_some() && !in_village(e, level),
            RaiderGoal::ThroughVillage { bed, stuck, .. } => {
                !e.m().nav.is_done()
                    && e.m().x.target.is_none()
                    && !near_middle(*bed, e.pos, f64::from(e.size().width) + 1.0)
                    && !*stuck
            }
            RaiderGoal::OpenDoor { .. } => false,
            _ => self.can_use(e, level),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            RaiderGoal::HoldGround => {
                e.m().nav.stop();
                shout(e, level, false, fx);
            }
            RaiderGoal::ThroughVillage { bed, stuck, .. } => {
                e.m().no_action_time = 0;
                nav::move_to(e, level, corner(*bed), THROUGH);
                *stuck = false;
            }
            RaiderGoal::Celebrate => set_celebrating(e, true),
            RaiderGoal::OpenDoor { door } => swing_door(*door, e.id, level, true, fx),
            RaiderGoal::ToRaid { .. } | RaiderGoal::Patrol { .. } => {}
        }
    }

    /// Ends the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            RaiderGoal::HoldGround => {
                if e.m().x.target.is_some() {
                    shout(e, level, true, fx);
                    e.set_aggressive(true);
                }
            }
            RaiderGoal::ThroughVillage { bed, visited, .. } => {
                if near_middle(*bed, e.pos, 1.0) {
                    visited.push(*bed);
                }
            }
            RaiderGoal::Celebrate => set_celebrating(e, false),
            RaiderGoal::OpenDoor { door } => swing_door(*door, e.id, level, false, fx),
            RaiderGoal::ToRaid { .. } | RaiderGoal::Patrol { .. } => {}
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            RaiderGoal::HoldGround => watch(e, level, fx),
            RaiderGoal::ToRaid { recruit_at } => {
                let Some(raid) = e.m().x.raid.filter(|r| r.active) else {
                    return;
                };
                if e.age > *recruit_at {
                    *recruit_at = e.age + RECRUIT_EVERY;
                    for (mob, r) in raiders_around(e, level, PARTY) {
                        if !r.in_raid && r.joins {
                            let leader = e.id;
                            fx.push(Effect::Game(GameOp::JoinRaid { mob, leader }));
                        }
                    }
                }
                if e.m().nav.is_done()
                    && let Some(to) =
                        spot_toward(e, level, (15, 4), bottom_center(raid.center), HALF_PI)
                {
                    nav::move_to(e, level, to, TO_RAID);
                }
            }
            RaiderGoal::ThroughVillage { bed, stuck, .. } => {
                if !e.m().nav.is_done() {
                    return;
                }
                let to = bottom_center(*bed);
                let next = spot_toward(e, level, (16, 7), to, NARROW)
                    .or_else(|| spot_toward(e, level, (8, 7), to, HALF_PI));
                match next {
                    Some(to) => {
                        nav::move_to(e, level, to, THROUGH);
                    }
                    None => *stuck = true,
                }
            }
            RaiderGoal::Celebrate => {
                if !e.is_silent() && e.rng.next_int(reduced(100)) == 0 {
                    let name = e.m().x.name;
                    let sound = match name {
                        "illusioner" => "minecraft:entity.illusioner.ambient".into(),
                        _ => format!("minecraft:entity.{name}.celebrate"),
                    };
                    e.speak(&sound, fx);
                }
                if e.vehicle.is_none() && e.rng.next_int(reduced(50)) == 0 {
                    e.m().jump_requested = true;
                }
            }
            RaiderGoal::Patrol { wait_until } => patrol(e, level, wait_until, fx),
            RaiderGoal::OpenDoor { .. } => {}
        }
    }
}

// A raider outside of raids that has seen somebody and was not hurt by a player.
fn holds_ground<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    e.m().x.raid.is_none()
        && e.patrolling()
        && e.m().x.target.is_some()
        && !e.m().x.aggressive
        && e.m()
            .last_hurt_by
            .is_none_or(|(id, _)| level.player(id).is_none())
}

// Stares at the target until it comes too close.
fn watch<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let Some(t) = live_target(e, level) else {
        return;
    };
    if t.pos.distance_sqr(e.pos) <= GROUND * GROUND {
        e.set_aggressive(true);
        return;
    }
    let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
    e.m().look.set_look_at(eye);
    if e.rng.next_int(50) == 0
        && let Some(sound) = e.ambient_voice(level)
    {
        e.speak(&sound, fx);
    }
}

// Opens or closes a wooden door.
fn swing_door(door: [i32; 3], by: i32, level: &impl Level, open: bool, fx: &mut Vec<Effect>) {
    if nav::mob_door(level.block(door[0], door[1], door[2])) {
        fx.push(Effect::Game(GameOp::DoorOpen {
            pos: door,
            open,
            by,
        }));
    }
}

// One look of a patrol at where to go next.
fn patrol<P>(e: &mut Entity<P>, level: &impl Level, wait_until: &mut i64, fx: &mut Vec<Effect>) {
    if !e.m().nav.is_done() {
        return;
    }
    let Some(target) = e.patrol_target() else {
        return;
    };
    let mut party = raiders_around(e, level, PARTY);
    party.retain(|(_, r)| !r.in_raid);
    if party.is_empty() {
        e.set_patrolling(false);
        return;
    }
    let captain = e.leads_patrol();
    if captain && near_middle(target, e.pos, 10.0) {
        e.find_patrol_target();
        return;
    }
    let goal = bottom_center(target);
    // Ninety radians and not degrees.
    let (sin, cos) = 90.0_f64.sin_cos();
    let off = e.pos - goal;
    let side = Vec3::new(off.x * cos + off.z * sin, off.y, off.z * cos - off.x * sin);
    let turned = side * 0.4 + goal;
    let step = (turned - e.pos).normalize() * 10.0 + e.pos;
    let at = containing(step.to_array());
    let at = ground(e, level, at[0], at[2]);
    let speed = if captain { CAPTAIN } else { PATROL };
    if !nav::move_to(e, level, corner(at), speed) {
        let here = block_at(e);
        let x = here[0] - 8 + e.rng.next_int(16);
        let z = here[2] - 8 + e.rng.next_int(16);
        let at = ground(e, level, x, z);
        nav::move_to(e, level, corner(at), PATROL);
        *wait_until = level.game_time() + PATROL_PAUSE;
    } else if captain {
        for (mob, _) in party {
            fx.push(Effect::Game(GameOp::FollowPatrol { mob, to: at }));
        }
    }
}

impl<P> Entity<P> {
    fn raider_flag(&self, key: &str) -> bool {
        self.kept(key).and_then(Tag::as_i64).is_some_and(|v| v != 0)
    }

    /// True for a raider that walks in a patrol.
    pub fn patrolling(&self) -> bool {
        self.raider_flag(PATROLLING)
    }

    /// Lets a raider walk in a patrol or not.
    pub fn set_patrolling(&mut self, on: bool) {
        self.set_kept(PATROLLING, Some(Tag::from(on)));
    }

    /// True for the captain of a patrol.
    pub fn leads_patrol(&self) -> bool {
        self.raider_flag(LEADER)
    }

    /// Makes a raider the captain of its patrol.
    pub fn set_patrol_leader(&mut self) {
        self.set_patrol_rank(true);
    }

    /// Sends a raider on patrol as its captain or not.
    pub fn set_patrol_rank(&mut self, leads: bool) {
        self.set_kept(LEADER, Some(Tag::from(leads)));
        self.set_patrolling(true);
    }

    /// The block a patrol walks to.
    pub fn patrol_target(&self) -> Option<[i32; 3]> {
        match self.kept(PATROL_TARGET)? {
            Tag::IntArray(p) => p.as_slice().try_into().ok(),
            _ => None,
        }
    }

    /// Sends a raider on patrol to a block.
    pub fn set_patrol_target(&mut self, to: [i32; 3]) {
        self.set_kept(PATROL_TARGET, Some(Tag::IntArray(to.to_vec())));
        self.set_patrolling(true);
    }

    /// Picks a far block for a patrol.
    pub fn find_patrol_target(&mut self) {
        let here = block_at(self);
        let x = here[0] - PATROL_RANGE + self.rng.next_int(2 * PATROL_RANGE);
        let z = here[2] - PATROL_RANGE + self.rng.next_int(2 * PATROL_RANGE);
        self.set_patrol_target([x, here[1], z]);
    }

    /// Puts on the banner of a captain.
    pub fn wear_captain_banner(&mut self) {
        self.set_equipment(HEAD, ominous_banner());
        if let Some(m) = self.mob_mut() {
            m.x.equip.drop[HEAD] = BANNER_DROP;
        }
    }

    /// What other raiders know about a raider.
    pub fn raider_facts(&self) -> Option<RaiderFacts> {
        let m = self.mob().filter(|m| is_raider(m.x.name))?;
        Some(RaiderFacts {
            in_raid: m.x.raid.is_some_and(|r| r.active),
            joins: self.joins_raids(),
        })
    }

    /// True for a living raider that may join a raid now.
    pub fn joins_raids(&self) -> bool {
        self.is_alive()
            && self.raider_flag(JOINS)
            && self.mob().is_some_and(|m| m.no_action_time <= TOO_IDLE)
    }

    /// Makes a raider part of a wave.
    pub fn join_wave(&mut self, raid: InRaid, wave: i32) {
        if let Some(m) = self.mob_mut() {
            m.x.raid = Some(raid);
        }
        self.set_kept(WAVE, Some(Tag::Int(wave)));
        self.set_kept(JOINS, Some(Tag::from(true)));
    }

    /// A mob shows that it attacks.
    pub fn raise_weapon(&mut self) {
        if self.mob().is_some() {
            self.set_aggressive(true);
        }
    }

    /// A raider of a structure never leads a patrol by chance.
    pub fn stays_a_follower(&mut self) {
        if self.mob().is_some_and(|m| is_raider(m.x.name)) && self.kept(LEADER).is_none() {
            self.set_kept(LEADER, Some(Tag::from(false)));
        }
    }

    /// Rolls what a raider is before it joins the world.
    pub(super) fn finalize_raider(&mut self) {
        let Some(name) = self.mob().map(|m| m.x.name).filter(|n| is_raider(n)) else {
            return;
        };
        let why = self.birth.reason;
        if self.kept(JOINS).is_none() {
            let joins = name != "witch" || why != SpawnReason::Natural;
            self.set_kept(JOINS, Some(Tag::from(joins)));
        }
        let sent = matches!(why, SpawnReason::Patrol | SpawnReason::Raid);
        if !sent
            && self.kept(LEADER).is_none()
            && self.rng.next_float() < LEADER_ODDS
            && may_lead(name)
        {
            self.set_kept(LEADER, Some(Tag::from(true)));
        }
        if self.leads_patrol() {
            self.wear_captain_banner();
        }
        if why == SpawnReason::Patrol {
            self.set_patrolling(true);
        }
    }

    /// Raid work of a raider before its goals run.
    pub(super) fn raider_tick(&mut self, level: &impl Level) {
        // The idle time of raiders runs twice as fast.
        self.m().no_action_time += 1;
        let foe = self.m().x.target.filter(|_| self.raider_flag(JOINS));
        if let Some(id) = foe
            && self.m().x.raid.is_some()
            && (level.player(id).is_some() || is_iron_golem(level, id))
        {
            self.m().no_action_time = 0;
        }
        if self.m().x.name == "vindicator" {
            let raided = level.raid_at(block_at(self)).is_some_and(|r| r.active);
            self.m().nav.opens_doors = raided;
        }
    }
}

fn is_iron_golem(level: &impl Level, id: i32) -> bool {
    level
        .kind_of(id)
        .is_some_and(|k| crate::entity::kind_name(k) == "minecraft:iron_golem")
}

#[cfg(test)]
#[path = "raider_tests.rs"]
mod tests;
