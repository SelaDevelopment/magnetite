use super::air_nav::{self, Space};
use crate::entity::{Entity, Level, NearPlayer};
use crate::math::{Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

/// Path following state.
#[derive(Debug, Clone, Default)]
pub(crate) struct Navigation {
    path: Vec<[i32; 3]>,
    index: usize,
    speed: f64,
    tick: i32,
    last_stuck_check: i32,
    last_stuck_pos: Vec3,
    timeout_node: Option<[i32; 3]>,
    timeout_timer: f64,
    timeout_limit: f64,
    last_timeout_check: u64,
    // The block the path was planned to.
    wanted: Option<[i32; 3]>,
    /// Paths may lead through doors the mob cannot walk through yet.
    pub opens_doors: bool,
    /// Paths end where the shade ends.
    pub shuns_sun: bool,
    // The path was planned or dropped since it was last shared with a mount.
    news: bool,
}

impl Navigation {
    /// Speed on the path.
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Changes the speed on the path.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    /// The path nodes and the index of the next one.
    pub fn debug_path(&self) -> (&[[i32; 3]], usize) {
        (&self.path, self.index)
    }

    /// Ticks until the next stuck check.
    pub fn stuck_countdown(&self) -> i32 {
        (100 - (self.tick - self.last_stuck_check)).max(0)
    }

    /// The node it comes from and the one it walks to.
    pub fn moving(&self) -> Option<([i32; 3], [i32; 3])> {
        if self.index == 0 || self.is_done() {
            return None;
        }
        Some((self.path[self.index - 1], self.path[self.index]))
    }

    /// The node the mob heads for.
    pub fn next_node(&self) -> Option<[i32; 3]> {
        self.path.get(self.index).copied()
    }

    /// Goes on to the node after it.
    pub fn advance(&mut self) -> Option<[i32; 3]> {
        self.index += 1;
        self.next_node()
    }

    pub fn is_done(&self) -> bool {
        self.index >= self.path.len()
    }

    pub fn stop(&mut self) {
        self.news |= !self.path.is_empty();
        self.path.clear();
        self.index = 0;
        self.wanted = None;
    }

    /// Drops the first node that fails a check and all nodes behind it.
    pub fn cut_where(&mut self, bad: impl FnMut(&[i32; 3]) -> bool) {
        if let Some(i) = self.path.iter().position(bad) {
            self.path.truncate(i);
        }
    }

    /// Hands a new path to the navigation of a mount.
    pub fn share(&mut self, mount: &mut Self) {
        if std::mem::take(&mut self.news) {
            mount.path.clone_from(&self.path);
            (mount.index, mount.wanted) = (self.index, self.wanted);
            mount.reset_timeout();
        } else if mount.path.is_empty() {
            self.path.clear();
            self.index = 0;
        } else {
            self.index = mount.index;
        }
        mount.speed = self.speed;
    }

    /// The block the current path was planned to.
    pub fn wanted(&self) -> Option<[i32; 3]> {
        self.wanted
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

pub(crate) fn dangerous(state: u32) -> bool {
    blocks::fluid(state) == Fluid::Lava
        || blocks::block_of_state(state).is_some_and(|b| {
            matches!(
                b.name,
                "minecraft:fire" | "minecraft:soul_fire" | "minecraft:cactus"
            )
        })
}

/// True for doors a mob that opens doors walks through.
pub(crate) fn mob_door(state: u32) -> bool {
    static RANGES: std::sync::OnceLock<Vec<(u32, u32)>> = std::sync::OnceLock::new();
    let ranges = RANGES.get_or_init(|| {
        let ids = magnetite_data::network::tags()
            .get("minecraft:block")
            .and_then(|t| t.get("minecraft:mob_interactable_doors"))
            .cloned()
            .unwrap_or_default();
        ids.iter()
            .filter_map(|&id| magnetite_data::registries::BLOCK.name(id as u32))
            .filter_map(blocks::by_name)
            .map(|b| (b.first_state, b.first_state + b.state_count))
            .collect()
    });
    ranges.iter().any(|&(a, b)| (a..b).contains(&state))
}

/// True for blocks of the vanilla LeavesBlock class.
pub(crate) fn is_leaves(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name.ends_with("_leaves"))
}

fn passable_with(level: &impl BlockView, x: i32, y: i32, z: i32, moves: Moves) -> bool {
    let s = level.block(x, y, z);
    if moves.lava && !blocked(s) {
        return blocks::fluid(s) != Fluid::Water;
    }
    if dangerous(s) {
        return false;
    }
    !blocked(s)
        || moves.leaves && is_leaves(s)
        || mob_door(s) && (moves.doors || super::grief::prop(s, "open") == Some("true"))
}

fn standable_with(
    level: &impl BlockView,
    x: i32,
    y: i32,
    z: i32,
    height: i32,
    moves: Moves,
) -> bool {
    let below = level.block(x, y - 1, z);
    let here = blocks::fluid(level.block(x, y, z));
    let afloat = if moves.lava {
        here == Fluid::Lava && blocks::fluid(level.block(x, y + 1, z)) != Fluid::Lava
    } else {
        here == Fluid::Water
    };
    let ground = blocked(below) && !dangerous(below) || afloat;
    ground && (0..height).all(|dy| passable_with(level, x, y + dy, z, moves))
}

fn water_malus(level: &impl BlockView, p: [i32; 3]) -> f64 {
    if blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Water {
        8.0
    } else {
        0.0
    }
}

// Water touching a solid block on any face.
fn water_border(level: &impl BlockView, p: [i32; 3]) -> bool {
    let [x, y, z] = p;
    let sides = [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ];
    sides
        .iter()
        .any(|&(dx, dy, dz)| blocked(level.block(x + dx, y + dy, z + dz)))
}

// Node cost, swimmers pay for land and shores.
fn malus(level: &impl BlockView, p: [i32; 3], swim: bool) -> f64 {
    if !swim {
        return water_malus(level, p);
    }
    let [x, y, z] = p;
    if blocks::fluid(level.block(x, y, z)) != Fluid::Water {
        return 6.0;
    }
    if water_border(level, p) { 4.0 } else { 0.0 }
}

/// True for mobs that path through water in three dimensions.
fn swims<P>(e: &Entity<P>) -> bool {
    matches!(e.kind.name, "minecraft:turtle" | "minecraft:drowned")
}

/// Ways a planned path may go besides walking.
#[derive(Debug, Clone, Copy, Default)]
struct Moves {
    /// Through doors the mob opens.
    doors: bool,
    /// Up and down through water.
    swim: bool,
    /// Through leaves that ravagers break.
    leaves: bool,
    /// Over lava and through fire.
    lava: bool,
    /// In every direction.
    space: Option<Space>,
}

impl Moves {
    fn of<P>(e: &Entity<P>, doors: bool) -> Self {
        Self {
            doors,
            swim: swims(e),
            leaves: e.kind.name == "minecraft:ravager",
            lava: e.kind.name == "minecraft:strider",
            space: air_nav::space_of(e),
        }
    }
}

#[derive(PartialEq)]
struct Open {
    f: f64,
    node: [i32; 3],
}

impl Eq for Open {}

impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.f.total_cmp(&self.f)
    }
}

