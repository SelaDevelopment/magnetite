// Where a segment first meets the shape of a block.

use crate::edge::nearest_direction;
use crate::math::{Aabb, Axis, Vec3, mth};
use crate::physics::{BlockView, Shaper, cell_boxes};

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

/// Where a segment meets the shape of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meeting {
    /// Fraction along the segment.
    pub at: f64,
    /// The way the side it meets faces.
    pub normal: Vec3,
    /// Place of that side on its axis. None when the segment starts inside.
    pub plane: Option<f64>,
}

/// The first side of a shape a segment enters. Touching one with its end is no hit.
pub fn clip_shape(
    from: Vec3,
    to: Vec3,
    boxes: impl Iterator<Item = Aabb> + Clone,
) -> Option<Meeting> {
    const SLIVER: f64 = 1.0e-7;
    const INSIDE: f64 = 0.001;
    let d = to - from;
    if d.length_sqr() < SLIVER {
        return None;
    }
    let start = from + d * INSIDE;
    let holds = |b: Aabb| {
        AXES.iter()
            .all(|&a| b.min(a) <= start.axis(a) && start.axis(a) < b.max(a))
    };
    if boxes.clone().any(holds) {
        return Some(Meeting {
            at: INSIDE,
            normal: nearest_direction(d) * -1.0,
            plane: None,
        });
    }
    let mut best: Option<Meeting> = None;
    for b in boxes {
        for a in AXES {
            let way = d.axis(a);
            if way.abs() <= SLIVER {
                continue;
            }
            let plane = if way > 0.0 { b.min(a) } else { b.max(a) };
            let at = (plane - from.axis(a)) / way;
            if !(0.0 < at && at < best.map_or(1.0, |m| m.at)) {
                continue;
            }
            let (u, v) = a.others();
            let on_side = [u, v].into_iter().all(|o| {
                let p = from.axis(o) + at * d.axis(o);
                b.min(o) - SLIVER < p && p < b.max(o) + SLIVER
            });
            if on_side {
                best = Some(Meeting {
                    at,
                    normal: Vec3::ZERO.with_axis(a, -way.signum()),
                    plane: Some(plane),
                });
            }
        }
    }
    best
}

/// Visits the cells a segment passes until one gives an answer.
pub fn walk_cells<T>(
    from: Vec3,
    to: Vec3,
    mut visit: impl FnMut([i32; 3]) -> Option<T>,
) -> Option<T> {
    if from == to {
        return None;
    }
    // Both ends reach a little further.
    let more = (to - from) * 1.0e-7;
    let (from, to) = (from - more, to + more);
    let (a, d) = (from.to_array(), (to - from).to_array());
    let mut cell = a.map(mth::floor);
    if let Some(found) = visit(cell) {
        return Some(found);
    }
    let step = d.map(|v| if v == 0.0 { 0 } else { v.signum() as i32 });
    let width: [f64; 3] = std::array::from_fn(|i| match step[i] {
        0 => f64::MAX,
        _ => 1.0 / d[i].abs(),
    });
    let mut next: [f64; 3] = std::array::from_fn(|i| {
        let inside = a[i] - a[i].floor();
        match step[i] {
            0 => f64::MAX,
            1 => width[i] * (1.0 - inside),
            _ => width[i] * inside,
        }
    });
    while next.iter().any(|&t| t <= 1.0) {
        let i = if next[0] < next[1] {
            if next[0] < next[2] { 0 } else { 2 }
        } else if next[1] < next[2] {
            1
        } else {
            2
        };
        cell[i] += step[i];
        next[i] += width[i];
        if let Some(found) = visit(cell) {
            return Some(found);
        }
    }
    None
}

/// The first block a segment meets as an entity collides with it.
pub fn first_block(
    view: &impl BlockView,
    from: Vec3,
    to: Vec3,
    s: &Shaper,
) -> Option<(Meeting, [i32; 3])> {
    walk_cells(from, to, |cell| {
        Some((clip_shape(from, to, cell_boxes(view, cell, s))?, cell))
    })
}

#[cfg(test)]
#[path = "ray_tests.rs"]
mod tests;
