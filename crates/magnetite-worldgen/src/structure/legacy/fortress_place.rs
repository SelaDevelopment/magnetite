// Block placement of nether fortress pieces, ported from the vanilla piece classes.

use crate::random::{LegacyRandomSource, RandomSource, WorldgenRandom};
use crate::structure::geom::{BoundingBox, Pos};
use crate::structure::level::Level;
use crate::structure::ops::Frame;
use crate::structure::{Piece, PiecePlacer, states};

/// Per piece state of a fortress piece.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fort {
    /// Chest still to place, corridor turns only.
    pub chest: bool,
    /// Private seed of the bridge end filler.
    pub seed: i32,
    /// Blaze spawner already placed.
    pub spawner: bool,
}

impl Fort {
    /// State of a saved fortress piece.
    pub fn load(tag: &magnetite_nbt::Compound) -> Fort {
        use crate::structure::load::{flag, int};
        Fort {
            chest: flag(tag, "Chest"),
            seed: int(tag, "Seed"),
            spawner: flag(tag, "Mob"),
        }
    }
}

impl PiecePlacer for Fort {
    fn save(&self, piece: &Piece, tag: &mut magnetite_nbt::Compound) -> bool {
        use magnetite_nbt::Tag;
        match piece.kind {
            "nebef" => {
                tag.insert("Seed".into(), Tag::Int(self.seed));
            }
            "nescrt" | "nesclt" => {
                tag.insert("Chest".into(), Tag::from(self.chest));
            }
            "nemt" => {
                tag.insert("Mob".into(), Tag::from(self.spawner));
            }
            _ => {}
        }
        true
    }

    fn place(
        &self,
        piece: &Piece,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
        chunk_box: &BoundingBox,
        _reference: Pos,
    ) {
        let f = Frame::new(piece, chunk_box);
        match piece.kind {
            "nebcr" => self.bridge_crossing(&f, level, random),
            "nebs" => self.bridge_straight(&f, level, random),
            "nebef" => self.end_filler(&f, level),
            "nerc" => self.room_crossing(&f, level, random),
            "nesr" => self.stairs_room(&f, level, random),
            "nemt" => self.throne(&f, level, random),
            "nece" => self.castle_entrance(&f, level, random),
            "nesc" => self.small_corridor(&f, level, random),
            "nescsc" => self.small_crossing(&f, level, random),
            "nescrt" => self.right_turn(&f, level, random),
            "nesclt" => self.left_turn(&f, level, random),
            "neccs" => self.corridor_stairs(&f, level, random),
            "nectb" => self.t_balcony(&f, level, random),
            "necsr" => self.stalk_room(&f, level, random),
            _ => {}
        }
    }
}

fn inside(f: &Frame, x: i32, y: i32, z: i32) -> bool {
    let p = f.world_pos(x, y, z);
    f.chunk_box.is_inside(p.0, p.1, p.2)
}

