use std::sync::OnceLock;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/block_light.rs"));
}

pub use generated::{LIGHT_FACE_PAIRS, LIGHT_FACES, LIGHT_FACESETS, STATE_LIGHT_FACESET};

/// Face id of an empty face.
pub const FACE_EMPTY: u16 = 0;
/// Face id of a face that covers the whole side.
pub const FACE_FULL: u16 = 1;

const SKYLIGHT_DOWN: u16 = 1 << 8;
const USES_SHAPE: u16 = 2 << 8;
const CAN_OCCLUDE: u16 = 4 << 8;

fn props(state: u32) -> u16 {
    generated::STATE_LIGHT_PROPS
        .get(state as usize)
        .copied()
        .unwrap_or(0)
}

/// Number of states in the light tables.
pub fn state_count() -> usize {
    generated::STATE_LIGHT_PROPS.len()
}

/// Light dampening of a state from 0 to 15.
pub fn dampening(state: u32) -> u8 {
    (props(state) & 15) as u8
}

/// Light emission of a state from 0 to 15.
pub fn emission(state: u32) -> u8 {
    ((props(state) >> 4) & 15) as u8
}

/// True if sky light passes straight down through the state.
pub fn propagates_skylight_down(state: u32) -> bool {
    props(state) & SKYLIGHT_DOWN != 0
}

/// True if the occlusion shape takes part in light occlusion.
pub fn uses_shape(state: u32) -> bool {
    props(state) & USES_SHAPE != 0
}

/// True if the state can occlude at all.
pub fn can_occlude(state: u32) -> bool {
    props(state) & CAN_OCCLUDE != 0
}

/// True if light treats the state as having no shape.
pub fn empty_shape(state: u32) -> bool {
    !can_occlude(state) || !uses_shape(state)
}

/// Light face ids of a state in vanilla direction order.
pub fn faces(state: u32) -> [u16; 6] {
    STATE_LIGHT_FACESET
        .get(state as usize)
        .map_or([FACE_EMPTY; 6], |&i| LIGHT_FACESETS[i as usize])
}

fn pair_bits() -> &'static (usize, Vec<u64>) {
    static BITS: OnceLock<(usize, Vec<u64>)> = OnceLock::new();
    BITS.get_or_init(|| {
        let n = LIGHT_FACES.len();
        let mut bits = vec![0u64; (n * n).div_ceil(64)];
        for &(a, b) in LIGHT_FACE_PAIRS {
            for i in [a as usize * n + b as usize, b as usize * n + a as usize] {
                bits[i / 64] |= 1 << (i % 64);
            }
        }
        (n, bits)
    })
}

/// True if two faces meeting at one boundary block light together.
pub fn faces_occlude(a: u16, b: u16) -> bool {
    if a == FACE_FULL || b == FACE_FULL {
        return true;
    }
    if a == FACE_EMPTY || b == FACE_EMPTY {
        return false;
    }
    let (n, bits) = pair_bits();
    let i = a as usize * n + b as usize;
    bits.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
}
