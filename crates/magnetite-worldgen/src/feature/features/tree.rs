// The tree feature with trunk, foliage and root placers and tree decorators.

use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{DIRS, Dir, HORIZONTAL, between, between_closed, p, shuffle};
use crate::feature::provider::{IntProvider, StateProvider, jbool, jf, jint, jstr};
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

pub use crate::feature::java_hash_set::JSet;

fn sorted_by_y(set: &JSet) -> Vec<Pos> {
    let mut v = set.to_vec();
    v.sort_by_key(|q| q.y);
    v
}

/// A foliage attachment point.
#[derive(Clone, Copy)]
pub struct Attach {
    pos: Pos,
    radius_offset: i32,
    height_offset: i32,
    size_x: i32,
    size_z: i32,
}

impl Attach {
    fn new(pos: Pos, radius_offset: i32, double: bool) -> Attach {
        let s = if double { 2 } else { 1 };
        Attach {
            pos,
            radius_offset,
            height_offset: 0,
            size_x: s,
            size_z: s,
        }
    }
    fn double(&self) -> bool {
        self.size_x == 2 && self.size_z == 2
    }
}

/// Positions placed by one tree.
#[derive(Default)]
pub(super) struct Placed {
    trunks: JSet,
    foliage: JSet,
    roots: JSet,
    pub(super) decorations: Vec<Pos>,
}

pub(crate) fn valid_tree_pos(r: &Region, q: Pos) -> bool {
    let s = r.get(q);
    block_states::is_air(s) || block_states::in_tag("replaceable_by_trees", s)
}

fn is_air_or_leaves(r: &Region, q: Pos) -> bool {
    let s = r.get(q);
    block_states::is_air(s) || block_states::in_tag("leaves", s)
}

#[derive(Clone)]
enum TrunkKind {
    Straight,
    Forking,
    Giant,
    MegaJungle,
    DarkOak,
    Fancy,
    Bending {
        min_leaves: i32,
        bend: IntProvider,
    },
    Upwards {
        steps: IntProvider,
        prob: f32,
        length: IntProvider,
        grow: Arc<Vec<bool>>,
    },
    Cherry {
        count: IntProvider,
        horizontal: IntProvider,
        start: (i32, i32),
        end: IntProvider,
    },
    Poplar {
        above: IntProvider,
        branches: IntProvider,
    },
}

struct Trunk {
    base: i32,
    a: i32,
    b: i32,
    kind: TrunkKind,
}

fn uniform_plain(v: &Value) -> (i32, i32) {
    (jint(v, "min_inclusive", 0), jint(v, "max_inclusive", 0))
}

impl Trunk {
    fn parse(v: &Value) -> Trunk {
        let kind = match short(jstr(v, "type")) {
            "straight_trunk_placer" => TrunkKind::Straight,
            "forking_trunk_placer" => TrunkKind::Forking,
            "giant_trunk_placer" => TrunkKind::Giant,
            "mega_jungle_trunk_placer" => TrunkKind::MegaJungle,
            "dark_oak_trunk_placer" => TrunkKind::DarkOak,
            "fancy_trunk_placer" => TrunkKind::Fancy,
            "bending_trunk_placer" => TrunkKind::Bending {
                min_leaves: jint(v, "min_height_for_leaves", 1),
                bend: IntProvider::parse(&v["bend_length"]),
            },
            "upwards_branching_trunk_placer" => TrunkKind::Upwards {
                steps: IntProvider::parse(&v["extra_branch_steps"]),
                prob: jf(v, "place_branch_per_log_probability", 0.0) as f32,
                length: IntProvider::parse(&v["extra_branch_length"]),
                grow: crate::feature::provider::block_set(&v["can_grow_through"]),
            },
            "cherry_trunk_placer" => TrunkKind::Cherry {
                count: IntProvider::parse(&v["branch_count"]),
                horizontal: IntProvider::parse(&v["branch_horizontal_length"]),
                start: uniform_plain(&v["branch_start_offset_from_top"]),
                end: IntProvider::parse(&v["branch_end_offset_from_top"]),
            },
            "poplar_trunk_placer" => TrunkKind::Poplar {
                above: IntProvider::parse(&v["trunk_height_above_branches"]),
                branches: IntProvider::parse(&v["branch_amount"]),
            },
            other => panic!("unknown trunk placer {other}"),
        };
        Trunk {
            base: jint(v, "base_height", 0),
            a: jint(v, "height_rand_a", 0),
            b: jint(v, "height_rand_b", 0),
            kind,
        }
    }

    fn tree_height(&self, rng: &mut Rng) -> i32 {
        self.base + rng.next_int_bound(self.a + 1) + rng.next_int_bound(self.b + 1)
    }

    fn valid(&self, r: &Region, q: Pos) -> bool {
        if let TrunkKind::Upwards { grow, .. } = &self.kind {
            return valid_tree_pos(r, q) || grow[r.get(q) as usize];
        }
        valid_tree_pos(r, q)
    }

    fn is_free(&self, r: &Region, q: Pos) -> bool {
        self.valid(r, q) || block_states::in_tag("logs", r.get(q))
    }
}

struct Ctx<'a> {
    cfg: &'a TreeCfg,
    placed: Placed,
}

fn set_trunk(c: &mut Ctx, r: &mut Region, q: Pos, s: u32) {
    c.placed.trunks.insert(q);
    r.set(q, s);
}

fn place_below(c: &mut Ctx, r: &mut Region, rng: &mut Rng, q: Pos) {
    if let Some(s) = c.cfg.below.optional(r, rng, q) {
        set_trunk(c, r, q, s);
    }
}

fn place_log(c: &mut Ctx, r: &mut Region, rng: &mut Rng, q: Pos, modifier: Option<&str>) -> bool {
    if c.cfg.trunk_placer.valid(r, q) {
        let mut s = c.cfg.trunk.state(r, rng, q);
        if let Some(axis) = modifier {
            s = block_states::with(s, "axis", axis);
        }
        set_trunk(c, r, q, s);
        true
    } else {
        false
    }
}

fn place_log_if_free(c: &mut Ctx, r: &mut Region, rng: &mut Rng, q: Pos) {
    if c.cfg.trunk_placer.is_free(r, q) {
        place_log(c, r, rng, q, None);
    }
}

fn random_horizontal(rng: &mut Rng) -> Dir {
    HORIZONTAL[rng.next_int_bound(4) as usize]
}