fn dist(a: [i32; 3], b: [i32; 3]) -> f64 {
    let d = |i: usize| (a[i] - b[i]) as f64;
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}

fn neighbors(
    level: &impl BlockView,
    n: [i32; 3],
    height: i32,
    moves: Moves,
    out: &mut Vec<[i32; 3]>,
) {
    if let Some(space) = moves.space {
        return space.neighbors(level, n, height, out);
    }
    out.clear();
    let [x, y, z] = n;
    let doors = moves.doors;
    let open = Moves {
        doors: false,
        ..moves
    };
    // Swimmers rise and sink only into open water away from solid faces.
    if moves.swim {
        for dy in [1, -1] {
            let to = [x, y + dy, z];
            let water = blocks::fluid(level.block(x, y + dy, z)) == Fluid::Water;
            if water
                && !water_border(level, to)
                && (0..height).all(|h| passable_with(level, x, y + dy + h, z, open))
            {
                out.push(to);
            }
        }
    }
    for (dx, dz) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        let (nx, nz) = (x + dx, z + dz);
        if dx != 0 && dz != 0 {
            // No corner cutting past walls.
            let side =
                |sx: i32, sz: i32| (0..height).all(|dy| passable_with(level, sx, y + dy, sz, open));
            if !side(x + dx, z) || !side(x, z + dz) {
                continue;
            }
            // Doors are only walked through straight on.
            if doors && mob_door(level.block(nx, y, nz)) {
                continue;
            }
        }
        if standable_with(level, nx, y, nz, height, moves) {
            out.push([nx, y, nz]);
        } else if !passable_with(level, nx, y, nz, moves) {
            if dx == 0 || dz == 0 {
                let headroom = passable_with(level, x, y + height, z, open);
                if headroom && standable_with(level, nx, y + 1, nz, height, moves) {
                    out.push([nx, y + 1, nz]);
                }
            }
        } else if (0..height).all(|dy| passable_with(level, nx, y + dy, nz, moves)) {
            // Drop down at most three blocks.
            for d in 1..=3 {
                if standable_with(level, nx, y - d, nz, height, moves) {
                    out.push([nx, y - d, nz]);
                    break;
                }
                if !passable_with(level, nx, y - d, nz, moves) {
                    break;
                }
            }
        }
    }
}

