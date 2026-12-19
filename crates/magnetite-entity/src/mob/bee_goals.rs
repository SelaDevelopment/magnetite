// What a calm bee does between its hive and its flowers.

use super::bee::{attracts_bees, burns, is_hive, nearest};
use super::control::in_block_tag;
use super::flutter;
use super::goals::reduced;
use super::grief::{Grief, prop, with_prop};
use super::nav;
use crate::Gone;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::entity_events::{Who, change_block};
use crate::gameevent::{GameEvent, center, containing};
use crate::math::{Rng, Vec3, mth};
use magnetite_data::blocks;

/// Blocks to a hive or a flower a bee gives up.
const TOO_FAR: i32 = 48;
/// Ticks a bee waits after a plugin kept it out of a hive.
const BARRED: i32 = 400;
/// Ticks without nectar after which a bee goes home.
const TIRED: i32 = 3600;
/// Ticks without nectar after which a bee goes back to its flower.
const HUNGRY: i32 = 600;
/// Ticks between two searches for a hive and after a visit to a flower.
const PAUSE: i32 = 200;
/// Ticks a bee flies to one place.
const TRAVEL: i32 = 2400;
/// Tries on the same way before a bee gives up its hive.
const STUCK: i32 = 60;
/// Ticks at a flower that fill a bee with nectar.
const FILLED: i32 = 400;
/// Ticks a bee spends on one flower at most.
const VISIT: i32 = 600;
/// Speed around a flower.
const HOVER: f64 = 0.3499999940395355;
/// Crops a bee grows with one load of nectar.
const CROPS: i32 = 10;
/// How far a bee turns from a place it flies toward.
const ASIDE: f64 = 0.3141592741012573;

/// A check from time to time.
#[derive(Debug, Clone, Default)]
pub(crate) struct Check {
    // Ticks between two checks.
    every: i64,
    last: i64,
}

impl Check {
    fn due(&mut self, rng: &mut Rng, now: i64) -> bool {
        if self.every == 0 {
            self.every = i64::from(20 + rng.next_int(21));
            self.last = -1;
        }
        now > self.last + self.every
    }
}

/// A visit to a flower.
#[derive(Debug, Clone, Default)]
pub(crate) struct Visit {
    ticks: i32,
    // Ticks close to the flower.
    good: i32,
    last_sound: i32,
    hover: Option<Vec3>,
    // Flowers out of reach and until when.
    closed: Vec<([i32; 3], i64)>,
}

/// The flight to a hive.
#[derive(Debug, Clone, Default)]
pub(crate) struct Trip {
    ticks: i32,
    stuck: i32,
    path: Vec<[i32; 3]>,
}

/// Goals of a bee.
#[derive(Debug, Clone)]
pub(crate) enum BeeGoal {
    /// Goes into its hive.
    EnterHive,
    /// Forgets a hive that is gone.
    CheckHive(Check),
    /// Forgets a flower that is gone.
    CheckFlower(Check),
    /// Collects nectar.
    Pollinate(Visit),
    /// Looks for a hive with space.
    FindHive,
    /// Flies to its hive.
    GoHome(Trip),
    /// Flies back to the flower it knows.
    GoToFlower {
        /// Goal ticks on the way.
        ticks: i32,
    },
    /// Grows the crops below.
    GrowCrops,
    /// Flies around.
    Wander,
}

