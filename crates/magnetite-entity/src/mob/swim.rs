// How water animals and allays with a brain move and fight.

use super::axolotl::HUNT_REST;
use super::flutter;
use super::goals::{live_target, mate_near, reduced, swing_for_attack, within_reach};
use super::nav;
use super::random_pos::{self, bottom_center};
use super::targets::{living, may_fight, sees};
use crate::entity::{Effect, Entity, GameOp, Level, NearEntity, NearPlayer};
use crate::entity_events::reason;
use crate::ext::in_entity_tag;
use crate::gameevent::containing;
use crate::math::{Vec3, mth};
use crate::mob::herd::HerdOp;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::dims::y_range;

/// Reaches of the tries for a place to swim to.
const TIERS: [(i32, i32); 6] = [(1, 1), (3, 3), (5, 5), (6, 5), (7, 7), (10, 7)];
/// Ticks without a way to its prey after which an axolotl gives up.
const TIRED: u64 = 200;
/// Ticks between two charges.
const CHARGE_REST: i32 = 80;
/// Blocks a charge covers.
const CHARGE_LENGTH: f64 = 12.0;
/// Farthest a target of a charge may be.
const CHARGE_SIGHT: f64 = 11.0;
/// Blocks around an axolotl that are searched for water.
const WATER_REACH: i32 = 6;

/// What a swimmer or allay with a brain does.
#[derive(Debug)]
pub(crate) enum SwimGoal {
    /// Goes on once its path ends.
    Stroll { speed: f64, to: Vec3, left: i32 },
    /// An allay flies on or rests.
    Hover { to: Option<Vec3>, left: i32 },
    /// An axolotl on land looks for water.
    Shore { to: Vec3, next: u64 },
    /// Looks for prey.
    Prey { next: i32 },
    /// An axolotl bites its prey.
    Fight { wait: i32, lost: Option<u64> },
    /// A nautilus charges.
    Charge { way: Vec3, from: Vec3 },
}

impl SwimGoal {
    pub(super) fn stroll(speed: f64) -> Self {
        Self::Stroll {
            speed,
            to: Vec3::ZERO,
            left: 0,
        }
    }