/// Path from a start block to a target.
fn find_path(
    level: &impl BlockView,
    start: [i32; 3],
    target: [i32; 3],
    height: i32,
    range: f64,
    moves: Moves,
) -> Vec<[i32; 3]> {
    find_path_multi(level, start, &[target], height, range, 1, moves).0
}

// Distance to the nearest of several targets with its index.
fn nearest(node: [i32; 3], targets: &[[i32; 3]]) -> (f64, usize) {
    let mut best = (f64::MAX, 0);
    for (i, t) in targets.iter().enumerate() {
        let d = dist(node, *t);
        if d < best.0 {
            best = (d, i);
        }
    }
    best
}

/// Path toward the nearest of several targets and the target it reached within a manhattan reach.
fn find_path_multi(
    level: &impl BlockView,
    start: [i32; 3],
    targets: &[[i32; 3]],
    height: i32,
    range: f64,
    reach: i32,
    moves: Moves,
) -> (Vec<[i32; 3]>, Option<usize>) {
    let max_visited = (range * 16.0) as usize;
    let mut open = BinaryHeap::new();
    let mut came: HashMap<[i32; 3], [i32; 3]> = HashMap::new();
    let mut cost: HashMap<[i32; 3], f64> = HashMap::new();
    cost.insert(start, 0.0);
    open.push(Open {
        f: nearest(start, targets).0,
        node: start,
    });
    let mut best = (start, nearest(start, targets).0);
    let mut reached = None;
    let mut visited = 0;
    let mut next = Vec::new();
    while let Some(Open { node, .. }) = open.pop() {
        visited += 1;
        if visited > max_visited {
            break;
        }
        let (h, _) = nearest(node, targets);
        if h < best.1 {
            best = (node, h);
        }
        let hit = targets
            .iter()
            .position(|t| (0..3).map(|i| (node[i] - t[i]).abs()).sum::<i32>() <= reach.max(1));
        if hit.is_some() {
            best = (node, h);
            reached = hit;
            break;
        }
        let g = cost[&node];
        neighbors(level, node, height, moves, &mut next);
        for &nb in &next {
            if dist(nb, start) > range {
                continue;
            }
            let extra = match moves.space {
                Some(space) => space.malus(level, nb),
                None => malus(level, nb, moves.swim),
            };
            let ng = g + dist(node, nb) + extra;
            if cost.get(&nb).is_none_or(|&c| ng < c) {
                cost.insert(nb, ng);
                came.insert(nb, node);
                open.push(Open {
                    f: ng + nearest(nb, targets).0,
                    node: nb,
                });
            }
        }
    }
    let mut path = vec![best.0];
    let mut cur = best.0;
    while let Some(&prev) = came.get(&cur) {
        path.push(prev);
        cur = prev;
    }
    path.reverse();
    (path, reached)
}

