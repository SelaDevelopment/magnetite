// Paths of mobs that fly or swim in three dimensions.

use super::nav::{blocked, dangerous};
use crate::entity::Entity;
use crate::math::{Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};

/// What a mob moves freely through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Space {
    /// Air and water.
    Air,
    /// Only water.
    Water,
}

/// The space of a mob that does not walk.
pub(super) fn space_of<P>(e: &Entity<P>) -> Option<Space> {
    match e.mob()?.x.fly_mode {
        0 => None,
        2 => Some(Space::Water),
        _ => Some(Space::Air),
    }
}

impl Space {
    // True when a mob of a height fits at a block.
    fn fits(self, level: &impl BlockView, p: [i32; 3], height: i32) -> bool {
        (0..height).all(|h| {
            let s = level.block(p[0], p[1] + h, p[2]);
            let wet = h > 0 || self == Self::Air || blocks::fluid(s) == Fluid::Water;
            wet && !blocked(s) && !dangerous(s)
        })
    }

    /// Extra cost of a block.
    pub(super) fn malus(self, level: &impl BlockView, p: [i32; 3]) -> f64 {
        let water = blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Water;
        if self == Self::Air && water { 8.0 } else { 0.0 }
    }

    /// Blocks around one that the mob can move to without cutting a corner.
    pub(super) fn neighbors(
        self,
        level: &impl BlockView,
        n: [i32; 3],
        height: i32,
        out: &mut Vec<[i32; 3]>,
    ) {
        out.clear();
        // Bit set of the free blocks around.
        let index = |d: [i32; 3]| (d[0] + 1) + (d[1] + 1) * 3 + (d[2] + 1) * 9;
        let steps = (0..27).map(|i| [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1]);
        let mut free = 0u32;
        for d in steps.clone() {
            if self.fits(level, [n[0] + d[0], n[1] + d[1], n[2] + d[2]], height) {
                free |= 1 << index(d);
            }
        }
        for d in steps.filter(|d| *d != [0, 0, 0]) {
            let clear = (0..8).all(|mask| {
                let part = [0, 1, 2].map(|i| if mask >> i & 1 != 0 { d[i] } else { 0 });
                part == [0, 0, 0] || free & 1 << index(part) != 0
            });
            if clear {
                out.push([n[0] + d[0], n[1] + d[1], n[2] + d[2]]);
            }
        }
    }
}

/// The block a path of a flying or swimming mob starts at.
pub(super) fn start<P>(e: &Entity<P>) -> [i32; 3] {
    [
        mth::floor(e.pos.x),
        mth::floor(e.pos.y + 0.5),
        mth::floor(e.pos.z),
    ]
}

/// Heads for the next node of the path.
pub(super) fn follow<P>(e: &mut Entity<P>) {
    let pos = e.pos;
    let m = e.m();
    let Some(n) = m.nav.next_node() else {
        return;
    };
    let center = |n: [i32; 3]| {
        Vec3::new(
            f64::from(n[0]) + 0.5,
            f64::from(n[1]) + 0.1,
            f64::from(n[2]) + 0.5,
        )
    };
    let next = if (center(n) - pos).length() < 0.8 {
        m.nav.advance()
    } else {
        Some(n)
    };
    m.x.fly_to = next.map(center);
}
