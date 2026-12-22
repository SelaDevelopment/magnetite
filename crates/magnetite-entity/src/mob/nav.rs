// How mobs follow their paths.

use super::path::{self, Path, PathKind, Walker};
use super::random_pos::{self, Ground};
use crate::entity::{Entity, Level, NearPlayer};
use crate::math::{Aabb, Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_facts::{self, PathStyle};
use std::collections::BTreeMap;

// Ticks between two checks that the mob still moves.
const STUCK_EVERY: i32 = 100;
// Ticks between two new plans after blocks changed.
const REPLAN_EVERY: u64 = 20;

/// Path following state.
#[derive(Debug, Clone)]
pub(crate) struct Navigation {
    path: Path,
    index: usize,
    speed: f64,
    tick: i32,
    last_stuck_check: i32,
    last_stuck_pos: Vec3,
    timeout_node: Option<[i32; 3]>,
    timeout_timer: f64,
    timeout_limit: f64,
    last_timeout_check: u64,
    // The path is new or went on to another node.
    moved_on: bool,
    // How close along the axes the path has to come.
    reach: i32,
    // Chases without a path in a row and the tick of the last one.
    failed: (u32, u64),
    // Blocks around the path changed at a time it could not plan again.
    replan: bool,
    last_plan: u64,
    // Block it keeps going to and the tick it may plan to one again.
    aim: Option<[i32; 3]>,
    rest: u64,
    // Block a climber heads for once its path is over.
    climb_to: Option<[i32; 3]>,
    /// Paths may lead through closed doors.
    pub opens_doors: bool,
    /// Paths may lead through open doors.
    pub passes_doors: bool,
    /// Stays at the surface of water.
    pub floats: bool,
    /// Costs of blocks that differ from those of its type.
    pub costs: Vec<(PathKind, f32)>,
    /// Share of the blocks a search looks at.
    pub effort: f32,
    /// Takes wanted places below other blocks as they are.
    pub below_surface: bool,
    /// Paths end where the shade ends.
    pub shuns_sun: bool,
    // The path was planned or dropped since it was last shared with a mount.
    news: bool,
}

impl Navigation {
    /// The navigation of a new mob of a type.
    pub fn new(kind: u32) -> Self {
        let facts = entity_facts::of(kind);
        Self {
            path: Path::default(),
            index: 0,
            speed: 0.0,
            tick: 0,
            last_stuck_check: 0,
            last_stuck_pos: Vec3::ZERO,
            timeout_node: None,
            timeout_timer: 0.0,
            timeout_limit: 0.0,
            last_timeout_check: 0,
            moved_on: false,
            reach: 1,
            failed: (0, 0),
            replan: false,
            last_plan: 0,
            aim: None,
            rest: 0,
            climb_to: None,
            opens_doors: facts.opens_doors,
            passes_doors: facts.passes_doors,
            floats: facts.floats,
            costs: Vec::new(),
            effort: 1.0,
            below_surface: false,
            shuns_sun: false,
            news: false,
        }
    }

    /// Changes the speed on the path.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    /// Changes what a kind of block costs. None goes back to the cost of the type.
    pub fn set_cost(&mut self, kind: PathKind, cost: Option<f32>) {
        self.costs.retain(|(k, _)| *k != kind);
        self.costs.extend(cost.map(|c| (kind, c)));
    }

    /// The current path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Starts the current path at a node.
    pub fn skip_to(&mut self, index: usize) {
        self.index = index;
    }

    /// The path nodes and the index of the next one.
    pub fn debug_path(&self) -> (&[[i32; 3]], usize) {
        (&self.path.nodes, self.index)
    }

    /// Ticks until the next stuck check.
    pub fn stuck_countdown(&self) -> i32 {
        (STUCK_EVERY - (self.tick - self.last_stuck_check)).max(0)
    }

    /// The node it comes from and the one it walks to.
    pub fn moving(&self) -> Option<([i32; 3], [i32; 3])> {
        if self.index == 0 || self.is_done() {
            return None;
        }
        let nodes = &self.path.nodes;
        Some((nodes[self.index - 1], nodes[self.index]))
    }

    /// The node the mob heads for.
    pub fn next_node(&self) -> Option<[i32; 3]> {
        self.path.nodes.get(self.index).copied()
    }

    /// Goes on to the node after it.
    pub fn advance(&mut self) -> Option<[i32; 3]> {
        self.index += 1;
        self.moved_on = true;
        self.next_node()
    }

    pub fn is_done(&self) -> bool {
        self.index >= self.path.nodes.len()
    }

    pub fn stop(&mut self) {
        self.news |= !self.path.nodes.is_empty();
        self.path = Path::default();
        self.index = 0;
    }

    /// Drops the first node that fails a check and all nodes behind it.
    pub fn cut_where(&mut self, bad: impl FnMut(&[i32; 3]) -> bool) {
        if let Some(i) = self.path.nodes.iter().position(bad) {
            self.path.cut(i);
        }
    }

    /// Hands a new path to the navigation of a mount.
    pub fn share(&mut self, mount: &mut Self) {
        if std::mem::take(&mut self.news) {
            mount.path.clone_from(&self.path);
            mount.index = self.index;
            mount.climb_to = self.climb_to;
            mount.reset_timeout();
        } else if mount.path.nodes.is_empty() {
            self.path = Path::default();
            self.index = 0;
        } else {
            self.index = mount.index;
        }
        mount.speed = self.speed;
    }

    /// The block the current path was planned to.
    pub fn wanted(&self) -> Option<[i32; 3]> {
        (!self.path.nodes.is_empty()).then_some(self.path.target)
    }

    /// True when a changed block may lie on the rest of the path.
    pub fn passes_by(&self, pos: Vec3, changed: [i32; 3]) -> bool {
        let Some(end) = self.path.nodes.last().filter(|_| !self.is_done()) else {
            return false;
        };
        let middle = [pos.x, pos.y, pos.z];
        let left = (self.path.nodes.len() - self.index) as f64;
        let d =
            [0, 1, 2].map(|i| f64::from(changed[i]) + 0.5 - (f64::from(end[i]) + middle[i]) / 2.0);
        !self.replan && d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < left * left
    }

    /// True when a changed block of a section may lie by the rest of the path.
    pub fn passes_section(&self, pos: Vec3, section: [i32; 3]) -> bool {
        // Half the diagonal of a section.
        const REACH: f64 = 14.0;
        let Some(end) = self.path.nodes.last().filter(|_| !self.is_done()) else {
            return false;
        };
        let middle = [pos.x, pos.y, pos.z];
        let left = (self.path.nodes.len() - self.index) as f64 + REACH;
        let d = [0, 1, 2]
            .map(|i| f64::from(section[i] * 16 + 8) - (f64::from(end[i]) + middle[i]) / 2.0);
        !self.replan && d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < left * left
    }

    /// Asks for a new plan to the same place.
    pub fn plan_again(&mut self) {
        self.replan = true;
    }

    fn reset_timeout(&mut self) {
        self.timeout_node = None;
        self.timeout_timer = 0.0;
        self.timeout_limit = 0.0;
    }
}

pub(crate) fn blocked(state: u32) -> bool {
    !blocks::collision_boxes(state).is_empty()
}

/// True for doors a mob that opens doors walks through.
pub(crate) fn mob_door(state: u32) -> bool {
    super::control::in_block_tag(state, "minecraft:mob_interactable_doors")
}

/// True for blocks of the vanilla LeavesBlock class.
pub(crate) fn is_leaves(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name.ends_with("_leaves"))
}

