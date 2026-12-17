// The first block a look or a shot meets.

use crate::level::{Dir, Pos};
use crate::state::is_air;
use magnetite_data::blocks::{Fluid, fluid, fluid_own_height};
use magnetite_entity::{Aabb, Vec3, clip_box, mth};

/// The blocks a ray passes.
pub trait Outlines {
    /// Block state at a position.
    fn state(&self, pos: Pos) -> u32;
    /// Outline of a block in its cell.
    fn outline(&self, state: u32, pos: Pos) -> Vec<[f64; 6]>;
}

/// The fluids that stop a ray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wet {
    /// None of them.
    None,
    /// Only full sources.
    Sources,
    /// Every fluid.
    Any,
}

/// Where a ray meets a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// The block.
    pub cell: Pos,
    /// The side it enters.
    pub face: Dir,
    /// Fraction along the ray.
    pub at: f64,
    plane: f64,
}

impl RayHit {
    /// The exact point of a ray that met a block.
    pub fn point(&self, from: Vec3, to: Vec3) -> Vec3 {
        let mut point = from + (to - from) * self.at;
        // The point lies on the face without a rounding error.
        if self.at > 0.0 {
            match self.face {
                Dir::West | Dir::East => point.x = self.plane,
                Dir::Down | Dir::Up => point.y = self.plane,
                Dir::North | Dir::South => point.z = self.plane,
            }
        }
        point
    }
}

// The face of a box a ray enters through and where that face lies on its axis.
fn entered_face(from: Vec3, to: Vec3, b: &Aabb) -> (Dir, f64) {
    let d = to - from;
    let sides = [
        (d.x, from.x, b.min.x, b.max.x, Dir::West, Dir::East),
        (d.y, from.y, b.min.y, b.max.y, Dir::Down, Dir::Up),
        (d.z, from.z, b.min.z, b.max.z, Dir::North, Dir::South),
    ];
    let mut best = (0.0, (Dir::Up, b.max.y));
    for (d, o, min, max, low, high) in sides {
        if d.abs() < 1.0e-12 {
            continue;
        }
        let (plane, face) = if d > 0.0 { (min, low) } else { (max, high) };
        let t = (plane - o) / d;
        if t > best.0 {
            best = (t, (face, plane));
        }
    }
    best.1
}

// The box a fluid fills in its cell.
fn fluid_box(blocks: &dyn Outlines, cell: Pos, state: u32, wet: Wet) -> Option<[f64; 6]> {
    let kind = fluid(state);
    if kind == Fluid::None || wet == Wet::None {
        return None;
    }
    if wet == Wet::Sources && !crate::ticking::fluid_of(state).is_some_and(|f| f.source) {
        return None;
    }
    let full = fluid(blocks.state([cell[0], cell[1] + 1, cell[2]])) == kind;
    let top = if full {
        1.0
    } else {
        f64::from(fluid_own_height(state))
    };
    Some([0.0, 0.0, 0.0, 1.0, top, 1.0])
}

/// The first block outline or fluid a segment meets.
pub fn ray(blocks: &dyn Outlines, from: Vec3, to: Vec3, wet: Wet) -> Option<RayHit> {
    let (a, b) = (from.to_array(), to.to_array());
    let d: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let mut cell: Pos = a.map(mth::floor);
    let step = d.map(|v| if v == 0.0 { 0 } else { v.signum() as i32 });
    let width: [f64; 3] = std::array::from_fn(|i| {
        if step[i] == 0 {
            f64::MAX
        } else {
            1.0 / d[i].abs()
        }
    });
    let mut next: [f64; 3] = std::array::from_fn(|i| {
        let inside = a[i] - f64::from(cell[i]);
        match step[i] {
            0 => f64::MAX,
            1 => (1.0 - inside) * width[i],
            _ => inside * width[i],
        }
    });
    loop {
        let state = blocks.state(cell);
        let origin = Vec3::from_array(cell.map(f64::from));
        let mut best: Option<((Dir, f64), f64)> = None;
        if !is_air(state) {
            let fluid = fluid_box(blocks, cell, state, wet);
            let outline = blocks.outline(state, cell);
            for b in outline.into_iter().chain(fluid) {
                let b = Aabb::new(
                    origin + Vec3::new(b[0], b[1], b[2]),
                    origin + Vec3::new(b[3], b[4], b[5]),
                );
                if let Some(t) = clip_box(from, to, &b)
                    && best.is_none_or(|(_, old)| t < old)
                {
                    best = Some((entered_face(from, to, &b), t));
                }
            }
        }
        if let Some(((face, plane), at)) = best {
            return Some(RayHit {
                cell,
                face,
                at,
                plane,
            });
        }
        let axis = (0..3).min_by(|&i, &j| next[i].total_cmp(&next[j]))?;
        if next[axis] > 1.0 {
            return None;
        }
        cell[axis] += step[axis];
        next[axis] += width[axis];
    }
}
