// Some blocks stand a little off the middle of their place.

use crate::math::Vec3;
use magnetite_data::blocks;
use std::ops::Range;
use std::sync::OnceLock;

// The position seed of vanilla Mth getSeed.
fn seed(x: i32, y: i32, z: i32) -> i64 {
    let mut s = i64::from(x.wrapping_mul(3_129_871))
        ^ i64::from(z).wrapping_mul(116_129_781)
        ^ i64::from(y);
    s = s
        .wrapping_mul(s)
        .wrapping_mul(42_317_861)
        .wrapping_add(s.wrapping_mul(11));
    s >> 16
}

/// The random offset of a state at a block. Kind 1 moves sideways and 2 also down.
pub fn offset(kind: u8, max_h: f32, max_v: f32, x: i32, z: i32) -> [f64; 3] {
    if kind & 3 == 0 {
        return [0.0; 3];
    }
    let s = seed(x, 0, z);
    let h = f64::from(max_h);
    let part = |bits: i64| f64::from((bits & 15) as f32 / 15.0);
    let ox = ((part(s) - 0.5) * 0.5).clamp(-h, h);
    let oz = ((part(s >> 8) - 0.5) * 0.5).clamp(-h, h);
    let oy = if kind & 3 == 2 {
        (part(s >> 4) - 1.0) * f64::from(max_v)
    } else {
        0.0
    };
    [ox, oy, oz]
}

// State ranges whose collision moves and how far it may go.
fn movers() -> &'static [(Range<u32>, f32)] {
    static S: OnceLock<Vec<(Range<u32>, f32)>> = OnceLock::new();
    S.get_or_init(|| {
        [
            ("minecraft:bamboo", 0.25),
            ("minecraft:pointed_dripstone", 0.125),
            ("minecraft:icicle", 0.125),
            ("minecraft:sulfur_spike", 0.125),
        ]
        .into_iter()
        .filter_map(|(name, far)| {
            let b = blocks::by_name(name)?;
            Some((b.first_state..b.first_state + b.state_count, far))
        })
        .collect()
    })
}

/// How far the collision of a state sits off its place.
pub(crate) fn collision_shift(state: u32, x: i32, z: i32) -> Vec3 {
    match movers().iter().find(|m| m.0.contains(&state)) {
        Some(&(_, far)) => Vec3::from_array(offset(1, far, 0.0, x, z)),
        None => Vec3::ZERO,
    }
}

#[cfg(test)]
mod tests {}
