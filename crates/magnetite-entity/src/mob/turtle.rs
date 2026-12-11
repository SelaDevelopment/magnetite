// Turtle home beach, eggs and the trip home, like vanilla Turtle and its goals.

use super::control::{Op, rotlerp};
use super::nav;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::gameevent::{GameEvent, center, containing};
use crate::math::{Vec3, mth};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::turtle::{HAS_EGG, LAYING_EGG};
use magnetite_protocol::types::MetaValue;

/// Sea level the travel goal keeps under, the one the block side uses.
const SEA_LEVEL: i32 = 63;

/// Sound source of blocks.
const BLOCKS: i32 = 4;

/// Home beach and travel of a turtle, like the vanilla Turtle fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Home {
    /// Beach block where it hatched or spawned.
    pub pos: [i32; 3],
    /// Heading home to lay eggs or after wandering off.
    pub going_home: bool,
    /// Ticks spent digging, zero when not laying.
    pub lay_counter: i32,
    /// Far block a travelling turtle swims toward.
    pub travel: Option<[i32; 3]>,
    /// A baby that just grew up and still owes its scute.
    pub grew_up: bool,
}

impl Home {
    pub(crate) fn at(pos: Vec3) -> Self {
        Self {
            pos: containing(pos.to_array()),
            going_home: false,
            lay_counter: 0,
            travel: None,
            grew_up: false,
        }
    }
}

// Goal ticks are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

// Vanilla closerToCenterThan, the block center lies within a distance.
fn near_center(p: [i32; 3], to: Vec3, dist: f64) -> bool {
    Vec3::from_array(center(p)).distance_sqr(to) < dist * dist
}

fn is_block(state: u32, name: &str) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name == name)
}

fn is_sand(level: &impl Level, p: [i32; 3]) -> bool {
    super::control::in_block_tag(level.block(p[0], p[1], p[2]), "minecraft:sand")
}

// Vanilla TurtleEggBlock onSand, the block below is sand.
fn on_sand(level: &impl Level, p: [i32; 3]) -> bool {
    is_sand(level, [p[0], p[1] - 1, p[2]])
}

/// Walking to a block, like vanilla MoveToBlockGoal.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MoveToBlock {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    target: [i32; 3],
    reached: bool,
}

/// The turtle goals, like the vanilla Turtle inner goal classes.
pub(crate) enum TurtleGoal {
    /// Lays eggs on sand near home.
    LayEgg(MoveToBlock),
    /// Heads for nearby water.
    GoToWater(MoveToBlock),
    /// Walks back to the home beach.
    GoHome {
        /// No way home was found.
        stuck: bool,
        /// Ticks spent close to home.
        close_ticks: i32,
    },
    /// Swims toward a far point.
    Travel {
        /// No way on was found.
        stuck: bool,
    },
}

impl TurtleGoal {
    pub(crate) fn lay_egg() -> Self {
        TurtleGoal::LayEgg(MoveToBlock::default())
    }

    pub(crate) fn go_to_water() -> Self {
        TurtleGoal::GoToWater(MoveToBlock::default())
    }

    pub(crate) fn go_home() -> Self {
        TurtleGoal::GoHome {
            stuck: false,
            close_ticks: 0,
        }
    }

    pub(crate) fn travel() -> Self {
        TurtleGoal::Travel { stuck: false }
    }

    /// Move to block goals tick every tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, TurtleGoal::LayEgg(_) | TurtleGoal::GoToWater(_))
    }
}

// Search range, vertical start and recalculation period of a move to block goal.
fn search(g: &TurtleGoal) -> (i32, i32, i32) {
    match g {
        TurtleGoal::GoToWater(_) => (24, -1, 160),
        _ => (16, 0, 40),
    }
}

fn valid_target(g: &TurtleGoal, level: &impl Level, p: [i32; 3]) -> bool {
    match g {
        TurtleGoal::LayEgg(_) => {
            blocks::is_air_state(level.block(p[0], p[1] + 1, p[2])) && is_sand(level, p)
        }
        _ => is_block(level.block(p[0], p[1], p[2]), "minecraft:water"),
    }
}

