// What a player points at when it clicks.

use super::attack::{self, Arena};
use super::spear::root_vehicle;
use crate::game::GameEntity;
use magnetite_block::ray::{Outlines, Wet, ray};
use magnetite_block::{Dir, Pos};
use magnetite_entity::{Aabb, BlockView, Vec3, clip_box, clip_entering, mth};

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

// Blocks as a click meets them.
struct Seen<'a>(&'a dyn BlockView);

impl Outlines for Seen<'_> {
    fn state(&self, pos: Pos) -> u32 {
        self.0.block(pos[0], pos[1], pos[2])
    }
    fn outline(&self, state: u32, pos: Pos) -> Vec<[f64; 6]> {
        crate::legacy_blocks::boxes(state, 1, pos).1
    }
}

fn clip(blocks: &dyn BlockView, from: Vec3, to: Vec3, wet: Wet) -> Option<(Pos, Dir, Vec3)> {
    let h = ray(&Seen(blocks), from, to, wet)?;
    Some((h.cell, h.face, h.point(from, to)))
}

/// The first block outline or fluid a segment meets and the exact point.
pub(crate) fn clip_with_fluids(
    blocks: &dyn BlockView,
    from: Vec3,
    to: Vec3,
) -> Option<(Pos, Dir, Vec3)> {
    clip(blocks, from, to, Wet::Any)
}

/// The first block outline a segment meets and the exact point.
pub(super) fn clip_blocks(
    blocks: &dyn BlockView,
    from: Vec3,
    to: Vec3,
) -> Option<(Pos, Dir, Vec3)> {
    clip(blocks, from, to, Wet::None)
}

// True for entities a look stops at.
fn pickable(target: &GameEntity) -> bool {
    if target.removed || !target.is_alive() || crate::survival::is_spectator(target) {
        return false;
    }
    attack::is_living(target)
        || target.kind.name == "minecraft:interaction"
        || !target.kind.is_living() && magnetite_entity::fireball_hittable(target.kind.id)
}

// True for entities a click can land on.
fn clickable(a: &Arena<'_>, clicker: &GameEntity, target: &GameEntity) -> bool {
    pickable(target) && root_vehicle(a, clicker, clicker.id) != root_vehicle(a, target, clicker.id)
}

/// True when an entity stands between the eye of a player and a point.
pub(super) fn entity_before(a: &Arena<'_>, e: &GameEntity, to: Vec3) -> bool {
    let eye = e.pos + Vec3::new(0.0, e.eye_height(), 0.0);
    let search = Aabb::new(eye, eye)
        .expand_towards(to - eye)
        .inflate(1.0, 1.0, 1.0);
    (a.near)(&search).into_iter().any(|id| {
        if id == e.id || !(a.ours)(id) {
            return false;
        }
        // Safe because only the player is borrowed mutably and this is another entity of the arena.
        let other = unsafe { a.entities.get_shared(id) };
        other.is_some_and(|t| pickable(t) && clip_entering(eye, to, &t.bbox()).is_some())
    })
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
        .then(|| ray(&Seen(a.blocks), eye, eye + look * blocks, Wet::None))
        .flatten();
    let mut aim = block.map_or(Aim::Air, |h| Aim::Block(h.cell, h.face));
    if entities <= 0.0 {
        return aim;
    }
    let mut nearest = block.map_or(1.0, |h| h.at * blocks / reach);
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
