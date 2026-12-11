// Helpers shared by the ticking blocks, tags, support shapes and common world edits.

use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::name;
use magnetite_data::blocks::{BLOCKS, STATE_COUNT, collision_boxes};
use magnetite_data::registries::BLOCK;
use magnetite_protocol::types::ItemStack;
use std::sync::OnceLock;

pub use crate::blocks::util::{full_collision, in_tag, is_any, set, stack};

/// Block registry id of every state, filled once.
fn registry_ids() -> &'static [u16] {
    static T: OnceLock<Vec<u16>> = OnceLock::new();
    T.get_or_init(|| {
        let mut v = vec![0u16; STATE_COUNT as usize];
        for b in BLOCKS {
            let id = BLOCK.id(b.name).unwrap_or(0) as u16;
            for s in 0..b.state_count {
                v[(b.first_state + s) as usize] = id;
            }
        }
        v
    })
}

/// Block registry id of a state, fast.
pub fn bid(state: u32) -> u32 {
    registry_ids().get(state as usize).copied().unwrap_or(0) as u32
}

/// Default state of a block, cached per call site.
#[macro_export]
macro_rules! dflt {
    ($n:literal) => {{
        static S: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *S.get_or_init(|| $crate::state::default_of($n))
    }};
}

/// Block registry id of a block, cached per call site.
#[macro_export]
macro_rules! bkid {
    ($n:literal) => {{
        static S: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *S.get_or_init(|| $crate::state::block_id_of($n))
    }};
}

/// Rectangles of a state's collision boxes on one face, in face coordinates.
fn face_rects(state: u32, dir: Dir) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    for b in collision_boxes(state) {
        let on_face = match dir {
            Dir::Down => b[1] <= 0.0,
            Dir::Up => b[4] >= 1.0,
            Dir::North => b[2] <= 0.0,
            Dir::South => b[5] >= 1.0,
            Dir::West => b[0] <= 0.0,
            Dir::East => b[3] >= 1.0,
        };
        if on_face {
            out.push(match dir {
                Dir::Down | Dir::Up => [b[0], b[2], b[3], b[5]],
                Dir::North | Dir::South => [b[0], b[1], b[3], b[4]],
                Dir::West | Dir::East => [b[2], b[1], b[5], b[4]],
            });
        }
    }
    out
}

// True when the rectangles together cover the area.
fn covers(rects: &[[f64; 4]], area: [f64; 4]) -> bool {
    let mut xs = vec![area[0], area[2]];
    let mut ys = vec![area[1], area[3]];
    for r in rects {
        xs.extend([r[0], r[2]]);
        ys.extend([r[1], r[3]]);
    }
    xs.retain(|&x| x >= area[0] && x <= area[2]);
    ys.retain(|&y| y >= area[1] && y <= area[3]);
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    for wx in xs.windows(2) {
        for wy in ys.windows(2) {
            if wx[1] - wx[0] < 1.0e-9 || wy[1] - wy[0] < 1.0e-9 {
                continue;
            }
            let (cx, cy) = ((wx[0] + wx[1]) / 2.0, (wy[0] + wy[1]) / 2.0);
            if !rects
                .iter()
                .any(|r| cx > r[0] && cx < r[2] && cy > r[1] && cy < r[3])
            {
                return false;
            }
        }
    }
    true
}

// Blocks whose support shape differs from their collision shape.
fn support_override(state: u32) -> Option<bool> {
    let n = name(state);
    match n.strip_prefix("minecraft:").unwrap_or(n) {
        "mud" | "soul_sand" => Some(true),
        _ if in_tag(state, "minecraft:leaves") || in_tag(state, "minecraft:fence_gates") => {
            Some(false)
        }
        "snow" if crate::state::int(state, "layers") == 8 => Some(true),
        _ => None,
    }
}

/// True when the face of the state is completely covered, like vanilla isFaceSturdy.
pub fn face_sturdy(state: u32, dir: Dir) -> bool {
    if let Some(v) = support_override(state) {
        return v;
    }
    let boxes = collision_boxes(state);
    if boxes.is_empty() {
        return false;
    }
    covers(&face_rects(state, dir), [0.0, 0.0, 1.0, 1.0])
}

/// True when the middle of the face is covered, like the center support type.
pub fn face_center_sturdy(state: u32, dir: Dir) -> bool {
    if dir == Dir::Down && in_tag(state, "minecraft:unstable_bottom_center") {
        return false;
    }
    if support_override(state) == Some(true) {
        return true;
    }
    if support_override(state) == Some(false) {
        return false;
    }
    covers(&face_rects(state, dir), [0.4375, 0.4375, 0.5625, 0.5625])
}

/// True when the rim of the face is covered, like the rigid support type.
pub fn face_rigid_sturdy(state: u32, dir: Dir) -> bool {
    if let Some(v) = support_override(state) {
        return v;
    }
    let rects = face_rects(state, dir);
    [
        [0.0, 0.0, 1.0, 0.125],
        [0.0, 0.875, 1.0, 1.0],
        [0.0, 0.0, 0.125, 1.0],
        [0.875, 0.0, 1.0, 1.0],
    ]
    .into_iter()
    .all(|a| covers(&rects, a))
}

/// True when two touching faces together cover the whole face, like vanilla mergedFaceOccludes.
pub fn merged_face_occludes(source: u32, target: u32, dir: Dir) -> bool {
    let mut rects = face_rects(source, dir);
    rects.extend(face_rects(target, dir.opposite()));
    covers(&rects, [0.0, 0.0, 1.0, 1.0])
}

/// Breaks a block with its drops and particles, true when it broke.
pub fn destroy(level: &mut dyn Level, pos: Pos) -> bool {
    crate::update::destroy_block(level, pos, true, flags::LIMIT)
}

/// Drops the items of a state without breaking it, like Block.dropResources.
pub fn drop_resources(level: &mut dyn Level, pos: Pos, state: u32) {
    let be = level.block_entity(pos).cloned();
    for item in crate::registry::drops(level, state, pos, be.as_ref()) {
        crate::registry::pop_resource(level, pos, item);
    }
}

/// Drops one stack at a block.
pub fn pop(level: &mut dyn Level, pos: Pos, item: ItemStack) {
    crate::registry::pop_resource(level, pos, item);
}

/// Position moved by an offset.
pub fn shift(pos: Pos, d: [i32; 3]) -> Pos {
    [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]
}

/// Position one block above.
pub fn above(pos: Pos) -> Pos {
    offset(pos, Dir::Up)
}

/// Position one block below.
pub fn below(pos: Pos) -> Pos {
    offset(pos, Dir::Down)
}
