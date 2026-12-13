// Crevasses carved into ice sheets and partly filled with water.

use super::{Feature, Pos, Region};
use crate::feature::block_states;
use crate::feature::pos::{HORIZONTAL, p};
use crate::feature::provider::{IntProvider, Pred, StateProvider, jf, jint};
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Rng = WorldgenRandom;
type Columns = HashMap<(i32, i32), CarveColumn>;

struct Crevasse {
    max_width: i32,
    max_length: i32,
    min_footprint: usize,
    cursor_range: i32,
    column_range: i32,
    twistiness: f32,
    tapering: f32,
    turn_factor: f32,
    carve_depth: IntProvider,
    fill_depth: IntProvider,
    surface_block: StateProvider,
    fill_block: StateProvider,
    carvable: Pred,
    barrier: Pred,
}

#[derive(Clone, Copy)]
struct CarveColumn {
    surface: Pos,
    original: u32,
    depth: i32,
}

impl CarveColumn {
    fn bottom_y(&self) -> i32 {
        self.surface.y - self.depth
    }

    fn contains_y(&self, y: i32) -> bool {
        y >= self.bottom_y() && y <= self.surface.y
    }
}

/// Parses the crevasse feature.
pub fn parse_crevasse(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Crevasse {
        max_width: jint(v, "max_width", 2),
        max_length: jint(v, "max_length", 4),
        min_footprint: jint(v, "min_footprint", 1).max(0) as usize,
        cursor_range: jint(v, "cursor_surface_search_range", 1),
        column_range: jint(v, "column_surface_search_range", 1),
        twistiness: jf(v, "twistiness", 0.0) as f32,
        tapering: jf(v, "tapering", 0.0) as f32,
        turn_factor: jf(v, "turn_factor", 0.0) as f32,
        carve_depth: IntProvider::parse(&v["carve_depth"]),
        fill_depth: IntProvider::parse(&v["fill_depth"]),
        surface_block: StateProvider::parse(&v["surface_block"]),
        fill_block: StateProvider::parse(&v["fill_block"]),
        carvable: Pred::parse(&v["carvable_blocks"]),
        barrier: Pred::parse(&v["acceptable_barrier"]),
    })
}

fn same_block(a: u32, b: u32) -> bool {
    block_states::name(a) == block_states::name(b)
}

fn has_steep_neighbor(cols: &Columns, c: &CarveColumn) -> bool {
    HORIZONTAL.iter().any(|d| {
        let n = c.surface.rel(*d);
        cols.get(&(n.x, n.z))
            .is_some_and(|o| (c.surface.y - o.surface.y).abs() > 1)
    })
}

fn remove_disconnected(cols: &mut Columns, origin: Pos) {
    let Some(first) = cols.get(&(origin.x, origin.z)).copied() else {
        cols.clear();
        return;
    };
    if has_steep_neighbor(cols, &first) {
        cols.clear();
        return;
    }
    let mut connected = vec![first];
    let mut processed = HashSet::from([(origin.x, origin.z)]);
    let mut i = 0;
    while i < connected.len() {
        let c = connected[i];
        for d in HORIZONTAL {
            let n = c.surface.rel(d);
            let key = (n.x, n.z);
            if let Some(nc) = cols.get(&key)
                && !processed.contains(&key)
                && !has_steep_neighbor(cols, nc)
            {
                connected.push(*nc);
                processed.insert(key);
            }
        }
        i += 1;
    }
    *cols = connected
        .into_iter()
        .map(|c| ((c.surface.x, c.surface.z), c))
        .collect();
}

impl Crevasse {
    fn find_surface(&self, r: &Region, center: Pos, range: i32) -> Option<(Pos, u32)> {
        let start = center.above_n(range / 2);
        let mut above_empty = block_states::is_air(r.get(start.above()));
        let min_y = r.min_y.max(start.y - range);
        let mut q = start;
        while q.y >= min_y {
            let s = r.get(q);
            if self.carvable.test(r, q) && above_empty {
                return Some((q, s));
            }
            above_empty = block_states::is_air(s);
            q = q.below();
        }
        None
    }