    pub(super) fn charge() -> Self {
        Self::Charge {
            way: Vec3::ZERO,
            from: Vec3::ZERO,
        }
    }

    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Stroll { .. } | Self::Hover { .. } => "random_stroll",
            Self::Shore { .. } => "try_find_water",
            Self::Prey { .. } => "nearest_attackable",
            Self::Fight { .. } | Self::Charge { .. } => "melee_attack",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Stroll { .. } | Self::Hover { .. } => "RandomStroll",
            Self::Shore { .. } => "TryFindLiquid",
            Self::Prey { .. } => "StartAttacking",
            Self::Fight { .. } => "MeleeAttack",
            Self::Charge { .. } => "ChargeAttack",
        }
    }

    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, Self::Fight { .. } | Self::Charge { .. })
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Stroll { to, .. } => {
                if !e.m().nav.is_done() {
                    return false;
                }
                let spot = if e.in_water {
                    e.swim_target(level)
                } else if e.kind.name == "minecraft:axolotl" {
                    nav::random_pos(e, level, 10, 7, true)
                } else {
                    None
                };
                spot.inspect(|p| *to = *p).is_some()
            }
            Self::Hover { to, left } => {
                if !e.m().nav.is_done() {
                    return false;
                }
                (*to, *left) = e.allay_whim(level);
                to.is_some() || *left > 0
            }
            Self::Shore { to, next } => {
                let here = e.block_pos();
                let busy = e.m().x.target.is_some() || !e.m().nav.is_done();
                if busy || water_source(level, here) {
                    return false;
                }
                let now = level.tick();
                if now < *next {
                    *next = now + 22;
                    return false;
                }
                *next = now + 40;
                let found = shore(level, here, e.pos);
                found.inspect(|p| *to = bottom_center(*p)).is_some()
            }
            Self::Prey { next } => {
                // Prey that died is forgotten.
                if e.m().x.target.is_some() && live_target(e, level).is_none() {
                    e.set_target(level, None, reason::FORGOT_TARGET);
                }
                *next -= 1;
                if *next > 0 || e.m().x.target.is_some() || e.courts(level) {
                    return false;
                }
                *next = reduced(20);
                let prey = if e.kind.name == "minecraft:axolotl" {
                    e.axolotl_prey(level)
                } else {
                    e.nautilus_prey(level)
                };
                if let Some(id) = prey {
                    let why = match level.player(id) {
                        Some(_) => reason::CLOSEST_PLAYER,
                        None => reason::CLOSEST_ENTITY,
                    };
                    e.set_target(level, Some(id), why);
                }
                false
            }
            Self::Fight { .. } => e.may_bite(level),
            Self::Charge { .. } => {
                e.m().x.target.is_some()
                    && live_target(e, level).is_some()
                    && e.charge_rest() == 0
                    && !e.courts(level)
            }
        }
    }

    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Stroll { left, .. } => *left > 0 && !e.m().nav.is_done(),
            Self::Hover { to, left } => *left > 0 && (to.is_none() || !e.m().nav.is_done()),
            Self::Shore { .. } => !e.m().nav.is_done(),
            Self::Prey { .. } => false,
            Self::Fight { lost, .. } => {
                let tired = lost.is_some_and(|at| level.tick().saturating_sub(at) > TIRED);
                !tired && e.may_bite(level)
            }
            Self::Charge { from, .. } => goes_on(e, level, *from),
        }
    }

    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Stroll { speed, to, left } => {
                *left = reduced(150 + e.rng.next_int(100));
                let pace = e.wet_pace(*speed);
                nav::keep_to(e, level, *to, None, pace);
            }
            Self::Hover { to, left } => {
                if let Some(to) = *to {
                    *left = reduced(150 + e.rng.next_int(100));
                    nav::keep_to(e, level, to, None, 1.0);
                }
            }
            Self::Shore { to, .. } => {
                e.m().look.set_look_at(*to);
                nav::keep_to(e, level, *to, None, e.wet_pace(0.15));
            }
            Self::Prey { .. } => {}
            Self::Fight { wait, lost } => (*wait, *lost) = (0, None),
            Self::Charge { way, from } => {
                *from = e.pos;
                let Some(t) = live_target(e, level) else {
                    return;
                };
                *way = (t.pos - e.pos).normalize() * e.charge_speed();
                e.m().nav.stop();
                if goes_on(e, level, *from) {
                    let sound = match e.kind.name {
                        "minecraft:zombie_nautilus" => "minecraft:entity.zombie_nautilus.dash",
                        _ => "minecraft:entity.nautilus.dash",
                    };
                    e.play_sound(sound, 1.0, 1.0, fx);
                }
            }
        }
    }

    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Stroll { .. } | Self::Hover { .. } | Self::Shore { .. } => e.m().nav.stop(),
            Self::Prey { .. } => {}
            Self::Fight { .. } => {
                if let Some(prey) = e.m().x.target {
                    let axolotl = e.id;
                    fx.push(Effect::Game(GameOp::AxolotlSaves { axolotl, prey }));
                }
                e.set_target(level, None, reason::FORGOT_TARGET);
                e.m().x.hunt_rest = HUNT_REST;
                e.m().nav.stop();
            }
            Self::Charge { .. } => e.end_charge(level),
        }
    }

    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Stroll { left, .. } | Self::Hover { left, .. } => *left -= 1,
            Self::Shore { .. } | Self::Prey { .. } => {}
            Self::Fight { wait, lost } => {
                let Some(t) = live_target(e, level) else {
                    return;
                };
                e.m().look.set_look_at(eyes(&t));
                *wait -= 1;
                if within_reach(e, &t) && sees(e, level, &t) {
                    e.m().nav.stop();
                    *lost = None;
                    if *wait <= 0 {
                        *wait = 20;
                        swing_for_attack(e, fx);
                        hit(e, &t, fx);
                    }
                    return;
                }
                let pace = e.wet_pace(0.6);
                if nav::keep_to(e, level, t.pos, Some(t.id), pace) {
                    *lost = None;
                } else {
                    lost.get_or_insert(level.tick());
                }
            }
            Self::Charge { way, .. } => {
                let Some(t) = live_target(e, level) else {
                    return;
                };
                e.face_point(eyes(&t));
                e.vel = *way;
                e.needs_sync = true;
                let Some(victim) = touched(e, level) else {
                    return;
                };
                if e.passengers.contains(&victim.id) {
                    return;
                }
                let power = e.charge_power();
                fx.push(Effect::Game(GameOp::Herd(HerdOp::Ram {
                    goat: e.id,
                    victim: victim.id,
                    damage: e.m().x.attack,
                    power,
                    yaw: e.yaw,
                })));
                e.vel = e.vel.multiply(0.6, 1.0, 0.6);
                e.end_charge(level);
            }
        }
    }
}