impl BeeGoal {
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::EnterHive => "bee_enter_hive",
            Self::CheckHive(_) => "bee_validate_hive",
            Self::CheckFlower(_) => "bee_validate_flower",
            Self::Pollinate(_) => "bee_pollinate",
            Self::FindHive => "bee_locate_hive",
            Self::GoHome(_) => "bee_go_to_hive",
            Self::GoToFlower { .. } => "bee_go_to_known_flower",
            Self::GrowCrops => "bee_grow_crop",
            Self::Wander => "bee_wander",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::EnterHive => "BeeEnterHiveGoal",
            Self::CheckHive(_) => "ValidateHiveGoal",
            Self::CheckFlower(_) => "ValidateFlowerGoal",
            Self::Pollinate(_) => "BeePollinateGoal",
            Self::FindHive => "BeeLocateHiveGoal",
            Self::GoHome(_) => "BeeGoToHiveGoal",
            Self::GoToFlower { .. } => "BeeGoToKnownFlowerGoal",
            Self::GrowCrops => "BeeGrowCropGoal",
            Self::Wander => "BeeWanderGoal",
        }
    }

    /// True for a goal that runs on every tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(self, Self::Pollinate(_))
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if let Self::Wander = self {
            return e.m().nav.is_done() && e.rng.next_int(10) == 0;
        }
        if e.raging(level) {
            return false;
        }
        match self {
            Self::EnterHive => at_open_hive(e, level),
            Self::CheckHive(c) | Self::CheckFlower(c) => c.due(&mut e.rng, level.game_time()),
            Self::Pollinate(v) => {
                if e.bee_state().flower_wait > 0 || e.bee_state().nectar() || level.raining() {
                    return false;
                }
                let found = find_flower(e, level, &mut v.closed);
                match found {
                    Some(_) => e.bee_state().flower = found,
                    None => e.bee_flower_pause(),
                }
                found.is_some()
            }
            Self::FindHive => {
                let st = e.bee_state();
                st.hive_wait == 0 && st.hive.is_none() && wants_home(e, level)
            }
            Self::GoHome(_) => may_go_home(e, level),
            Self::GoToFlower { .. } => {
                if e.mob_home().is_some() {
                    return false;
                }
                let st = e.bee_state();
                let known = st.flower.filter(|_| st.dry() > HUNGRY);
                known.is_some_and(|f| !closer(e, f, 2))
            }
            Self::GrowCrops => {
                e.bee_state().crops() < CROPS
                    && e.rng.next_float() >= 0.3
                    && e.bee_state().nectar()
                    && hive_valid(e, level)
            }
            Self::Wander => false,
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Wander => !e.m().nav.is_done(),
            Self::GoHome(_) | Self::GoToFlower { .. } | Self::GrowCrops => self.can_use(e, level),
            Self::Pollinate(v) => {
                let st = e.bee_state();
                if !st.pollinating || st.flower.is_none() || level.raining() || e.raging(level) {
                    return false;
                }
                v.good <= FILLED || e.rng.next_float() < 0.2
            }
            _ => false,
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::EnterHive => enter_hive(e, level, fx),
            Self::CheckHive(c) => {
                c.last = level.game_time();
                let seen = e.bee_state().hive.is_some_and(|h| level.in_view(h));
                if seen && !hive_valid(e, level) {
                    drop_hive(e);
                }
            }
            Self::CheckFlower(c) => {
                c.last = level.game_time();
                let gone =
                    |f: [i32; 3]| level.in_view(f) && !attracts_bees(level.block(f[0], f[1], f[2]));
                if e.bee_state().flower.is_some_and(gone) {
                    drop_flower(e);
                }
            }
            Self::Pollinate(v) => {
                (v.ticks, v.good, v.last_sound) = (0, 0, 0);
                e.m().nav.stop();
                let st = e.bee_state();
                st.pollinating = true;
                st.set_dry(0);
            }
            Self::FindHive => find_hive(e, level),
            Self::GoHome(t) => (t.ticks, t.stuck) = (0, 0),
            Self::GoToFlower { ticks } => *ticks = 0,
            Self::GrowCrops => {}
            Self::Wander => {
                let way = wander_way(e, level);
                if let Some(to) = flutter::bee_spot(e, level, way) {
                    nav::move_near(e, level, containing(to.to_array()), 1, 1.0);
                }
            }
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        match self {
            Self::Pollinate(v) => {
                if v.good > FILLED {
                    e.set_bee_nectar(true);
                }
                let st = e.bee_state();
                st.pollinating = false;
                st.flower_wait = PAUSE;
                e.m().nav.stop();
            }
            Self::GoHome(_) | Self::GoToFlower { .. } => {
                let nav = &mut e.m().nav;
                nav.stop();
                nav.effort = 1.0;
            }
            _ => {}
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Pollinate(v) => pollinate(v, e, fx),
            Self::GoHome(t) => go_home(t, e, level),
            Self::GoToFlower { ticks } => {
                let Some(f) = e.bee_state().flower else {
                    return;
                };
                *ticks += 1;
                if *ticks > reduced(TRAVEL) {
                    drop_flower(e);
                } else if e.m().nav.is_done() {
                    if closer(e, f, TOO_FAR) {
                        fly_toward(e, level, f);
                    } else {
                        drop_flower(e);
                    }
                }
            }
            Self::GrowCrops if e.rng.next_int(reduced(30)) == 0 => grow_crops(e, level, fx),
            _ => {}
        }
    }
}

// True when a place is closer to the block of a bee than a distance.
fn closer<P>(e: &Entity<P>, p: [i32; 3], far: i32) -> bool {
    let at = e.block_pos();
    let d = |i: usize| i64::from(p[i] - at[i]).pow(2);
    d(0) + d(1) + d(2) < i64::from(far).pow(2)
}

/// True when the hive a bee remembers is there and not too far.
pub(super) fn hive_valid<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let Some(h) = e.bee_state().hive else {
        return false;
    };
    closer(e, h, TOO_FAR) && (!level.in_view(h) || is_hive(level.block(h[0], h[1], h[2])))
}

fn drop_hive<P>(e: &mut Entity<P>) {
    let st = e.bee_state();
    st.hive = None;
    st.hive_wait = PAUSE;
}