    fn append_branch(
        &self,
        r: &Region,
        rng: &mut Rng,
        cols: &mut Columns,
        origin: Pos,
        depth: i32,
        yaw: f32,
    ) {
        let mut yaw = yaw;
        let len = self.max_length / 2;
        let (mut cx, mut cz) = (origin.x as f64, origin.z as f64);
        let mut prev_y = origin.y;
        let mut accel = 0.0f32;
        for step in 0..len {
            cx += (yaw as f64).cos();
            cz += (yaw as f64).sin();
            let turn_dir = rng.next_gaussian() as f32;
            let turn_mag = rng.next_float();
            accel = accel * 0.5f32 + turn_dir * turn_mag * self.twistiness;
            yaw += accel * self.turn_factor;
            let (bx, bz) = (cx.floor() as i32, cz.floor() as i32);
            let Some((surface, _)) = self.find_surface(r, p(bx, prev_y, bz), self.cursor_range)
            else {
                continue;
            };
            let progress = step as f32 / len as f32;
            let taper = 1.0f32 - progress * self.tapering;
            let radius = (self.max_width as f32 * 0.5f32 * taper).max(0.5f32);
            let radius_sq = radius * radius;
            let max_depth = ((depth as f32 * taper) as i32).max(1);
            let expanded = radius.ceil() as i32;
            for x in bx - expanded..=bx + expanded {
                for z in bz - expanded..=bz + expanded {
                    let (dx, dz) = ((x - bx) as f64, (z - bz) as f64);
                    if dx * dx + dz * dz > radius_sq as f64 || cols.contains_key(&(x, z)) {
                        continue;
                    }
                    let Some((top, original)) =
                        self.find_surface(r, p(x, surface.y, z), self.column_range)
                    else {
                        continue;
                    };
                    let mut d = 1;
                    let mut t = top.below();
                    while d < max_depth && self.carvable.test(r, t) {
                        t = t.below();
                        d += 1;
                    }
                    let col = CarveColumn {
                        surface: top,
                        original,
                        depth: d - 1,
                    };
                    cols.insert((x, z), col);
                }
            }
            prev_y = surface.y;
        }
    }

    fn seal_sides(&self, r: &mut Region, cols: &Columns, c: &CarveColumn, q: Pos, placed: u32) {
        for d in HORIZONTAL {
            let n = q.rel(d);
            if self.barrier.test(r, n) {
                continue;
            }
            if cols.get(&(n.x, n.z)).is_some_and(|o| o.contains_y(q.y)) {
                continue;
            }
            if !same_block(r.get(n), placed) {
                r.set(n, c.original);
            }
        }
    }

    fn carve(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        cols: &Columns,
        c: &CarveColumn,
        fill_level: i32,
    ) {
        let air = block_states::ids().air.def;
        let min_y = c.bottom_y();
        let mut carved = false;
        let mut q = c.surface;
        while q.y >= min_y {
            let fill = self
                .fill_block
                .optional(r, rng, q)
                .filter(|_| q.y <= fill_level);
            let should_fill = fill.is_some();
            let placed = fill.unwrap_or(air);
            if !should_fill
                && HORIZONTAL
                    .iter()
                    .any(|d| block_states::has_fluid(r.get(q.rel(*d))))
            {
                break;
            }
            self.seal_sides(r, cols, c, q, placed);
            r.set(q, placed);
            if should_fill && q.y == min_y {
                let below = q.below();
                if !self.barrier.test(r, below) && !same_block(r.get(below), placed) {
                    r.set(below, c.original);
                }
            }
            carved = true;
            q = q.below();
        }
        if carved && let Some(s) = self.surface_block.optional(r, rng, c.surface) {
            r.set(c.surface, s);
        }
    }
}

impl Feature for Crevasse {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let depth = self.carve_depth.sample(rng);
        if o.y <= r.min_y + depth {
            return false;
        }
        let yaw = rng.next_float() * 6.2831855f32;
        let fill_depth = self.fill_depth.sample(rng);
        let mut cols = Columns::new();
        for dir in 0..2 {
            let turned = yaw + dir as f32 * 3.1415927f32;
            self.append_branch(r, rng, &mut cols, o, depth, turned);
        }
        remove_disconnected(&mut cols, o);
        if cols.len() < self.min_footprint {
            return false;
        }
        let lowest = cols.values().map(|c| c.surface.y).min().unwrap_or(o.y);
        let fill_level = (o.y - fill_depth).min(lowest - 1);
        let mut order: Vec<CarveColumn> = cols.values().copied().collect();
        order.sort_by_key(|c| (c.surface.x, c.surface.z));
        for c in &order {
            self.carve(r, rng, &cols, c, fill_level);
        }
        true
    }
}