// Vanilla findNearestBlock, rings outward one layer at a time.
fn find_block<P>(e: &Entity<P>, g: &TurtleGoal, level: &impl Level) -> Option<[i32; 3]> {
    let (range, v_start, _) = search(g);
    let m = containing(e.pos.to_array());
    let mut y = v_start;
    while y <= 1 {
        for r in 0..range {
            let mut x = 0;
            while x <= r {
                let mut z = if x < r && x > -r { r } else { 0 };
                while z <= r {
                    let p = [m[0] + x, m[1] + y - 1, m[2] + z];
                    if valid_target(g, level, p) {
                        return Some(p);
                    }
                    z = if z > 0 { -z } else { 1 - z };
                }
                x = if x > 0 { -x } else { 1 - x };
            }
        }
        y = if y > 0 { -y } else { 1 - y };
    }
    None
}

// Vanilla generateRandomDirectionWithinRadians around a direction.
fn direction_within<P>(
    e: &mut Entity<P>,
    h: i32,
    v: i32,
    dir: Vec3,
    max_rad: f64,
) -> Option<[i32; 3]> {
    let mid = dir.z.atan2(dir.x) - 1.5707963705062866;
    let rad = mid + (2.0 * e.rng.next_float() - 1.0) as f64 * max_rad;
    let dist = e.rng.next_double().sqrt() * h as f64 * std::f32::consts::SQRT_2 as f64;
    let (xt, zt) = (-dist * rad.sin(), dist * rad.cos());
    if xt.abs() > h as f64 || zt.abs() > h as f64 {
        return None;
    }
    let yt = e.rng.next_int(2 * v + 1) - v;
    Some([mth::floor(xt), yt, mth::floor(zt)])
}

// Path cost a turtle sees in a block, water and danger, like vanilla hasMalus for turtles.
fn has_malus(level: &impl Level, p: [i32; 3]) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    !blocks::collision_boxes(s).is_empty()
        || blocks::fluid(s) == Fluid::Lava
        || blocks::block_of_state(s).is_some_and(|b| {
            matches!(
                b.name,
                "minecraft:fire" | "minecraft:soul_fire" | "minecraft:cactus"
            )
        })
}

// Vanilla Turtle getWalkTargetValue, water away from home, then sand, then light.
fn walk_value(going_home: bool, level: &impl Level, p: [i32; 3]) -> f64 {
    if !going_home && blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Water {
        return 10.0;
    }
    if on_sand(level, p) {
        return 10.0;
    }
    let v = level.light_at(p[0], p[1], p[2]) as f32 / 15.0;
    (v / (4.0 - 3.0 * v) - 0.5) as f64
}

// Vanilla DefaultRandomPos getPosTowards with the turtle navigation rules.
fn pos_towards<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    h: i32,
    v: i32,
    to: Vec3,
    max_rad: f64,
) -> Option<Vec3> {
    let dir = to - e.pos;
    let (going_home, travelling) = e
        .home_state()
        .map_or((false, false), |h| (h.going_home, h.travel.is_some()));
    let mut best: Option<([i32; 3], f64)> = None;
    for _ in 0..10 {
        let Some(d) = direction_within(e, h, v, dir, max_rad) else {
            continue;
        };
        let p = [
            mth::floor(d[0] as f64 + e.pos.x),
            mth::floor(d[1] as f64 + e.pos.y),
            mth::floor(d[2] as f64 + e.pos.z),
        ];
        let (min_y, max_y) = magnetite_data::dims::y_range(e.dim);
        if p[1] < min_y || p[1] > max_y {
            continue;
        }
        // A travelling turtle stops only in water, else on anything but air.
        let stable = if travelling {
            is_block(level.block(p[0], p[1], p[2]), "minecraft:water")
        } else {
            !blocks::is_air_state(level.block(p[0], p[1] - 1, p[2]))
        };
        if !stable || has_malus(level, p) {
            continue;
        }
        let w = walk_value(going_home, level, p);
        if best.is_none_or(|(_, bw)| w > bw) {
            best = Some((p, w));
        }
    }
    best.map(|(p, _)| Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5))
}

fn bottom_center(p: [i32; 3]) -> Vec3 {
    Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5)
}

impl<P> Entity<P> {
    /// True for a turtle carrying eggs.
    pub fn has_egg(&self) -> bool {
        self.kind.name == "minecraft:turtle"
            && matches!(self.meta.get(HAS_EGG.index), Some(MetaValue::Boolean(true)))
    }

