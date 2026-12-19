// Foxes stalk prey and pounce on it. They look for shelter and walk through villages at night.

use super::drowned::bright_outside;
use super::fox::{CROUCHES, FACEPLANTED, INTERESTED, POUNCES, SITS, SLEEPS};
use super::goals::{live_target, reduced};
use super::random_pos::{self, Ground};
use super::{nav, sun};
use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer, kind_name};
use crate::gameevent::{center, containing};
use crate::math::{Vec3, mth};
use magnetite_data::blocks;

/// Squared distance a fox starts to crouch at.
const CLOSE: f64 = 36.0;
const STALK_SPEED: f64 = 1.5;
const SHELTER_SPEED: f64 = 1.25;
const SHELTER_WAIT: i32 = 100;
const STUCK_TICKS: i32 = 40;
/// Crouch of a fox that is ready to jump.
const CROUCHED: f32 = 5.0;
/// Pitch of a fox with its head in the snow.
const NOSE_DOWN: f32 = 60.0;
const BREAK_BLOCK: i32 = 2001;
/// Sections a village may be away.
const VILLAGE: i32 = 6;

/// What only foxes do.
#[derive(Debug, Clone)]
pub(crate) enum FoxGoal {
    /// Its head is stuck in the snow.
    Faceplant { ticks: i32 },
    /// Sneaks up on a chicken or a rabbit.
    Stalk,
    /// Jumps on its prey.
    Pounce,
    /// Runs under a roof in a storm and by day.
    Shelter { wait: i32, to: Vec3 },
    /// Walks through a village at night.
    Stroll { to: Option<[i32; 3]> },
}

fn section(p: [i32; 3]) -> [i32; 3] {
    p.map(|v| v >> 4)
}

fn steps(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap_or(0)
}

// Nothing stands between a fox and its prey.
fn path_clear<P>(e: &Entity<P>, level: &impl Level, to: Vec3) -> bool {
    let (dx, dz) = (to.x - e.pos.x, to.z - e.pos.z);
    let slope = dz / dx;
    (0..6).all(|i| {
        let part = f64::from(i as f32 / 6.0);
        let z = if slope == 0.0 { 0.0 } else { dz * part };
        let x = if slope == 0.0 { dx * part } else { z / slope };
        (1..4).all(|up| {
            let p = [e.pos.x + x, e.pos.y + f64::from(up), e.pos.z + z];
            let [x, y, z] = containing(p);
            blocks::is_replaceable(level.block(x, y, z))
        })
    })
}

// Blocks the top of the ground near a height.
fn ground(level: &impl Level, at: [i32; 3]) -> [i32; 3] {
    let solid = |y: i32| {
        let state = level.block(at[0], y, at[2]);
        !nav::is_leaves(state) && nav::is_solid(level, [at[0], y, at[2]])
    };
    let top = (at[1] - 16..at[1] + 16).rev().find(|y| solid(*y));
    [at[0], top.map_or(at[1], |y| y + 1), at[2]]
}

fn stroll_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<[i32; 3]> {
    if bright_outside(e.dim, level) || e.rng.next_int(reduced(200)) != 0 {
        return None;
    }
    let here = section(e.block_pos());
    let mut villages = Vec::new();
    level.village_sections(here, VILLAGE, &mut villages);
    if villages.is_empty() {
        return None;
    }
    let away = |p: [i32; 3]| villages.iter().map(|v| steps(*v, section(p))).min();
    let spot = random_pos::pick(
        e,
        level,
        Ground::Land,
        15.0,
        |r| Some(random_pos::direction(r, 15, 7)),
        |p| -f64::from(away(p).unwrap_or(i32::MAX)),
    )?;
    Some(containing(spot.to_array()))
}