pub(crate) fn is_solid(level: &impl BlockView, p: [i32; 3]) -> bool {
    blocks::is_solid(level.block(p[0], p[1], p[2]))
}

/// True when standing at a block costs a mob something.
pub(crate) fn has_malus<P>(e: &Entity<P>, level: &impl Level, p: [i32; 3]) -> bool {
    path::costs(e, level)[path::kind_at(level, e.dim, p) as usize] != 0.0
}

fn wet<P>(e: &Entity<P>) -> bool {
    e.in_water || e.in_lava
}

// True when a mob stands where it can plan and follow a path.
fn may_plan<P>(e: &Entity<P>) -> bool {
    match path::style_of(e) {
        PathStyle::Ground | PathStyle::Climb => e.on_ground || wet(e) || e.vehicle.is_some(),
        PathStyle::Amphibious | PathStyle::Frog => true,
        PathStyle::Fly => e.vehicle.is_none() || wet(e) && e.mob().is_some_and(|m| m.nav.floats),
        PathStyle::Water => wet(e) || e.kind.name == "minecraft:dolphin",
    }
}

/// True when a mob may end a walk at a block.
pub(crate) fn stable<P>(e: &Entity<P>, level: &impl Level, p: [i32; 3]) -> bool {
    let here = level.block(p[0], p[1], p[2]);
    let below = level.block(p[0], p[1] - 1, p[2]);
    let is = |name: &str| blocks::block_of_state(here).is_some_and(|b| b.name == name);
    match (path::style_of(e), e.kind.name) {
        (_, "minecraft:bee") => !blocks::is_air_state(below),
        (_, "minecraft:turtle") if e.turtle_travels() => is("minecraft:water"),
        (_, "minecraft:strider") if is("minecraft:lava") => true,
        (PathStyle::Amphibious | PathStyle::Frog, _) => !blocks::is_air_state(below),
        (PathStyle::Water, _) => !blocks::is_solid_render(here),
        (PathStyle::Fly, _) => blocks::face_full(here, 1),
        _ => blocks::is_solid_render(below),
    }
}