fn eyes(t: &NearPlayer) -> Vec3 {
    Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z)
}

// The game deals the hit with the held weapon.
fn hit<P>(e: &mut Entity<P>, t: &NearPlayer, fx: &mut Vec<Effect>) {
    e.sync_gear();
    let damage = e.m().x.attack;
    fx.push(Effect::Game(GameOp::Melee {
        attacker: e.id,
        target: t.id,
        damage,
    }));
}

fn water_source(level: &impl Level, p: [i32; 3]) -> bool {
    let state = level.block(p[0], p[1], p[2]);
    blocks::fluid(state) == Fluid::Water && blocks::fluid_property(state, "source") == Some(1)
}

// The closest water with air above it or else any water close by.
fn shore(level: &impl Level, here: [i32; 3], pos: Vec3) -> Option<[i32; 3]> {
    let range = -WATER_REACH..=WATER_REACH;
    let mut found = Vec::new();
    for x in range.clone() {
        for y in range.clone() {
            for z in range.clone() {
                let p = [here[0] + x, here[1] + y, here[2] + z];
                let water = blocks::block_of_state(level.block(p[0], p[1], p[2]))
                    .is_some_and(|b| b.name == "minecraft:water");
                if (x, z) != (0, 0) && water && water_source(level, p) {
                    found.push((x.abs() + y.abs() + z.abs(), p));
                }
            }
        }
    }
    found.sort_by_key(|(steps, _)| *steps);
    let open = |p: &[i32; 3]| blocks::is_air_state(level.block(p[0], p[1] + 1, p[2]));
    let far = |p: &[i32; 3]| {
        let middle = Vec3::from_array(p.map(|c| f64::from(c) + 0.5));
        middle.distance_sqr(pos) >= 1.5 * 1.5
    };
    let mut blocks = found.into_iter().map(|(_, p)| p);
    let first = blocks.clone().find(far);
    blocks.find(open).or(first)
}

// True while a charge goes on.
fn goes_on<P>(e: &mut Entity<P>, level: &impl Level, from: Vec3) -> bool {
    if e.nautilus_tame() || e.charge_rest() > 0 {
        return false;
    }
    live_target(e, level).is_some_and(|t| {
        from.distance_sqr(e.pos) < CHARGE_LENGTH * CHARGE_LENGTH
            && t.pos.distance_sqr(e.pos) < CHARGE_SIGHT * CHARGE_SIGHT
            && sees(e, level, &t)
    })
}

// The first living entity a charging nautilus touches.
fn touched<P>(e: &Entity<P>, level: &impl Level) -> Option<NearEntity> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox(), &mut near);
    near.retain(|n| {
        n.id != e.id && n.alive && n.bbox().intersects(&e.bbox()) && may_fight(e, level, n.id)
    });
    near.into_iter().next()
}

impl<P> Entity<P> {
    /// True while it heads for a mate.
    pub(super) fn courts(&mut self, level: &impl Level) -> bool {
        self.m().x.love > 0 && mate_near(self, level, 8.0).is_some()
    }