impl FoxGoal {
    pub(super) fn paper_key(&self) -> &'static str {
        match self {
            Self::Faceplant { .. } => "fox_faceplant",
            Self::Stalk => "fox_stalk_prey",
            Self::Pounce => "fox_pounce",
            Self::Shelter { .. } => "fox_seek_shelter",
            Self::Stroll { .. } => "fox_stroll_through_village",
        }
    }

    pub(super) fn debug_name(&self) -> &'static str {
        match self {
            Self::Faceplant { .. } => "FaceplantGoal",
            Self::Stalk => "StalkPreyGoal",
            Self::Pounce => "FoxPounceGoal",
            Self::Shelter { .. } => "SeekShelterGoal",
            Self::Stroll { .. } => "FoxStrollThroughVillageGoal",
        }
    }

    pub(super) fn shelter() -> Self {
        Self::Shelter {
            wait: reduced(SHELTER_WAIT),
            to: Vec3::ZERO,
        }
    }

    /// True for the jump that nothing interrupts.
    pub(super) fn firm(&self) -> bool {
        matches!(self, Self::Pounce)
    }

    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Faceplant { .. } => e.fox_flag(FACEPLANTED),
            Self::Stalk => {
                !e.fox_flag(SLEEPS | CROUCHES | INTERESTED)
                    && !e.m().jumping
                    && prey(e, level).is_some_and(|t| t.pos.distance_sqr(e.pos) > CLOSE)
            }
            Self::Pounce => {
                let Some(t) = live_target(e, level).filter(|_| e.m().x.crouch >= CROUCHED) else {
                    return false;
                };
                let clear = path_clear(e, level, t.pos);
                if !clear {
                    e.fox_mark(CROUCHES | INTERESTED, false);
                }
                clear
            }
            Self::Shelter { wait, to } => {
                if e.fox_flag(SLEEPS) || e.m().x.target.is_some() {
                    return false;
                }
                let [x, y, z] = e.block_pos();
                let open = level.sees_sky(x, y, z);
                let storm = level.thundering() && open;
                if !storm {
                    if *wait > 0 {
                        *wait -= 1;
                        return false;
                    }
                    *wait = SHELTER_WAIT;
                    let mut village = Vec::new();
                    level.village_sections(section([x, y, z]), 1, &mut village);
                    if !open || !bright_outside(e.dim, level) || !village.is_empty() {
                        return false;
                    }
                }
                let Some(found) = sun::cover(e, level, |p| !likes(level, p)) else {
                    return false;
                };
                *to = found;
                true
            }
            Self::Stroll { to } => {
                if !e.fox_roams() {
                    return false;
                }
                *to = stroll_spot(e, level);
                to.is_some()
            }
        }
    }

    pub(super) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Faceplant { ticks } => e.fox_flag(FACEPLANTED) && *ticks > 0,
            Self::Stalk => self.can_use(e, level),
            Self::Pounce => {
                let up = e.vel.y;
                let landed = up * up < 0.05000000074505806 && e.pitch.abs() < 15.0 && e.on_ground;
                live_target(e, level).is_some() && !landed && !e.fox_flag(FACEPLANTED)
            }
            Self::Shelter { .. } => !e.m().nav.is_done(),
            Self::Stroll { to } => {
                let nav = &e.m().nav;
                to.is_some() && !nav.is_done() && nav.wanted() == *to && e.fox_roams()
            }
        }
    }

    pub(super) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Faceplant { ticks } => *ticks = reduced(STUCK_TICKS),
            Self::Stalk => {
                e.fox_sit(false);
                e.fox_mark(FACEPLANTED, false);
            }
            Self::Pounce => {
                e.fox_mark(INTERESTED, false);
                e.fox_mark(POUNCES, true);
                if let Some(t) = live_target(e, level) {
                    e.fox_stare(&t);
                    let way = (t.pos - e.pos).normalize();
                    e.vel = e.vel + Vec3::new(way.x * 0.8, 0.9, way.z * 0.8);
                }
                e.m().nav.stop();
            }
            Self::Shelter { to, .. } => {
                e.fox_clear();
                nav::move_to(e, level, *to, SHELTER_SPEED);
            }
            Self::Stroll { .. } => e.fox_clear(),
        }
    }

    pub(super) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Faceplant { .. } => e.fox_mark(FACEPLANTED, false),
            Self::Stalk => match live_target(e, level) {
                Some(t) if path_clear(e, level, t.pos) => e.fox_creep(&t),
                _ => e.fox_mark(CROUCHES | INTERESTED, false),
            },
            Self::Pounce => {
                e.fox_mark(CROUCHES | INTERESTED | POUNCES, false);
                e.m().x.crouch = 0.0;
            }
            Self::Shelter { .. } | Self::Stroll { .. } => {}
        }
    }

    pub(super) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Faceplant { ticks } => *ticks -= 1,
            Self::Stalk => {
                let Some(t) = live_target(e, level) else {
                    return;
                };
                if t.pos.distance_sqr(e.pos) <= CLOSE {
                    e.fox_creep(&t);
                } else {
                    e.fox_look(&t);
                    nav::chase(e, level, &t, STALK_SPEED);
                }
            }
            Self::Pounce => pounce(e, level, fx),
            Self::Shelter { .. } => {}
            Self::Stroll { to } => {
                let Some(goal) = *to else {
                    return;
                };
                let far = Vec3::from_array(center(goal)).distance_sqr(e.pos) >= 100.0;
                if e.m().nav.is_done() && far {
                    walk_on(e, level, goal);
                }
            }
        }
    }
}

// A fox likes grass and light.
fn likes(level: &impl Level, p: [i32; 3]) -> bool {
    let below = blocks::block_of_state(level.block(p[0], p[1] - 1, p[2]));
    below.is_some_and(|b| b.name == "minecraft:grass_block")
        || level.brightness(p[0], p[1], p[2]) >= 0.5
}