// The block a walking mob heads for to get to a block in the air or in the ground.
fn surface(level: &impl Level, dim: u8, at: [i32; 3]) -> [i32; 3] {
    let (min_y, max_y) = magnetite_data::dims::y_range(dim);
    let state = |y: i32| level.block(at[0], y, at[2]);
    let mut y = at[1];
    if blocks::is_air_state(state(y)) {
        let floor = (min_y..y).rev().find(|y| !blocks::is_air_state(state(*y)));
        if let Some(floor) = floor {
            return [at[0], floor + 1, at[2]];
        }
        y += 1;
        while y <= max_y && blocks::is_air_state(state(y)) {
            y += 1;
        }
    }
    if blocks::is_solid(state(y)) {
        y += 1;
        while y <= max_y && blocks::is_solid(state(y)) {
            y += 1;
        }
    }
    [at[0], y, at[2]]
}

// Blocks a mob rises over a cauldron on its way.
fn step_over_cauldrons(level: &impl Level, path: &mut Path) {
    for i in 0..path.nodes.len() {
        let n = path.nodes[i];
        let state = level.block(n[0], n[1], n[2]);
        if !super::control::in_block_tag(state, "minecraft:cauldrons") {
            continue;
        }
        path.nodes[i][1] += 1;
        if let Some(next) = path.nodes.get_mut(i + 1)
            && n[1] >= next[1]
        {
            next[1] = n[1] + 1;
            path.kinds[i + 1] = path.kinds[i];
        }
    }
}

// Longest way a mob looks for.
fn path_length<P>(e: &Entity<P>) -> f32 {
    let (kind, range) = match e.led_frame() {
        Some(f) => (f.kind, f.range),
        None => (e.kind, e.mob().map_or(0.0, |m| m.follow_range) as f32),
    };
    range.max(entity_facts::of(kind.id).path_length)
}

// The way to one of several blocks that plugins agree to.
fn find<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    targets: &[[i32; 3]],
    of: Option<i32>,
    reach: i32,
    length: f32,
) -> Option<Path> {
    let (min_y, _) = magnetite_data::dims::y_range(e.dim);
    if targets.is_empty() || e.pos.y < f64::from(min_y) || !may_plan(e) {
        return None;
    }
    // A brain only thinks of the place.
    let of = of.filter(|_| !e.mob().is_some_and(|m| super::state::has_brain(m.x.name)));
    let nav = &e.mob()?.nav;
    if !nav.is_done() && targets.contains(&nav.path.target) {
        return Some(nav.path.clone());
    }
    let refused = |t: &[i32; 3]| {
        let at = Vec3::from_array(t.map(f64::from));
        !level.within_border(t[0], t[2]) || crate::mob_hooks::pathfind(e, at, of)
    };
    let targets: Vec<[i32; 3]> = targets.iter().copied().filter(|t| !refused(t)).collect();
    let effort = nav.effort;
    let mut mob = Walker::of(e, level);
    let path = path::find(level, &mut mob, &targets, reach, length, effort)?;
    e.m().nav.reach = reach;
    Some(path)
}