/// Plans a path toward the nearest of several blocks within a range.
/// Blocks of height a mob needs free on its way.
pub(crate) fn tall<P>(e: &Entity<P>) -> i32 {
    (f64::from(e.size().height) + 1.0).floor() as i32
}

pub(crate) fn plan_multi<P>(
    e: &Entity<P>,
    level: &impl Level,
    targets: &[[i32; 3]],
    range: f64,
    reach: i32,
) -> (Vec<[i32; 3]>, Option<usize>) {
    let height = tall(e);
    let start = start_node(e, level);
    find_path_multi(
        level,
        start,
        targets,
        height,
        range,
        reach,
        Moves::of(e, true),
    )
}

/// True when a mob of a height standing at a block can walk to a target.
pub(crate) fn reaches_from(
    level: &impl BlockView,
    start: [i32; 3],
    target: [i32; 3],
    height: i32,
    range: f64,
    reach: i32,
) -> bool {
    let moves = Moves {
        doors: true,
        ..Moves::default()
    };
    find_path_multi(level, start, &[target], height, range, reach, moves)
        .1
        .is_some()
}

fn start_node<P>(e: &Entity<P>, level: &impl Level) -> [i32; 3] {
    if air_nav::space_of(e).is_some() {
        return air_nav::start(e);
    }
    // Swimmers start at the low corner of their box.
    if e.in_water && swims(e) {
        let b = e.bbox();
        return block_at(Vec3::new(b.min.x, b.min.y + 0.5, b.min.z));
    }
    let x = mth::floor(e.pos.x);
    let z = mth::floor(e.pos.z);
    let mut y = if e.on_ground {
        mth::floor(e.pos.y + 0.5)
    } else {
        mth::floor(e.pos.y)
    };
    if !e.on_ground && !e.in_water {
        // Falling mobs plan from the ground below.
        for _ in 0..8 {
            if blocked(level.block(x, y - 1, z)) {
                break;
            }
            y -= 1;
        }
    }
    [x, y, z]
}

/// Plans a path to a position without following it.
pub(crate) fn plan<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    target: Vec3,
) -> Option<Vec<[i32; 3]>> {
    plan_for(e, level, target, None)
}

/// Plans a path to the place of an entity.
pub(crate) fn plan_for<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    target: Vec3,
    of: Option<i32>,
) -> Option<Vec<[i32; 3]>> {
    if crate::mob_hooks::pathfind(e, target, of) {
        return None;
    }
    let height = tall(e);
    let start = start_node(e, level);
    let goal = block_at(target);
    let range = search_range(e);
    let doors = e.m().nav.opens_doors;
    let path = find_path(level, start, goal, height, range, Moves::of(e, doors));
    if path.len() <= 1 && path.first() == Some(&start) && start != goal {
        return None;
    }
    Some(path)
}

/// Starts following a planned path.
pub(crate) fn follow_path<P>(e: &mut Entity<P>, path: Vec<[i32; 3]>, speed: f64) {
    let m = e.m();
    m.nav.wanted = path.last().copied();
    m.nav.path = path;
    m.nav.news = true;
    m.nav.index = 0;
    m.nav.speed = speed;
    m.nav.reset_timeout();
}

/// Plans a path close to a block. True when it gets there.
pub(crate) fn plan_near<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    reach: i32,
) -> Option<(Vec<[i32; 3]>, bool)> {
    if crate::mob_hooks::pathfind(e, Vec3::from_array(to.map(f64::from)), None) {
        return None;
    }
    let range = search_range(e);
    let (path, hit) = plan_multi(e, level, &[to], range, reach);
    Some((path, hit.is_some()))
}