// Prey a fox sneaks up on.
fn prey<P>(e: &mut Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let t = live_target(e, level)?;
    let kind = level.kind_of(t.id).map(kind_name)?;
    matches!(kind, "minecraft:chicken" | "minecraft:rabbit").then_some(t)
}

// Walks ten blocks of the way to a far place.
fn walk_on<P>(e: &mut Entity<P>, level: &impl Level, goal: [i32; 3]) {
    let end = random_pos::bottom_center(goal);
    let part = (e.pos - end) * 0.4 + end;
    let next = (part - e.pos).normalize() * 10.0 + e.pos;
    let there = ground(level, containing(next.to_array()));
    let to = Vec3::new(
        f64::from(there[0]),
        f64::from(there[1]),
        f64::from(there[2]),
    );
    if nav::move_to(e, level, to, 1.0) {
        return;
    }
    let [x, y, z] = e.block_pos();
    let near = [x - 8 + e.rng.next_int(16), y, z - 8 + e.rng.next_int(16)];
    let [x, y, z] = ground(level, near);
    let to = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
    nav::move_to(e, level, to, 1.0);
}

fn pounce<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let target = live_target(e, level);
    if let Some(t) = &target {
        e.fox_stare(t);
    }
    if !e.fox_flag(FACEPLANTED) {
        let v = e.vel;
        if v.y * v.y < 0.029999999329447746 && e.pitch != 0.0 {
            e.pitch -= 0.2 * mth::wrap_degrees(e.pitch);
        } else {
            let flat = v.x.hypot(v.z);
            let len = flat.hypot(v.y);
            if len > 9.999999747378752e-6 {
                let down = (flat / len).acos().to_degrees();
                e.pitch = if v.y > 0.0 { -down } else { down } as f32;
            }
        }
    }
    if let Some(t) = target.filter(|t| t.pos.distance_sqr(e.pos) <= 4.0) {
        e.sync_gear();
        let damage = e.m().x.attack;
        fx.push(Effect::Game(GameOp::Melee {
            attacker: e.id,
            target: t.id,
            damage,
        }));
        return;
    }
    let [x, y, z] = e.block_pos();
    let snow = blocks::block_of_state(level.block(x, y, z));
    if e.pitch > 0.0
        && e.on_ground
        && e.vel.y as f32 != 0.0
        && snow.is_some_and(|b| b.name == "minecraft:snow")
    {
        e.pitch = NOSE_DOWN;
        e.set_target(level, None, crate::entity_events::reason::FORGOT_TARGET);
        e.fox_mark(FACEPLANTED, true);
    }
}

impl<P> Entity<P> {
    fn fox_look(&mut self, t: &NearPlayer) {
        let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
        self.m().look.set_look_at(eye);
    }

    fn fox_stare(&mut self, t: &NearPlayer) {
        let eye = Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z);
        self.m().look.look_at_by(eye, 60.0, 30.0);
    }

    // Crouches and watches its prey.
    fn fox_creep(&mut self, t: &NearPlayer) {
        self.fox_mark(INTERESTED | CROUCHES, true);
        self.m().nav.stop();
        self.fox_look(t);
    }

    // Free to walk through a village.
    fn fox_roams(&mut self) -> bool {
        !self.fox_flag(SLEEPS | SITS) && !self.fox_defends() && self.m().x.target.is_none()
    }

    /// True for a fox that keeps its head where it is.
    pub(super) fn fox_aims(&self) -> bool {
        self.fox_flag(POUNCES | CROUCHES | INTERESTED | FACEPLANTED)
    }

    /// True for a fox that has something else in mind.
    pub(super) fn fox_intent(&self) -> bool {
        self.fox_flag(FACEPLANTED | INTERESTED)
    }

    /// True for a fox whose legs do not move.
    pub(super) fn fox_stays(&self) -> bool {
        self.fox_flag(SLEEPS | SITS | FACEPLANTED)
    }

    /// Crouches deeper and kicks up snow.
    pub(super) fn fox_crouch(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.m().x.target.is_none() {
            self.fox_mark(CROUCHES | INTERESTED, false);
        }
        self.m().x.crouch = if self.fox_flag(CROUCHES) {
            (self.m().x.crouch + 0.2).min(CROUCHED)
        } else {
            0.0
        };
        if self.fox_flag(FACEPLANTED) && self.rng.next_float() < 0.2 {
            let pos = self.block_pos();
            let data = level.block(pos[0], pos[1], pos[2]) as i32;
            let event = BREAK_BLOCK;
            fx.push(Effect::Game(GameOp::LevelEvent { event, pos, data }));
        }
        if self.fox_defends() {
            if self.m().x.target.is_none() {
                self.fox_calm();
            } else if self.rng.next_float() < 0.05 {
                self.play_sound("minecraft:entity.fox.aggro", 1.0, 1.0, fx);
            }
        }
    }
}

#[cfg(test)]
#[path = "fox_hunt_tests.rs"]
mod tests;