/// The way to the first of several blocks it gets close to with the index of that block.
pub(crate) fn plan_any<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    targets: &[[i32; 3]],
    reach: i32,
) -> Option<(Path, Option<usize>)> {
    let path = find(e, level, targets, None, reach, path_length(e))?;
    let hit = targets.iter().position(|t| *t == path.target);
    let hit = hit.filter(|_| path.reached);
    Some((path, hit))
}

/// The way close to a block or to the entity that stands there.
pub(crate) fn plan_for<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    of: Option<i32>,
    reach: i32,
) -> Option<Path> {
    let length = path_length(e);
    plan_within(e, level, to, of, reach, length)
}

/// The way close to a block of at most a length.
pub(crate) fn plan_within<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    of: Option<i32>,
    reach: i32,
    length: f32,
) -> Option<Path> {
    let mut to = to;
    let style = path::style_of(e);
    if style == PathStyle::Climb {
        e.m().nav.climb_to = Some(to);
    }
    if matches!(style, PathStyle::Ground | PathStyle::Climb) {
        if !level.has_chunk_at(to[0], to[2]) {
            return None;
        }
        if !e.m().nav.below_surface {
            to = surface(level, e.dim, to);
        }
    }
    find(e, level, &[to], of, reach, length)
}

/// True when a mob of the same type at another place gets close to a block.
pub(crate) fn reaches_from<P>(
    e: &Entity<P>,
    level: &impl Level,
    at: Vec3,
    to: [i32; 3],
    reach: i32,
) -> bool {
    let mob = Walker::of(e, level).at(at);
    let to = surface(level, e.dim, to);
    path::find(level, &mut mob.clone(), &[to], reach, path_length(e), 1.0)
        .is_some_and(|p| p.reached)
}

/// The way close to a block.
pub(crate) fn plan<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    reach: i32,
) -> Option<Path> {
    plan_for(e, level, to, None, reach)
}

/// Starts following a planned path. False when it leads nowhere.
pub(crate) fn follow_path<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    path: Path,
    speed: f64,
) -> bool {
    let nav = &mut e.m().nav;
    if path.nodes != nav.path.nodes {
        nav.index = 0;
        nav.news = true;
        nav.moved_on = true;
        nav.path = path;
        nav.reset_timeout();
    }
    if nav.is_done() {
        return false;
    }
    step_over_cauldrons(level, &mut nav.path);
    super::sun::keep_shaded(e, level);
    let nav = &mut e.m().nav;
    if nav.path.nodes.is_empty() {
        return false;
    }
    nav.speed = speed;
    true
}

/// Follows a path close to a block. True when it gets there.
pub(crate) fn move_near<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    reach: i32,
    speed: f64,
) -> bool {
    let Some(path) = plan(e, level, to, reach) else {
        e.m().nav.stop();
        return false;
    };
    let there = path.reached;
    follow_path(e, level, path, speed);
    there
}

/// Plans a path to a position and starts following it.
pub(crate) fn move_to<P>(e: &mut Entity<P>, level: &impl Level, target: Vec3, speed: f64) -> bool {
    head_for(e, level, target, None, speed)
}

/// Plans a path to an entity and starts following it.
pub(crate) fn chase<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    target: &NearPlayer,
    speed: f64,
) -> bool {
    head_for(e, level, target.pos, Some(target.id), speed)
}

/// Plans a path to a place and names the entity that stands there.
pub(crate) fn head_for<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    target: Vec3,
    of: Option<i32>,
    speed: f64,
) -> bool {
    // Climbers want to touch what they chase and go straight for it without a path.
    let climbs = of.is_some() && path::style_of(e) == PathStyle::Climb;
    let reach = i32::from(!climbs);
    let now = level.tick();
    let nav = &e.m().nav;
    // A chase that failed often rests for a while.
    if of.is_some() && nav.path.nodes.is_empty() && nav.failed.0 > 10 && now < nav.failed.1 + 40 {
        return false;
    }
    if let Some(path) = plan_for(e, level, block_at(target), of, reach) {
        let goes = follow_path(e, level, path, speed);
        if of.is_some() {
            let failed = &mut e.m().nav.failed;
            *failed = if goes { (0, 0) } else { (failed.0 + 1, now) };
        }
        return goes;
    }
    if of.is_some() {
        let failed = &mut e.m().nav.failed;
        *failed = (failed.0 + 1, now);
    }
    if climbs {
        e.m().nav.speed = speed;
        return true;
    }
    e.m().nav.stop();
    false
}