/// Follows a path close to a block. True when it gets there.
pub(crate) fn move_near<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    to: [i32; 3],
    reach: i32,
    speed: f64,
) -> bool {
    let Some((path, there)) = plan_near(e, level, to, reach) else {
        e.m().nav.stop();
        return false;
    };
    follow_path(e, path, speed);
    e.m().nav.wanted = Some(to);
    there
}

// How far a mob looks for a way.
fn search_range<P>(e: &mut Entity<P>) -> f64 {
    let range = e.m().follow_range;
    // Bees find their way back over a long distance.
    let least = if e.kind.name == "minecraft:bee" {
        48.0
    } else {
        0.0
    };
    range.max(least)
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
    match plan_for(e, level, target, of) {
        Some(path) => {
            follow_path(e, path, speed);
            super::sun::keep_shaded(e, level);
            e.m().nav.wanted = Some(block_at(target));
            !e.m().nav.path.is_empty()
        }
        None => {
            e.m().nav.stop();
            false
        }
    }
}

fn block_at(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

/// Walks on to a position and plans again only when its block changed.
pub(crate) fn keep_moving_to<P>(e: &mut Entity<P>, level: &impl Level, target: Vec3, speed: f64) {
    let nav = &mut e.m().nav;
    if !nav.is_done() && nav.wanted == Some(block_at(target)) {
        nav.speed = speed;
        return;
    }
    move_to(e, level, target, speed);
}

fn ground_y(level: &impl Level, p: Vec3) -> f64 {
    let b = [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)];
    let below = level.block(b[0], b[1] - 1, b[2]);
    if blocks::is_air_state(below) {
        return p.y;
    }
    let top = blocks::collision_boxes(below)
        .iter()
        .map(|c| c[4])
        .fold(0.0f64, f64::max);
    (b[1] - 1) as f64 + top
}

/// Advances along the path and steers the move control.
pub(crate) fn tick<P>(e: &mut Entity<P>, level: &impl Level) {
    e.m().nav.tick += 1;
    if e.m().nav.is_done() {
        return;
    }
    if air_nav::space_of(e).is_some() {
        return air_nav::follow(e);
    }
    let width = e.size().width;
    let offset = (width + 1.0) as i32 as f64 * 0.5;
    if e.on_ground || e.in_water || e.in_lava {
        follow(e, level);
    } else {
        let pos = e.pos;
        let on_ground = e.on_ground;
        let nav = &mut e.m().nav;
        let n = nav.path[nav.index];
        let next = Vec3::new(n[0] as f64 + offset, n[1] as f64, n[2] as f64 + offset);
        if pos.y > next.y
            && !on_ground
            && mth::floor(pos.x) == mth::floor(next.x)
            && mth::floor(pos.z) == mth::floor(next.z)
        {
            nav.index += 1;
        }
    }
    let nav = &e.m().nav;
    if nav.is_done() {
        return;
    }
    let n = nav.path[nav.index];
    let speed = nav.speed;
    let target = Vec3::new(n[0] as f64 + offset, n[1] as f64, n[2] as f64 + offset);
    // Swimmers aim at the node itself.
    let y = if swims(e) {
        target.y
    } else {
        ground_y(level, target)
    };
    e.m()
        .move_ctl
        .set_wanted(Vec3::new(target.x, y, target.z), speed);
}