    /// Sets whether a turtle carries eggs.
    pub fn set_has_egg(&mut self, on: bool) {
        self.meta.set(HAS_EGG.index, MetaValue::Boolean(on));
    }

    fn laying_egg(&self) -> bool {
        matches!(
            self.meta.get(LAYING_EGG.index),
            Some(MetaValue::Boolean(true))
        )
    }

    fn set_laying_egg(&mut self, on: bool) {
        if let Some(h) = self.home_mut() {
            h.lay_counter = i32::from(on);
        }
        self.meta.set(LAYING_EGG.index, MetaValue::Boolean(on));
    }

    /// A bred turtle carries eggs home instead of having a baby, like vanilla TurtleBreedGoal.
    pub fn turtle_bred(&mut self) {
        self.set_has_egg(true);
    }

    /// True when a turtle may stroll on land, like vanilla TurtleRandomStrollGoal.
    pub(crate) fn turtle_may_stroll(&self) -> bool {
        !self.in_water && !self.home_state().is_some_and(|h| h.going_home) && !self.has_egg()
    }

    /// A turtle that grew up owes a scute, like vanilla Turtle ageBoundaryReached.
    pub(crate) fn turtle_age_boundary(&mut self) {
        let adult = self.mob().is_some_and(|m| m.x.age >= 0);
        if let Some(h) = self.home_mut() {
            h.grew_up = adult;
        }
    }

    // Drops the scute a turtle owes when mobs drop loot, from the turtle grow gift table.
    pub(crate) fn turtle_grow_drop(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.turtle_scute_now(level.mob_drops(), fx);
    }

    /// Drops the scute a turtle owes at once, as when feeding grew it up, like ageBoundaryReached.
    pub fn turtle_scute_now(&mut self, mob_drops: bool, fx: &mut Vec<Effect>) {
        let owed = self
            .home_mut()
            .is_some_and(|h| std::mem::take(&mut h.grew_up));
        if owed && mob_drops {
            self.drop_loot_table("gameplay/turtle_grow", fx);
        }
    }

    /// True when a swimming turtle sinks, like the end of vanilla Turtle travelInWater.
    pub(crate) fn turtle_sinks(&self) -> bool {
        let near_home = self
            .home_state()
            .is_some_and(|h| h.going_home && near_center(h.pos, self.pos, 20.0));
        self.mob().is_some_and(|m| m.x.target.is_none()) && !near_home
    }

    // Digging dust while laying eggs on sand, like the end of vanilla Turtle aiStep.
    pub(crate) fn turtle_digging(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let counter = self.home_state().map_or(0, |h| h.lay_counter);
        if !self.is_alive() || !self.laying_egg() || counter < 1 || counter % 5 != 0 {
            return;
        }
        let p = containing(self.pos.to_array());
        if on_sand(level, p) {
            let below = level.block(p[0], p[1] - 1, p[2]);
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: 2001,
                pos: p,
                data: below as i32,
            }));
            self.game_event(GameEvent::EntityAction, fx);
        }
    }
}

fn set_speed<P>(e: &mut Entity<P>, speed: f32) {
    let m = e.m();
    m.speed = speed;
    m.zza = speed;
}

/// Turtle steering, slow ashore and swimming up and down, like vanilla TurtleMoveControl.
pub(crate) fn move_tick<P>(e: &mut Entity<P>) {
    let far = e
        .home_state()
        .is_none_or(|h| !near_center(h.pos, e.pos, 16.0));
    let baby = e.m().x.age < 0;
    let mut speed = e.m().speed;
    if e.in_water {
        e.vel.y += 0.005;
        if far {
            speed = (speed / 2.0).max(0.08);
        }
        if baby {
            speed = (speed / 3.0).max(0.06);
        }
    } else if e.on_ground {
        speed = (speed / 2.0).max(0.06);
    }
    set_speed(e, speed);
    let ctl = e.m().move_ctl.clone();
    if ctl.op != Op::MoveTo || e.m().nav.is_done() {
        set_speed(e, 0.0);
        return;
    }
    let d = ctl.wanted - e.pos;
    let dist = d.length();
    if dist < 9.999999747378752e-6 {
        set_speed(e, 0.0);
        return;
    }
    let yd = d.y / dist;
    let turn = (d.z.atan2(d.x) * 57.2957763671875) as f32 - 90.0;
    e.yaw = rotlerp(e.yaw, turn, 90.0);
    e.body_yaw = e.yaw;
    let wanted = (ctl.speed_mod * e.m().movement_speed()) as f32;
    let speed = speed + 0.125 * (wanted - speed);
    set_speed(e, speed);
    e.vel.y += f64::from(speed) * yd * 0.1;
}