/// Keeps going to a place and plans again once that moved. False while no way leads there.
pub(crate) fn keep_to<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: Vec3,
    of: Option<i32>,
    speed: f64,
) -> bool {
    let (at, now) = (block_at(to), level.tick());
    let nav = &mut e.m().nav;
    let gap = |t: [i32; 3]| (0..3).map(|i| (t[i] - at[i]).pow(2)).sum::<i32>();
    if !nav.is_done() && nav.aim.is_some_and(|t| gap(t) <= 4) {
        nav.speed = speed;
        return nav.path.reached && nav.path.target == at;
    }
    if now < nav.rest {
        return false;
    }
    nav.aim = Some(at);
    if let Some(path) = plan_for(e, level, at, of, 0) {
        let there = path.reached;
        follow_path(e, level, path, speed);
        return there;
    }
    // A step in the right direction when no way leads there.
    let way = to - e.pos;
    let step = random_pos::pick(
        e,
        level,
        Ground::Solid,
        10.0,
        |r| random_pos::direction_within(r, (0.0, 10.0), 7, way, random_pos::HALF_PI),
        |_| 0.0,
    );
    let goes = step.is_some_and(|p| {
        let path = plan_for(e, level, block_at(p), None, 0);
        path.is_some_and(|p| follow_path(e, level, p, speed))
    });
    if !goes {
        e.m().nav.rest = now + e.rng.next_int(40) as u64;
    }
    false
}

