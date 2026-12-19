// The first block a look or a shot meets.

use crate::level::{Dir, Pos};
use crate::state::is_air;
use magnetite_data::blocks::{Fluid, fluid, fluid_own_height};
use magnetite_entity::{Aabb, Vec3, clip_shape, walk_cells};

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
    plane: Option<f64>,
}

impl RayHit {
    /// The exact point of a ray that met a block.
    pub fn point(&self, from: Vec3, to: Vec3) -> Vec3 {
        let mut point = from + (to - from) * self.at;
        // The point lies on the face without a rounding error.
        if let Some(plane) = self.plane {
            match self.face {
                Dir::West | Dir::East => point.x = plane,
                Dir::Down | Dir::Up => point.y = plane,
                Dir::North | Dir::South => point.z = plane,
            }
        }
        point
    }
}

// The direction a side faces.
fn facing(normal: Vec3) -> Dir {
    let way = normal.to_array().map(|c| c as i32);
    let known = Dir::ALL.into_iter().find(|d| d.step() == way);
    known.unwrap_or(Dir::Up)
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
    walk_cells(from, to, |cell| {
        let state = blocks.state(cell);
        if is_air(state) {
            return None;
        }
        let origin = Vec3::from_array(cell.map(f64::from));
        let placed = |b: &[f64; 6]| {
            Aabb::new(
                origin + Vec3::new(b[0], b[1], b[2]),
                origin + Vec3::new(b[3], b[4], b[5]),
            )
        };
        let outline = blocks.outline(state, cell);
        let solid = clip_shape(from, to, outline.iter().map(placed));
        let fluid = fluid_box(blocks, cell, state, wet);
        let fluid = clip_shape(from, to, fluid.iter().map(placed));
        let hit = match (solid, fluid) {
            (Some(s), Some(f)) if f.at < s.at => f,
            (s, f) => s.or(f)?,
        };
        Some(RayHit {
            cell,
            face: facing(hit.normal),
            at: hit.at,
            plane: hit.plane,
        })
    })
}
