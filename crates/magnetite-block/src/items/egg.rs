// What spawn eggs and buckets need to know about the place of a new mob.

use crate::level::{Level, Pos};
use magnetite_data::blocks::collision_boxes;
use magnetite_entity::Trust;
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;

/// Distance that still counts as touching.
const TOUCH: f64 = 1.0e-7;

/// True when a type may be in a world of this difficulty.
pub fn may_exist(kind: &str, difficulty: i32) -> bool {
    difficulty != 0 || magnetite_entity::mob::allowed_in_peaceful(kind)
}

/// Marks saved data of a mob that still rolls its looks and gear.
pub const UNFINISHED: &str = "mm_unfinished";

/// Saved data of a mob that an item brings.
pub fn egg_data(kind: &str, reason: SpawnReason, egg: &ItemStack) -> Compound {
    let mut data = Compound::new();
    magnetite_entity::dress(&mut data, egg, kind, Trust::NOBODY);
    spawn_reason(&mut data, reason);
    data
}

/// Height where a new entity stands in a block or on the clicked top of the block below.
pub fn stand_offset(level: &dyn Level, pos: Pos, kind: &str, from_top: bool) -> f64 {
    let half = magnetite_data::entities::by_name(kind).map_or(0.3, |k| f64::from(k.width) / 2.0);
    let deep = if from_top { 1.0 } else { 0.0 };
    // Everything here is relative to the block.
    let (low, high) = ([0.0, -deep, 0.0], [1.0; 3]);
    let overlaps = |b: &[f64; 6], lo: [f64; 3], hi: [f64; 3], axes: &[usize]| {
        axes.iter()
            .all(|&i| b[i] < hi[i] - TOUCH && b[i + 3] > lo[i] + TOUCH)
    };
    let (feet_low, feet_high) = ([0.5 - half, 0.0, 0.5 - half], [0.5 + half, 0.0, 0.5 + half]);
    let mut drop = -1.0 - deep;
    for dx in -1..=1 {
        for dy in -2..=1 {
            for dz in -1..=1 {
                let state = level.block([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                let boxes: Vec<[f64; 6]> = collision_boxes(state)
                    .iter()
                    .map(|b| {
                        let by = [dx, dy, dz].map(f64::from);
                        std::array::from_fn(|i| b[i] + by[i % 3])
                    })
                    .collect();
                if !boxes.iter().any(|b| overlaps(b, low, high, &[0, 1, 2])) {
                    continue;
                }
                for b in &boxes {
                    if b[4] <= 1.0 + TOUCH && overlaps(b, feet_low, feet_high, &[0, 2]) {
                        drop = f64::max(drop, b[4] - 1.0);
                    }
                }
            }
        }
    }
    1.0 + drop.min(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;

    fn offset_on(below: &str, at: &str, kind: &str, from_top: bool) -> f64 {
        let mut l = TestLevel::new();
        l.put([0, 4, 0], below);
        l.put([0, 5, 0], at);
        stand_offset(&l, [0, 5, 0], kind, from_top)
    }

    #[test]
    fn new_mobs_stand_on_what_is_there() {
        let pig = "minecraft:pig";
        let (air, stone) = ("minecraft:air", "minecraft:stone");
        assert_eq!(offset_on(stone, air, pig, true), 0.0);
        assert_eq!(offset_on(stone, air, pig, false), 0.0);
        // On top of a lower half only when that top was clicked.
        assert_eq!(offset_on("minecraft:oak_slab", air, pig, true), -0.5);
        assert_eq!(offset_on("minecraft:oak_slab", air, pig, false), 0.0);
        assert_eq!(offset_on("minecraft:oak_fence", air, pig, true), 0.5);
        assert_eq!(offset_on(stone, "minecraft:oak_slab", pig, false), 0.5);
        assert_eq!(offset_on(stone, "minecraft:short_grass", pig, false), 0.0);
        // Nothing below keeps it one block down at most.
        assert_eq!(offset_on(air, air, pig, true), -1.0);
    }

    #[test]
    fn monsters_stay_out_of_peaceful_worlds() {
        assert!(!may_exist("minecraft:zombie", 0));
        assert!(may_exist("minecraft:zombie", 1));
        assert!(may_exist("minecraft:cow", 0));
    }
}