    // True while an axolotl has prey it may go for.
    fn may_bite(&mut self, level: &impl Level) -> bool {
        let prey = live_target(self, level);
        prey.is_some_and(|t| may_fight(self, level, t.id)) && !self.courts(level)
    }

    // Turns the whole body to a point at once.
    fn face_point(&mut self, at: Vec3) {
        let way = at - self.pos - Vec3::new(0.0, self.eye_height(), 0.0);
        let flat = way.horizontal_distance_sqr().sqrt();
        self.pitch = -(way.y.atan2(flat) * 57.2957763671875) as f32;
        self.yaw = (way.z.atan2(way.x) * 57.2957763671875) as f32 - 90.0;
    }

    // The closest living things that a filter lets through.
    fn around(&self, level: &impl Level, keep: impl Fn(&NearEntity) -> bool) -> Vec<NearEntity> {
        let range = self.mob_attribute("follow_range").map_or(16.0, |(_, v)| v);
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(range, range, range), &mut near);
        near.retain(|n| n.id != self.id && n.alive && keep(n));
        let far = |n: &NearEntity| n.pos.distance_sqr(self.pos);
        near.sort_by(|a, b| far(a).total_cmp(&far(b)));
        near
    }

    // What an axolotl goes for.
    fn axolotl_prey(&mut self, level: &impl Level) -> Option<i32> {
        let rests = self.m().x.hunt_rest > 0;
        let hated = |n: &NearEntity| {
            in_entity_tag(n.kind, "minecraft:axolotl_always_hostiles")
                || !rests && in_entity_tag(n.kind, "minecraft:axolotl_hunt_targets")
        };
        let close = |n: &NearEntity| n.pos.distance_sqr(self.pos) <= 64.0;
        self.around(level, |n| close(n) && hated(n) && level.in_water(n.id))
            .into_iter()
            .find(|n| self.sees_prey(level, n.id))
            .map(|n| n.id)
    }

    fn sees_prey(&self, level: &impl Level, id: i32) -> bool {
        living(level, id).is_some_and(|t| sees(self, level, &t)) && may_fight(self, level, id)
    }

    // Whom a nautilus goes for.
    fn nautilus_prey(&mut self, level: &impl Level) -> Option<i32> {
        if !self.in_water || self.is_young() || self.nautilus_tame() {
            return None;
        }
        let now = level.tick();
        let grudge = self.m().last_hurt_by;
        let grudge = grudge.filter(|(_, at)| now.saturating_sub(*at) < 400);
        let inside = |n: &NearEntity| level.border_holds(&n.bbox());
        if let Some((id, _)) = grudge
            && level.in_water(id)
            && level.entity(id).is_none_or(|n| inside(&n))
            && may_fight(self, level, id)
        {
            return Some(id);
        }
        if !self.nautilus_hunts() || self.rng.next_float() < 0.5 {
            return None;
        }
        let hated = |n: &NearEntity| in_entity_tag(n.kind, "minecraft:nautilus_hostiles");
        self.around(level, |n| hated(n) && level.in_water(n.id) && inside(n))
            .into_iter()
            .find(|n| living(level, n.id).is_some_and(|t| sees(self, level, &t)))
            .map(|n| n.id)
    }

    fn charge_speed(&self) -> f64 {
        if self.kind.name == "minecraft:zombie_nautilus" {
            0.5
        } else {
            0.6000000238418579
        }
    }

    // The push of a charge.
    fn charge_power(&mut self) -> f32 {
        let boost = self.mob_effect_level("speed") - self.mob_effect_level("slowness");
        let pace = self.charge_speed() * self.m().movement_speed();
        (pace.clamp(0.2, 2.0) as f32 + 0.25 * boost as f32) * 2.0
    }

    fn end_charge(&mut self, level: &impl Level) {
        self.rest_from_charge(CHARGE_REST);
        self.set_target(level, None, reason::FORGOT_TARGET);
    }

    /// A far place in one line of water.
    pub(super) fn swim_target(&mut self, level: &impl Level) -> Option<Vec3> {
        let mut last: Option<Vec3> = None;
        for (h, v) in TIERS {
            let next = match last {
                None => self.swim_place(level, h, v),
                Some(p) => {
                    let way = (p - self.pos).normalize();
                    let (h, v) = (f64::from(h), f64::from(v));
                    Some(self.pos + way.multiply(h, v, h))
                }
            };
            let outside = |p: [i32; 3]| {
                self.nautilus_restricted(f64::from(h)) && !self.nautilus_within_home(p)
            };
            let fluid = |p: [i32; 3]| blocks::fluid(level.block(p[0], p[1], p[2])) != Fluid::None;
            let next = next.filter(|p| {
                let p = containing(p.to_array());
                fluid(p) && !outside(p)
            });
            if next.is_none() {
                return last;
            }
            last = next;
        }
        last
    }

    /// A random place in the water around.
    pub(super) fn swim_place(&mut self, level: &impl Level, h: i32, v: i32) -> Option<Vec3> {
        for _ in 0..=10 {
            let p = self.best_block(level, h, v)?;
            let state = level.block(p[0], p[1], p[2]);
            if blocks::fluid(state) == Fluid::Water && !nav::blocked(state) {
                return Some(bottom_center(p));
            }
        }
        None
    }

    // The block it likes best out of ten tries.
    fn best_block(&mut self, level: &impl Level, h: i32, v: i32) -> Option<[i32; 3]> {
        let (low, high) = y_range(self.dim);
        let limited = self.nautilus_restricted(f64::from(h));
        let home = self.nautilus_home().filter(|_| h > 1);
        let mut best = (f64::NEG_INFINITY, None);
        for _ in 0..10 {
            let d = random_pos::direction(&mut self.rng, h, v).map(f64::from);
            let mut at = self.pos + Vec3::from_array(d);
            if let Some((c, _)) = home {
                // Half of the steps lead back to its home.
                let half = f64::from(h) / 2.0;
                let mut pull = |at: f64, to: i32| {
                    let by = self.rng.next_double() * half;
                    if at > f64::from(to) { -by } else { by }
                };
                at.x += pull(self.pos.x, c[0]);
                at.z += pull(self.pos.z, c[2]);
            }
            let p = containing(at.to_array());
            let fits = (low..=high).contains(&p[1])
                && (!limited || self.nautilus_within_home(p))
                && nav::stable(self, level, p)
                && !nav::has_malus(self, level, p);
            let value = random_pos::walk_value(self, level, p);
            if fits && value > best.0 {
                best = (value, Some(p));
            }
        }
        best.1
    }

    /// The point it looks at right now.
    pub(super) fn looked_at(&self) -> Option<Vec3> {
        let look = &self.mob()?.look;
        (look.cooldown > 0).then_some(look.wanted)
    }

    /// Draws one of some weighted parts and removes it.
    pub(super) fn draw_part<T>(&mut self, parts: &mut Vec<(i32, T)>) -> T {
        let all: i32 = parts.iter().map(|p| p.0).sum();
        let mut roll = self.rng.next_int(all);
        let at = parts.iter().position(|p| {
            roll -= p.0;
            roll < 0
        });
        parts.remove(at.unwrap_or(0)).1
    }

    // Where an allay flies next or how long it rests.
    fn allay_whim(&mut self, level: &impl Level) -> (Option<Vec3>, i32) {
        let looks = self.looked_at();
        // Two parts fly on and two go to what it looks at and one rests.
        let mut parts = vec![(2, 0), (2, 1), (1, 2)];
        while !parts.is_empty() {
            let found = match self.draw_part(&mut parts) {
                0 => {
                    let way = mth::view_vector(self.yaw, self.pitch);
                    flutter::air_ahead(self, level, way, (10, 7, -2), random_pos::HALF_PI)
                }
                1 => looks.filter(|p| p.distance_sqr(self.pos) > 9.0),
                _ => return (None, reduced(30 + self.rng.next_int(31))),
            };
            if found.is_some() {
                return (found, 0);
            }
        }
        (None, 0)
    }
}

#[cfg(test)]
#[path = "swim_tests.rs"]
mod tests;