fn place_trunk(c: &mut Ctx, r: &mut Region, rng: &mut Rng, height: i32, o: Pos) -> Vec<Attach> {
    let t = &c.cfg.trunk_placer;
    let kind = t.kind.clone();
    match kind {
        TrunkKind::Straight => {
            place_below(c, r, rng, o.below());
            for y in 0..height {
                place_log(c, r, rng, o.above_n(y), None);
            }
            vec![Attach::new(o.above_n(height), 0, false)]
        }
        TrunkKind::Forking => {
            place_below(c, r, rng, o.below());
            let mut out = Vec::new();
            let lean = random_horizontal(rng);
            let lean_height = height - rng.next_int_bound(4) - 1;
            let mut lean_steps = 3 - rng.next_int_bound(3);
            let (mut tx, mut tz) = (o.x, o.z);
            let mut ey: Option<i32> = None;
            for yo in 0..height {
                let yy = o.y + yo;
                if yo >= lean_height && lean_steps > 0 {
                    let (dx, _, dz) = lean.step();
                    tx += dx;
                    tz += dz;
                    lean_steps -= 1;
                }
                if place_log(c, r, rng, p(tx, yy, tz), None) {
                    ey = Some(yy + 1);
                }
            }
            if let Some(e) = ey {
                out.push(Attach::new(p(tx, e, tz), 1, false));
            }
            tx = o.x;
            tz = o.z;
            let branch_dir = random_horizontal(rng);
            if branch_dir != lean {
                let branch_pos = lean_height - rng.next_int_bound(2) - 1;
                let mut branch_steps = 1 + rng.next_int_bound(3);
                ey = None;
                let mut yo = branch_pos;
                while yo < height && branch_steps > 0 {
                    if yo >= 1 {
                        let yy = o.y + yo;
                        let (dx, _, dz) = branch_dir.step();
                        tx += dx;
                        tz += dz;
                        if place_log(c, r, rng, p(tx, yy, tz), None) {
                            ey = Some(yy + 1);
                        }
                    }
                    yo += 1;
                    branch_steps -= 1;
                }
                if let Some(e) = ey {
                    out.push(Attach::new(p(tx, e, tz), 0, false));
                }
            }
            out
        }
        TrunkKind::Giant | TrunkKind::MegaJungle => {
            let below = o.below();
            place_below(c, r, rng, below);
            place_below(c, r, rng, below.rel(Dir::East));
            place_below(c, r, rng, below.rel(Dir::South));
            place_below(c, r, rng, below.rel(Dir::South).rel(Dir::East));
            for hh in 0..height {
                place_log_if_free(c, r, rng, o.off(0, hh, 0));
                if hh < height - 1 {
                    place_log_if_free(c, r, rng, o.off(1, hh, 0));
                    place_log_if_free(c, r, rng, o.off(1, hh, 1));
                    place_log_if_free(c, r, rng, o.off(0, hh, 1));
                }
            }
            let mut out = vec![Attach::new(o.above_n(height), 0, true)];
            if matches!(kind, TrunkKind::MegaJungle) {
                let mut bh = height - 2 - rng.next_int_bound(4);
                while bh > height / 2 {
                    let angle = rng.next_float() * 6.2831855f32;
                    let (mut bx, mut bz) = (0, 0);
                    for b in 0..5 {
                        bx = (1.5f32 + crate::feature::pos::cos(angle as f64) * b as f32) as i32;
                        bz = (1.5f32 + crate::feature::pos::sin(angle as f64) * b as f32) as i32;
                        place_log(c, r, rng, o.off(bx, bh - 3 + b / 2, bz), None);
                    }
                    out.push(Attach::new(o.off(bx, bh, bz), -2, false));
                    bh -= 2 + rng.next_int_bound(4);
                }
            }
            out
        }
        TrunkKind::DarkOak => {
            let mut out = Vec::new();
            let below = o.below();
            place_below(c, r, rng, below);
            place_below(c, r, rng, below.rel(Dir::East));
            place_below(c, r, rng, below.rel(Dir::South));
            place_below(c, r, rng, below.rel(Dir::South).rel(Dir::East));
            let lean = random_horizontal(rng);
            let lean_height = height - rng.next_int_bound(4);
            let mut lean_steps = 2 - rng.next_int_bound(3);
            let (x, y, z) = (o.x, o.y, o.z);
            let (mut tx, mut tz) = (x, z);
            let ey = y + height - 1;
            for dy in 0..height {
                if dy >= lean_height && lean_steps > 0 {
                    let (dx, _, dz) = lean.step();
                    tx += dx;
                    tz += dz;
                    lean_steps -= 1;
                }
                let yy = y + dy;
                let bp = p(tx, yy, tz);
                if is_air_or_leaves(r, bp) {
                    place_log(c, r, rng, bp, None);
                    place_log(c, r, rng, bp.rel(Dir::East), None);
                    place_log(c, r, rng, bp.rel(Dir::South), None);
                    place_log(c, r, rng, bp.rel(Dir::East).rel(Dir::South), None);
                }
            }
            out.push(Attach::new(p(tx, ey, tz), 0, true));
            for ox in -1..=2 {
                for oz in -1..=2 {
                    if (!(0..=1).contains(&ox) || !(0..=1).contains(&oz))
                        && rng.next_int_bound(3) <= 0
                    {
                        let length = rng.next_int_bound(3) + 2;
                        for by in 0..length {
                            place_log(c, r, rng, p(x + ox, ey - by - 1, z + oz), None);
                        }
                        out.push(Attach::new(p(x + ox, ey, z + oz), 0, false));
                    }
                }
            }
            out
        }
        TrunkKind::Fancy => place_fancy(c, r, rng, height, o),
        TrunkKind::Bending { min_leaves, bend } => {
            let dir = random_horizontal(rng);
            let log_height = height - 1;
            let mut pos = o;
            place_below(c, r, rng, pos.below());
            let mut pts = Vec::new();
            for i in 0..=log_height {
                if i + 1 >= log_height + rng.next_int_bound(2) {
                    pos = pos.rel(dir);
                }
                if valid_tree_pos(r, pos) {
                    place_log(c, r, rng, pos, None);
                }
                if i >= min_leaves {
                    pts.push(Attach::new(pos, 0, false));
                }
                pos = pos.above();
            }
            let dir_len = bend.sample(rng);
            for _ in 0..=dir_len {
                if valid_tree_pos(r, pos) {
                    place_log(c, r, rng, pos, None);
                }
                pts.push(Attach::new(pos, 0, false));
                pos = pos.rel(dir);
            }
            pts
        }
        TrunkKind::Upwards {
            steps,
            prob,
            length,
            ..
        } => {
            let mut out = Vec::new();
            for hp in 0..height {
                let cur = o.y + hp;
                let lp = p(o.x, cur, o.z);
                if place_log(c, r, rng, lp, None) && hp < height - 1 && rng.next_float() < prob {
                    let dir = random_horizontal(rng);
                    let len = length.sample(rng);
                    let bpos = 0.max(len - length.sample(rng) - 1);
                    let bsteps = steps.sample(rng);
                    place_branch(c, r, rng, height, &mut out, lp, cur, dir, bpos, bsteps);
                }
                if hp == height - 1 {
                    out.push(Attach::new(p(o.x, cur + 1, o.z), 0, false));
                }
            }
            out
        }
        TrunkKind::Cherry {
            count,
            horizontal,
            start,
            end,
        } => {
            place_below(c, r, rng, o.below());
            let second = (start.0, start.1 - 1);
            let first_off = 0.max(height - 1 + between(rng, start.0, start.1));
            let mut second_off = 0.max(height - 1 + between(rng, second.0, second.1));
            if second_off >= first_off {
                second_off += 1;
            }
            let branch_count = count.sample(rng);
            let middle = branch_count == 3;
            let both = branch_count >= 2;
            let trunk_height = if middle {
                height
            } else if both {
                first_off.max(second_off) + 1
            } else {
                first_off + 1
            };
            for y in 0..trunk_height {
                place_log(c, r, rng, o.above_n(y), None);
            }
            let mut out = Vec::new();
            if middle {
                out.push(Attach::new(o.above_n(trunk_height), 0, false));
            }
            let tdir = random_horizontal(rng);
            let axis = tdir.axis();
            out.push(cherry_branch(
                c,
                r,
                rng,
                height,
                o,
                axis,
                tdir,
                first_off,
                first_off < trunk_height - 1,
                &horizontal,
                &end,
            ));
            if both {
                out.push(cherry_branch(
                    c,
                    r,
                    rng,
                    height,
                    o,
                    axis,
                    tdir.opposite(),
                    second_off,
                    second_off < trunk_height - 1,
                    &horizontal,
                    &end,
                ));
            }
            out
        }
        TrunkKind::Poplar { above, branches } => {
            place_below(c, r, rng, o.below());
            let up_to = height - above.sample(rng);
            for y in 0..height {
                place_log(c, r, rng, o.above_n(y), None);
                let mut dirs = DIRS.to_vec();
                shuffle(&mut dirs, rng);
                let dirs: Vec<Dir> = dirs.into_iter().filter(|d| d.is_horizontal()).collect();
                if up_to - 1 == y {
                    let n = branches.sample(rng);
                    for d in dirs.iter().take(n as usize) {
                        place_log(c, r, rng, o.above_n(y).rel(*d), Some(d.axis()));
                    }
                }
            }
            vec![Attach::new(o.above_n(up_to), 0, false)]
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn place_branch(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    height: i32,
    out: &mut Vec<Attach>,
    log_pos: Pos,
    cur: i32,
    dir: Dir,
    branch_pos: i32,
    mut steps: i32,
) {
    let mut along = cur + branch_pos;
    let (mut lx, mut lz) = (log_pos.x, log_pos.z);
    let mut idx = branch_pos;
    while idx < height && steps > 0 {
        if idx >= 1 {
            let ph = cur + idx;
            let (dx, _, dz) = dir.step();
            lx += dx;
            lz += dz;
            along = ph;
            if place_log(c, r, rng, p(lx, ph, lz), None) {
                along += 1;
            }
            out.push(Attach::new(p(lx, ph, lz), 0, false));
        }
        idx += 1;
        steps -= 1;
    }
    if along - cur > 1 {
        let fp = p(lx, along, lz);
        out.push(Attach::new(fp, 0, false));
        out.push(Attach::new(fp.below_n(2), 0, false));
    }
}

#[allow(clippy::too_many_arguments)]
fn cherry_branch(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    height: i32,
    o: Pos,
    axis: &str,
    dir: Dir,
    offset: i32,
    middle_up: bool,
    horizontal: &IntProvider,
    end: &IntProvider,
) -> Attach {
    let mut lp = o.above_n(offset);
    let end_off = height - 1 + end.sample(rng);
    let extend = middle_up || end_off < offset;
    let dist = horizontal.sample(rng) + if extend { 1 } else { 0 };
    let end_pos = o.rel_n(dir, dist).above_n(end_off);
    let steps = if extend { 2 } else { 1 };
    for _ in 0..steps {
        lp = lp.rel(dir);
        place_log(c, r, rng, lp, Some(axis));
    }
    let vert = if end_pos.y > lp.y { Dir::Up } else { Dir::Down };
    loop {
        let d = lp.manhattan(end_pos);
        if d == 0 {
            return Attach::new(end_pos.above(), 0, false);
        }
        let chance = (end_pos.y - lp.y).abs() as f32 / d as f32;
        let grow = rng.next_float() < chance;
        lp = lp.rel(if grow { vert } else { dir });
        place_log(c, r, rng, lp, if grow { None } else { Some(axis) });
    }
}

struct FancyCoords {
    attach: Attach,
    branch_base: i32,
}

fn fancy_shape(height: i32, y: i32) -> f32 {
    if (y as f32) < height as f32 * 0.3f32 {
        return -1.0;
    }
    let radius = height as f32 / 2.0f32;
    let adjacent = radius - y as f32;
    let mut distance = (radius * radius - adjacent * adjacent).sqrt();
    if adjacent == 0.0 {
        distance = radius;
    } else if adjacent.abs() >= radius {
        return 0.0;
    }
    distance * 0.5f32
}

fn make_limb(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    start: Pos,
    end: Pos,
    do_place: bool,
) -> bool {
    if !do_place && start == end {
        return true;
    }
    let delta = p(end.x - start.x, end.y - start.y, end.z - start.z);
    let steps = delta.x.abs().max(delta.y.abs().max(delta.z.abs()));
    let dx = delta.x as f32 / steps as f32;
    let dy = delta.y as f32 / steps as f32;
    let dz = delta.z as f32 / steps as f32;
    for i in 0..=steps {
        let bp = start.off(
            (0.5f32 + i as f32 * dx).floor() as i32,
            (0.5f32 + i as f32 * dy).floor() as i32,
            (0.5f32 + i as f32 * dz).floor() as i32,
        );
        if do_place {
            let xd = (bp.x - start.x).abs();
            let zd = (bp.z - start.z).abs();
            let md = xd.max(zd);
            let axis = if md > 0 {
                if xd == md { "x" } else { "z" }
            } else {
                "y"
            };
            place_log(c, r, rng, bp, Some(axis));
        } else if !c.cfg.trunk_placer.is_free(r, bp) {
            return false;
        }
    }
    true
}

fn place_fancy(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    tree_height: i32,
    o: Pos,
) -> Vec<Attach> {
    let height = tree_height + 2;
    let trunk_height = (height as f64 * 0.618).floor() as i32;
    place_below(c, r, rng, o.below());
    let clusters = 1.min((1.382f64 + (1.0 * height as f64 / 13.0).powi(2)).floor() as i32);
    let trunk_top = o.y + trunk_height;
    let mut rel_y = height - 5;
    let mut coords: Vec<FancyCoords> = vec![FancyCoords {
        attach: Attach::new(o.above_n(rel_y), 0, false),
        branch_base: trunk_top,
    }];
    while rel_y >= 0 {
        let shape = fancy_shape(height, rel_y);
        if shape >= 0.0 {
            for _ in 0..clusters {
                let radius = 1.0 * shape as f64 * (rng.next_float() as f64 + 0.328);
                let angle = (rng.next_float() * 2.0f32) as f64 * std::f64::consts::PI;
                let x = radius * angle.sin() + 0.5;
                let z = radius * angle.cos() + 0.5;
                let check_start = o.off(x.floor() as i32, rel_y - 1, z.floor() as i32);
                let check_end = check_start.above_n(5);
                if make_limb(c, r, rng, check_start, check_end, false) {
                    let dx = o.x - check_start.x;
                    let dz = o.z - check_start.z;
                    let bh = check_start.y as f64 - ((dx * dx + dz * dz) as f64).sqrt() * 0.381;
                    let branch_top = if bh > trunk_top as f64 {
                        trunk_top
                    } else {
                        bh as i32
                    };
                    let base = p(o.x, branch_top, o.z);
                    if make_limb(c, r, rng, base, check_start, false) {
                        coords.push(FancyCoords {
                            attach: Attach::new(check_start, 0, false),
                            branch_base: base.y,
                        });
                    }
                }
            }
        }
        rel_y -= 1;
    }
    make_limb(c, r, rng, o, o.above_n(trunk_height), true);
    for e in &coords {
        let bb = e.branch_base;
        let base = p(o.x, bb, o.z);
        if base != e.attach.pos && (bb - o.y) as f64 >= height as f64 * 0.2 {
            make_limb(c, r, rng, base, e.attach.pos, true);
        }
    }
    let mut out = Vec::new();
    for e in &coords {
        if ((e.branch_base - o.y) as f64) >= height as f64 * 0.2 {
            out.push(e.attach);
        }
    }
    out
}

#[derive(Clone)]
enum FoliageKind {
    Blob {
        height: i32,
    },
    Fancy {
        height: i32,
    },
    Bush {
        height: i32,
    },
    Acacia,
    MegaJungle {
        height: i32,
    },
    Pine {
        height: IntProvider,
    },
    Spruce {
        trunk_height: IntProvider,
    },
    MegaPine {
        crown: IntProvider,
    },
    DarkOak,
    RandomSpread {
        height: IntProvider,
        attempts: i32,
    },
    Cherry {
        height: IntProvider,
        wide_hole: f32,
        corner_hole: f32,
        hang: f32,
        hang_ext: f32,
    },
    Poplar {
        height: IntProvider,
        side_hole: f32,
    },
}

struct Foliage {
    radius: IntProvider,
    offset: IntProvider,
    kind: FoliageKind,
}

impl Foliage {
    fn parse(v: &Value) -> Foliage {
        let h = || jint(v, "height", 0);
        let hp = || IntProvider::parse(&v["height"]);
        let kind = match short(jstr(v, "type")) {
            "blob_foliage_placer" => FoliageKind::Blob { height: h() },
            "fancy_foliage_placer" => FoliageKind::Fancy { height: h() },
            "bush_foliage_placer" => FoliageKind::Bush { height: h() },
            "acacia_foliage_placer" => FoliageKind::Acacia,
            "jungle_foliage_placer" => FoliageKind::MegaJungle { height: h() },
            "pine_foliage_placer" => FoliageKind::Pine { height: hp() },
            "spruce_foliage_placer" => FoliageKind::Spruce {
                trunk_height: IntProvider::parse(&v["trunk_height"]),
            },
            "mega_pine_foliage_placer" => FoliageKind::MegaPine {
                crown: IntProvider::parse(&v["crown_height"]),
            },
            "dark_oak_foliage_placer" => FoliageKind::DarkOak,
            "random_spread_foliage_placer" => FoliageKind::RandomSpread {
                height: IntProvider::parse(&v["foliage_height"]),
                attempts: jint(v, "leaf_placement_attempts", 0),
            },
            "cherry_foliage_placer" => FoliageKind::Cherry {
                height: hp(),
                wide_hole: jf(v, "wide_bottom_layer_hole_chance", 0.0) as f32,
                corner_hole: jf(v, "corner_hole_chance", 0.0) as f32,
                hang: jf(v, "hanging_leaves_chance", 0.0) as f32,
                hang_ext: jf(v, "hanging_leaves_extension_chance", 0.0) as f32,
            },
            "poplar_foliage_placer" => FoliageKind::Poplar {
                height: hp(),
                side_hole: jf(v, "side_hole_chance", 0.0) as f32,
            },
            other => panic!("unknown foliage placer {other}"),
        };
        Foliage {
            radius: IntProvider::parse(&v["radius"]),
            offset: IntProvider::parse(&v["offset"]),
            kind,
        }
    }

    fn height(&self, rng: &mut Rng, tree_height: i32) -> i32 {
        match &self.kind {
            FoliageKind::Blob { height }
            | FoliageKind::Fancy { height }
            | FoliageKind::Bush { height }
            | FoliageKind::MegaJungle { height } => *height,
            FoliageKind::Acacia => 0,
            FoliageKind::DarkOak => 4,
            FoliageKind::Pine { height } => height.sample(rng),
            FoliageKind::Spruce { trunk_height } => 4.max(tree_height - trunk_height.sample(rng)),
            FoliageKind::MegaPine { crown } => crown.sample(rng),
            FoliageKind::RandomSpread { height, .. } => height.sample(rng),
            FoliageKind::Cherry { height, .. } | FoliageKind::Poplar { height, .. } => {
                height.sample(rng)
            }
        }
    }

    fn radius(&self, rng: &mut Rng, trunk_height: i32) -> i32 {
        let base = self.radius.sample(rng);
        if let FoliageKind::Pine { .. } = self.kind {
            return base + rng.next_int_bound((trunk_height + 1).max(1));
        }
        base
    }

    fn skip(&self, rng: &mut Rng, dx: i32, y: i32, dz: i32, cr: i32, double: bool) -> bool {
        match &self.kind {
            FoliageKind::Blob { .. } => {
                dx == cr && dz == cr && (rng.next_int_bound(2) == 0 || y == 0)
            }
            FoliageKind::Fancy { .. } => {
                let (a, b) = (dx as f32 + 0.5f32, dz as f32 + 0.5f32);
                a * a + b * b > (cr * cr) as f32
            }
            FoliageKind::Bush { .. } => dx == cr && dz == cr && rng.next_int_bound(2) == 0,
            FoliageKind::Acacia => {
                if y == 0 {
                    (dx > 1 || dz > 1) && dx != 0 && dz != 0
                } else {
                    dx == cr && dz == cr && cr > 0
                }
            }
            FoliageKind::MegaJungle { .. } | FoliageKind::MegaPine { .. } => {
                if dx + dz >= 7 {
                    true
                } else {
                    dx * dx + dz * dz > cr * cr
                }
            }
            FoliageKind::Pine { .. } | FoliageKind::Spruce { .. } => dx == cr && dz == cr && cr > 0,
            FoliageKind::DarkOak => {
                if y == -1 && !double {
                    dx == cr && dz == cr
                } else if y == 1 {
                    dx + dz > cr * 2 - 2
                } else {
                    false
                }
            }
            FoliageKind::RandomSpread { .. } => false,
            FoliageKind::Cherry {
                wide_hole,
                corner_hole,
                ..
            } => {
                if y == -1 && (dx == cr || dz == cr) && rng.next_float() < *wide_hole {
                    return true;
                }
                let corner = dx == cr && dz == cr;
                let wide = cr > 2;
                if wide {
                    corner || (dx + dz > cr * 2 - 2 && rng.next_float() < *corner_hole)
                } else {
                    corner && rng.next_float() < *corner_hole
                }
            }
            FoliageKind::Poplar { .. } => false,
        }
    }

    fn skip_signed(&self, rng: &mut Rng, dx: i32, y: i32, dz: i32, cr: i32, double: bool) -> bool {
        if matches!(self.kind, FoliageKind::DarkOak)
            && y == 0
            && double
            && (dx == -cr || dx >= cr)
            && (dz == -cr || dz >= cr)
        {
            return true;
        }
        let (min_dx, min_dz) = if double {
            (dx.abs().min((dx - 1).abs()), dz.abs().min((dz - 1).abs()))
        } else {
            (dx.abs(), dz.abs())
        };
        self.skip(rng, min_dx, y, min_dz, cr, double)
    }
}

fn try_place_leaf(c: &mut Ctx, r: &mut Region, rng: &mut Rng, q: Pos) -> bool {
    let persistent = block_states::bool_prop(r.get(q), "persistent");
    if !persistent && valid_tree_pos(r, q) {
        let mut s = c.cfg.foliage.state(r, rng, q);
        if block_states::has_prop(s, "waterlogged") {
            let here = r.get(q);
            s = block_states::with_bool(
                s,
                "waterlogged",
                block_states::is_water_fluid(here) && behavior::fluid_is_source(here),
            );
        }
        c.placed.foliage.insert(q);
        r.set(q, s);
        true
    } else {
        false
    }
}

fn leaves_row(c: &mut Ctx, r: &mut Region, rng: &mut Rng, o: Pos, cr: i32, y: i32, double: bool) {
    let off = if double { 1 } else { 0 };
    for dx in -cr..=cr + off {
        for dz in -cr..=cr + off {
            if !c.cfg.foliage_placer.skip_signed(rng, dx, y, dz, cr, double) {
                try_place_leaf(c, r, rng, o.off(dx, y, dz));
            }
        }
    }
}

fn try_place_extension(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    chance: f32,
    log_pos: Pos,
    q: Pos,
) -> bool {
    if q.manhattan(log_pos) >= 7 {
        return false;
    }
    if rng.next_float() > chance {
        return false;
    }
    try_place_leaf(c, r, rng, q)
}

#[allow(clippy::too_many_arguments)]
fn leaves_row_hanging(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    o: Pos,
    cr: i32,
    y: i32,
    double: bool,
    chance: f32,
    ext_chance: f32,
) {
    leaves_row(c, r, rng, o, cr, y, double);
    let off = if double { 1 } else { 0 };
    let log_pos = o.below();
    for along in HORIZONTAL {
        let to_edge = along.clockwise();
        let positive = matches!(to_edge, Dir::East | Dir::South);
        let off_to_edge = if positive { cr + off } else { cr };
        let mut pos = o
            .off(0, y - 1, 0)
            .rel_n(to_edge, off_to_edge)
            .rel_n(along, -cr);
        let mut off_along = -cr;
        while off_along < cr + off {
            let leaves_above = c.placed.foliage.contains(pos.above());
            if leaves_above && try_place_extension(c, r, rng, chance, log_pos, pos) {
                let below = pos.below();
                try_place_extension(c, r, rng, ext_chance, log_pos, below);
            }
            off_along += 1;
            pos = pos.rel(along);
        }
    }
}

fn create_foliage(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    a: Attach,
    foliage_height: i32,
    leaf_radius: i32,
) {
    let offset = c.cfg.foliage_placer.offset.sample(rng);
    let kind = c.cfg.foliage_placer.kind.clone();
    let double = a.double();
    let fh = foliage_height + a.height_offset;
    match kind {
        FoliageKind::Blob { .. } => {
            let mut yo = offset;
            while yo >= offset - fh {
                let cr = (leaf_radius + a.radius_offset - 1 - yo / 2).max(0);
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                yo -= 1;
            }
        }
        FoliageKind::Fancy { .. } => {
            let mut yo = offset;
            while yo >= offset - foliage_height {
                let cr = leaf_radius
                    + if yo != offset && yo != offset - foliage_height {
                        1
                    } else {
                        0
                    };
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                yo -= 1;
            }
        }
        FoliageKind::Bush { .. } => {
            let mut yo = offset;
            while yo >= offset - fh {
                let cr = leaf_radius + a.radius_offset - 1 - yo;
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                yo -= 1;
            }
        }
        FoliageKind::Acacia => {
            let fp = a.pos.above_n(offset);
            leaves_row(
                c,
                r,
                rng,
                fp,
                leaf_radius + a.radius_offset,
                -1 - fh,
                double,
            );
            leaves_row(c, r, rng, fp, leaf_radius - 1, -fh, double);
            leaves_row(c, r, rng, fp, leaf_radius + a.radius_offset - 1, 0, double);
        }
        FoliageKind::MegaJungle { .. } => {
            let leaf_height = (if double {
                foliage_height
            } else {
                1 + rng.next_int_bound(2)
            }) + a.height_offset;
            let mut yo = offset;
            while yo >= offset - leaf_height {
                let cr = leaf_radius + a.radius_offset + 1 - yo;
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                yo -= 1;
            }
        }
        FoliageKind::Pine { .. } => {
            let mut cr = 0;
            let mut yo = offset;
            while yo >= offset - fh {
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                if cr >= 1 && yo == offset - fh + 1 {
                    cr -= 1;
                } else if cr < leaf_radius + a.radius_offset {
                    cr += 1;
                }
                yo -= 1;
            }
        }
        FoliageKind::Spruce { .. } => {
            let mut cr = rng.next_int_bound(2);
            let mut max_r = 1;
            let mut min_r = 0;
            let mut yo = offset;
            while yo >= -fh {
                leaves_row(c, r, rng, a.pos, cr, yo, double);
                if cr >= max_r {
                    cr = min_r;
                    min_r = 1;
                    max_r = (max_r + 1).min(leaf_radius + a.radius_offset);
                } else {
                    cr += 1;
                }
                yo -= 1;
            }
        }
        FoliageKind::MegaPine { .. } => {
            let fp = a.pos;
            let mut prev = 0;
            let mut yy = fp.y - fh + offset;
            while yy <= fp.y + offset {
                let yo = fp.y - yy;
                let smooth =
                    leaf_radius + a.radius_offset + (yo as f32 / fh as f32 * 3.5f32).floor() as i32;
                let jagged = if yo > 0 && smooth == prev && (yy & 1) == 0 {
                    smooth + 1
                } else {
                    smooth
                };
                leaves_row(c, r, rng, p(fp.x, yy, fp.z), jagged, 0, double);
                prev = smooth;
                yy += 1;
            }
        }
        FoliageKind::DarkOak => {
            let pos = a.pos.above_n(offset);
            if double {
                leaves_row(c, r, rng, pos, leaf_radius + 2, -1, double);
                leaves_row(c, r, rng, pos, leaf_radius + 3, 0, double);
                leaves_row(c, r, rng, pos, leaf_radius + 2, 1, double);
                if rng.next_bool() {
                    leaves_row(c, r, rng, pos, leaf_radius, 2, double);
                }
            } else {
                leaves_row(c, r, rng, pos, leaf_radius + 2, -1, double);
                leaves_row(c, r, rng, pos, leaf_radius + 1, 0, double);
            }
        }
        FoliageKind::RandomSpread { attempts, .. } => {
            for _ in 0..attempts {
                let a1 = rng.next_int_bound(leaf_radius) - rng.next_int_bound(leaf_radius);
                let a2 = rng.next_int_bound(foliage_height) - rng.next_int_bound(foliage_height);
                let a3 = rng.next_int_bound(leaf_radius) - rng.next_int_bound(leaf_radius);
                try_place_leaf(c, r, rng, a.pos.off(a1, a2, a3));
            }
        }
        FoliageKind::Cherry { hang, hang_ext, .. } => {
            let fp = a.pos.above_n(offset);
            let cr = leaf_radius + a.radius_offset - 1;
            leaves_row(c, r, rng, fp, cr - 2, fh - 3, double);
            leaves_row(c, r, rng, fp, cr - 1, fh - 4, double);
            let mut y = fh - 5;
            while y >= 0 {
                leaves_row(c, r, rng, fp, cr, y, double);
                y -= 1;
            }
            leaves_row_hanging(c, r, rng, fp, cr, -1, double, hang, hang_ext);
            leaves_row_hanging(c, r, rng, fp, cr - 1, -2, double, hang, hang_ext);
        }
        FoliageKind::Poplar { side_hole, .. } => {
            poplar_foliage(c, r, rng, a, offset, leaf_radius, fh, side_hole);
        }
    }
}

fn rhombus_corner(dx: i32, dz: i32, cr: i32, partial: bool, flip: bool) -> i32 {
    let small = if flip {
        (dx > 0 && dz > 0) || (dz < 0 && dx < 0)
    } else {
        (dx > 0 && dz < 0) || (dz > 0 && dx < 0)
    };
    if small {
        cr - 1
    } else if partial {
        cr + 1
    } else {
        cr
    }
}

fn within_rhombus(cr: i32, adx: i32, adz: i32, corner: i32, extra: i32) -> bool {
    adx + adz <= cr * 2 - (corner + extra)
}

#[allow(clippy::too_many_arguments)]
fn poplar_row(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    o: Pos,
    cr: i32,
    y: i32,
    double: bool,
    fh: i32,
    flip: bool,
    side_hole: f32,
) {
    let off = if double { 1 } else { 0 };
    for dx in -cr..=cr + off {
        for dz in -cr..=cr + off {
            let partial = fh - 1 == y || fh - 2 == y;
            let corner = rhombus_corner(dx, dz, cr, partial, flip);
            let (adx, adz) = (dx.abs(), dz.abs());
            let edge = adx == cr || adz == cr;
            let skip = if partial && edge {
                true
            } else {
                let extra = if rng.next_float() <= side_hole { 1 } else { 0 };
                !within_rhombus(cr, adx, adz, corner, extra)
            };
            if !skip {
                try_place_leaf(c, r, rng, o.off(dx, y, dz));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn poplar_foliage(
    c: &mut Ctx,
    r: &mut Region,
    rng: &mut Rng,
    a: Attach,
    offset: i32,
    leaf_radius: i32,
    fh: i32,
    side_hole: f32,
) {
    let double = a.double();
    let fp = a.pos.above_n(offset);
    let cr = leaf_radius + a.radius_offset - 1;
    let flip = rng.next_bool();
    poplar_row(c, r, rng, fp, cr - 2, fh - 1, double, fh, flip, side_hole);
    poplar_row(c, r, rng, fp, cr - 1, fh - 2, double, fh, flip, side_hole);
    poplar_row(c, r, rng, fp, cr - 1, fh - 3, double, fh, flip, side_hole);
    let mut y = fh - 4;
    while y >= 1 {
        poplar_row(c, r, rng, fp, cr, y, double, fh, flip, side_hole);
        y -= 1;
    }
    // Replace some leaves with sideways logs.
    let y = fh - 4;
    let off = if double { 1 } else { 0 };
    for dx in -cr..=cr + off {
        for dz in -cr..=cr + off {
            let (adz, adx) = (dz.abs(), dx.abs());
            let partial = fh - 1 == y || fh - 2 == y;
            if within_rhombus(cr, adx, adz, rhombus_corner(dx, dz, cr, partial, flip), 2)
                && ((adz == 0 && cr - adx >= 4) || (adx == 0 && cr - adz >= 4))
            {
                let q = fp.off(dx, y, dz);
                let want = c.cfg.foliage.state(r, rng, q);
                if r.get(q) == want {
                    let axis = if adz == 0 { "x" } else { "z" };
                    let log = block_states::with(c.cfg.trunk.state(r, rng, q), "axis", axis);
                    c.placed.foliage.insert(q);
                    r.set(q, log);
                }
            }
        }
    }
    poplar_row(c, r, rng, fp, cr - 1, 0, double, fh, flip, side_hole);
    poplar_row(
        c,
        r,
        rng,
        fp,
        (cr - 2).clamp(1, 2),
        -1,
        double,
        fh,
        flip,
        side_hole,
    );
}

struct Size {
    min_clipped: Option<i32>,
    limit: i32,
    upper_limit: i32,
    lower: i32,
    middle: i32,
    upper: i32,
    three: bool,
}

impl Size {
    fn parse(v: &Value) -> Size {
        let three = short(jstr(v, "type")) == "three_layers_feature_size";
        Size {
            min_clipped: v
                .get("min_clipped_height")
                .and_then(Value::as_i64)
                .map(|x| x as i32),
            limit: jint(v, "limit", 1),
            upper_limit: jint(v, "upper_limit", 1),
            lower: jint(v, "lower_size", 0),
            middle: jint(v, "middle_size", 1),
            upper: jint(v, "upper_size", 1),
            three,
        }
    }
    fn at(&self, tree_height: i32, y: i32) -> i32 {
        if self.three {
            if y < self.limit {
                self.lower
            } else if y >= tree_height - self.upper_limit {
                self.upper
            } else {
                self.middle
            }
        } else if y < self.limit {
            self.lower
        } else {
            self.upper
        }
    }
}

struct Root {
    trunk_offset: IntProvider,
    provider: StateProvider,
    above: Option<(StateProvider, f32)>,
    can_grow: Arc<Vec<bool>>,
    muddy_in: Arc<Vec<bool>>,
    muddy: StateProvider,
    width: i32,
    length: i32,
    skew: f32,
}

impl Root {
    fn parse(v: &Value) -> Root {
        let m = &v["mangrove_root_placement"];
        Root {
            trunk_offset: IntProvider::parse(&v["trunk_offset_y"]),
            provider: StateProvider::parse(&v["root_provider"]),
            above: v.get("above_root_placement").map(|a| {
                (
                    StateProvider::parse(&a["above_root_provider"]),
                    jf(a, "above_root_placement_chance", 0.0) as f32,
                )
            }),
            can_grow: crate::feature::provider::block_set(&m["can_grow_through"]),
            muddy_in: crate::feature::provider::block_set(&m["muddy_roots_in"]),
            muddy: StateProvider::parse(&m["muddy_roots_provider"]),
            width: jint(m, "max_root_width", 1),
            length: jint(m, "max_root_length", 1),
            skew: jf(m, "random_skew_chance", 0.0) as f32,
        }
    }

    fn can_place(&self, r: &Region, q: Pos) -> bool {
        valid_tree_pos(r, q) || self.can_grow[r.get(q) as usize]
    }

    fn waterlogged(r: &Region, q: Pos, s: u32) -> u32 {
        if block_states::has_prop(s, "waterlogged") {
            block_states::with_bool(s, "waterlogged", block_states::is_water_fluid(r.get(q)))
        } else {
            s
        }
    }

    fn place_root(&self, c: &mut Ctx, r: &mut Region, rng: &mut Rng, q: Pos) {
        if self.muddy_in[r.get(q) as usize] {
            let s = self.muddy.state(r, rng, q);
            let s = Self::waterlogged(r, q, s);
            c.placed.roots.insert(q);
            r.set(q, s);
            return;
        }
        if self.can_place(r, q) {
            let s = self.provider.state(r, rng, q);
            let s = Self::waterlogged(r, q, s);
            c.placed.roots.insert(q);
            r.set(q, s);
            if let Some((prov, chance)) = &self.above {
                let above = q.above();
                if rng.next_float() < *chance && block_states::is_air(r.get(above)) {
                    let s = prov.state(r, rng, above);
                    let s = Self::waterlogged(r, above, s);
                    c.placed.roots.insert(above);
                    r.set(above, s);
                }
            }
        }
    }

    fn potential(&self, q: Pos, prev: Dir, rng: &mut Rng, origin: Pos) -> Vec<Pos> {
        let below = q.below();
        let next_to = q.rel(prev);
        let width = q.manhattan(origin);
        if width > self.width - 3 && width <= self.width {
            if rng.next_float() < self.skew {
                vec![below, next_to.below()]
            } else {
                vec![below]
            }
        } else if width > self.width {
            vec![below]
        } else if rng.next_float() < self.skew {
            vec![below]
        } else if rng.next_bool() {
            vec![next_to]
        } else {
            vec![below]
        }
    }

    fn simulate(
        &self,
        r: &Region,
        rng: &mut Rng,
        q: Pos,
        dir: Dir,
        origin: Pos,
        out: &mut Vec<Pos>,
        layer: i32,
    ) -> bool {
        if layer != self.length && out.len() as i32 <= self.length {
            for pos in self.potential(q, dir, rng, origin) {
                if self.can_place(r, pos) {
                    out.push(pos);
                    if !self.simulate(r, rng, pos, dir, origin, out, layer + 1) {
                        return false;
                    }
                }
            }
            true
        } else {
            false
        }
    }

    fn place_roots(
        &self,
        c: &mut Ctx,
        r: &mut Region,
        rng: &mut Rng,
        origin: Pos,
        trunk_origin: Pos,
    ) -> bool {
        let mut roots: Vec<Pos> = Vec::new();
        let mut col = origin;
        while col.y < trunk_origin.y {
            if !self.can_place(r, col) {
                return false;
            }
            col = col.above();
        }
        roots.push(trunk_origin.below());
        for dir in HORIZONTAL {
            let q = trunk_origin.rel(dir);
            let mut in_dir = Vec::new();
            if !self.simulate(r, rng, q, dir, trunk_origin, &mut in_dir, 0) {
                return false;
            }
            roots.extend(in_dir);
            roots.push(trunk_origin.rel(dir));
        }
        for q in roots {
            self.place_root(c, r, rng, q);
        }
        true
    }
}

pub(super) enum Decorator {
    TrunkVine,
    LeaveVine(f32),
    PaleMoss {
        leaves: f32,
        trunk: f32,
        ground: f32,
    },
    CreakingHeart(f32),
    Cocoa(f32),
    ShelfMushroom(f32),
    Beehive(f32),
    AlterGround(StateProvider),
    AttachedToLeaves {
        prob: f32,
        xz: i32,
        y: i32,
        provider: StateProvider,
        empty: i32,
        dirs: Vec<Dir>,
    },
    PlaceOnGround {
        tries: i32,
        radius: i32,
        height: i32,
        provider: StateProvider,
    },
    AttachedToLogs {
        prob: f32,
        provider: StateProvider,
        dirs: Vec<Dir>,
    },
}

fn dirs(v: &Value) -> Vec<Dir> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|d| d.as_str().and_then(Dir::parse))
                .collect()
        })
        .unwrap_or_default()
}

impl Decorator {
    pub(super) fn parse(v: &Value) -> Decorator {
        let f = |k: &str| jf(v, k, 0.0) as f32;
        match short(jstr(v, "type")) {
            "trunk_vine" => Decorator::TrunkVine,
            "leave_vine" => Decorator::LeaveVine(f("probability")),
            "pale_moss" => Decorator::PaleMoss {
                leaves: f("leaves_probability"),
                trunk: f("trunk_probability"),
                ground: f("ground_probability"),
            },
            "creaking_heart" => Decorator::CreakingHeart(f("probability")),
            "cocoa" => Decorator::Cocoa(f("probability")),
            "shelf_mushroom" => Decorator::ShelfMushroom(f("probability")),
            "beehive" => Decorator::Beehive(f("probability")),
            "alter_ground" => Decorator::AlterGround(StateProvider::parse(&v["provider"])),
            "attached_to_leaves" => Decorator::AttachedToLeaves {
                prob: f("probability"),
                xz: jint(v, "exclusion_radius_xz", 0),
                y: jint(v, "exclusion_radius_y", 0),
                provider: StateProvider::parse(&v["block_provider"]),
                empty: jint(v, "required_empty_blocks", 1),
                dirs: dirs(&v["directions"]),
            },
            "place_on_ground" => Decorator::PlaceOnGround {
                tries: jint(v, "tries", 128),
                radius: jint(v, "radius", 2),
                height: jint(v, "height", 1),
                provider: StateProvider::parse(&v["block_state_provider"]),
            },
            "attached_to_logs" => Decorator::AttachedToLogs {
                prob: f("probability"),
                provider: StateProvider::parse(&v["block_provider"]),
                dirs: dirs(&v["directions"]),
            },
            other => panic!("unknown tree decorator {other}"),
        }
    }
}

pub(super) struct DCtx {
    pub(super) logs: Vec<Pos>,
    pub(super) leaves: Vec<Pos>,
    pub(super) roots: Vec<Pos>,
}

fn deco_set(placed: &mut Placed, r: &mut Region, q: Pos, s: u32) {
    placed.decorations.push(q);
    r.set(q, s);
}

fn place_vine(placed: &mut Placed, r: &mut Region, q: Pos, face: &str) {
    deco_set(
        placed,
        r,
        q,
        block_states::with_bool(ids().vine.def, face, true),
    );
}

fn hanging_vine(placed: &mut Placed, r: &mut Region, q: Pos, face: &str) {
    place_vine(placed, r, q, face);
    let mut max = 4;
    let mut cur = q.below();
    while r.is_air(cur) && max > 0 {
        place_vine(placed, r, cur, face);
        cur = cur.below();
        max -= 1;
    }
}

fn lowest_trunk_or_root(d: &DCtx) -> Vec<Pos> {
    let mut out = Vec::new();
    if d.roots.is_empty() {
        out.extend(&d.logs);
    } else if !d.logs.is_empty() && d.roots[0].y == d.logs[0].y {
        out.extend(&d.logs);
        out.extend(&d.roots);
    } else {
        out.extend(&d.roots);
    }
    out
}

fn is_water(s: u32) -> bool {
    ids().water.is(s)
}

fn water_nearby(r: &Region, q: Pos) -> bool {
    is_water(r.get(q))
        || is_water(r.get(q.rel(Dir::East)))
        || is_water(r.get(q.rel(Dir::West)))
        || is_water(r.get(q.rel(Dir::North)))
        || is_water(r.get(q.rel(Dir::South)))
}

fn shelf_replaceable(r: &Region, q: Pos) -> bool {
    magnetite_data::blocks::is_replaceable(r.get(q)) && !water_nearby(r, q)
}

fn has_shelf(r: &Region, q: Pos) -> bool {
    block_states::name(r.get(q)) == "minecraft:shelf_mushroom"
}

fn place_shelf(placed: &mut Placed, r: &mut Region, rng: &mut Rng, q: Pos, facing: Dir) {
    let s = block_states::state_of("minecraft:shelf_mushroom", &[]);
    let s = block_states::with_int(s, "age", rng.next_int_bound(2));
    let s = block_states::with(s, "facing", facing.name());
    deco_set(placed, r, q, s);
}

pub(super) fn run_decorator(
    d: &Decorator,
    placed: &mut Placed,
    r: &mut Region,
    rng: &mut Rng,
    ctx: &DCtx,
    lvl_feature: &dyn Fn(&mut Region, &mut Rng, Pos),
) {
    match d {
        Decorator::TrunkVine => {
            for q in &ctx.logs {
                for (dir, face) in [
                    (Dir::West, "east"),
                    (Dir::East, "west"),
                    (Dir::North, "south"),
                    (Dir::South, "north"),
                ] {
                    if rng.next_int_bound(3) > 0 {
                        let t = q.rel(dir);
                        if r.is_air(t) {
                            place_vine(placed, r, t, face);
                        }
                    }
                }
            }
        }
        Decorator::LeaveVine(prob) => {
            for q in &ctx.leaves {
                for (dir, face) in [
                    (Dir::West, "east"),
                    (Dir::East, "west"),
                    (Dir::North, "south"),
                    (Dir::South, "north"),
                ] {
                    if rng.next_float() < *prob {
                        let t = q.rel(dir);
                        if r.is_air(t) {
                            hanging_vine(placed, r, t, face);
                        }
                    }
                }
            }
        }
        Decorator::AttachedToLogs {
            prob,
            provider,
            dirs,
        } => {
            let mut logs = ctx.logs.clone();
            shuffle(&mut logs, rng);
            for lp in logs {
                let dir = dirs[rng.next_int_bound(dirs.len() as i32) as usize];
                let t = lp.rel(dir);
                if rng.next_float() <= *prob && r.is_air(t) {
                    let s = provider.state(r, rng, t);
                    deco_set(placed, r, t, s);
                }
            }
        }
        Decorator::Cocoa(prob) => {
            if rng.next_float() >= *prob || ctx.logs.is_empty() {
                return;
            }
            let tree_y = ctx.logs[0].y;
            for q in ctx.logs.iter().filter(|q| q.y - tree_y <= 2) {
                for dir in HORIZONTAL {
                    if rng.next_float() <= 0.25f32 {
                        let opp = dir.opposite();
                        let (dx, _, dz) = opp.step();
                        let cp = q.off(dx, 0, dz);
                        if r.is_air(cp) {
                            let s = block_states::state_of("minecraft:cocoa", &[]);
                            let s = block_states::with_int(s, "age", rng.next_int_bound(3));
                            let s = block_states::with(s, "facing", dir.name());
                            deco_set(placed, r, cp, s);
                        }
                    }
                }
            }
        }
        Decorator::Beehive(prob) => {
            if ctx.logs.is_empty() || rng.next_float() >= *prob {
                return;
            }
            let hive_y = if !ctx.leaves.is_empty() {
                (ctx.leaves[0].y - 1).max(ctx.logs[0].y + 1)
            } else {
                (ctx.logs[0].y + 1 + rng.next_int_bound(3)).min(ctx.logs[ctx.logs.len() - 1].y)
            };
            let spawn = [Dir::East, Dir::South, Dir::West];
            let mut places: Vec<Pos> = Vec::new();
            for q in ctx.logs.iter().filter(|q| q.y == hive_y) {
                for d in spawn {
                    places.push(q.rel(d));
                }
            }
            if places.is_empty() {
                return;
            }
            shuffle(&mut places, rng);
            let hive = places
                .iter()
                .find(|q| r.is_air(**q) && r.is_air(q.rel(Dir::South)))
                .copied();
            if let Some(h) = hive {
                let s = block_states::with(
                    block_states::state_of("minecraft:bee_nest", &[]),
                    "facing",
                    "south",
                );
                deco_set(placed, r, h, s);
                let bees = 2 + rng.next_int_bound(2);
                for _ in 0..bees {
                    rng.next_int_bound(599);
                }
            }
        }
        Decorator::AlterGround(provider) => {
            let list = lowest_trunk_or_root(ctx);
            if list.is_empty() {
                return;
            }
            let min_y = list[0].y;
            for q in list.iter().filter(|q| q.y == min_y) {
                for c0 in [
                    q.rel(Dir::West).rel(Dir::North),
                    q.rel_n(Dir::East, 2).rel(Dir::North),
                    q.rel(Dir::West).rel_n(Dir::South, 2),
                    q.rel_n(Dir::East, 2).rel_n(Dir::South, 2),
                ] {
                    alter_circle(placed, r, rng, provider, c0);
                }
                for _ in 0..5 {
                    let pl = rng.next_int_bound(64);
                    let (xx, zz) = (pl % 8, pl / 8);
                    if xx == 0 || xx == 7 || zz == 0 || zz == 7 {
                        alter_circle(placed, r, rng, provider, q.off(-3 + xx, 0, -3 + zz));
                    }
                }
            }
        }
        Decorator::AttachedToLeaves {
            prob,
            xz,
            y,
            provider,
            empty,
            dirs,
        } => {
            let mut black: std::collections::HashSet<Pos> = std::collections::HashSet::new();
            let mut leaves = ctx.leaves.clone();
            shuffle(&mut leaves, rng);
            for lp in leaves {
                let dir = dirs[rng.next_int_bound(dirs.len() as i32) as usize];
                let t = lp.rel(dir);
                if !black.contains(&t)
                    && rng.next_float() < *prob
                    && (1..=*empty).all(|i| r.is_air(lp.rel_n(dir, i)))
                {
                    for q in between_closed(t.off(-xz, -y, -xz), t.off(*xz, *y, *xz)) {
                        black.insert(q);
                    }
                    let s = provider.state(r, rng, t);
                    deco_set(placed, r, t, s);
                }
            }
        }
        Decorator::PlaceOnGround {
            tries,
            radius,
            height,
            provider,
        } => {
            let list = lowest_trunk_or_root(ctx);
            if list.is_empty() {
                return;
            }
            let origin = list[0];
            let min_y = origin.y;
            let (mut min_x, mut max_x, mut min_z, mut max_z) =
                (origin.x, origin.x, origin.z, origin.z);
            for q in &list {
                if q.y == min_y {
                    min_x = min_x.min(q.x);
                    max_x = max_x.max(q.x);
                    min_z = min_z.min(q.z);
                    max_z = max_z.max(q.z);
                }
            }
            let (bx0, bx1, by0, by1, bz0, bz1) = (
                min_x - radius,
                max_x + radius,
                min_y - height,
                min_y + height,
                min_z - radius,
                max_z + radius,
            );
            for _ in 0..*tries {
                let x = between(rng, bx0, bx1);
                let yy = between(rng, by0, by1);
                let z = between(rng, bz0, bz1);
                let pos = p(x, yy, z);
                let above = pos.above();
                let sa = r.get(above);
                if (block_states::is_air(sa) || ids().vine.is(sa))
                    && magnetite_data::blocks::is_solid_render(r.get(pos))
                    && r.height_at(
                        crate::feature::region::Hm::MotionBlockingNoLeaves,
                        pos.x,
                        pos.z,
                    ) <= above.y
                {
                    let s = provider.state(r, rng, above);
                    deco_set(placed, r, above, s);
                }
            }
        }
        Decorator::CreakingHeart(prob) => {
            if ctx.logs.is_empty() || rng.next_float() >= *prob {
                return;
            }
            let mut places = ctx.logs.clone();
            shuffle(&mut places, rng);
            let target = places
                .iter()
                .find(|q| {
                    DIRS.iter()
                        .all(|d| block_states::in_tag("logs", r.get(q.rel(*d))))
                })
                .copied();
            if let Some(t) = target {
                let s = block_states::state_of(
                    "minecraft:creaking_heart",
                    &[("creaking_heart_state", "dormant"), ("natural", "true")],
                );
                deco_set(placed, r, t, s);
            }
        }
        Decorator::ShelfMushroom(prob) => {
            if rng.next_float() >= *prob || ctx.logs.is_empty() {
                return;
            }
            let logs = &ctx.logs;
            let fallen = logs[0].y == logs[logs.len() - 1].y;
            if fallen {
                let first = logs[0];
                let last = logs[logs.len() - 1];
                let dirs = if first.x != last.x {
                    [Dir::North, Dir::South]
                } else {
                    [Dir::East, Dir::West]
                };
                for lp in logs {
                    for facing in dirs {
                        if rng.next_float() <= 0.25f32 {
                            let (dx, _, dz) = facing.step();
                            let mp = lp.off(dx, 0, dz);
                            if shelf_replaceable(r, mp)
                                && !HORIZONTAL.iter().any(|d| has_shelf(r, mp.rel(*d)))
                                && !HORIZONTAL.iter().any(|d| has_shelf(r, lp.rel(*d)))
                            {
                                place_shelf(placed, r, rng, mp, facing);
                            }
                        }
                    }
                }
            } else {
                let first = random_horizontal(rng);
                let dirs = [first, first.clockwise()];
                let base_y = logs[0].y;
                for lp in logs {
                    let dy = lp.y - base_y;
                    if (1..=4).contains(&dy) {
                        for facing in dirs {
                            if rng.next_float() <= 0.25f32 {
                                let (dx, _, dz) = facing.step();
                                let mp = lp.off(dx, 0, dz);
                                if shelf_replaceable(r, mp) && !has_shelf(r, mp.below()) {
                                    place_shelf(placed, r, rng, mp, facing);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        Decorator::PaleMoss {
            leaves,
            trunk,
            ground,
        } => {
            let mut logs = ctx.logs.clone();
            shuffle(&mut logs, rng);
            if logs.is_empty() {
                return;
            }
            let origin = *logs.iter().min_by_key(|q| q.y).unwrap_or(&logs[0]);
            if rng.next_float() < *ground {
                lvl_feature(r, rng, origin.above());
            }
            for q in &ctx.logs {
                if rng.next_float() < *trunk {
                    let down = q.below();
                    if r.is_air(down) {
                        moss_hanger(placed, r, rng, down);
                    }
                }
            }
            for q in &ctx.leaves {
                if rng.next_float() < *leaves {
                    let down = q.below();
                    if r.is_air(down) {
                        moss_hanger(placed, r, rng, down);
                    }
                }
            }
        }
    }
}

fn moss_hanger(placed: &mut Placed, r: &mut Region, rng: &mut Rng, mut q: Pos) {
    let base = block_states::state_of("minecraft:pale_hanging_moss", &[]);
    while r.is_air(q.below()) && rng.next_float() >= 0.5f32 {
        deco_set(placed, r, q, block_states::with_bool(base, "tip", false));
        q = q.below();
    }
    deco_set(placed, r, q, block_states::with_bool(base, "tip", true));
}

fn alter_circle(
    placed: &mut Placed,
    r: &mut Region,
    rng: &mut Rng,
    provider: &StateProvider,
    q: Pos,
) {
    for xx in -2i32..=2 {
        for zz in -2i32..=2 {
            if xx.abs() != 2 || zz.abs() != 2 {
                alter_block(placed, r, rng, provider, q.off(xx, 0, zz));
            }
        }
    }
}

fn alter_block(
    placed: &mut Placed,
    r: &mut Region,
    rng: &mut Rng,
    provider: &StateProvider,
    q: Pos,
) {
    let mut dy = 2;
    while dy >= -3 {
        let cursor = q.above_n(dy);
        if let Some(s) = provider.optional(r, rng, cursor) {
            deco_set(placed, r, cursor, s);
            break;
        }
        if !r.is_air(cursor) && dy < 0 {
            break;
        }
        dy -= 1;
    }
}

/// The parsed tree configuration.
pub struct TreeCfg {
    trunk: StateProvider,
    trunk_placer: Trunk,
    foliage: StateProvider,
    foliage_placer: Foliage,
    root: Option<Root>,
    size: Size,
    decorators: Vec<Decorator>,
    ignore_vines: bool,
    below: StateProvider,
}

/// Parses a tree feature.
pub fn parse_tree(v: &Value) -> Arc<dyn Feature> {
    Arc::new(TreeCfg {
        trunk: StateProvider::parse(&v["trunk_provider"]),
        trunk_placer: Trunk::parse(&v["trunk_placer"]),
        foliage: StateProvider::parse(&v["foliage_provider"]),
        foliage_placer: Foliage::parse(&v["foliage_placer"]),
        root: v.get("root_placer").map(Root::parse),
        size: Size::parse(&v["minimum_size"]),
        decorators: v["decorators"]
            .as_array()
            .map(|a| a.iter().map(Decorator::parse).collect())
            .unwrap_or_default(),
        ignore_vines: jbool(v, "ignore_vines", false),
        below: StateProvider::parse(&v["below_trunk_provider"]),
    })
}

impl TreeCfg {
    fn max_free_height(&self, r: &Region, max_h: i32, tree_pos: Pos) -> i32 {
        for y in 0..=max_h + 1 {
            let rad = self.size.at(max_h, y);
            for x in -rad..=rad {
                for z in -rad..=rad {
                    let bp = tree_pos.off(x, y, z);
                    if !self.trunk_placer.is_free(r, bp)
                        || (!self.ignore_vines && ids().vine.is(r.get(bp)))
                    {
                        return y - 2;
                    }
                }
            }
        }
        max_h
    }

    fn do_place(&self, c: &mut Ctx, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let tree_height = self.trunk_placer.tree_height(rng);
        let foliage_height = self.foliage_placer.height(rng, tree_height);
        let trunk_height = tree_height - foliage_height;
        let leaf_radius = self.foliage_placer.radius(rng, trunk_height);
        let trunk_origin = match &self.root {
            Some(root) => origin.above_n(root.trunk_offset.sample(rng)),
            None => origin,
        };
        let min_y = origin.y.min(trunk_origin.y);
        let max_y = origin.y.max(trunk_origin.y) + tree_height + 1;
        let top = r.min_y + r.height - 1;
        if min_y >= r.min_y + 1 && max_y <= top + 1 {
            let clipped = self.max_free_height(r, tree_height, trunk_origin);
            if clipped >= tree_height || (self.size.min_clipped.is_some_and(|m| clipped >= m)) {
                if let Some(root) = &self.root {
                    if !root.place_roots(c, r, rng, origin, trunk_origin) {
                        return false;
                    }
                }
                let attachments = place_trunk(c, r, rng, clipped, trunk_origin);
                for a in attachments {
                    create_foliage(c, r, rng, a, foliage_height, leaf_radius);
                }
                return true;
            }
        }
        false
    }
}

impl Feature for TreeCfg {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let mut c = Ctx {
            cfg: self,
            placed: Placed {
                trunks: JSet::new(),
                foliage: JSet::new(),
                roots: JSet::new(),
                decorations: Vec::new(),
            },
        };
        let result = self.do_place(&mut c, r, rng, origin);
        if !(result && (!c.placed.trunks.is_empty() || !c.placed.foliage.is_empty())) {
            return false;
        }
        if !self.decorators.is_empty() {
            let dctx = DCtx {
                logs: sorted_by_y(&c.placed.trunks),
                leaves: sorted_by_y(&c.placed.foliage),
                roots: sorted_by_y(&c.placed.roots),
            };
            let moss = crate::feature::registry::configured("pale_moss_patch");
            let patch = move |r: &mut Region, rng: &mut Rng, o: Pos| {
                moss.place(r, rng, o);
            };
            for d in &self.decorators {
                run_decorator(d, &mut c.placed, r, rng, &dctx, &patch);
            }
        }
        // Bounds of everything placed.
        let mut all: Vec<Pos> = c.placed.roots.to_vec();
        all.extend(c.placed.trunks.to_vec());
        all.extend(c.placed.foliage.to_vec());
        all.extend(c.placed.decorations.iter().copied());
        if all.is_empty() {
            return false;
        }
        let (mut min, mut max) = (all[0], all[0]);
        for q in &all {
            min = p(min.x.min(q.x), min.y.min(q.y), min.z.min(q.z));
            max = p(max.x.max(q.x), max.y.max(q.y), max.z.max(q.z));
        }
        let shape = update_leaves(r, min, max, &c.placed);
        update_shape_at_edge(r, &shape, min);
        true
    }
}

/// Bit grid of filled positions.
pub struct Shape {
    sx: i32,
    sy: i32,
    sz: i32,
    bits: Vec<bool>,
}

impl Shape {
    fn new(min: Pos, max: Pos) -> Shape {
        let (sx, sy, sz) = (max.x - min.x + 1, max.y - min.y + 1, max.z - min.z + 1);
        Shape {
            sx,
            sy,
            sz,
            bits: vec![false; (sx * sy * sz) as usize],
        }
    }
    fn idx(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * self.sy + y) * self.sz + z) as usize
    }
    fn fill(&mut self, x: i32, y: i32, z: i32) {
        let i = self.idx(x, y, z);
        self.bits[i] = true;
    }
    fn is_full(&self, x: i32, y: i32, z: i32) -> bool {
        x >= 0
            && y >= 0
            && z >= 0
            && x < self.sx
            && y < self.sy
            && z < self.sz
            && self.bits[self.idx(x, y, z)]
    }
}

fn inside(min: Pos, max: Pos, q: Pos) -> bool {
    q.x >= min.x && q.x <= max.x && q.y >= min.y && q.y <= max.y && q.z >= min.z && q.z <= max.z
}

fn leaf_distance(state: u32) -> Option<i32> {
    if block_states::in_tag("prevents_nearby_leaf_decay", state) {
        Some(0)
    } else {
        block_states::int_prop(state, "distance")
    }
}

fn update_leaves(r: &mut Region, min: Pos, max: Pos, placed: &Placed) -> Shape {
    let mut shape = Shape::new(min, max);
    let mut to_check: Vec<JSet> = (0..7).map(|_| JSet::new()).collect();
    for q in placed
        .decorations
        .iter()
        .chain(placed.roots.to_vec().iter())
    {
        if inside(min, max, *q) {
            shape.fill(q.x - min.x, q.y - min.y, q.z - min.z);
        }
    }
    let mut smallest = 0usize;
    for q in placed.trunks.to_vec() {
        to_check[0].insert(q);
    }
    loop {
        while smallest >= 7 || !to_check[smallest].is_empty() {
            if smallest >= 7 {
                return shape;
            }
            let q = to_check[smallest].first().unwrap_or(min);
            to_check[smallest].remove(q);
            if inside(min, max, q) {
                if smallest != 0 {
                    let s = r.get(q);
                    r.set(q, block_states::with_int(s, "distance", smallest as i32));
                }
                shape.fill(q.x - min.x, q.y - min.y, q.z - min.z);
                for d in DIRS {
                    let n = q.rel(d);
                    if inside(min, max, n) && !shape.is_full(n.x - min.x, n.y - min.y, n.z - min.z)
                    {
                        let cur = r.get(n);
                        if let Some(dist) = leaf_distance(cur) {
                            let nd = dist.min(smallest as i32 + 1);
                            if nd < 7 {
                                to_check[nd as usize].insert(n);
                                smallest = smallest.min(nd as usize);
                            }
                        }
                    }
                }
            }
        }
        smallest += 1;
    }
}

fn axis_choose(axis: usize, x: i32, y: i32, z: i32) -> i32 {
    [x, y, z][axis]
}

// Axis cycles as numbers, 0 none, 1 forward, 2 backward.
fn cycle_axis(cycle: usize, axis: usize) -> usize {
    match cycle {
        0 => axis,
        1 => (axis + 1) % 3,
        _ => (axis + 2) % 3,
    }
}

fn cycle_xyz(cycle: usize, x: i32, y: i32, z: i32, axis: usize) -> i32 {
    match cycle {
        0 => axis_choose(axis, x, y, z),
        1 => axis_choose(axis, z, x, y),
        _ => axis_choose(axis, y, z, x),
    }
}

fn update_shape_at_edge(r: &mut Region, shape: &Shape, start: Pos) {
    let size = [shape.sx, shape.sy, shape.sz];
    for transform in 0..3usize {
        let inverse = match transform {
            0 => 0,
            1 => 2,
            _ => 1,
        };
        let c_axis = cycle_axis(inverse, 2);
        let a_size = size[cycle_axis(inverse, 0)];
        let b_size = size[cycle_axis(inverse, 1)];
        let c_size = size[c_axis];
        let (neg, pos_d) = match c_axis {
            0 => (Dir::West, Dir::East),
            1 => (Dir::Down, Dir::Up),
            _ => (Dir::North, Dir::South),
        };
        for a in 0..a_size {
            for b in 0..b_size {
                let mut last_full = false;
                for c in 0..=c_size {
                    let full = c != c_size
                        && shape.is_full(
                            cycle_xyz(inverse, a, b, c, 0),
                            cycle_xyz(inverse, a, b, c, 1),
                            cycle_xyz(inverse, a, b, c, 2),
                        );
                    if !last_full && full {
                        let (x, y, z) = (
                            cycle_xyz(inverse, a, b, c, 0),
                            cycle_xyz(inverse, a, b, c, 1),
                            cycle_xyz(inverse, a, b, c, 2),
                        );
                        edge_update(r, neg, p(start.x + x, start.y + y, start.z + z));
                    }
                    if last_full && !full {
                        let (x, y, z) = (
                            cycle_xyz(inverse, a, b, c - 1, 0),
                            cycle_xyz(inverse, a, b, c - 1, 1),
                            cycle_xyz(inverse, a, b, c - 1, 2),
                        );
                        edge_update(r, pos_d, p(start.x + x, start.y + y, start.z + z));
                    }
                    last_full = full;
                }
            }
        }
    }
}

fn edge_update(r: &mut Region, dir: Dir, q: Pos) {
    let n = q.rel(dir);
    let state = r.get(q);
    let neighbor = r.get(n);
    let new_state = behavior::update_shape(r, state, q, dir, n, neighbor);
    if new_state != state {
        r.set(q, new_state);
    }
    let new_neighbor = behavior::update_shape(r, neighbor, n, dir.opposite(), q, new_state);
    if new_neighbor != neighbor {
        r.set(n, new_neighbor);
    }
}