// A swimmer heads for the next node once it has a clear way or passed this one.
fn cuts_ahead<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let Some(nav) = e.mob().map(|m| &m.nav).filter(|_| swims(e)) else {
        return false;
    };
    let (Some(&n), Some(&after)) = (nav.path.get(nav.index), nav.path.get(nav.index + 1)) else {
        return false;
    };
    // Nodes beside fire or cactus and doors are never cut.
    let near = |d: [i32; 3]| level.block(n[0] + d[0], n[1] + d[1], n[2] + d[2]);
    let around =
        (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [x, y, z])));
    if mob_door(near([0, 0, 0])) || around.map(near).any(dangerous) {
        return false;
    }
    let half = f64::from(e.size().height) * 0.5;
    let at = Vec3::new(e.pos.x, e.pos.y + half, e.pos.z);
    let here = super::random_pos::bottom_center(n);
    let to_here = here - at;
    if to_here.length_sqr() >= 4.0 {
        return false;
    }
    if e.in_water || e.in_lava {
        let offset = f64::from((e.size().width + 1.0) as i32) * 0.5;
        let (x, z) = (f64::from(n[0]) + offset, f64::from(n[2]) + offset);
        let to = Vec3::new(x, f64::from(n[1]) + half, z);
        if crate::physics::clip_blocks_for(level, at, to, &e.shaper()).is_none() {
            return true;
        }
    }
    let to_next = super::random_pos::bottom_center(after) - at;
    if to_next.length_sqr() >= to_here.length_sqr() && to_here.length_sqr() >= 0.5 {
        return false;
    }
    let (a, b) = (to_here.normalize(), to_next.normalize());
    a.x * b.x + a.y * b.y + a.z * b.z < 0.0
}