// Gives up a hive it cannot get to.
fn shun_hive<P>(e: &mut Entity<P>) {
    let st = e.bee_state();
    if let Some(h) = st.hive {
        st.shunned.push(h);
        let old = st.shunned.len().saturating_sub(3);
        st.shunned.drain(..old);
    }
    drop_hive(e);
}

fn drop_flower<P>(e: &mut Entity<P>) {
    e.bee_state().flower = None;
    e.bee_flower_pause();
}

// True for a bee that has a reason to go home and a safe hive.
fn wants_home<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let (stung, pos) = (e.has_stung(), e.pos);
    let target = e.m().x.target.is_some();
    let st = e.bee_state();
    if st.barred() > 0 || st.pollinating || stung || target {
        return false;
    }
    let reason = st.nectar() || st.dry() > TIRED || level.bees_stay(pos);
    reason && !st.hive.is_some_and(|h| burns(level, h))
}

fn at_open_hive<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let Some(h) = e.bee_state().hive else {
        return false;
    };
    let near = Vec3::from_array(center(h)).distance_sqr(e.pos) < 4.0;
    if !near || !wants_home(e, level) || !hive_valid(e, level) {
        return false;
    }
    if level.hive_full(h) == Some(true) {
        e.bee_state().hive = None;
        return false;
    }
    true
}

fn enter_hive<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let Some(h) = e.bee_state().hive else {
        return;
    };
    if crate::mob_hooks::enter_block(e, h) {
        e.bee_state().set_barred(BARRED);
        return;
    }
    let nectar = e.bee_state().nectar();
    let Some(tag) = crate::nbt::entity_to_nbt(e) else {
        return;
    };
    fx.push(Effect::HiveEnter {
        pos: h,
        nectar,
        data: Box::new(tag),
    });
    let state = level.block(h[0], h[1], h[2]);
    e.game_event_at(GameEvent::BlockChange, center(h), Some(state), fx);
    e.remove(Gone::EnterBlock, fx);
}

// The closest hive with space that the bee did not give up.
fn find_hive<P>(e: &mut Entity<P>, level: &impl Level) {
    let at = e.block_pos();
    e.bee_state().hive_wait = PAUSE;
    let homes = match level.pois_in_range("minecraft:bee_home", at, 20) {
        Some(mut homes) => {
            homes.retain(|h| level.hive_full(*h) == Some(false));
            let far = |h: &[i32; 3]| (0..3).map(|i| i64::from(h[i] - at[i]).pow(2)).sum::<i64>();
            homes.sort_by_key(far);
            homes
        }
        // Levels without an index look at the blocks around.
        None => Vec::from_iter(nearest(level, e.pos, 12, is_hive)),
    };
    let st = e.bee_state();
    let Some(&first) = homes.first() else {
        return;
    };
    let open = homes.iter().find(|h| !st.shunned.contains(h));
    if open.is_none() {
        st.shunned.clear();
    }
    st.hive = Some(*open.unwrap_or(&first));
}

fn may_go_home<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    let Some(h) = e.bee_state().hive else {
        return false;
    };
    e.mob_home().is_none() && hive_valid(e, level) && !closer(e, h, 2) && wants_home(e, level)
}

fn go_home<P>(t: &mut Trip, e: &mut Entity<P>, level: &impl Level) {
    let Some(h) = e.bee_state().hive else {
        return;
    };
    t.ticks += 1;
    if t.ticks > reduced(TRAVEL) {
        return shun_hive(e);
    }
    if !e.m().nav.is_done() {
        return;
    }
    if !closer(e, h, 16) {
        if closer(e, h, TOO_FAR) {
            fly_toward(e, level, h);
        } else {
            drop_hive(e);
        }
        return;
    }
    let reach = if closer(e, h, 3) { 1 } else { 2 };
    e.m().nav.effort = 10.0;
    if !nav::move_near(e, level, h, reach, 1.0) {
        return shun_hive(e);
    }
    let path = e.m().nav.debug_path().0;
    if t.path == path {
        t.stuck += 1;
        if t.stuck > STUCK {
            t.stuck = 0;
            drop_hive(e);
        }
    } else {
        t.path = path.to_vec();
    }
}

// Flies a part of the way to a place that is far.
fn fly_toward<P>(e: &mut Entity<P>, level: &impl Level, to: [i32; 3]) {
    let at = e.block_pos();
    let rise = match to[1] - at[1] {
        3.. => 4,
        ..=-3 => -4,
        _ => 0,
    };
    let far: i32 = (0..3).map(|i| (to[i] - at[i]).abs()).sum();
    let (h, v) = if far < 15 { (far / 2, far / 2) } else { (6, 8) };
    let way = super::random_pos::bottom_center(to) - e.pos;
    if let Some(p) = flutter::air_toward(e, level, way, (h, v, rise), ASIDE) {
        e.m().nav.effort = 0.5;
        nav::move_to(e, level, p, 1.0);
    }
}

