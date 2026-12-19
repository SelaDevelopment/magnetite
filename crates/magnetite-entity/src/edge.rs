// The world border as a wall.

use crate::entity::Entity;
use crate::math::{Aabb, Vec3, mth};
use crate::physics::{BlockView, clip_blocks_for};
use crate::projectile_hooks::{block_hit, face_id};

// The far sides themselves are outside.
const INSIDE: f64 = 9.999999747378752e-6;
/// Blocks from the middle of a world that no border passes.
const FARTHEST: f64 = 29_999_984.0;

/// The sides of a world border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edges {
    /// West and north side.
    pub min: [f64; 2],
    /// East and south side.
    pub max: [f64; 2],
}

impl Edges {
    /// The sides around a center. None without a size.
    pub fn around(center: [f64; 2], size: f64) -> Option<Self> {
        let half = size / 2.0;
        (size > 0.0).then(|| Self {
            min: center.map(|c| (c - half).clamp(-FARTHEST, FARTHEST)),
            max: center.map(|c| (c + half).clamp(-FARTHEST, FARTHEST)),
        })
    }

    fn within(&self, x: f64, z: f64, margin: f64) -> bool {
        x >= self.min[0] - margin
            && x < self.max[0] + margin
            && z >= self.min[1] - margin
            && z < self.max[1] + margin
    }

    /// True when a point is inside.
    pub fn holds(&self, x: f64, z: f64) -> bool {
        self.within(x, z, 0.0)
    }

    /// True when a block is inside.
    pub fn holds_block(&self, x: i32, z: i32) -> bool {
        self.holds(f64::from(x), f64::from(z))
    }

    /// True when a whole box is inside.
    pub fn holds_box(&self, b: &Aabb) -> bool {
        self.holds(b.min.x, b.min.z) && self.holds(b.max.x - INSIDE, b.max.z - INSIDE)
    }

    /// The closest point inside.
    pub fn clamp(&self, p: Vec3) -> Vec3 {
        let keep = |v: f64, i: usize| v.min(self.max[i] - INSIDE).max(self.min[i]);
        Vec3::new(keep(p.x, 0), p.y, keep(p.z, 1))
    }

    // Distance to the closest side.
    fn distance(&self, x: f64, z: f64) -> f64 {
        let west = (x - self.min[0]).min(self.max[0] - x);
        west.min(z - self.min[1]).min(self.max[1] - z)
    }

    /// Adds the walls that hold back someone at a point who reaches through a box.
    pub fn walls(&self, x: f64, z: f64, reach: &Aabb, out: &mut Vec<Aabb>) {
        let size = reach.max - reach.min;
        let wide = size.x.max(size.z).max(1.0);
        if self.distance(x, z) >= wide * 2.0 || !self.within(x, z, wide) {
            return;
        }
        let all = f64::INFINITY;
        let wall = |min: [f64; 2], max: [f64; 2]| {
            Aabb::new(
                Vec3::new(min[0], -all, min[1]),
                Vec3::new(max[0], all, max[1]),
            )
        };
        let (low, high) = (self.min.map(f64::floor), self.max.map(f64::ceil));
        out.extend([
            wall([-all, -all], [low[0], all]),
            wall([high[0], -all], [all, all]),
            wall([-all, -all], [all, low[1]]),
            wall([-all, high[1]], [all, all]),
        ]);
    }

    /// True when someone at a point may not fill a box.
    pub fn stops(&self, x: f64, z: f64, b: &Aabb) -> bool {
        let mut walls = Vec::new();
        self.walls(x, z, b, &mut walls);
        walls.iter().any(|w| w.intersects(b))
    }
}

/// Where the flight of a projectile ends.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stop {
    /// The place it reaches.
    pub at: Vec3,
    /// The block and the side of it when the world border is in the way.
    pub border: Option<([i32; 3], Vec3)>,
}

impl Stop {
    /// The block and the face that was hit.
    pub fn block(&self, view: &impl BlockView, from: Vec3, to: Vec3) -> Option<([i32; 3], i32)> {
        match self.border {
            Some((cell, side)) => Some((cell, face_id(side))),
            None => block_hit(view, from, to),
        }
    }
}

// The direction closest to a way.
pub(crate) fn nearest_direction(way: Vec3) -> Vec3 {
    let sides = [
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, -1.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
    ];
    let dot = |s: &Vec3| (way.x * s.x + way.y * s.y + way.z * s.z) as f32;
    let first = sides[0];
    sides
        .into_iter()
        .fold(first, |best, s| if dot(&s) > dot(&best) { s } else { best })
}

/// The border in the way of a flight that would reach a point.
pub(crate) fn border_stop(view: &impl BlockView, from: Vec3, reached: Vec3) -> Option<Stop> {
    let edges = view.border()?;
    if !edges.holds(from.x, from.z) || edges.holds(reached.x, reached.z) {
        return None;
    }
    let at = edges.clamp(reached);
    let cell = [at.x, at.y, at.z].map(mth::floor);
    Some(Stop {
        at,
        border: Some((cell, nearest_direction(reached - from))),
    })
}

impl<P> Entity<P> {
    /// What a flying entity meets first of blocks and the world border.
    pub(crate) fn flight_stop(&self, view: &impl BlockView, from: Vec3, to: Vec3) -> Option<Stop> {
        let block = clip_blocks_for(view, from, to, &self.shaper());
        let reached = block.map_or(to, |t| from + (to - from) * t);
        let stop = block.map(|_| Stop {
            at: reached,
            border: None,
        });
        border_stop(view, from, reached).or(stop)
    }
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