fn block_at(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

// Where the mob is for its path.
fn path_pos<P>(e: &Entity<P>, level: &impl Level) -> Vec3 {
    let y = match path::style_of(e) {
        PathStyle::Fly => e.pos.y,
        PathStyle::Ground | PathStyle::Climb => surface_y(e, level),
        _ => e.pos.y + f64::from(e.size().height) * 0.5,
    };
    Vec3::new(e.pos.x, y, e.pos.z)
}

// Height of the ground or the water under a walking mob.
fn surface_y<P>(e: &Entity<P>, level: &impl Level) -> f64 {
    const DEEP: i32 = 16;
    if !e.in_water || !e.mob().is_some_and(|m| m.nav.floats) {
        return f64::from(mth::floor(e.pos.y + 0.5));
    }
    let [x, low, z] = block_at(e.pos);
    let dry = |y: &i32| blocks::fluid(level.block(x, *y, z)) != Fluid::Water;
    f64::from((low..=low + DEEP).find(dry).unwrap_or(low))
}

// Where a mob stands at a node.
fn at_node<P>(e: &Entity<P>, n: [i32; 3]) -> Vec3 {
    let half = f64::from((e.size().width + 1.0) as i32) * 0.5;
    let n = n.map(f64::from);
    Vec3::new(n[0] + half, n[1], n[2] + half)
}

fn center(n: [i32; 3]) -> Vec3 {
    let n = n.map(f64::from);
    Vec3::new(n[0] + 0.5, n[1], n[2] + 0.5)
}

// Plans again when blocks around the path changed.
fn replan<P>(e: &mut Entity<P>, level: &impl Level) {
    let now = level.tick();
    let can = may_plan(e);
    let nav = &mut e.m().nav;
    if !nav.replan || now.saturating_sub(nav.last_plan) <= REPLAN_EVERY || !can {
        return;
    }
    (nav.replan, nav.last_plan) = (false, now);
    let Some(to) = nav.wanted() else {
        return;
    };
    let reach = nav.reach;
    nav.path = Path::default();
    nav.index = 0;
    nav.news = true;
    if let Some(path) = plan(e, level, to, reach) {
        let nav = &mut e.m().nav;
        nav.path = path;
        nav.reset_timeout();
    }
}

/// Advances along the path and steers the move control.
pub(crate) fn tick<P>(e: &mut Entity<P>, level: &impl Level) {
    if std::mem::take(&mut e.m().nav.moved_on) {
        rest_stuck_check(e, level);
    }
    e.m().nav.tick += 1;
    replan(e, level);
    if e.m().nav.is_done() {
        climb_on(e);
        return;
    }
    let flies = path::style_of(e) == PathStyle::Fly;
    if may_plan(e) {
        follow(e, level);
    } else if let Some(n) = e.m().nav.next_node() {
        let next = at_node(e, n);
        let at = if flies { e.pos } else { path_pos(e, level) };
        let above = at.x.floor() == next.x.floor() && at.z.floor() == next.z.floor();
        let there = if flies {
            at.y.floor() == next.y.floor()
        } else {
            at.y > next.y && !e.on_ground
        };
        if above && there {
            e.m().nav.advance();
        }
    }
    let Some(n) = e.m().nav.next_node() else {
        return;
    };
    let mut to = at_node(e, n);
    if matches!(path::style_of(e), PathStyle::Ground | PathStyle::Climb) {
        let at = block_at(to);
        if !blocks::is_air_state(level.block(at[0], at[1] - 1, at[2])) {
            to.y = path::floor_level(level, at);
        }
    }
    let speed = e.m().nav.speed;
    e.m().move_ctl.set_wanted(to, speed);
}

// A climber without a path heads straight for the block it wanted.
fn climb_on<P>(e: &mut Entity<P>) {
    let Some(to) = e.m().nav.climb_to else {
        return;
    };
    let width = f64::from(e.size().width);
    let near = |y: f64| {
        let d = Vec3::new(f64::from(to[0]) + 0.5, y + 0.5, f64::from(to[2]) + 0.5) - e.pos;
        d.length_sqr() < width * width
    };
    let level_with = f64::from(mth::floor(e.pos.y));
    if near(f64::from(to[1])) || e.pos.y > f64::from(to[1]) && near(level_with) {
        e.m().nav.climb_to = None;
        return;
    }
    let speed = e.m().nav.speed;
    e.m()
        .move_ctl
        .set_wanted(Vec3::from_array(to.map(f64::from)), speed);
}

fn rest_stuck_check<P>(e: &mut Entity<P>, level: &impl Level) {
    let at = path_pos(e, level);
    let nav = &mut e.m().nav;
    (nav.last_stuck_check, nav.last_stuck_pos) = (nav.tick, at);
}

// True when a mob gets to its next position in a straight line.
fn goes_straight<P>(e: &Entity<P>, level: &impl Level, from: Vec3, to: Vec3) -> bool {
    let fluids = match path::style_of(e) {
        PathStyle::Ground | PathStyle::Climb => return false,
        PathStyle::Amphibious | PathStyle::Frog if !wet(e) => return false,
        PathStyle::Fly => e.kind.name != "minecraft:happy_ghast",
        _ => false,
    };
    let to = to + Vec3::new(0.0, f64::from(e.size().height) * 0.5, 0.0);
    crate::physics::clip_blocks_for(level, from, to, &e.shaper()).is_none()
        && !(fluids && crosses_fluid(level, from, to))
}

// True when a line passes through a fluid.
fn crosses_fluid(level: &impl Level, from: Vec3, to: Vec3) -> bool {
    let hit = crate::ray::walk_cells(from, to, |[x, y, z]| {
        let state = level.block(x, y, z);
        if blocks::fluid(state) == Fluid::None {
            return None;
        }
        let above = blocks::fluid(level.block(x, y + 1, z)) == blocks::fluid(state);
        let top = if above {
            1.0
        } else {
            f64::from(blocks::fluid_own_height(state))
        };
        let low = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
        let filled = Aabb::new(low, low + Vec3::new(1.0, top, 1.0));
        crate::ray::clip_shape(from, to, std::iter::once(filled))
    });
    hit.is_some()
}

// True when a mob may head for the node after the next one.
fn cuts_corner<P>(e: &Entity<P>, level: &impl Level, at: Vec3) -> bool {
    let Some(nav) = e.mob().map(|m| &m.nav) else {
        return false;
    };
    let i = nav.index;
    let (Some(&n), Some(&after)) = (nav.path.nodes.get(i), nav.path.nodes.get(i + 1)) else {
        return false;
    };
    match nav.path.kinds.get(i) {
        Some(PathKind::FireInNeighbor | PathKind::DamagingInNeighbor | PathKind::WalkableDoor) => {
            return false;
        }
        Some(PathKind::WaterBorder) if path::style_of(e) == PathStyle::Frog => return false,
        _ => {}
    }
    let to_here = center(n) - at;
    if to_here.length_sqr() >= 4.0 {
        return false;
    }
    if goes_straight(e, level, at, at_node(e, n)) {
        return true;
    }
    let to_next = center(after) - at;
    if to_next.length_sqr() >= to_here.length_sqr() && to_here.length_sqr() >= 0.5 {
        return false;
    }
    let (a, b) = (to_here.normalize(), to_next.normalize());
    a.x * b.x + a.y * b.y + a.z * b.z < 0.0
}

fn follow<P>(e: &mut Entity<P>, level: &impl Level) {
    let Some(n) = e.m().nav.next_node() else {
        return;
    };
    let width = e.size().width;
    let close = f64::from(if width > 0.75 {
        width / 2.0
    } else {
        0.75 - width / 2.0
    });
    let high = if path::style_of(e) == PathStyle::Water {
        0.5
    } else {
        1.0
    };
    let at = path_pos(e, level);
    let d = center(n) - e.pos;
    let there = d.x.abs() < close && d.z.abs() < close && d.y.abs() < high;
    if there || cuts_corner(e, level, at) {
        e.m().nav.index += 1;
        rest_stuck_check(e, level);
    }
    watch_progress(e, level, at);
}

// Gives up on a path the mob does not get ahead on.
fn watch_progress<P>(e: &mut Entity<P>, level: &impl Level, at: Vec3) {
    let speed = e.m().speed;
    let now = level.tick();
    let nav = &mut e.m().nav;
    if nav.tick - nav.last_stuck_check > STUCK_EVERY {
        let pace = if speed >= 1.0 { speed } else { speed * speed };
        let least = f64::from(pace * 100.0 * 0.25);
        let stuck = at.distance_sqr(nav.last_stuck_pos) < least * least;
        nav.last_stuck_check = nav.tick;
        nav.last_stuck_pos = at;
        if stuck {
            nav.stop();
            return;
        }
    }
    let Some(n) = nav.next_node() else {
        return;
    };
    if nav.timeout_node == Some(n) {
        nav.timeout_timer += now.saturating_sub(nav.last_timeout_check) as f64;
    } else {
        nav.timeout_node = Some(n);
        let left = at.distance_sqr(center(n)).sqrt();
        nav.timeout_limit = if speed > 0.0 {
            left / f64::from(speed) * 20.0
        } else {
            0.0
        };
    }
    if nav.timeout_limit > 0.0 && nav.timeout_timer > nav.timeout_limit * 3.0 {
        nav.reset_timeout();
        nav.stop();
    }
    nav.last_timeout_check = now;
}

/// Random walk target near the mob.
pub(crate) fn random_pos<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    h: i32,
    v: i32,
    land: bool,
) -> Option<Vec3> {
    let mut best: Option<([i32; 3], f64)> = None;
    let limited = e.home_limits(f64::from(h));
    for _ in 0..10 {
        let d = super::random_pos::direction(&mut e.rng, h, v);
        let mut p = e.step_to(f64::from(h), d);
        let (min_y, max_y) = magnetite_data::dims::y_range(e.dim);
        if p[1] < min_y || p[1] > max_y || limited && !e.within_home(p) || !stable(e, level, p) {
            continue;
        }
        if land {
            while p[1] <= max_y && is_solid(level, p) {
                p[1] += 1;
            }
            if blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Water {
                continue;
            }
        }
        if has_malus(e, level, p) {
            continue;
        }
        let w = super::random_pos::walk_value(e, level, p);
        if w > best.map_or(f64::NEG_INFINITY, |b| b.1) {
            best = Some((p, w));
        }
    }
    best.map(|(p, _)| center(p))
}

impl<P> Entity<P> {
    /// Makes a mob whose path runs by one of the changed blocks plan it again.
    pub fn blocks_changed(&mut self, changed: &BTreeMap<[i32; 3], Vec<[i32; 3]>>) {
        let pos = self.pos;
        if let Some(m) = self.mob_mut()
            && changed.iter().any(|(s, list)| {
                m.nav.passes_section(pos, *s) && list.iter().any(|p| m.nav.passes_by(pos, *p))
            })
        {
            m.nav.plan_again();
        }
    }
}

#[cfg(test)]
#[path = "nav_tests.rs"]
mod tests;