// The closest flower the bee can get to.
fn find_flower<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    closed: &mut Vec<([i32; 3], i64)>,
) -> Option<[i32; 3]> {
    let (at, now) = (e.block_pos(), level.game_time());
    let mut near = Vec::new();
    for dy in -5..=5i32 {
        for dz in -5..=5i32 {
            for dx in -5..=5i32 {
                let p = [at[0] + dx, at[1] + dy, at[2] + dz];
                if attracts_bees(level.block(p[0], p[1], p[2])) {
                    near.push((dx.abs() + dy.abs() + dz.abs(), p));
                }
            }
        }
    }
    near.sort_by_key(|n| n.0);
    closed.retain(|(p, until)| now < *until && near.iter().any(|n| n.1 == *p));
    for (_, p) in near {
        if closed.iter().any(|c| c.0 == p) {
            continue;
        }
        if nav::plan(e, level, p, 1).is_some_and(|w| w.reached) {
            return Some(p);
        }
        closed.push((p, now + 600));
    }
    None
}

fn pollinate<P>(v: &mut Visit, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    let Some(f) = e.bee_state().flower else {
        return;
    };
    v.ticks += 1;
    if v.ticks > VISIT {
        drop_flower(e);
        let st = e.bee_state();
        st.pollinating = false;
        st.flower_wait = PAUSE;
        return;
    }
    let middle = super::random_pos::bottom_center(f) + Vec3::new(0.0, 0.6000000238418579, 0.0);
    if middle.distance_sqr(e.pos) > 1.0 {
        v.hover = Some(middle);
        return hover_to(e, middle);
    }
    let mut spot = *v.hover.get_or_insert(middle);
    let arrived = spot.distance_sqr(e.pos) <= 0.010000000000000002;
    let mut moves = true;
    if arrived {
        moves = e.rng.next_int(25) == 0;
        if moves {
            let mut aside = || f64::from((e.rng.next_float() * 2.0 - 1.0) * 0.333_333_34);
            spot = middle + Vec3::new(aside(), 0.0, aside());
            v.hover = Some(spot);
        }
        e.m().look.set_look_at(middle);
    }
    if moves {
        hover_to(e, spot);
    }
    v.good += 1;
    if e.rng.next_float() < 0.05 && v.good > v.last_sound + 60 {
        v.last_sound = v.good;
        e.play_sound("minecraft:entity.bee.pollinate", 1.0, 1.0, fx);
    }
}

fn hover_to<P>(e: &mut Entity<P>, to: Vec3) {
    e.m().move_ctl.set_wanted(to, HOVER);
}

// The next state of a crop that bees grow.
fn grown(state: u32) -> Option<u32> {
    if !in_block_tag(state, "minecraft:bee_growables") {
        return None;
    }
    let name = blocks::block_of_state(state)?.name;
    let ripe = match name {
        "minecraft:cave_vines" | "minecraft:cave_vines_plant" => {
            let bare = prop(state, "berries") == Some("false");
            return bare.then(|| with_prop(state, "berries", "true"));
        }
        "minecraft:pitcher_crop" => return None,
        "minecraft:torchflower_crop" if prop(state, "age") == Some("1") => {
            return blocks::default_state("torchflower");
        }
        "minecraft:torchflower_crop" => 1,
        "minecraft:beetroots" | "minecraft:sweet_berry_bush" => 3,
        _ => 7,
    };
    let age: i32 = prop(state, "age")?.parse().ok()?;
    (age < ripe).then(|| with_prop(state, "age", &(age + 1).to_string()))
}

fn grow_crops<P>(e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
    let [x, y, z] = e.block_pos();
    for down in 1..=2 {
        let pos = [x, y - down, z];
        let from = level.block(x, y - down, z);
        let Some(to) = grown(from) else {
            continue;
        };
        if change_block(Who::of(e), pos, to) {
            continue;
        }
        fx.push(Effect::Game(GameOp::Grief(Grief::Tend { pos, from, to })));
        let st = e.bee_state();
        st.set_crops(st.crops() + 1);
    }
}

// Home when the bee is far from it or where it looks.
fn wander_way<P>(e: &mut Entity<P>, level: &impl Level) -> Vec3 {
    let st = e.bee_state();
    let lost = st.hive.is_none() && st.flower.is_none();
    let leash = if lost { 32 } else { 24 };
    let hive = st.hive;
    match hive.filter(|h| !closer(e, *h, leash)) {
        Some(h) if hive_valid(e, level) => Vec3::from_array(center(h)) - e.pos,
        _ => mth::view_vector(e.yaw, e.pitch),
    }
}

#[cfg(test)]
#[path = "bee_goals_tests.rs"]
mod tests;