fn follow<P>(e: &mut Entity<P>, level: &impl Level) {
    let width = e.size().width;
    let ahead = cuts_ahead(e, level);
    let max = if width > 0.75 {
        width / 2.0
    } else {
        0.75 - width / 2.0
    } as f64;
    let pos = e.pos;
    let mob_pos = Vec3::new(pos.x, mth::floor(pos.y) as f64, pos.z);
    let speed = e.m().speed;
    let now = level.tick();
    let nav = &mut e.m().nav;
    let n = nav.path[nav.index];
    let xd = (pos.x - (n[0] as f64 + 0.5)).abs();
    let yd = (pos.y - n[1] as f64).abs();
    let zd = (pos.z - (n[2] as f64 + 0.5)).abs();
    if xd < max && zd < max && yd < 1.0 || ahead {
        nav.index += 1;
    }
    // Stuck and timeout detection.
    if nav.tick - nav.last_stuck_check > 100 {
        let effective = if speed >= 1.0 { speed } else { speed * speed };
        let threshold = (effective * 100.0 * 0.25) as f64;
        let stuck = mob_pos.distance_sqr(nav.last_stuck_pos) < threshold * threshold;
        nav.last_stuck_check = nav.tick;
        nav.last_stuck_pos = mob_pos;
        if stuck {
            nav.stop();
            return;
        }
    }
    if !nav.is_done() {
        let n = nav.path[nav.index];
        if nav.timeout_node == Some(n) {
            nav.timeout_timer += now.saturating_sub(nav.last_timeout_check) as f64;
        } else {
            nav.timeout_node = Some(n);
            let d = mob_pos
                .distance_sqr(Vec3::new(n[0] as f64 + 0.5, n[1] as f64, n[2] as f64 + 0.5))
                .sqrt();
            nav.timeout_limit = if speed > 0.0 {
                d / speed as f64 * 20.0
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
}

pub(crate) fn is_solid(level: &impl BlockView, p: [i32; 3]) -> bool {
    blocks::is_solid(level.block(p[0], p[1], p[2]))
}

pub(crate) fn has_malus(level: &impl BlockView, p: [i32; 3]) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    blocked(s) || dangerous(s) || blocks::fluid(s) == Fluid::Water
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
    let walks_lava = Moves::of(e, false).lava;
    for _ in 0..10 {
        let dx = e.rng.next_int(2 * h + 1) - h;
        let dy = e.rng.next_int(2 * v + 1) - v;
        let dz = e.rng.next_int(2 * h + 1) - h;
        let mut p = [
            mth::floor(dx as f64 + e.pos.x),
            mth::floor(dy as f64 + e.pos.y),
            mth::floor(dz as f64 + e.pos.z),
        ];
        let (min_y, max_y) = magnetite_data::dims::y_range(e.dim);
        if p[1] < min_y || p[1] > max_y {
            continue;
        }
        let lava = walks_lava && blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Lava;
        if !lava && !blocks::is_solid_render(level.block(p[0], p[1] - 1, p[2])) {
            continue;
        }
        if land {
            while p[1] <= max_y + 1 && is_solid(level, p) {
                p[1] += 1;
            }
        }
        if !lava && has_malus(level, p) {
            continue;
        }
        let w = super::random_pos::walk_value(e, level, p);
        if w > best.map_or(f64::NEG_INFINITY, |b| b.1) {
            best = Some((p, w));
        }
    }
    best.map(|(p, _)| Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::tests::TestWorld;

    #[test]
    fn path_goes_around_a_wall() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        for z in -2..=2 {
            w.blocks.insert([2, 0, z], stone);
            w.blocks.insert([2, 1, z], stone);
        }
        let path = find_path(&w, [0, 0, 0], [4, 0, 0], 2, 16.0, Moves::default());
        assert_eq!(path[0], [0, 0, 0]);
        let last = *path.last().unwrap();
        assert!(
            (0..3).map(|i| (last[i] - [4, 0, 0][i]).abs()).sum::<i32>() <= 1,
            "{path:?}"
        );
        assert!(
            path.iter()
                .all(|p| !(p[0] == 2 && (-2..=2).contains(&p[2])))
        );
    }

    #[test]
    fn flyers_plan_over_a_wall() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        for (y, z) in (0..4).flat_map(|y| (-9..=9).map(move |z| (y, z))) {
            w.blocks.insert([2, y, z], stone);
        }
        let moves = Moves {
            space: Some(Space::Air),
            ..Moves::default()
        };
        let path = find_path(&w, [0, 1, 0], [5, 2, 0], 1, 32.0, moves);
        assert!(path.iter().any(|p| p[1] >= 4), "{path:?}");
        assert!(path.iter().all(|p| p[0] != 2 || p[1] >= 4));
        assert!(dist(*path.last().unwrap(), [5, 2, 0]) <= 1.0);
    }

    #[test]
    fn swimmers_rise_through_water_walkers_cannot() {
        let mut w = TestWorld::default();
        let water = blocks::default_state("water").unwrap();
        for y in -4..=-1 {
            for x in -1..=1 {
                for z in -1..=1 {
                    w.blocks.insert([x, y, z], water);
                }
            }
        }
        let near = |p: &[[i32; 3]]| {
            let last = *p.last().unwrap();
            (0..3).map(|i| (last[i] - [1, 0, 0][i]).abs()).sum::<i32>() <= 1
        };
        let walk = find_path(&w, [0, -4, 0], [1, 0, 0], 1, 16.0, Moves::default());
        assert!(!near(&walk), "{walk:?}");
        let swim = Moves {
            swim: true,
            ..Moves::default()
        };
        let swim = find_path(&w, [0, -4, 0], [1, 0, 0], 1, 16.0, swim);
        assert!(near(&swim), "{swim:?}");
        assert!(swim.contains(&[0, -2, 0]), "{swim:?}");
    }

    #[test]
    fn ravagers_plan_through_leaves() {
        let mut w = TestWorld::default();
        let leaves = blocks::default_state("oak_leaves").unwrap();
        // A hedge two high across the way.
        for z in -20..=20 {
            w.blocks.insert([2, 0, z], leaves);
            w.blocks.insert([2, 1, z], leaves);
        }
        let reached = |p: &[[i32; 3]]| p.last() == Some(&[4, 0, 0]) || p.contains(&[3, 0, 0]);
        let walk = find_path(&w, [0, 0, 0], [4, 0, 0], 3, 16.0, Moves::default());
        assert!(!reached(&walk), "{walk:?}");
        let ravager = Moves {
            leaves: true,
            ..Moves::default()
        };
        let through = find_path(&w, [0, 0, 0], [4, 0, 0], 3, 16.0, ravager);
        assert!(through.contains(&[2, 0, 0]), "{through:?}");
    }

    #[test]
    fn path_climbs_one_block() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        for z in -5..=5 {
            for x in 2..6 {
                w.blocks.insert([x, 0, z], stone);
            }
        }
        let path = find_path(&w, [0, 0, 0], [4, 1, 0], 2, 16.0, Moves::default());
        assert!(path.iter().any(|p| p[1] == 1), "{path:?}");
    }
}