/// Vanilla canUse of a turtle goal.
pub(crate) fn can_use<P>(g: &mut TurtleGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    let baby = e.m().x.age < 0;
    let egg = e.has_egg();
    let Some(home) = e.home_state().copied() else {
        return false;
    };
    let ready = match g {
        TurtleGoal::LayEgg(_) => egg && near_center(home.pos, e.pos, 9.0),
        TurtleGoal::GoToWater(_) => baby && !e.in_water || !home.going_home && !e.in_water && !egg,
        TurtleGoal::GoHome { .. } => {
            return !baby
                && (egg
                    || e.rng.next_int(reduced(700)) == 0 && !near_center(home.pos, e.pos, 64.0));
        }
        TurtleGoal::Travel { .. } => return !home.going_home && !egg && e.in_water,
    };
    if !ready {
        return false;
    }
    // Vanilla MoveToBlockGoal canUse, a search every ten to twenty seconds.
    let next = match g {
        TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) => m.next_start,
        _ => 0,
    };
    if next > 0 {
        if let TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) = g {
            m.next_start -= 1;
        }
        return false;
    }
    let wait = reduced(200 + e.rng.next_int(200));
    let found = find_block(e, g, level);
    if let TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) = g {
        m.next_start = wait;
        if let Some(p) = found {
            m.target = p;
        }
    }
    found.is_some()
}

/// Vanilla canContinueToUse of a turtle goal.
pub(crate) fn can_continue<P>(g: &mut TurtleGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    let egg = e.has_egg();
    let love = e.m().x.love > 0;
    let walking = !e.m().nav.is_done();
    let Some(home) = e.home_state().copied() else {
        return false;
    };
    let target = match g {
        TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) => Some(m.target),
        _ => None,
    };
    let valid = target.is_some_and(|t| valid_target(g, level, t));
    match g {
        TurtleGoal::LayEgg(m) => {
            m.try_ticks >= -m.max_stay
                && m.try_ticks <= 1200
                && valid
                && egg
                && near_center(home.pos, e.pos, 9.0)
        }
        TurtleGoal::GoToWater(m) => !e.in_water && m.try_ticks <= 1200 && valid,
        TurtleGoal::GoHome { stuck, close_ticks } => {
            !near_center(home.pos, e.pos, 7.0) && !*stuck && *close_ticks <= reduced(600)
        }
        TurtleGoal::Travel { stuck } => walking && !*stuck && !home.going_home && !love && !egg,
    }
}

/// Vanilla start of a turtle goal.
pub(crate) fn start<P>(g: &mut TurtleGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) => {
            let t = m.target;
            nav::move_to(e, level, bottom_center([t[0], t[1] + 1, t[2]]), 1.0);
            m.try_ticks = 0;
            let inner = e.rng.next_int(1200) + 1200;
            m.max_stay = e.rng.next_int(inner) + 1200;
        }
        TurtleGoal::GoHome { stuck, close_ticks } => {
            if let Some(h) = e.home_mut() {
                h.going_home = true;
            }
            *stuck = false;
            *close_ticks = 0;
        }
        TurtleGoal::Travel { stuck } => {
            let xt = e.rng.next_int(1025) - 512;
            let mut yt = e.rng.next_int(9) - 4;
            let zt = e.rng.next_int(1025) - 512;
            if yt as f64 + e.pos.y > (SEA_LEVEL - 1) as f64 {
                yt = 0;
            }
            let to = containing([
                xt as f64 + e.pos.x,
                yt as f64 + e.pos.y,
                zt as f64 + e.pos.z,
            ]);
            if let Some(h) = e.home_mut() {
                h.travel = Some(to);
            }
            *stuck = false;
        }
    }
}

/// Vanilla stop of a turtle goal.
pub(crate) fn stop<P>(g: &mut TurtleGoal, e: &mut Entity<P>) {
    match g {
        TurtleGoal::GoHome { .. } => {
            if let Some(h) = e.home_mut() {
                h.going_home = false;
            }
        }
        TurtleGoal::Travel { .. } => {
            if let Some(h) = e.home_mut() {
                h.travel = None;
            }
        }
        _ => {}
    }
}

