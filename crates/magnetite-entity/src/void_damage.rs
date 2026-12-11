// Void damage settings per world, like the fields Paper keeps on each world for plugins.

use std::sync::atomic::{AtomicU64, Ordering};

/// Damage the void deals by default, the vanilla fell out of world amount.
pub const DEFAULT_AMOUNT: f32 = 4.0;
/// Height below the bottom of the world where the void starts by default.
pub const DEFAULT_OFFSET: f64 = -64.0;

// Bit 32 set means the void hurts, the low half holds the amount as float bits.
const DEFAULT_PACKED: u64 = (1 << 32) | DEFAULT_AMOUNT.to_bits() as u64;

static PACKED: [AtomicU64; 256] = [const { AtomicU64::new(DEFAULT_PACKED) }; 256];
static OFFSET: [AtomicU64; 256] = [const { AtomicU64::new(DEFAULT_OFFSET.to_bits()) }; 256];

/// The void settings of a world, whether it hurts, the amount and the offset from the bottom.
pub fn settings(dim: u8) -> (bool, f32, f64) {
    let p = PACKED[dim as usize].load(Ordering::Relaxed);
    let offset = f64::from_bits(OFFSET[dim as usize].load(Ordering::Relaxed));
    (p >> 32 != 0, f32::from_bits(p as u32), offset)
}

/// Turns the void check of a world on or off.
pub fn set_enabled(dim: u8, on: bool) {
    let slot = &PACKED[dim as usize];
    let _ = slot.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |p| {
        Some((p & 0xFFFF_FFFF) | (u64::from(on) << 32))
    });
}

/// Sets the damage the void deals each tick in a world.
pub fn set_amount(dim: u8, amount: f32) {
    let slot = &PACKED[dim as usize];
    let _ = slot.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |p| {
        Some((p & !0xFFFF_FFFF) | u64::from(amount.to_bits()))
    });
}

/// Sets how far from the bottom of a world the void starts.
pub fn set_offset(dim: u8, offset: f64) {
    OFFSET[dim as usize].store(offset.to_bits(), Ordering::Relaxed);
}

/// Puts the vanilla settings back, for a world that is created again.
pub fn reset(dim: u8) {
    PACKED[dim as usize].store(DEFAULT_PACKED, Ordering::Relaxed);
    OFFSET[dim as usize].store(DEFAULT_OFFSET.to_bits(), Ordering::Relaxed);
}

/// True when an entity at this height is in the void of its world, like Paper checkBelowWorld.
pub fn below_world(dim: u8, y: f64) -> bool {
    let (on, _, offset) = settings(dim);
    on && y < f64::from(magnetite_data::dims::type_of(dim).min_y) + offset
}

/// Damage a living entity takes each tick in the void of its world.
pub fn amount(dim: u8) -> f32 {
    settings(dim).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_start_vanilla_and_change_per_world() {
        let dim = 200;
        reset(dim);
        assert_eq!(settings(dim), (true, 4.0, -64.0));
        let min = f64::from(magnetite_data::dims::type_of(dim).min_y);
        assert!(below_world(dim, min - 64.5));
        assert!(!below_world(dim, min - 63.5));
        set_amount(dim, 2.5);
        set_offset(dim, 10.0);
        assert_eq!(settings(dim), (true, 2.5, 10.0));
        assert!(below_world(dim, min + 9.0));
        set_enabled(dim, false);
        assert!(!below_world(dim, min - 100.0));
        assert_eq!(amount(dim), 2.5);
        reset(dim);
        assert_eq!(settings(dim), (true, 4.0, -64.0));
    }
}