impl Fort {
    fn end_filler(&self, f: &Frame, level: &mut Level<'_, '_>) {
        let bricks = states::state("minecraft:nether_bricks");
        let mut r = LegacyRandomSource::new(i64::from(self.seed));
        for x in 0..=4 {
            for y in 3..=4 {
                let z = r.next_int_bound(8);
                f.generate_box(level, x, y, 0, x, y, z, bricks, bricks, false);
            }
        }
        let z = r.next_int_bound(8);
        f.generate_box(level, 0, 5, 0, 0, 5, z, bricks, bricks, false);
        let z = r.next_int_bound(8);
        f.generate_box(level, 4, 5, 0, 4, 5, z, bricks, bricks, false);
        for x in 0..=4 {
            let z = r.next_int_bound(5);
            f.generate_box(level, x, 2, 0, x, 2, z, bricks, bricks, false);
        }
        for x in 0..=4 {
            for y in 0..=1 {
                let z = r.next_int_bound(3);
                f.generate_box(level, x, y, 0, x, y, z, bricks, bricks, false);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn bridge_crossing(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 7, 3, 0, 11, 4, 18, bricks, bricks, false);
        f.generate_box(level, 0, 3, 7, 18, 4, 11, bricks, bricks, false);
        f.generate_box(level, 8, 5, 0, 10, 7, 18, air, air, false);
        f.generate_box(level, 0, 5, 8, 18, 7, 10, air, air, false);
        f.generate_box(level, 7, 5, 0, 7, 5, 7, bricks, bricks, false);
        f.generate_box(level, 7, 5, 11, 7, 5, 18, bricks, bricks, false);
        f.generate_box(level, 11, 5, 0, 11, 5, 7, bricks, bricks, false);
        f.generate_box(level, 11, 5, 11, 11, 5, 18, bricks, bricks, false);
        f.generate_box(level, 0, 5, 7, 7, 5, 7, bricks, bricks, false);
        f.generate_box(level, 11, 5, 7, 18, 5, 7, bricks, bricks, false);
        f.generate_box(level, 0, 5, 11, 7, 5, 11, bricks, bricks, false);
        f.generate_box(level, 11, 5, 11, 18, 5, 11, bricks, bricks, false);
        f.generate_box(level, 7, 2, 0, 11, 2, 5, bricks, bricks, false);
        f.generate_box(level, 7, 2, 13, 11, 2, 18, bricks, bricks, false);
        f.generate_box(level, 7, 0, 0, 11, 1, 3, bricks, bricks, false);
        f.generate_box(level, 7, 0, 15, 11, 1, 18, bricks, bricks, false);
        for x in 7..=11 {
            for z in 0..=2 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, x, -1, 18 - z);
            }
        }
        f.generate_box(level, 0, 2, 7, 5, 2, 11, bricks, bricks, false);
        f.generate_box(level, 13, 2, 7, 18, 2, 11, bricks, bricks, false);
        f.generate_box(level, 0, 0, 7, 3, 1, 11, bricks, bricks, false);
        f.generate_box(level, 15, 0, 7, 18, 1, 11, bricks, bricks, false);
        for x in 0..=2 {
            for z in 7..=11 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, 18 - x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn bridge_straight(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 3, 0, 4, 4, 18, bricks, bricks, false);
        f.generate_box(level, 1, 5, 0, 3, 7, 18, air, air, false);
        f.generate_box(level, 0, 5, 0, 0, 5, 18, bricks, bricks, false);
        f.generate_box(level, 4, 5, 0, 4, 5, 18, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 4, 2, 5, bricks, bricks, false);
        f.generate_box(level, 0, 2, 13, 4, 2, 18, bricks, bricks, false);
        f.generate_box(level, 0, 0, 0, 4, 1, 3, bricks, bricks, false);
        f.generate_box(level, 0, 0, 15, 4, 1, 18, bricks, bricks, false);
        for x in 0..=4 {
            for z in 0..=2 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, x, -1, 18 - z);
            }
        }
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        let nse_fence = states::set(ns_fence, "east", "true");
        let nsw_fence = states::set(ns_fence, "west", "true");
        f.generate_box(level, 0, 1, 1, 0, 4, 1, nse_fence, nse_fence, false);
        f.generate_box(level, 0, 3, 4, 0, 4, 4, nse_fence, nse_fence, false);
        f.generate_box(level, 0, 3, 14, 0, 4, 14, nse_fence, nse_fence, false);
        f.generate_box(level, 0, 1, 17, 0, 4, 17, nse_fence, nse_fence, false);
        f.generate_box(level, 4, 1, 1, 4, 4, 1, nsw_fence, nsw_fence, false);
        f.generate_box(level, 4, 3, 4, 4, 4, 4, nsw_fence, nsw_fence, false);
        f.generate_box(level, 4, 3, 14, 4, 4, 14, nsw_fence, nsw_fence, false);
        f.generate_box(level, 4, 1, 17, 4, 4, 17, nsw_fence, nsw_fence, false);
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn corridor_stairs(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        let stairs = states::state_with("minecraft:nether_brick_stairs", &[("facing", "south")]);
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        for step in 0..=9 {
            let floor = i32::max(1, 7 - step);
            let roof = i32::min(i32::max(floor + 5, 14 - step), 13);
            let z = step;
            f.generate_box(level, 0, 0, z, 4, floor, z, bricks, bricks, false);
            f.generate_box(level, 1, floor + 1, z, 3, roof - 1, z, air, air, false);
            if step <= 6 {
                f.place_block(level, stairs, 1, floor + 1, z);
                f.place_block(level, stairs, 2, floor + 1, z);
                f.place_block(level, stairs, 3, floor + 1, z);
            }
            f.generate_box(level, 0, roof, z, 4, roof, z, bricks, bricks, false);
            f.generate_box(
                level,
                0,
                floor + 1,
                z,
                0,
                roof - 1,
                z,
                bricks,
                bricks,
                false,
            );
            f.generate_box(
                level,
                4,
                floor + 1,
                z,
                4,
                roof - 1,
                z,
                bricks,
                bricks,
                false,
            );
            if (step & 1) == 0 {
                f.generate_box(
                    level,
                    0,
                    floor + 2,
                    z,
                    0,
                    floor + 3,
                    z,
                    ns_fence,
                    ns_fence,
                    false,
                );
                f.generate_box(
                    level,
                    4,
                    floor + 2,
                    z,
                    4,
                    floor + 3,
                    z,
                    ns_fence,
                    ns_fence,
                    false,
                );
            }
            for x in 0..=4 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn t_balcony(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        f.generate_box(level, 0, 0, 0, 8, 1, 8, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 8, 5, 8, air, air, false);
        f.generate_box(level, 0, 6, 0, 8, 6, 5, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 2, 5, 0, bricks, bricks, false);
        f.generate_box(level, 6, 2, 0, 8, 5, 0, bricks, bricks, false);
        f.generate_box(level, 1, 3, 0, 1, 4, 0, we_fence, we_fence, false);
        f.generate_box(level, 7, 3, 0, 7, 4, 0, we_fence, we_fence, false);
        f.generate_box(level, 0, 2, 4, 8, 2, 8, bricks, bricks, false);
        f.generate_box(level, 1, 1, 4, 2, 2, 4, air, air, false);
        f.generate_box(level, 6, 1, 4, 7, 2, 4, air, air, false);
        f.generate_box(level, 1, 3, 8, 7, 3, 8, we_fence, we_fence, false);
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("east", "true"), ("south", "true")],
            ),
            0,
            3,
            8,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("west", "true"), ("south", "true")],
            ),
            8,
            3,
            8,
        );
        f.generate_box(level, 0, 3, 6, 0, 3, 7, ns_fence, ns_fence, false);
        f.generate_box(level, 8, 3, 6, 8, 3, 7, ns_fence, ns_fence, false);
        f.generate_box(level, 0, 3, 4, 0, 5, 5, bricks, bricks, false);
        f.generate_box(level, 8, 3, 4, 8, 5, 5, bricks, bricks, false);
        f.generate_box(level, 1, 3, 5, 2, 5, 5, bricks, bricks, false);
        f.generate_box(level, 6, 3, 5, 7, 5, 5, bricks, bricks, false);
        f.generate_box(level, 1, 4, 5, 1, 5, 5, we_fence, we_fence, false);
        f.generate_box(level, 7, 4, 5, 7, 5, 5, we_fence, we_fence, false);
        for z in 0..=5 {
            for x in 0..=8 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn castle_entrance(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        let lava = states::state("minecraft:lava");
        f.generate_box(level, 0, 3, 0, 12, 4, 12, bricks, bricks, false);
        f.generate_box(level, 0, 5, 0, 12, 13, 12, air, air, false);
        f.generate_box(level, 0, 5, 0, 1, 12, 12, bricks, bricks, false);
        f.generate_box(level, 11, 5, 0, 12, 12, 12, bricks, bricks, false);
        f.generate_box(level, 2, 5, 11, 4, 12, 12, bricks, bricks, false);
        f.generate_box(level, 8, 5, 11, 10, 12, 12, bricks, bricks, false);
        f.generate_box(level, 5, 9, 11, 7, 12, 12, bricks, bricks, false);
        f.generate_box(level, 2, 5, 0, 4, 12, 1, bricks, bricks, false);
        f.generate_box(level, 8, 5, 0, 10, 12, 1, bricks, bricks, false);
        f.generate_box(level, 5, 9, 0, 7, 12, 1, bricks, bricks, false);
        f.generate_box(level, 2, 11, 2, 10, 12, 10, bricks, bricks, false);
        f.generate_box(
            level,
            5,
            8,
            0,
            7,
            8,
            0,
            states::state_with("minecraft:nether_brick_fence", &[]),
            states::state_with("minecraft:nether_brick_fence", &[]),
            false,
        );
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        for i in (1..=11).step_by(2) {
            f.generate_box(level, i, 10, 0, i, 11, 0, we_fence, we_fence, false);
            f.generate_box(level, i, 10, 12, i, 11, 12, we_fence, we_fence, false);
            f.generate_box(level, 0, 10, i, 0, 11, i, ns_fence, ns_fence, false);
            f.generate_box(level, 12, 10, i, 12, 11, i, ns_fence, ns_fence, false);
            f.place_block(level, bricks, i, 13, 0);
            f.place_block(level, bricks, i, 13, 12);
            f.place_block(level, bricks, 0, 13, i);
            f.place_block(level, bricks, 12, 13, i);
            if i != 11 {
                f.place_block(level, we_fence, i + 1, 13, 0);
                f.place_block(level, we_fence, i + 1, 13, 12);
                f.place_block(level, ns_fence, 0, 13, i + 1);
                f.place_block(level, ns_fence, 12, 13, i + 1);
            }
        }
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("north", "true"), ("east", "true")],
            ),
            0,
            13,
            0,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("south", "true"), ("east", "true")],
            ),
            0,
            13,
            12,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("south", "true"), ("west", "true")],
            ),
            12,
            13,
            12,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("north", "true"), ("west", "true")],
            ),
            12,
            13,
            0,
        );
        for z in (3..=9).step_by(2) {
            f.generate_box(
                level,
                1,
                7,
                z,
                1,
                8,
                z,
                states::set(ns_fence, "west", "true"),
                states::set(ns_fence, "west", "true"),
                false,
            );
            f.generate_box(
                level,
                11,
                7,
                z,
                11,
                8,
                z,
                states::set(ns_fence, "east", "true"),
                states::set(ns_fence, "east", "true"),
                false,
            );
        }
        f.generate_box(level, 4, 2, 0, 8, 2, 12, bricks, bricks, false);
        f.generate_box(level, 0, 2, 4, 12, 2, 8, bricks, bricks, false);
        f.generate_box(level, 4, 0, 0, 8, 1, 3, bricks, bricks, false);
        f.generate_box(level, 4, 0, 9, 8, 1, 12, bricks, bricks, false);
        f.generate_box(level, 0, 0, 4, 3, 1, 8, bricks, bricks, false);
        f.generate_box(level, 9, 0, 4, 12, 1, 8, bricks, bricks, false);
        for x in 4..=8 {
            for z in 0..=2 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, x, -1, 12 - z);
            }
        }
        for x in 0..=2 {
            for z in 4..=8 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, 12 - x, -1, z);
            }
        }
        f.generate_box(level, 5, 5, 5, 7, 5, 7, bricks, bricks, false);
        f.generate_box(level, 6, 1, 6, 6, 4, 6, air, air, false);
        f.place_block(level, bricks, 6, 0, 6);
        f.place_block(level, lava, 6, 5, 6);
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn small_crossing(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 4, 1, 4, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 4, 5, 4, air, air, false);
        f.generate_box(level, 0, 2, 0, 0, 5, 0, bricks, bricks, false);
        f.generate_box(level, 4, 2, 0, 4, 5, 0, bricks, bricks, false);
        f.generate_box(level, 0, 2, 4, 0, 5, 4, bricks, bricks, false);
        f.generate_box(level, 4, 2, 4, 4, 5, 4, bricks, bricks, false);
        f.generate_box(level, 0, 6, 0, 4, 6, 4, bricks, bricks, false);
        for x in 0..=4 {
            for z in 0..=4 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn left_turn(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 4, 1, 4, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 4, 5, 4, air, air, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.generate_box(level, 4, 2, 0, 4, 5, 4, bricks, bricks, false);
        f.generate_box(level, 4, 3, 1, 4, 4, 1, ns_fence, ns_fence, false);
        f.generate_box(level, 4, 3, 3, 4, 4, 3, ns_fence, ns_fence, false);
        f.generate_box(level, 0, 2, 0, 0, 5, 0, bricks, bricks, false);
        f.generate_box(level, 0, 2, 4, 3, 5, 4, bricks, bricks, false);
        f.generate_box(level, 1, 3, 4, 1, 4, 4, we_fence, we_fence, false);
        f.generate_box(level, 3, 3, 4, 3, 4, 4, we_fence, we_fence, false);
        if self.chest && inside(f, 3, 2, 3) {
            f.create_chest(level, random, 3, 2, 3, "minecraft:chests/nether_bridge");
        }
        f.generate_box(level, 0, 6, 0, 4, 6, 4, bricks, bricks, false);
        for x in 0..=4 {
            for z in 0..=4 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn small_corridor(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 4, 1, 4, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 4, 5, 4, air, air, false);
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.generate_box(level, 0, 2, 0, 0, 5, 4, bricks, bricks, false);
        f.generate_box(level, 4, 2, 0, 4, 5, 4, bricks, bricks, false);
        f.generate_box(level, 0, 3, 1, 0, 4, 1, ns_fence, ns_fence, false);
        f.generate_box(level, 0, 3, 3, 0, 4, 3, ns_fence, ns_fence, false);
        f.generate_box(level, 4, 3, 1, 4, 4, 1, ns_fence, ns_fence, false);
        f.generate_box(level, 4, 3, 3, 4, 4, 3, ns_fence, ns_fence, false);
        f.generate_box(level, 0, 6, 0, 4, 6, 4, bricks, bricks, false);
        for x in 0..=4 {
            for z in 0..=4 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn right_turn(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 4, 1, 4, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 4, 5, 4, air, air, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.generate_box(level, 0, 2, 0, 0, 5, 4, bricks, bricks, false);
        f.generate_box(level, 0, 3, 1, 0, 4, 1, ns_fence, ns_fence, false);
        f.generate_box(level, 0, 3, 3, 0, 4, 3, ns_fence, ns_fence, false);
        f.generate_box(level, 4, 2, 0, 4, 5, 0, bricks, bricks, false);
        f.generate_box(level, 1, 2, 4, 4, 5, 4, bricks, bricks, false);
        f.generate_box(level, 1, 3, 4, 1, 4, 4, we_fence, we_fence, false);
        f.generate_box(level, 3, 3, 4, 3, 4, 4, we_fence, we_fence, false);
        if self.chest && inside(f, 1, 2, 3) {
            f.create_chest(level, random, 1, 2, 3, "minecraft:chests/nether_bridge");
        }
        f.generate_box(level, 0, 6, 0, 4, 6, 4, bricks, bricks, false);
        for x in 0..=4 {
            for z in 0..=4 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn stalk_room(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        let soul_sand = states::state("minecraft:soul_sand");
        let wart = states::state("minecraft:nether_wart");
        f.generate_box(level, 0, 3, 0, 12, 4, 12, bricks, bricks, false);
        f.generate_box(level, 0, 5, 0, 12, 13, 12, air, air, false);
        f.generate_box(level, 0, 5, 0, 1, 12, 12, bricks, bricks, false);
        f.generate_box(level, 11, 5, 0, 12, 12, 12, bricks, bricks, false);
        f.generate_box(level, 2, 5, 11, 4, 12, 12, bricks, bricks, false);
        f.generate_box(level, 8, 5, 11, 10, 12, 12, bricks, bricks, false);
        f.generate_box(level, 5, 9, 11, 7, 12, 12, bricks, bricks, false);
        f.generate_box(level, 2, 5, 0, 4, 12, 1, bricks, bricks, false);
        f.generate_box(level, 8, 5, 0, 10, 12, 1, bricks, bricks, false);
        f.generate_box(level, 5, 9, 0, 7, 12, 1, bricks, bricks, false);
        f.generate_box(level, 2, 11, 2, 10, 12, 10, bricks, bricks, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        let nsw_fence = states::set(ns_fence, "west", "true");
        let nse_fence = states::set(ns_fence, "east", "true");
        for i in (1..=11).step_by(2) {
            f.generate_box(level, i, 10, 0, i, 11, 0, we_fence, we_fence, false);
            f.generate_box(level, i, 10, 12, i, 11, 12, we_fence, we_fence, false);
            f.generate_box(level, 0, 10, i, 0, 11, i, ns_fence, ns_fence, false);
            f.generate_box(level, 12, 10, i, 12, 11, i, ns_fence, ns_fence, false);
            f.place_block(level, bricks, i, 13, 0);
            f.place_block(level, bricks, i, 13, 12);
            f.place_block(level, bricks, 0, 13, i);
            f.place_block(level, bricks, 12, 13, i);
            if i != 11 {
                f.place_block(level, we_fence, i + 1, 13, 0);
                f.place_block(level, we_fence, i + 1, 13, 12);
                f.place_block(level, ns_fence, 0, 13, i + 1);
                f.place_block(level, ns_fence, 12, 13, i + 1);
            }
        }
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("north", "true"), ("east", "true")],
            ),
            0,
            13,
            0,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("south", "true"), ("east", "true")],
            ),
            0,
            13,
            12,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("south", "true"), ("west", "true")],
            ),
            12,
            13,
            12,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("north", "true"), ("west", "true")],
            ),
            12,
            13,
            0,
        );
        for z in (3..=9).step_by(2) {
            f.generate_box(level, 1, 7, z, 1, 8, z, nsw_fence, nsw_fence, false);
            f.generate_box(level, 11, 7, z, 11, 8, z, nse_fence, nse_fence, false);
        }
        let stairs = states::state_with("minecraft:nether_brick_stairs", &[("facing", "north")]);
        for i in 0..=6 {
            let z = i + 4;
            for x in 5..=7 {
                f.place_block(level, stairs, x, 5 + i, z);
            }
            if z >= 5 && z <= 8 {
                f.generate_box(level, 5, 5, z, 7, i + 4, z, bricks, bricks, false);
            } else if z >= 9 && z <= 10 {
                f.generate_box(level, 5, 8, z, 7, i + 4, z, bricks, bricks, false);
            }
            if i >= 1 {
                f.generate_box(level, 5, 6 + i, z, 7, 9 + i, z, air, air, false);
            }
        }
        for x in 5..=7 {
            f.place_block(level, stairs, x, 12, 11);
        }
        f.generate_box(level, 5, 6, 7, 5, 7, 7, nse_fence, nse_fence, false);
        f.generate_box(level, 7, 6, 7, 7, 7, 7, nsw_fence, nsw_fence, false);
        f.generate_box(level, 5, 13, 12, 7, 13, 12, air, air, false);
        f.generate_box(level, 2, 5, 2, 3, 5, 3, bricks, bricks, false);
        f.generate_box(level, 2, 5, 9, 3, 5, 10, bricks, bricks, false);
        f.generate_box(level, 2, 5, 4, 2, 5, 8, bricks, bricks, false);
        f.generate_box(level, 9, 5, 2, 10, 5, 3, bricks, bricks, false);
        f.generate_box(level, 9, 5, 9, 10, 5, 10, bricks, bricks, false);
        f.generate_box(level, 10, 5, 4, 10, 5, 8, bricks, bricks, false);
        let east_stairs = states::set(stairs, "facing", "east");
        let west_stairs = states::set(stairs, "facing", "west");
        f.place_block(level, west_stairs, 4, 5, 2);
        f.place_block(level, west_stairs, 4, 5, 3);
        f.place_block(level, west_stairs, 4, 5, 9);
        f.place_block(level, west_stairs, 4, 5, 10);
        f.place_block(level, east_stairs, 8, 5, 2);
        f.place_block(level, east_stairs, 8, 5, 3);
        f.place_block(level, east_stairs, 8, 5, 9);
        f.place_block(level, east_stairs, 8, 5, 10);
        f.generate_box(level, 3, 4, 4, 4, 4, 8, soul_sand, soul_sand, false);
        f.generate_box(level, 8, 4, 4, 9, 4, 8, soul_sand, soul_sand, false);
        f.generate_box(level, 3, 5, 4, 4, 5, 8, wart, wart, false);
        f.generate_box(level, 8, 5, 4, 9, 5, 8, wart, wart, false);
        f.generate_box(level, 4, 2, 0, 8, 2, 12, bricks, bricks, false);
        f.generate_box(level, 0, 2, 4, 12, 2, 8, bricks, bricks, false);
        f.generate_box(level, 4, 0, 0, 8, 1, 3, bricks, bricks, false);
        f.generate_box(level, 4, 0, 9, 8, 1, 12, bricks, bricks, false);
        f.generate_box(level, 0, 0, 4, 3, 1, 8, bricks, bricks, false);
        f.generate_box(level, 9, 0, 4, 12, 1, 8, bricks, bricks, false);
        for x in 4..=8 {
            for z in 0..=2 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, x, -1, 12 - z);
            }
        }
        for x in 0..=2 {
            for z in 4..=8 {
                f.fill_column_down(level, bricks, x, -1, z);
                f.fill_column_down(level, bricks, 12 - x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn throne(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 2, 0, 6, 7, 7, air, air, false);
        f.generate_box(level, 1, 0, 0, 5, 1, 7, bricks, bricks, false);
        f.generate_box(level, 1, 2, 1, 5, 2, 7, bricks, bricks, false);
        f.generate_box(level, 1, 3, 2, 5, 3, 7, bricks, bricks, false);
        f.generate_box(level, 1, 4, 3, 5, 4, 7, bricks, bricks, false);
        f.generate_box(level, 1, 2, 0, 1, 4, 2, bricks, bricks, false);
        f.generate_box(level, 5, 2, 0, 5, 4, 2, bricks, bricks, false);
        f.generate_box(level, 1, 5, 2, 1, 5, 3, bricks, bricks, false);
        f.generate_box(level, 5, 5, 2, 5, 5, 3, bricks, bricks, false);
        f.generate_box(level, 0, 5, 3, 0, 5, 8, bricks, bricks, false);
        f.generate_box(level, 6, 5, 3, 6, 5, 8, bricks, bricks, false);
        f.generate_box(level, 1, 5, 8, 5, 5, 8, bricks, bricks, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("west", "true")]),
            1,
            6,
            3,
        );
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("east", "true")]),
            5,
            6,
            3,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("east", "true"), ("north", "true")],
            ),
            0,
            6,
            3,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("west", "true"), ("north", "true")],
            ),
            6,
            6,
            3,
        );
        f.generate_box(level, 0, 6, 4, 0, 6, 7, ns_fence, ns_fence, false);
        f.generate_box(level, 6, 6, 4, 6, 6, 7, ns_fence, ns_fence, false);
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("east", "true"), ("south", "true")],
            ),
            0,
            6,
            8,
        );
        f.place_block(
            level,
            states::state_with(
                "minecraft:nether_brick_fence",
                &[("west", "true"), ("south", "true")],
            ),
            6,
            6,
            8,
        );
        f.generate_box(level, 1, 6, 8, 5, 6, 8, we_fence, we_fence, false);
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("east", "true")]),
            1,
            7,
            8,
        );
        f.generate_box(level, 2, 7, 8, 4, 7, 8, we_fence, we_fence, false);
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("west", "true")]),
            5,
            7,
            8,
        );
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("east", "true")]),
            2,
            8,
            8,
        );
        f.place_block(level, we_fence, 3, 8, 8);
        f.place_block(
            level,
            states::state_with("minecraft:nether_brick_fence", &[("west", "true")]),
            4,
            8,
            8,
        );
        if !self.spawner && inside(f, 3, 5, 5) {
            f.create_spawner(level, 3, 5, 5, "minecraft:blaze");
        }
        for x in 0..=6 {
            for z in 0..=6 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn room_crossing(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 6, 1, 6, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 6, 7, 6, air, air, false);
        f.generate_box(level, 0, 2, 0, 1, 6, 0, bricks, bricks, false);
        f.generate_box(level, 0, 2, 6, 1, 6, 6, bricks, bricks, false);
        f.generate_box(level, 5, 2, 0, 6, 6, 0, bricks, bricks, false);
        f.generate_box(level, 5, 2, 6, 6, 6, 6, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 0, 6, 1, bricks, bricks, false);
        f.generate_box(level, 0, 2, 5, 0, 6, 6, bricks, bricks, false);
        f.generate_box(level, 6, 2, 0, 6, 6, 1, bricks, bricks, false);
        f.generate_box(level, 6, 2, 5, 6, 6, 6, bricks, bricks, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.generate_box(level, 2, 6, 0, 4, 6, 0, bricks, bricks, false);
        f.generate_box(level, 2, 5, 0, 4, 5, 0, we_fence, we_fence, false);
        f.generate_box(level, 2, 6, 6, 4, 6, 6, bricks, bricks, false);
        f.generate_box(level, 2, 5, 6, 4, 5, 6, we_fence, we_fence, false);
        f.generate_box(level, 0, 6, 2, 0, 6, 4, bricks, bricks, false);
        f.generate_box(level, 0, 5, 2, 0, 5, 4, ns_fence, ns_fence, false);
        f.generate_box(level, 6, 6, 2, 6, 6, 4, bricks, bricks, false);
        f.generate_box(level, 6, 5, 2, 6, 5, 4, ns_fence, ns_fence, false);
        for x in 0..=6 {
            for z in 0..=6 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }

    #[allow(clippy::manual_range_contains, clippy::identity_op)]
    pub(super) fn stairs_room(
        &self,
        f: &Frame,
        level: &mut Level<'_, '_>,
        _random: &mut WorldgenRandom,
    ) {
        let bricks = states::state("minecraft:nether_bricks");
        let air = 0;
        f.generate_box(level, 0, 0, 0, 6, 1, 6, bricks, bricks, false);
        f.generate_box(level, 0, 2, 0, 6, 10, 6, air, air, false);
        f.generate_box(level, 0, 2, 0, 1, 8, 0, bricks, bricks, false);
        f.generate_box(level, 5, 2, 0, 6, 8, 0, bricks, bricks, false);
        f.generate_box(level, 0, 2, 1, 0, 8, 6, bricks, bricks, false);
        f.generate_box(level, 6, 2, 1, 6, 8, 6, bricks, bricks, false);
        f.generate_box(level, 1, 2, 6, 5, 8, 6, bricks, bricks, false);
        let we_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("west", "true"), ("east", "true")],
        );
        let ns_fence = states::state_with(
            "minecraft:nether_brick_fence",
            &[("north", "true"), ("south", "true")],
        );
        f.generate_box(level, 0, 3, 2, 0, 5, 4, ns_fence, ns_fence, false);
        f.generate_box(level, 6, 3, 2, 6, 5, 2, ns_fence, ns_fence, false);
        f.generate_box(level, 6, 3, 4, 6, 5, 4, ns_fence, ns_fence, false);
        f.place_block(level, bricks, 5, 2, 5);
        f.generate_box(level, 4, 2, 5, 4, 3, 5, bricks, bricks, false);
        f.generate_box(level, 3, 2, 5, 3, 4, 5, bricks, bricks, false);
        f.generate_box(level, 2, 2, 5, 2, 5, 5, bricks, bricks, false);
        f.generate_box(level, 1, 2, 5, 1, 6, 5, bricks, bricks, false);
        f.generate_box(level, 1, 7, 1, 5, 7, 4, bricks, bricks, false);
        f.generate_box(level, 6, 8, 2, 6, 8, 4, air, air, false);
        f.generate_box(level, 2, 6, 0, 4, 8, 0, bricks, bricks, false);
        f.generate_box(level, 2, 5, 0, 4, 5, 0, we_fence, we_fence, false);
        for x in 0..=6 {
            for z in 0..=6 {
                f.fill_column_down(level, bricks, x, -1, z);
            }
        }
    }
}