/// Vanilla tick of a turtle goal.
pub(crate) fn tick<P>(
    g: &mut TurtleGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    let recalc = search(g).2;
    match g {
        TurtleGoal::LayEgg(m) | TurtleGoal::GoToWater(m) => {
            let t = m.target;
            let above = [t[0], t[1] + 1, t[2]];
            if !near_center(above, e.pos, 1.0) {
                m.reached = false;
                m.try_ticks += 1;
                if m.try_ticks % recalc == 0 {
                    nav::move_to(e, level, bottom_center(above), 1.0);
                }
            } else {
                m.reached = true;
                m.try_ticks -= 1;
            }
        }
        TurtleGoal::GoHome { stuck, close_ticks } => {
            let Some(home) = e.home_state().map(|h| h.pos) else {
                return;
            };
            let close = near_center(home, e.pos, 16.0);
            if close {
                *close_ticks += 1;
            }
            if e.m().nav.is_done() {
                let to = bottom_center(home);
                let mut next = pos_towards(e, level, 16, 3, to, 0.3141592741012573)
                    .or_else(|| pos_towards(e, level, 8, 7, to, 1.5707963705062866));
                if let Some(n) = next {
                    let b = containing(n.to_array());
                    if !close && !is_block(level.block(b[0], b[1], b[2]), "minecraft:water") {
                        next = pos_towards(e, level, 16, 5, to, 1.5707963705062866);
                    }
                }
                match next {
                    Some(n) => {
                        nav::move_to(e, level, n, 1.0);
                    }
                    None => *stuck = true,
                }
            }
        }
        TurtleGoal::Travel { stuck } => {
            let Some(to) = e.home_state().and_then(|h| h.travel) else {
                *stuck = true;
                return;
            };
            if e.m().nav.is_done() {
                let to = bottom_center(to);
                let next = pos_towards(e, level, 16, 3, to, 0.3141592741012573)
                    .or_else(|| pos_towards(e, level, 8, 7, to, 1.5707963705062866));
                match next {
                    Some(n) => {
                        nav::move_to(e, level, n, 1.0);
                    }
                    None => *stuck = true,
                }
            }
        }
    }
    if let TurtleGoal::LayEgg(m) = g {
        lay_egg_tick(*m, e, level, fx);
    }
}

// Vanilla TurtleLayEggGoal tick after the walk, digging then laying the eggs.
fn lay_egg_tick<P>(m: MoveToBlock, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    if e.in_water || !m.reached {
        return;
    }
    let counter = e.home_state().map_or(0, |h| h.lay_counter);
    if counter < 1 {
        e.set_laying_egg(true);
    } else if counter > 200 {
        let at = containing(e.pos.to_array());
        let pitch = 0.9 + e.rng.next_float() * 0.2;
        let seed = e.rng.next_long();
        let egg = [m.target[0], m.target[1] + 1, m.target[2]];
        let eggs = e.rng.next_int(4) + 1;
        let state = blocks::by_name("turtle_egg")
            .and_then(|b| b.state_with(&[("eggs", &eggs.to_string()), ("hatch", "0")]));
        // Like Paper, a turtle needs leave to lay, and without it lays nothing and makes no sound.
        let who = crate::entity_events::Who::of(e);
        let allowed = state.filter(|&s| !crate::entity_events::change_block(who, egg, s));
        if allowed.is_some()
            && let Some(packet) = crate::sound::sound_packet(
                "minecraft:entity.turtle.lay_egg",
                BLOCKS,
                Vec3::from_array(center(at)),
                0.3,
                pitch,
                seed,
            )
        {
            fx.push(Effect::Sound {
                pos: Vec3::from_array(center(at)),
                packet,
            });
        }
        if let Some(state) = allowed {
            let from = level.block(egg[0], egg[1], egg[2]);
            fx.push(Effect::Game(GameOp::SetBlock {
                pos: egg,
                from,
                to: state,
            }));
            e.game_event_at(GameEvent::BlockPlace, center(egg), Some(state), fx);
        }
        e.set_has_egg(false);
        e.set_laying_egg(false);
        e.m().x.love = 600;
    }
    if e.laying_egg()
        && let Some(h) = e.home_mut()
    {
        h.lay_counter += 1;
    }
}
