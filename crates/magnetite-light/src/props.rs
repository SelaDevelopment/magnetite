// Per state light properties packed for the propagation loops.

use magnetite_data::light as data;
use std::sync::OnceLock;

/// Direction offsets in vanilla order, down, up, north, south, west and east.
pub(crate) const DIRS: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];
pub(crate) const DOWN: usize = 0;
pub(crate) const UP: usize = 1;
pub(crate) const NORTH: usize = 2;
pub(crate) const SOUTH: usize = 3;
pub(crate) const WEST: usize = 4;
pub(crate) const EAST: usize = 5;

/// The direction pointing back.
#[inline]
pub(crate) fn opposite(d: usize) -> usize {
    d ^ 1
}

const EMPTY_SHAPE: u32 = 1 << 8;
const USES_SHAPE: u32 = 1 << 9;

/// Packed light info of one state.
pub(crate) type Info = u32;

fn table() -> &'static [Info] {
    static T: OnceLock<Vec<Info>> = OnceLock::new();
    T.get_or_init(|| {
        (0..data::state_count() as u32)
            .map(|s| {
                let mut v = data::dampening(s) as u32 | (data::emission(s) as u32) << 4;
                if data::empty_shape(s) {
                    v |= EMPTY_SHAPE;
                }
                if data::uses_shape(s) {
                    v |= USES_SHAPE;
                }
                v | (data::STATE_LIGHT_FACESET[s as usize] as u32) << 16
            })
            .collect()
    })
}

/// Light info of a state.
#[inline]
pub(crate) fn info(state: u32) -> Info {
    table().get(state as usize).copied().unwrap_or(0)
}

/// Info of air.
pub(crate) fn air() -> Info {
    info(0)
}

/// Info of bedrock, which vanilla reads for chunks that are not loaded.
pub(crate) fn bedrock() -> Info {
    static B: OnceLock<Info> = OnceLock::new();
    *B.get_or_init(|| info(magnetite_data::blocks::default_state("bedrock").unwrap_or(0)))
}

#[inline]
pub(crate) fn dampening(i: Info) -> i32 {
    (i & 15) as i32
}

/// Dampening with a floor of one.
#[inline]
pub(crate) fn opacity(i: Info) -> i32 {
    dampening(i).max(1)
}

#[inline]
pub(crate) fn emission(i: Info) -> i32 {
    ((i >> 4) & 15) as i32
}

#[inline]
pub(crate) fn empty_shape(i: Info) -> bool {
    i & EMPTY_SHAPE != 0
}

#[inline]
fn face(i: Info, dir: usize) -> u16 {
    data::LIGHT_FACESETS[(i >> 16) as usize][dir]
}

/// True if the faces between two blocks block light moving one way.
#[inline]
pub(crate) fn shape_occludes(from: Info, to: Info, dir: usize) -> bool {
    if empty_shape(from) && empty_shape(to) {
        return false;
    }
    data::faces_occlude(face(from, dir), face(to, opposite(dir)))
}

/// True if sky light can not pass straight down from top into bottom.
#[inline]
pub(crate) fn edge_occluded(top: Info, bottom: Info) -> bool {
    dampening(bottom) != 0 || shape_occludes(top, bottom, DOWN)
}

/// True if a change between two states can change light.
pub(crate) fn differs(old: u32, new: u32) -> bool {
    if old == new {
        return false;
    }
    let (a, b) = (info(old), info(new));
    (a & 0xff) != (b & 0xff) || (a | b) & USES_SHAPE != 0
}
