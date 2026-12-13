// The vanilla retrogen that fills the ground below zero of chunks saved before the build height grew.

use std::sync::OnceLock;

/// Lowest y and one past the highest y that retrogen generates and writes.
pub const UPGRADE_HEIGHT: (i32, i32) = (-64, 0);

// Biomes the noise may place below zero, the rest keep the old biome at y zero.
fn kept(id: u32) -> bool {
    static K: OnceLock<Vec<u32>> = OnceLock::new();
    K.get_or_init(|| crate::biome::tag_ids("minecraft:generated_in_below_zero_retrogen"))
        .contains(&id)
}

/// Noise biomes of an upgrading chunk by quart y, then z, then x from min_y, fresh below zero only where vanilla allows it.
pub fn noise_biomes(saved: &[u32], fresh: &[u32], min_y: i32) -> Vec<u32> {
    let zero = ((0 - min_y) >> 2) as usize;
    let (lo, hi) = (
        ((UPGRADE_HEIGHT.0 - min_y).max(0) >> 2) as usize,
        ((UPGRADE_HEIGHT.1 - min_y).max(0) >> 2) as usize,
    );
    let mut out = saved.to_vec();
    for qy in lo..hi.min(saved.len() / 16) {
        for i in 0..16 {
            let at = qy * 16 + i;
            let Some(&f) = fresh.get(at) else { continue };
            out[at] = if kept(f) {
                f
            } else {
                saved.get(zero * 16 + i).copied().unwrap_or(f)
            };
        }
    }
    out
}

/// Turns the old bedrock floor from y zero to four into deepslate, states by y, then z, then x from min_y.
pub fn replace_old_bedrock(states: &mut [u32], min_y: i32) {
    let bedrock = magnetite_data::blocks::by_name("minecraft:bedrock");
    let Some(deepslate) = magnetite_data::blocks::default_state("minecraft:deepslate") else {
        return;
    };
    for y in 0..=4 {
        let base = ((y - min_y) * 256) as usize;
        for s in states.iter_mut().skip(base).take(256) {
            if bedrock.is_some_and(|b| (b.first_state..b.first_state + b.state_count).contains(s)) {
                *s = deepslate;
            }
        }
    }
}

/// Clears the ground below zero in the columns whose old floor had a hole, a set bit by z times sixteen plus x.
pub fn bedrock_mask(states: &mut [u32], min_y: i32, holes: &[u64]) {
    for col in 0..256usize {
        if holes.get(col >> 6).is_none_or(|w| w >> (col & 63) & 1 == 0) {
            continue;
        }
        for y in UPGRADE_HEIGHT.0.max(min_y)..UPGRADE_HEIGHT.1 {
            if let Some(s) = states.get_mut(((y - min_y) * 256) as usize + col) {
                *s = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_floor_turns_to_deepslate_and_holes_stay_open() {
        let bedrock = magnetite_data::blocks::default_state("minecraft:bedrock").unwrap();
        let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap();
        let deepslate = magnetite_data::blocks::default_state("minecraft:deepslate").unwrap();
        let min_y = -64;
        let mut states = vec![stone; 384 * 256];
        for col in 0..256 {
            states[(64 * 256) + col] = bedrock;
            states[(70 * 256) + col] = bedrock;
        }
        replace_old_bedrock(&mut states, min_y);
        bedrock_mask(&mut states, min_y, &[1 << 17, 0, 0, 0]);
        assert_eq!(states[64 * 256], deepslate);
        assert_eq!(states[70 * 256], bedrock);
        assert_eq!(states[17], 0);
        assert_eq!(states[63 * 256 + 17], 0);
        assert_eq!(states[64 * 256 + 17], deepslate);
        assert_eq!(states[18], stone);
    }

    #[test]
    fn only_tagged_biomes_come_from_the_noise_below_zero() {
        let lush = magnetite_world::biome_id("minecraft:lush_caves");
        let plains = magnetite_world::biome_id("minecraft:plains");
        let forest = magnetite_world::biome_id("minecraft:forest");
        let saved = vec![forest; 96 * 16];
        let mut fresh = vec![plains; 96 * 16];
        fresh[3] = lush;
        let out = noise_biomes(&saved, &fresh, -64);
        assert_eq!(out[3], lush);
        assert_eq!(out[4], forest);
        assert_eq!(out[16 * 16 + 3], forest);
    }
}
