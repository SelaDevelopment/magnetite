// What a player points at when it clicks.

use super::attack::{self, Arena};
use super::spear::root_vehicle;
use crate::game::GameEntity;
use magnetite_block::{Dir, Pos};
use magnetite_data::blocks::{Fluid, fluid, fluid_own_height};
use magnetite_entity::{Aabb, BlockView, Vec3, clip_box, mth};

/// The first thing along the look of a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Aim {
    /// Nothing within reach.
    Air,
    /// A block and the face that was hit.
    Block(Pos, Dir),
    /// An entity and the distance to the hit point.
    Entity(i32, f64),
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

// Where a segment meets a block.
struct Hit {
    cell: Pos,
    face: Dir,
    at: f64,
    plane: f64,
}

/// The first block outline a segment meets.
fn clip_outline(blocks: &dyn BlockView, from: Vec3, to: Vec3) -> Option<(Pos, Dir, f64)> {
    clip(blocks, from, to, false).map(|h| (h.cell, h.face, h.at))
}

/// The first block outline or fluid a segment meets and the exact point.
pub(crate) fn clip_with_fluids(
    blocks: &dyn BlockView,
    from: Vec3,
    to: Vec3,
) -> Option<(Pos, Dir, Vec3)> {
    let h = clip(blocks, from, to, true)?;
    let mut point = from + (to - from) * h.at;
    // The point lies on the face without a rounding error.
    if h.at > 0.0 {
        match h.face {
            Dir::West | Dir::East => point.x = h.plane,
            Dir::Down | Dir::Up => point.y = h.plane,
            Dir::North | Dir::South => point.z = h.plane,
        }
    }
    Some((h.cell, h.face, point))
}

// The box a fluid fills in its cell.
fn fluid_box(blocks: &dyn BlockView, cell: Pos, state: u32) -> Option<[f64; 6]> {
    let kind = fluid(state);
    if kind == Fluid::None {
        return None;
    }
    let full = fluid(blocks.block(cell[0], cell[1] + 1, cell[2])) == kind;
    let top = if full {
        1.0
    } else {
        f64::from(fluid_own_height(state))
    };
    Some([0.0, 0.0, 0.0, 1.0, top, 1.0])
}

fn clip(blocks: &dyn BlockView, from: Vec3, to: Vec3, fluids: bool) -> Option<Hit> {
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
        let state = blocks.block(cell[0], cell[1], cell[2]);
        let origin = Vec3::from_array(cell.map(f64::from));
        let mut best: Option<((Dir, f64), f64)> = None;
        if !magnetite_block::state::is_air(state) {
            let wet = fluids.then(|| fluid_box(blocks, cell, state)).flatten();
            let outline = crate::legacy_blocks::boxes(state, 1, cell).1;
            for b in outline.into_iter().chain(wet) {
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
            return Some(Hit {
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

// True for entities a click can land on.
fn clickable(a: &Arena<'_>, clicker: &GameEntity, target: &GameEntity) -> bool {
    if target.removed || !target.is_alive() || crate::survival::is_spectator(target) {
        return false;
    }
    let body = attack::is_living(target)
        || target.kind.name == "minecraft:interaction"
        || !target.kind.is_living() && magnetite_entity::fireball_hittable(target.kind.id);
    body && root_vehicle(a, clicker, clicker.id) != root_vehicle(a, target, clicker.id)
}

/// The nearest block or entity a player looks at.
pub(super) fn aim(a: &Arena<'_>, e: &GameEntity, blocks: f64, entities: f64) -> Aim {
    let look = mth::view_vector(e.yaw, e.pitch);
    let eye = e.pos + Vec3::new(0.0, e.eye_height(), 0.0);
    let reach = blocks.max(entities);
    if reach.is_nan() || reach <= 0.0 {
        return Aim::Air;
    }
    let to = eye + look * reach;
    let block = (blocks > 0.0)
        .then(|| clip_outline(a.blocks, eye, eye + look * blocks))
        .flatten();
    let mut aim = block.map_or(Aim::Air, |(pos, face, _)| Aim::Block(pos, face));
    if entities <= 0.0 {
        return aim;
    }
    let mut nearest = block.map_or(1.0, |(_, _, t)| t * blocks / reach);
    let search = Aabb::new(eye, eye)
        .expand_towards(to - eye)
        .inflate(1.0, 1.0, 1.0);
    for id in (a.near)(&search) {
        if id == e.id {
            continue;
        }
        // Safe because only the clicker is borrowed mutably and this is another entity of the arena.
        let Some(t) = (a.ours)(id)
            .then(|| unsafe { a.entities.get_shared(id) })
            .flatten()
        else {
            continue;
        };
        let Some(at) = clip_box(eye, to, &t.bbox()).filter(|&at| at < nearest) else {
            continue;
        };
        if clickable(a, e, t) {
            nearest = at;
            aim = Aim::Entity(id, at * reach);
        }
    }
    aim
}
