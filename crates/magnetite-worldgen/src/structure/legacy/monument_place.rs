// Block placement of ocean monuments, the vanilla OceanMonumentPieces postProcess.

use super::monument_rooms::{DOWN, EAST, Kind, Layout, NORTH, Room, SOUTH, UP, WEST};
use crate::random::{RandomSource, WorldgenRandom};
use crate::structure::geom::{BoundingBox, Pos};
use crate::structure::level::{EntitySpawn, Level};
use crate::structure::ops::Frame;
use crate::structure::states;
use crate::structure::{Piece, PiecePlacer};

/// Block states used by the monument.
struct Blocks {
    gray: u32,
    light: u32,
    black: u32,
    lamp: u32,
    gold: u32,
    sponge: u32,
    water: u32,
}

impl Blocks {
    fn new() -> Blocks {
        Blocks {
            gray: states::state("minecraft:prismarine"),
            light: states::state("minecraft:prismarine_bricks"),
            black: states::state("minecraft:dark_prismarine"),
            lamp: states::state("minecraft:sea_lantern"),
            gold: states::state("minecraft:gold_block"),
            sponge: states::state("minecraft:wet_sponge"),
            water: states::state("minecraft:water"),
        }
    }
}

/// Places the whole monument from its start piece.
#[derive(Debug)]
pub struct MonumentPlacer {
    /// Rooms and child pieces generated with the start.
    pub layout: Layout,
}

impl PiecePlacer for MonumentPlacer {
    // Vanilla saves only the building piece, its rooms are rebuilt while it generates.
    fn save(&self, _piece: &Piece, _tag: &mut magnetite_nbt::Compound) -> bool {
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
        let lv = level;
        let f = Frame::new(piece, chunk_box);
        let b = Blocks::new();
        let water_height = lv.sea_level().max(64) - piece.bbox.min_y;
        water_box(&f, lv, 0, 0, 0, 58, water_height, 58);
        wing(&f, lv, &b, false, 0);
        wing(&f, lv, &b, true, 33);
        entrance_archs(&f, lv, &b);
        entrance_wall(&f, lv, &b);
        roof_piece(&f, lv, &b);
        lower_wall(&f, lv, &b);
        middle_wall(&f, lv, &b);
        upper_wall(&f, lv, &b);
        for pillar_x in 0..7 {
            let mut pillar_z = 0;
            while pillar_z < 7 {
                if pillar_z == 0 && pillar_x == 3 {
                    pillar_z = 6;
                }
                let bx = pillar_x * 9;
                let bz = pillar_z * 9;
                for w in 0..4 {
                    for d in 0..4 {
                        f.place_block(lv, b.light, bx + w, 0, bz + d);
                        f.fill_column_down(lv, b.light, bx + w, -1, bz + d);
                    }
                }
                if pillar_x != 0 && pillar_x != 6 {
                    pillar_z += 6;
                } else {
                    pillar_z += 1;
                }
            }
        }
        for i in 0..5 {
            water_box(&f, lv, -1 - i, i * 2, -1 - i, -1 - i, 23, 58 + i);
            water_box(&f, lv, 58 + i, i * 2, -1 - i, 58 + i, 23, 58 + i);
            water_box(&f, lv, -i, i * 2, -1 - i, 57 + i, 23, -1 - i);
            water_box(&f, lv, -i, i * 2, 58 + i, 57 + i, 23, 58 + i);
        }
        let rooms = &self.layout.rooms;
        for c in &self.layout.children {
            if !c.bbox.intersects(chunk_box) {
                continue;
            }
            let f = Frame::with(c.bbox, piece.orientation, chunk_box);
            match c.kind {
                Kind::Entry => entry_room(&f, lv, &b, &rooms[c.room]),
                Kind::Core => core_room(&f, lv, &b),
                Kind::DoubleX => double_x(&f, lv, &b, rooms, &rooms[c.room]),
                Kind::DoubleXY => double_xy(&f, lv, &b, rooms, &rooms[c.room]),
                Kind::DoubleY => double_y(&f, lv, &b, rooms, &rooms[c.room]),
                Kind::DoubleYZ => double_yz(&f, lv, &b, rooms, &rooms[c.room]),
                Kind::DoubleZ => double_z(&f, lv, &b, rooms, &rooms[c.room]),
                Kind::SimpleRoom => simple_room(&f, lv, &b, random, c.design, &rooms[c.room]),
                Kind::SimpleTop => simple_top_room(&f, lv, &b, random, &rooms[c.room]),
                Kind::Wing => wing_room(&f, lv, &b, c.design),
                Kind::Penthouse => penthouse(&f, lv, &b),
            }
        }
    }
}

fn at<'a>(rooms: &'a [Room], r: &Room, dir: usize) -> &'a Room {
    &rooms[r.conn[dir].expect("monument room link")]
}

fn intersects(f: &Frame, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
    let (wx0, wz0) = (f.world_x(x0, z0), f.world_z(x0, z0));
    let (wx1, wz1) = (f.world_x(x1, z1), f.world_z(x1, z1));
    f.chunk_box
        .intersects_xz(wx0.min(wx1), wz0.min(wz1), wx0.max(wx1), wz0.max(wz1))
}

fn keeps_water(s: u32) -> bool {
    ["ice", "packed_ice", "blue_ice", "water"]
        .iter()
        .any(|n| states::is_block(s, n))
}

#[allow(clippy::too_many_arguments)]
fn water_box(
    f: &Frame,
    lv: &mut Level<'_, '_>,
    x0: i32,
    y0: i32,
    z0: i32,
    x1: i32,
    y1: i32,
    z1: i32,
) {
    let water = states::state("minecraft:water");
    for y in y0..=y1 {
        for x in x0..=x1 {
            for z in z0..=z1 {
                let s = f.get_block(lv, x, y, z);
                if keeps_water(s) {
                    continue;
                }
                if f.world_y(y) >= lv.sea_level() && s != water {
                    f.place_block(lv, 0, x, y, z);
                } else {
                    f.place_block(lv, water, x, y, z);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_only(
    f: &Frame,
    lv: &mut Level<'_, '_>,
    b: &Blocks,
    x0: i32,
    y0: i32,
    z0: i32,
    x1: i32,
    y1: i32,
    z1: i32,
    target: u32,
) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            for z in z0..=z1 {
                if f.get_block(lv, x, y, z) == b.water {
                    f.place_block(lv, target, x, y, z);
                }
            }
        }
    }
}

fn default_floor(
    f: &Frame,
    lv: &mut Level<'_, '_>,
    b: &Blocks,
    x_off: i32,
    z_off: i32,
    down_opening: bool,
) {
    if down_opening {
        f.generate_box(
            lv,
            x_off,
            0,
            z_off,
            x_off + 2,
            0,
            z_off + 7,
            b.gray,
            b.gray,
            false,
        );
        f.generate_box(
            lv,
            x_off + 5,
            0,
            z_off,
            x_off + 7,
            0,
            z_off + 7,
            b.gray,
            b.gray,
            false,
        );
        f.generate_box(
            lv,
            x_off + 3,
            0,
            z_off,
            x_off + 4,
            0,
            z_off + 2,
            b.gray,
            b.gray,
            false,
        );
        f.generate_box(
            lv,
            x_off + 3,
            0,
            z_off + 5,
            x_off + 4,
            0,
            z_off + 7,
            b.gray,
            b.gray,
            false,
        );
        f.generate_box(
            lv,
            x_off + 3,
            0,
            z_off + 2,
            x_off + 4,
            0,
            z_off + 2,
            b.light,
            b.light,
            false,
        );
        f.generate_box(
            lv,
            x_off + 3,
            0,
            z_off + 5,
            x_off + 4,
            0,
            z_off + 5,
            b.light,
            b.light,
            false,
        );
        f.generate_box(
            lv,
            x_off + 2,
            0,
            z_off + 3,
            x_off + 2,
            0,
            z_off + 4,
            b.light,
            b.light,
            false,
        );
        f.generate_box(
            lv,
            x_off + 5,
            0,
            z_off + 3,
            x_off + 5,
            0,
            z_off + 4,
            b.light,
            b.light,
            false,
        );
    } else {
        f.generate_box(
            lv,
            x_off,
            0,
            z_off,
            x_off + 7,
            0,
            z_off + 7,
            b.gray,
            b.gray,
            false,
        );
    }
}

fn spawn_elder(f: &Frame, lv: &mut Level<'_, '_>, x: i32, y: i32, z: i32) {
    let p = f.world_pos(x, y, z);
    if f.chunk_box.is_inside(p.0, p.1, p.2) {
        lv.out.entities.push(EntitySpawn {
            id: "minecraft:elder_guardian".into(),
            pos: p,
            nbt: None,
        });
    }
}

fn core_room(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    fill_only(f, lv, b, 1, 8, 0, 14, 8, 14, b.gray);
    let mut block = b.light;
    f.generate_box(lv, 0, 7, 0, 0, 7, 15, block, block, false);
    f.generate_box(lv, 15, 7, 0, 15, 7, 15, block, block, false);
    f.generate_box(lv, 1, 7, 0, 15, 7, 0, block, block, false);
    f.generate_box(lv, 1, 7, 15, 14, 7, 15, block, block, false);

    for yx in 1..=6 {
        block = b.light;
        if yx == 2 || yx == 6 {
            block = b.gray;
        }

        for x in (0..=15).step_by(15) {
            f.generate_box(lv, x, yx, 0, x, yx, 1, block, block, false);
            f.generate_box(lv, x, yx, 6, x, yx, 9, block, block, false);
            f.generate_box(lv, x, yx, 14, x, yx, 15, block, block, false);
        }

        f.generate_box(lv, 1, yx, 0, 1, yx, 0, block, block, false);
        f.generate_box(lv, 6, yx, 0, 9, yx, 0, block, block, false);
        f.generate_box(lv, 14, yx, 0, 14, yx, 0, block, block, false);
        f.generate_box(lv, 1, yx, 15, 14, yx, 15, block, block, false);
    }

    f.generate_box(lv, 6, 3, 6, 9, 6, 9, b.black, b.black, false);
    f.generate_box(lv, 7, 4, 7, 8, 5, 8, b.gold, b.gold, false);

    for yx in (3..=6).step_by(3) {
        for x in (6..=9).step_by(3) {
            f.place_block(lv, b.lamp, x, yx, 6);
            f.place_block(lv, b.lamp, x, yx, 9);
        }
    }

    f.generate_box(lv, 5, 1, 6, 5, 2, 6, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 9, 5, 2, 9, b.light, b.light, false);
    f.generate_box(lv, 10, 1, 6, 10, 2, 6, b.light, b.light, false);
    f.generate_box(lv, 10, 1, 9, 10, 2, 9, b.light, b.light, false);
    f.generate_box(lv, 6, 1, 5, 6, 2, 5, b.light, b.light, false);
    f.generate_box(lv, 9, 1, 5, 9, 2, 5, b.light, b.light, false);
    f.generate_box(lv, 6, 1, 10, 6, 2, 10, b.light, b.light, false);
    f.generate_box(lv, 9, 1, 10, 9, 2, 10, b.light, b.light, false);
    f.generate_box(lv, 5, 2, 5, 5, 6, 5, b.light, b.light, false);
    f.generate_box(lv, 5, 2, 10, 5, 6, 10, b.light, b.light, false);
    f.generate_box(lv, 10, 2, 5, 10, 6, 5, b.light, b.light, false);
    f.generate_box(lv, 10, 2, 10, 10, 6, 10, b.light, b.light, false);
    f.generate_box(lv, 5, 7, 1, 5, 7, 6, b.light, b.light, false);
    f.generate_box(lv, 10, 7, 1, 10, 7, 6, b.light, b.light, false);
    f.generate_box(lv, 5, 7, 9, 5, 7, 14, b.light, b.light, false);
    f.generate_box(lv, 10, 7, 9, 10, 7, 14, b.light, b.light, false);
    f.generate_box(lv, 1, 7, 5, 6, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 1, 7, 10, 6, 7, 10, b.light, b.light, false);
    f.generate_box(lv, 9, 7, 5, 14, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 9, 7, 10, 14, 7, 10, b.light, b.light, false);
    f.generate_box(lv, 2, 1, 2, 2, 1, 3, b.light, b.light, false);
    f.generate_box(lv, 3, 1, 2, 3, 1, 2, b.light, b.light, false);
    f.generate_box(lv, 13, 1, 2, 13, 1, 3, b.light, b.light, false);
    f.generate_box(lv, 12, 1, 2, 12, 1, 2, b.light, b.light, false);
    f.generate_box(lv, 2, 1, 12, 2, 1, 13, b.light, b.light, false);
    f.generate_box(lv, 3, 1, 13, 3, 1, 13, b.light, b.light, false);
    f.generate_box(lv, 13, 1, 12, 13, 1, 13, b.light, b.light, false);
    f.generate_box(lv, 12, 1, 13, 12, 1, 13, b.light, b.light, false);
}

fn wing(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, flipped: bool, xoff: i32) {
    if intersects(f, xoff, 0, xoff + 23, 20) {
        f.generate_box(lv, xoff, 0, 0, xoff + 24, 0, 20, b.gray, b.gray, false);
        water_box(f, lv, xoff, 1, 0, xoff + 24, 10, 20);

        for i in 0..4 {
            f.generate_box(
                lv,
                xoff + i,
                i + 1,
                i,
                xoff + i,
                i + 1,
                20,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                xoff + i + 7,
                i + 5,
                i + 7,
                xoff + i + 7,
                i + 5,
                20,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                xoff + 17 - i,
                i + 5,
                i + 7,
                xoff + 17 - i,
                i + 5,
                20,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                xoff + 24 - i,
                i + 1,
                i,
                xoff + 24 - i,
                i + 1,
                20,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                xoff + i + 1,
                i + 1,
                i,
                xoff + 23 - i,
                i + 1,
                i,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                xoff + i + 8,
                i + 5,
                i + 7,
                xoff + 16 - i,
                i + 5,
                i + 7,
                b.light,
                b.light,
                false,
            );
        }

        f.generate_box(lv, xoff + 4, 4, 4, xoff + 6, 4, 20, b.gray, b.gray, false);
        f.generate_box(lv, xoff + 7, 4, 4, xoff + 17, 4, 6, b.gray, b.gray, false);
        f.generate_box(lv, xoff + 18, 4, 4, xoff + 20, 4, 20, b.gray, b.gray, false);
        f.generate_box(
            lv,
            xoff + 11,
            8,
            11,
            xoff + 13,
            8,
            20,
            b.gray,
            b.gray,
            false,
        );
        f.place_block(lv, b.light, xoff + 12, 9, 12);
        f.place_block(lv, b.light, xoff + 12, 9, 15);
        f.place_block(lv, b.light, xoff + 12, 9, 18);
        let left_pos = xoff + (if flipped { 19 } else { 5 });
        let right_pos = xoff + (if flipped { 5 } else { 19 });

        for z in (5..=20).rev().step_by(3) {
            f.place_block(lv, b.light, left_pos, 5, z);
        }

        for z in (7..=19).rev().step_by(3) {
            f.place_block(lv, b.light, right_pos, 5, z);
        }

        for i in 0..4 {
            let pos = if flipped {
                xoff + 24 - (17 - i * 3)
            } else {
                xoff + 17 - i * 3
            };
            f.place_block(lv, b.light, pos, 5, 5);
        }

        f.place_block(lv, b.light, right_pos, 5, 5);
        f.generate_box(
            lv,
            xoff + 11,
            1,
            12,
            xoff + 13,
            7,
            12,
            b.gray,
            b.gray,
            false,
        );
        f.generate_box(
            lv,
            xoff + 12,
            1,
            11,
            xoff + 12,
            7,
            13,
            b.gray,
            b.gray,
            false,
        );
    }
}

fn entrance_archs(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 22, 5, 35, 17) {
        water_box(f, lv, 25, 0, 0, 32, 8, 20);

        for i in 0..4 {
            f.generate_box(
                lv,
                24,
                2,
                5 + i * 4,
                24,
                4,
                5 + i * 4,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                22,
                4,
                5 + i * 4,
                23,
                4,
                5 + i * 4,
                b.light,
                b.light,
                false,
            );
            f.place_block(lv, b.light, 25, 5, 5 + i * 4);
            f.place_block(lv, b.light, 26, 6, 5 + i * 4);
            f.place_block(lv, b.lamp, 26, 5, 5 + i * 4);
            f.generate_box(
                lv,
                33,
                2,
                5 + i * 4,
                33,
                4,
                5 + i * 4,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                34,
                4,
                5 + i * 4,
                35,
                4,
                5 + i * 4,
                b.light,
                b.light,
                false,
            );
            f.place_block(lv, b.light, 32, 5, 5 + i * 4);
            f.place_block(lv, b.light, 31, 6, 5 + i * 4);
            f.place_block(lv, b.lamp, 31, 5, 5 + i * 4);
            f.generate_box(
                lv,
                27,
                6,
                5 + i * 4,
                30,
                6,
                5 + i * 4,
                b.gray,
                b.gray,
                false,
            );
        }
    }
}

fn entrance_wall(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 15, 20, 42, 21) {
        f.generate_box(lv, 15, 0, 21, 42, 0, 21, b.gray, b.gray, false);
        water_box(f, lv, 26, 1, 21, 31, 3, 21);
        f.generate_box(lv, 21, 12, 21, 36, 12, 21, b.gray, b.gray, false);
        f.generate_box(lv, 17, 11, 21, 40, 11, 21, b.gray, b.gray, false);
        f.generate_box(lv, 16, 10, 21, 41, 10, 21, b.gray, b.gray, false);
        f.generate_box(lv, 15, 7, 21, 42, 9, 21, b.gray, b.gray, false);
        f.generate_box(lv, 16, 6, 21, 41, 6, 21, b.gray, b.gray, false);
        f.generate_box(lv, 17, 5, 21, 40, 5, 21, b.gray, b.gray, false);
        f.generate_box(lv, 21, 4, 21, 36, 4, 21, b.gray, b.gray, false);
        f.generate_box(lv, 22, 3, 21, 26, 3, 21, b.gray, b.gray, false);
        f.generate_box(lv, 31, 3, 21, 35, 3, 21, b.gray, b.gray, false);
        f.generate_box(lv, 23, 2, 21, 25, 2, 21, b.gray, b.gray, false);
        f.generate_box(lv, 32, 2, 21, 34, 2, 21, b.gray, b.gray, false);
        f.generate_box(lv, 28, 4, 20, 29, 4, 21, b.light, b.light, false);
        f.place_block(lv, b.light, 27, 3, 21);
        f.place_block(lv, b.light, 30, 3, 21);
        f.place_block(lv, b.light, 26, 2, 21);
        f.place_block(lv, b.light, 31, 2, 21);
        f.place_block(lv, b.light, 25, 1, 21);
        f.place_block(lv, b.light, 32, 1, 21);

        for i in 0..7 {
            f.place_block(lv, b.black, 28 - i, 6 + i, 21);
            f.place_block(lv, b.black, 29 + i, 6 + i, 21);
        }

        for i in 0..4 {
            f.place_block(lv, b.black, 28 - i, 9 + i, 21);
            f.place_block(lv, b.black, 29 + i, 9 + i, 21);
        }

        f.place_block(lv, b.black, 28, 12, 21);
        f.place_block(lv, b.black, 29, 12, 21);

        for i in 0..3 {
            f.place_block(lv, b.black, 22 - i * 2, 8, 21);
            f.place_block(lv, b.black, 22 - i * 2, 9, 21);
            f.place_block(lv, b.black, 35 + i * 2, 8, 21);
            f.place_block(lv, b.black, 35 + i * 2, 9, 21);
        }

        water_box(f, lv, 15, 13, 21, 42, 15, 21);
        water_box(f, lv, 15, 1, 21, 15, 6, 21);
        water_box(f, lv, 16, 1, 21, 16, 5, 21);
        water_box(f, lv, 17, 1, 21, 20, 4, 21);
        water_box(f, lv, 21, 1, 21, 21, 3, 21);
        water_box(f, lv, 22, 1, 21, 22, 2, 21);
        water_box(f, lv, 23, 1, 21, 24, 1, 21);
        water_box(f, lv, 42, 1, 21, 42, 6, 21);
        water_box(f, lv, 41, 1, 21, 41, 5, 21);
        water_box(f, lv, 37, 1, 21, 40, 4, 21);
        water_box(f, lv, 36, 1, 21, 36, 3, 21);
        water_box(f, lv, 33, 1, 21, 34, 1, 21);
        water_box(f, lv, 35, 1, 21, 35, 2, 21);
    }
}

fn roof_piece(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 21, 21, 36, 36) {
        f.generate_box(lv, 21, 0, 22, 36, 0, 36, b.gray, b.gray, false);
        water_box(f, lv, 21, 1, 22, 36, 23, 36);

        for i in 0..4 {
            f.generate_box(
                lv,
                21 + i,
                13 + i,
                21 + i,
                36 - i,
                13 + i,
                21 + i,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                21 + i,
                13 + i,
                36 - i,
                36 - i,
                13 + i,
                36 - i,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                21 + i,
                13 + i,
                22 + i,
                21 + i,
                13 + i,
                35 - i,
                b.light,
                b.light,
                false,
            );
            f.generate_box(
                lv,
                36 - i,
                13 + i,
                22 + i,
                36 - i,
                13 + i,
                35 - i,
                b.light,
                b.light,
                false,
            );
        }

        f.generate_box(lv, 25, 16, 25, 32, 16, 32, b.gray, b.gray, false);
        f.generate_box(lv, 25, 17, 25, 25, 19, 25, b.light, b.light, false);
        f.generate_box(lv, 32, 17, 25, 32, 19, 25, b.light, b.light, false);
        f.generate_box(lv, 25, 17, 32, 25, 19, 32, b.light, b.light, false);
        f.generate_box(lv, 32, 17, 32, 32, 19, 32, b.light, b.light, false);
        f.place_block(lv, b.light, 26, 20, 26);
        f.place_block(lv, b.light, 27, 21, 27);
        f.place_block(lv, b.lamp, 27, 20, 27);
        f.place_block(lv, b.light, 26, 20, 31);
        f.place_block(lv, b.light, 27, 21, 30);
        f.place_block(lv, b.lamp, 27, 20, 30);
        f.place_block(lv, b.light, 31, 20, 31);
        f.place_block(lv, b.light, 30, 21, 30);
        f.place_block(lv, b.lamp, 30, 20, 30);
        f.place_block(lv, b.light, 31, 20, 26);
        f.place_block(lv, b.light, 30, 21, 27);
        f.place_block(lv, b.lamp, 30, 20, 27);
        f.generate_box(lv, 28, 21, 27, 29, 21, 27, b.gray, b.gray, false);
        f.generate_box(lv, 27, 21, 28, 27, 21, 29, b.gray, b.gray, false);
        f.generate_box(lv, 28, 21, 30, 29, 21, 30, b.gray, b.gray, false);
        f.generate_box(lv, 30, 21, 28, 30, 21, 29, b.gray, b.gray, false);
    }
}

fn lower_wall(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 0, 21, 6, 58) {
        f.generate_box(lv, 0, 0, 21, 6, 0, 57, b.gray, b.gray, false);
        water_box(f, lv, 0, 1, 21, 6, 7, 57);
        f.generate_box(lv, 4, 4, 21, 6, 4, 53, b.gray, b.gray, false);

        for i in 0..4 {
            f.generate_box(lv, i, i + 1, 21, i, i + 1, 57 - i, b.light, b.light, false);
        }

        for z in (23..53).step_by(3) {
            f.place_block(lv, b.light, 5, 5, z);
        }

        f.place_block(lv, b.light, 5, 5, 52);

        for i in 0..4 {
            f.generate_box(lv, i, i + 1, 21, i, i + 1, 57 - i, b.light, b.light, false);
        }

        f.generate_box(lv, 4, 1, 52, 6, 3, 52, b.gray, b.gray, false);
        f.generate_box(lv, 5, 1, 51, 5, 3, 53, b.gray, b.gray, false);
    }

    if intersects(f, 51, 21, 58, 58) {
        f.generate_box(lv, 51, 0, 21, 57, 0, 57, b.gray, b.gray, false);
        water_box(f, lv, 51, 1, 21, 57, 7, 57);
        f.generate_box(lv, 51, 4, 21, 53, 4, 53, b.gray, b.gray, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                57 - i,
                i + 1,
                21,
                57 - i,
                i + 1,
                57 - i,
                b.light,
                b.light,
                false,
            );
        }

        for z in (23..53).step_by(3) {
            f.place_block(lv, b.light, 52, 5, z);
        }

        f.place_block(lv, b.light, 52, 5, 52);
        f.generate_box(lv, 51, 1, 52, 53, 3, 52, b.gray, b.gray, false);
        f.generate_box(lv, 52, 1, 51, 52, 3, 53, b.gray, b.gray, false);
    }

    if intersects(f, 0, 51, 57, 57) {
        f.generate_box(lv, 7, 0, 51, 50, 0, 57, b.gray, b.gray, false);
        water_box(f, lv, 7, 1, 51, 50, 10, 57);

        for i in 0..4 {
            f.generate_box(
                lv,
                i + 1,
                i + 1,
                57 - i,
                56 - i,
                i + 1,
                57 - i,
                b.light,
                b.light,
                false,
            );
        }
    }
}

fn middle_wall(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 7, 21, 13, 50) {
        f.generate_box(lv, 7, 0, 21, 13, 0, 50, b.gray, b.gray, false);
        water_box(f, lv, 7, 1, 21, 13, 10, 50);
        f.generate_box(lv, 11, 8, 21, 13, 8, 53, b.gray, b.gray, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                i + 7,
                i + 5,
                21,
                i + 7,
                i + 5,
                54,
                b.light,
                b.light,
                false,
            );
        }

        for z in (21..=45).step_by(3) {
            f.place_block(lv, b.light, 12, 9, z);
        }
    }

    if intersects(f, 44, 21, 50, 54) {
        f.generate_box(lv, 44, 0, 21, 50, 0, 50, b.gray, b.gray, false);
        water_box(f, lv, 44, 1, 21, 50, 10, 50);
        f.generate_box(lv, 44, 8, 21, 46, 8, 53, b.gray, b.gray, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                50 - i,
                i + 5,
                21,
                50 - i,
                i + 5,
                54,
                b.light,
                b.light,
                false,
            );
        }

        for z in (21..=45).step_by(3) {
            f.place_block(lv, b.light, 45, 9, z);
        }
    }

    if intersects(f, 8, 44, 49, 54) {
        f.generate_box(lv, 14, 0, 44, 43, 0, 50, b.gray, b.gray, false);
        water_box(f, lv, 14, 1, 44, 43, 10, 50);

        for x in (12..=45).step_by(3) {
            f.place_block(lv, b.light, x, 9, 45);
            f.place_block(lv, b.light, x, 9, 52);
            if x == 12 || x == 18 || x == 24 || x == 33 || x == 39 || x == 45 {
                f.place_block(lv, b.light, x, 9, 47);
                f.place_block(lv, b.light, x, 9, 50);
                f.place_block(lv, b.light, x, 10, 45);
                f.place_block(lv, b.light, x, 10, 46);
                f.place_block(lv, b.light, x, 10, 51);
                f.place_block(lv, b.light, x, 10, 52);
                f.place_block(lv, b.light, x, 11, 47);
                f.place_block(lv, b.light, x, 11, 50);
                f.place_block(lv, b.light, x, 12, 48);
                f.place_block(lv, b.light, x, 12, 49);
            }
        }

        for i in 0..3 {
            f.generate_box(
                lv,
                8 + i,
                5 + i,
                54,
                49 - i,
                5 + i,
                54,
                b.gray,
                b.gray,
                false,
            );
        }

        f.generate_box(lv, 11, 8, 54, 46, 8, 54, b.light, b.light, false);
        f.generate_box(lv, 14, 8, 44, 43, 8, 53, b.gray, b.gray, false);
    }
}

fn upper_wall(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    if intersects(f, 14, 21, 20, 43) {
        f.generate_box(lv, 14, 0, 21, 20, 0, 43, b.gray, b.gray, false);
        water_box(f, lv, 14, 1, 22, 20, 14, 43);
        f.generate_box(lv, 18, 12, 22, 20, 12, 39, b.gray, b.gray, false);
        f.generate_box(lv, 18, 12, 21, 20, 12, 21, b.light, b.light, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                i + 14,
                i + 9,
                21,
                i + 14,
                i + 9,
                43 - i,
                b.light,
                b.light,
                false,
            );
        }

        for z in (23..=39).step_by(3) {
            f.place_block(lv, b.light, 19, 13, z);
        }
    }

    if intersects(f, 37, 21, 43, 43) {
        f.generate_box(lv, 37, 0, 21, 43, 0, 43, b.gray, b.gray, false);
        water_box(f, lv, 37, 1, 22, 43, 14, 43);
        f.generate_box(lv, 37, 12, 22, 39, 12, 39, b.gray, b.gray, false);
        f.generate_box(lv, 37, 12, 21, 39, 12, 21, b.light, b.light, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                43 - i,
                i + 9,
                21,
                43 - i,
                i + 9,
                43 - i,
                b.light,
                b.light,
                false,
            );
        }

        for z in (23..=39).step_by(3) {
            f.place_block(lv, b.light, 38, 13, z);
        }
    }

    if intersects(f, 15, 37, 42, 43) {
        f.generate_box(lv, 21, 0, 37, 36, 0, 43, b.gray, b.gray, false);
        water_box(f, lv, 21, 1, 37, 36, 14, 43);
        f.generate_box(lv, 21, 12, 37, 36, 12, 39, b.gray, b.gray, false);

        for i in 0..4 {
            f.generate_box(
                lv,
                15 + i,
                i + 9,
                43 - i,
                42 - i,
                i + 9,
                43 - i,
                b.light,
                b.light,
                false,
            );
        }

        for x in (21..=36).step_by(3) {
            f.place_block(lv, b.light, x, 13, 38);
        }
    }
}

fn double_x(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, rooms: &[Room], me: &Room) {
    let east = at(rooms, me, EAST);
    let west = me;
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 8, 0, east.open[DOWN]);
        default_floor(f, lv, b, 0, 0, west.open[DOWN]);
    }

    if west.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 4, 1, 7, 4, 6, b.gray);
    }

    if east.conn[UP].is_none() {
        fill_only(f, lv, b, 8, 4, 1, 14, 4, 6, b.gray);
    }

    f.generate_box(lv, 0, 3, 0, 0, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 15, 3, 0, 15, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 0, 15, 3, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 7, 14, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 2, 0, 0, 2, 7, b.gray, b.gray, false);
    f.generate_box(lv, 15, 2, 0, 15, 2, 7, b.gray, b.gray, false);
    f.generate_box(lv, 1, 2, 0, 15, 2, 0, b.gray, b.gray, false);
    f.generate_box(lv, 1, 2, 7, 14, 2, 7, b.gray, b.gray, false);
    f.generate_box(lv, 0, 1, 0, 0, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 15, 1, 0, 15, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 0, 15, 1, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 7, 14, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 0, 10, 1, 4, b.light, b.light, false);
    f.generate_box(lv, 6, 2, 0, 9, 2, 3, b.gray, b.gray, false);
    f.generate_box(lv, 5, 3, 0, 10, 3, 4, b.light, b.light, false);
    f.place_block(lv, b.lamp, 6, 2, 3);
    f.place_block(lv, b.lamp, 9, 2, 3);
    if west.open[SOUTH] {
        water_box(f, lv, 3, 1, 0, 4, 2, 0);
    }

    if west.open[NORTH] {
        water_box(f, lv, 3, 1, 7, 4, 2, 7);
    }

    if west.open[WEST] {
        water_box(f, lv, 0, 1, 3, 0, 2, 4);
    }

    if east.open[SOUTH] {
        water_box(f, lv, 11, 1, 0, 12, 2, 0);
    }

    if east.open[NORTH] {
        water_box(f, lv, 11, 1, 7, 12, 2, 7);
    }

    if east.open[EAST] {
        water_box(f, lv, 15, 1, 3, 15, 2, 4);
    }
}

fn double_xy(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, rooms: &[Room], me: &Room) {
    let east = at(rooms, me, EAST);
    let west = me;
    let west_up = at(rooms, west, UP);
    let east_up = at(rooms, east, UP);
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 8, 0, east.open[DOWN]);
        default_floor(f, lv, b, 0, 0, west.open[DOWN]);
    }

    if west_up.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 8, 1, 7, 8, 6, b.gray);
    }

    if east_up.conn[UP].is_none() {
        fill_only(f, lv, b, 8, 8, 1, 14, 8, 6, b.gray);
    }

    for y in 1..=7 {
        let mut block = b.light;
        if y == 2 || y == 6 {
            block = b.gray;
        }

        f.generate_box(lv, 0, y, 0, 0, y, 7, block, block, false);
        f.generate_box(lv, 15, y, 0, 15, y, 7, block, block, false);
        f.generate_box(lv, 1, y, 0, 15, y, 0, block, block, false);
        f.generate_box(lv, 1, y, 7, 14, y, 7, block, block, false);
    }

    f.generate_box(lv, 2, 1, 3, 2, 7, 4, b.light, b.light, false);
    f.generate_box(lv, 3, 1, 2, 4, 7, 2, b.light, b.light, false);
    f.generate_box(lv, 3, 1, 5, 4, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 13, 1, 3, 13, 7, 4, b.light, b.light, false);
    f.generate_box(lv, 11, 1, 2, 12, 7, 2, b.light, b.light, false);
    f.generate_box(lv, 11, 1, 5, 12, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 3, 5, 3, 4, b.light, b.light, false);
    f.generate_box(lv, 10, 1, 3, 10, 3, 4, b.light, b.light, false);
    f.generate_box(lv, 5, 7, 2, 10, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 5, 5, 2, 5, 7, 2, b.light, b.light, false);
    f.generate_box(lv, 10, 5, 2, 10, 7, 2, b.light, b.light, false);
    f.generate_box(lv, 5, 5, 5, 5, 7, 5, b.light, b.light, false);
    f.generate_box(lv, 10, 5, 5, 10, 7, 5, b.light, b.light, false);
    f.place_block(lv, b.light, 6, 6, 2);
    f.place_block(lv, b.light, 9, 6, 2);
    f.place_block(lv, b.light, 6, 6, 5);
    f.place_block(lv, b.light, 9, 6, 5);
    f.generate_box(lv, 5, 4, 3, 6, 4, 4, b.light, b.light, false);
    f.generate_box(lv, 9, 4, 3, 10, 4, 4, b.light, b.light, false);
    f.place_block(lv, b.lamp, 5, 4, 2);
    f.place_block(lv, b.lamp, 5, 4, 5);
    f.place_block(lv, b.lamp, 10, 4, 2);
    f.place_block(lv, b.lamp, 10, 4, 5);
    if west.open[SOUTH] {
        water_box(f, lv, 3, 1, 0, 4, 2, 0);
    }

    if west.open[NORTH] {
        water_box(f, lv, 3, 1, 7, 4, 2, 7);
    }

    if west.open[WEST] {
        water_box(f, lv, 0, 1, 3, 0, 2, 4);
    }

    if east.open[SOUTH] {
        water_box(f, lv, 11, 1, 0, 12, 2, 0);
    }

    if east.open[NORTH] {
        water_box(f, lv, 11, 1, 7, 12, 2, 7);
    }

    if east.open[EAST] {
        water_box(f, lv, 15, 1, 3, 15, 2, 4);
    }

    if west_up.open[SOUTH] {
        water_box(f, lv, 3, 5, 0, 4, 6, 0);
    }

    if west_up.open[NORTH] {
        water_box(f, lv, 3, 5, 7, 4, 6, 7);
    }

    if west_up.open[WEST] {
        water_box(f, lv, 0, 5, 3, 0, 6, 4);
    }

    if east_up.open[SOUTH] {
        water_box(f, lv, 11, 5, 0, 12, 6, 0);
    }

    if east_up.open[NORTH] {
        water_box(f, lv, 11, 5, 7, 12, 6, 7);
    }

    if east_up.open[EAST] {
        water_box(f, lv, 15, 5, 3, 15, 6, 4);
    }
}

fn double_y(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, rooms: &[Room], me: &Room) {
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 0, 0, me.open[DOWN]);
    }

    let above = at(rooms, me, UP);
    if above.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 8, 1, 6, 8, 6, b.gray);
    }

    f.generate_box(lv, 0, 4, 0, 0, 4, 7, b.light, b.light, false);
    f.generate_box(lv, 7, 4, 0, 7, 4, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 4, 0, 6, 4, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 4, 7, 6, 4, 7, b.light, b.light, false);
    f.generate_box(lv, 2, 4, 1, 2, 4, 2, b.light, b.light, false);
    f.generate_box(lv, 1, 4, 2, 1, 4, 2, b.light, b.light, false);
    f.generate_box(lv, 5, 4, 1, 5, 4, 2, b.light, b.light, false);
    f.generate_box(lv, 6, 4, 2, 6, 4, 2, b.light, b.light, false);
    f.generate_box(lv, 2, 4, 5, 2, 4, 6, b.light, b.light, false);
    f.generate_box(lv, 1, 4, 5, 1, 4, 5, b.light, b.light, false);
    f.generate_box(lv, 5, 4, 5, 5, 4, 6, b.light, b.light, false);
    f.generate_box(lv, 6, 4, 5, 6, 4, 5, b.light, b.light, false);
    let mut definition = me;

    for y in (1..=5).step_by(4) {
        let z = 0;
        if definition.open[SOUTH] {
            f.generate_box(lv, 2, y, z, 2, y + 2, z, b.light, b.light, false);
            f.generate_box(lv, 5, y, z, 5, y + 2, z, b.light, b.light, false);
            f.generate_box(lv, 3, y + 2, z, 4, y + 2, z, b.light, b.light, false);
        } else {
            f.generate_box(lv, 0, y, z, 7, y + 2, z, b.light, b.light, false);
            f.generate_box(lv, 0, y + 1, z, 7, y + 1, z, b.gray, b.gray, false);
        }

        let var13 = 7;
        if definition.open[NORTH] {
            f.generate_box(lv, 2, y, var13, 2, y + 2, var13, b.light, b.light, false);
            f.generate_box(lv, 5, y, var13, 5, y + 2, var13, b.light, b.light, false);
            f.generate_box(
                lv,
                3,
                y + 2,
                var13,
                4,
                y + 2,
                var13,
                b.light,
                b.light,
                false,
            );
        } else {
            f.generate_box(lv, 0, y, var13, 7, y + 2, var13, b.light, b.light, false);
            f.generate_box(lv, 0, y + 1, var13, 7, y + 1, var13, b.gray, b.gray, false);
        }

        let x = 0;
        if definition.open[WEST] {
            f.generate_box(lv, x, y, 2, x, y + 2, 2, b.light, b.light, false);
            f.generate_box(lv, x, y, 5, x, y + 2, 5, b.light, b.light, false);
            f.generate_box(lv, x, y + 2, 3, x, y + 2, 4, b.light, b.light, false);
        } else {
            f.generate_box(lv, x, y, 0, x, y + 2, 7, b.light, b.light, false);
            f.generate_box(lv, x, y + 1, 0, x, y + 1, 7, b.gray, b.gray, false);
        }

        let var14 = 7;
        if definition.open[EAST] {
            f.generate_box(lv, var14, y, 2, var14, y + 2, 2, b.light, b.light, false);
            f.generate_box(lv, var14, y, 5, var14, y + 2, 5, b.light, b.light, false);
            f.generate_box(
                lv,
                var14,
                y + 2,
                3,
                var14,
                y + 2,
                4,
                b.light,
                b.light,
                false,
            );
        } else {
            f.generate_box(lv, var14, y, 0, var14, y + 2, 7, b.light, b.light, false);
            f.generate_box(lv, var14, y + 1, 0, var14, y + 1, 7, b.gray, b.gray, false);
        }

        definition = above;
    }
}

fn double_yz(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, rooms: &[Room], me: &Room) {
    let north = at(rooms, me, NORTH);
    let south = me;
    let north_up = at(rooms, north, UP);
    let south_up = at(rooms, south, UP);
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 0, 8, north.open[DOWN]);
        default_floor(f, lv, b, 0, 0, south.open[DOWN]);
    }

    if south_up.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 8, 1, 6, 8, 7, b.gray);
    }

    if north_up.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 8, 8, 6, 8, 14, b.gray);
    }

    for y in 1..=7 {
        let mut block = b.light;
        if y == 2 || y == 6 {
            block = b.gray;
        }

        f.generate_box(lv, 0, y, 0, 0, y, 15, block, block, false);
        f.generate_box(lv, 7, y, 0, 7, y, 15, block, block, false);
        f.generate_box(lv, 1, y, 0, 6, y, 0, block, block, false);
        f.generate_box(lv, 1, y, 15, 6, y, 15, block, block, false);
    }

    for y in 1..=7 {
        let mut block = b.black;
        if y == 2 || y == 6 {
            block = b.lamp;
        }

        f.generate_box(lv, 3, y, 7, 4, y, 8, block, block, false);
    }

    if south.open[SOUTH] {
        water_box(f, lv, 3, 1, 0, 4, 2, 0);
    }

    if south.open[EAST] {
        water_box(f, lv, 7, 1, 3, 7, 2, 4);
    }

    if south.open[WEST] {
        water_box(f, lv, 0, 1, 3, 0, 2, 4);
    }

    if north.open[NORTH] {
        water_box(f, lv, 3, 1, 15, 4, 2, 15);
    }

    if north.open[WEST] {
        water_box(f, lv, 0, 1, 11, 0, 2, 12);
    }

    if north.open[EAST] {
        water_box(f, lv, 7, 1, 11, 7, 2, 12);
    }

    if south_up.open[SOUTH] {
        water_box(f, lv, 3, 5, 0, 4, 6, 0);
    }

    if south_up.open[EAST] {
        water_box(f, lv, 7, 5, 3, 7, 6, 4);
        f.generate_box(lv, 5, 4, 2, 6, 4, 5, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 2, 6, 3, 2, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 5, 6, 3, 5, b.light, b.light, false);
    }

    if south_up.open[WEST] {
        water_box(f, lv, 0, 5, 3, 0, 6, 4);
        f.generate_box(lv, 1, 4, 2, 2, 4, 5, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 2, 1, 3, 2, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 5, 1, 3, 5, b.light, b.light, false);
    }

    if north_up.open[NORTH] {
        water_box(f, lv, 3, 5, 15, 4, 6, 15);
    }

    if north_up.open[WEST] {
        water_box(f, lv, 0, 5, 11, 0, 6, 12);
        f.generate_box(lv, 1, 4, 10, 2, 4, 13, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 10, 1, 3, 10, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 13, 1, 3, 13, b.light, b.light, false);
    }

    if north_up.open[EAST] {
        water_box(f, lv, 7, 5, 11, 7, 6, 12);
        f.generate_box(lv, 5, 4, 10, 6, 4, 13, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 10, 6, 3, 10, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 13, 6, 3, 13, b.light, b.light, false);
    }
}

fn double_z(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, rooms: &[Room], me: &Room) {
    let north = at(rooms, me, NORTH);
    let south = me;
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 0, 8, north.open[DOWN]);
        default_floor(f, lv, b, 0, 0, south.open[DOWN]);
    }

    if south.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 4, 1, 6, 4, 7, b.gray);
    }

    if north.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 4, 8, 6, 4, 14, b.gray);
    }

    f.generate_box(lv, 0, 3, 0, 0, 3, 15, b.light, b.light, false);
    f.generate_box(lv, 7, 3, 0, 7, 3, 15, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 0, 7, 3, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 15, 6, 3, 15, b.light, b.light, false);
    f.generate_box(lv, 0, 2, 0, 0, 2, 15, b.gray, b.gray, false);
    f.generate_box(lv, 7, 2, 0, 7, 2, 15, b.gray, b.gray, false);
    f.generate_box(lv, 1, 2, 0, 7, 2, 0, b.gray, b.gray, false);
    f.generate_box(lv, 1, 2, 15, 6, 2, 15, b.gray, b.gray, false);
    f.generate_box(lv, 0, 1, 0, 0, 1, 15, b.light, b.light, false);
    f.generate_box(lv, 7, 1, 0, 7, 1, 15, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 0, 7, 1, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 15, 6, 1, 15, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 1, 1, 1, 2, b.light, b.light, false);
    f.generate_box(lv, 6, 1, 1, 6, 1, 2, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 1, 1, 3, 2, b.light, b.light, false);
    f.generate_box(lv, 6, 3, 1, 6, 3, 2, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 13, 1, 1, 14, b.light, b.light, false);
    f.generate_box(lv, 6, 1, 13, 6, 1, 14, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 13, 1, 3, 14, b.light, b.light, false);
    f.generate_box(lv, 6, 3, 13, 6, 3, 14, b.light, b.light, false);
    f.generate_box(lv, 2, 1, 6, 2, 3, 6, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 6, 5, 3, 6, b.light, b.light, false);
    f.generate_box(lv, 2, 1, 9, 2, 3, 9, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 9, 5, 3, 9, b.light, b.light, false);
    f.generate_box(lv, 3, 2, 6, 4, 2, 6, b.light, b.light, false);
    f.generate_box(lv, 3, 2, 9, 4, 2, 9, b.light, b.light, false);
    f.generate_box(lv, 2, 2, 7, 2, 2, 8, b.light, b.light, false);
    f.generate_box(lv, 5, 2, 7, 5, 2, 8, b.light, b.light, false);
    f.place_block(lv, b.lamp, 2, 2, 5);
    f.place_block(lv, b.lamp, 5, 2, 5);
    f.place_block(lv, b.lamp, 2, 2, 10);
    f.place_block(lv, b.lamp, 5, 2, 10);
    f.place_block(lv, b.light, 2, 3, 5);
    f.place_block(lv, b.light, 5, 3, 5);
    f.place_block(lv, b.light, 2, 3, 10);
    f.place_block(lv, b.light, 5, 3, 10);
    if south.open[SOUTH] {
        water_box(f, lv, 3, 1, 0, 4, 2, 0);
    }

    if south.open[EAST] {
        water_box(f, lv, 7, 1, 3, 7, 2, 4);
    }

    if south.open[WEST] {
        water_box(f, lv, 0, 1, 3, 0, 2, 4);
    }

    if north.open[NORTH] {
        water_box(f, lv, 3, 1, 15, 4, 2, 15);
    }

    if north.open[WEST] {
        water_box(f, lv, 0, 1, 11, 0, 2, 12);
    }

    if north.open[EAST] {
        water_box(f, lv, 7, 1, 11, 7, 2, 12);
    }
}

fn entry_room(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, me: &Room) {
    f.generate_box(lv, 0, 3, 0, 2, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 5, 3, 0, 7, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 2, 0, 1, 2, 7, b.light, b.light, false);
    f.generate_box(lv, 6, 2, 0, 7, 2, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 1, 0, 0, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 7, 1, 0, 7, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 1, 7, 7, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 0, 2, 3, 0, b.light, b.light, false);
    f.generate_box(lv, 5, 1, 0, 6, 3, 0, b.light, b.light, false);
    if me.open[NORTH] {
        water_box(f, lv, 3, 1, 7, 4, 2, 7);
    }

    if me.open[WEST] {
        water_box(f, lv, 0, 1, 3, 1, 2, 4);
    }

    if me.open[EAST] {
        water_box(f, lv, 6, 1, 3, 7, 2, 4);
    }
}

fn penthouse(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks) {
    f.generate_box(lv, 2, -1, 2, 11, -1, 11, b.light, b.light, false);
    f.generate_box(lv, 0, -1, 0, 1, -1, 11, b.gray, b.gray, false);
    f.generate_box(lv, 12, -1, 0, 13, -1, 11, b.gray, b.gray, false);
    f.generate_box(lv, 2, -1, 0, 11, -1, 1, b.gray, b.gray, false);
    f.generate_box(lv, 2, -1, 12, 11, -1, 13, b.gray, b.gray, false);
    f.generate_box(lv, 0, 0, 0, 0, 0, 13, b.light, b.light, false);
    f.generate_box(lv, 13, 0, 0, 13, 0, 13, b.light, b.light, false);
    f.generate_box(lv, 1, 0, 0, 12, 0, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 0, 13, 12, 0, 13, b.light, b.light, false);

    for i in (2..=11).step_by(3) {
        f.place_block(lv, b.lamp, 0, 0, i);
        f.place_block(lv, b.lamp, 13, 0, i);
        f.place_block(lv, b.lamp, i, 0, 0);
    }

    f.generate_box(lv, 2, 0, 3, 4, 0, 9, b.light, b.light, false);
    f.generate_box(lv, 9, 0, 3, 11, 0, 9, b.light, b.light, false);
    f.generate_box(lv, 4, 0, 9, 9, 0, 11, b.light, b.light, false);
    f.place_block(lv, b.light, 5, 0, 8);
    f.place_block(lv, b.light, 8, 0, 8);
    f.place_block(lv, b.light, 10, 0, 10);
    f.place_block(lv, b.light, 3, 0, 10);
    f.generate_box(lv, 3, 0, 3, 3, 0, 7, b.black, b.black, false);
    f.generate_box(lv, 10, 0, 3, 10, 0, 7, b.black, b.black, false);
    f.generate_box(lv, 6, 0, 10, 7, 0, 10, b.black, b.black, false);
    let mut x = 3;

    for _ in 0..2 {
        for z in (2..=8).step_by(3) {
            f.generate_box(lv, x, 0, z, x, 2, z, b.light, b.light, false);
        }

        x = 10;
    }

    f.generate_box(lv, 5, 0, 10, 5, 2, 10, b.light, b.light, false);
    f.generate_box(lv, 8, 0, 10, 8, 2, 10, b.light, b.light, false);
    f.generate_box(lv, 6, -1, 7, 7, -1, 8, b.black, b.black, false);
    water_box(f, lv, 6, -1, 3, 7, -1, 4);
    spawn_elder(f, lv, 6, 1, 6);
}

fn simple_room(
    f: &Frame,
    lv: &mut Level<'_, '_>,
    b: &Blocks,
    random: &mut WorldgenRandom,
    main_design: i32,
    me: &Room,
) {
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 0, 0, me.open[DOWN]);
    }

    if me.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 4, 1, 6, 4, 6, b.gray);
    }

    let center_pillar = main_design != 0
        && random.next_bool()
        && !me.open[DOWN]
        && !me.open[UP]
        && me.count_openings() > 1;

    if main_design == 0 {
        f.generate_box(lv, 0, 1, 0, 2, 1, 2, b.light, b.light, false);
        f.generate_box(lv, 0, 3, 0, 2, 3, 2, b.light, b.light, false);
        f.generate_box(lv, 0, 2, 0, 0, 2, 2, b.gray, b.gray, false);
        f.generate_box(lv, 1, 2, 0, 2, 2, 0, b.gray, b.gray, false);
        f.place_block(lv, b.lamp, 1, 2, 1);
        f.generate_box(lv, 5, 1, 0, 7, 1, 2, b.light, b.light, false);
        f.generate_box(lv, 5, 3, 0, 7, 3, 2, b.light, b.light, false);
        f.generate_box(lv, 7, 2, 0, 7, 2, 2, b.gray, b.gray, false);
        f.generate_box(lv, 5, 2, 0, 6, 2, 0, b.gray, b.gray, false);
        f.place_block(lv, b.lamp, 6, 2, 1);
        f.generate_box(lv, 0, 1, 5, 2, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 0, 3, 5, 2, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 0, 2, 5, 0, 2, 7, b.gray, b.gray, false);
        f.generate_box(lv, 1, 2, 7, 2, 2, 7, b.gray, b.gray, false);
        f.place_block(lv, b.lamp, 1, 2, 6);
        f.generate_box(lv, 5, 1, 5, 7, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 5, 3, 5, 7, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 7, 2, 5, 7, 2, 7, b.gray, b.gray, false);
        f.generate_box(lv, 5, 2, 7, 6, 2, 7, b.gray, b.gray, false);
        f.place_block(lv, b.lamp, 6, 2, 6);
        if me.open[SOUTH] {
            f.generate_box(lv, 3, 3, 0, 4, 3, 0, b.light, b.light, false);
        } else {
            f.generate_box(lv, 3, 3, 0, 4, 3, 1, b.light, b.light, false);
            f.generate_box(lv, 3, 2, 0, 4, 2, 0, b.gray, b.gray, false);
            f.generate_box(lv, 3, 1, 0, 4, 1, 1, b.light, b.light, false);
        }

        if me.open[NORTH] {
            f.generate_box(lv, 3, 3, 7, 4, 3, 7, b.light, b.light, false);
        } else {
            f.generate_box(lv, 3, 3, 6, 4, 3, 7, b.light, b.light, false);
            f.generate_box(lv, 3, 2, 7, 4, 2, 7, b.gray, b.gray, false);
            f.generate_box(lv, 3, 1, 6, 4, 1, 7, b.light, b.light, false);
        }

        if me.open[WEST] {
            f.generate_box(lv, 0, 3, 3, 0, 3, 4, b.light, b.light, false);
        } else {
            f.generate_box(lv, 0, 3, 3, 1, 3, 4, b.light, b.light, false);
            f.generate_box(lv, 0, 2, 3, 0, 2, 4, b.gray, b.gray, false);
            f.generate_box(lv, 0, 1, 3, 1, 1, 4, b.light, b.light, false);
        }

        if me.open[EAST] {
            f.generate_box(lv, 7, 3, 3, 7, 3, 4, b.light, b.light, false);
        } else {
            f.generate_box(lv, 6, 3, 3, 7, 3, 4, b.light, b.light, false);
            f.generate_box(lv, 7, 2, 3, 7, 2, 4, b.gray, b.gray, false);
            f.generate_box(lv, 6, 1, 3, 7, 1, 4, b.light, b.light, false);
        }
    } else if main_design == 1 {
        f.generate_box(lv, 2, 1, 2, 2, 3, 2, b.light, b.light, false);
        f.generate_box(lv, 2, 1, 5, 2, 3, 5, b.light, b.light, false);
        f.generate_box(lv, 5, 1, 5, 5, 3, 5, b.light, b.light, false);
        f.generate_box(lv, 5, 1, 2, 5, 3, 2, b.light, b.light, false);
        f.place_block(lv, b.lamp, 2, 2, 2);
        f.place_block(lv, b.lamp, 2, 2, 5);
        f.place_block(lv, b.lamp, 5, 2, 5);
        f.place_block(lv, b.lamp, 5, 2, 2);
        f.generate_box(lv, 0, 1, 0, 1, 3, 0, b.light, b.light, false);
        f.generate_box(lv, 0, 1, 1, 0, 3, 1, b.light, b.light, false);
        f.generate_box(lv, 0, 1, 7, 1, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 0, 1, 6, 0, 3, 6, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 7, 7, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 7, 1, 6, 7, 3, 6, b.light, b.light, false);
        f.generate_box(lv, 6, 1, 0, 7, 3, 0, b.light, b.light, false);
        f.generate_box(lv, 7, 1, 1, 7, 3, 1, b.light, b.light, false);
        f.place_block(lv, b.gray, 1, 2, 0);
        f.place_block(lv, b.gray, 0, 2, 1);
        f.place_block(lv, b.gray, 1, 2, 7);
        f.place_block(lv, b.gray, 0, 2, 6);
        f.place_block(lv, b.gray, 6, 2, 7);
        f.place_block(lv, b.gray, 7, 2, 6);
        f.place_block(lv, b.gray, 6, 2, 0);
        f.place_block(lv, b.gray, 7, 2, 1);
        if !me.open[SOUTH] {
            f.generate_box(lv, 1, 3, 0, 6, 3, 0, b.light, b.light, false);
            f.generate_box(lv, 1, 2, 0, 6, 2, 0, b.gray, b.gray, false);
            f.generate_box(lv, 1, 1, 0, 6, 1, 0, b.light, b.light, false);
        }

        if !me.open[NORTH] {
            f.generate_box(lv, 1, 3, 7, 6, 3, 7, b.light, b.light, false);
            f.generate_box(lv, 1, 2, 7, 6, 2, 7, b.gray, b.gray, false);
            f.generate_box(lv, 1, 1, 7, 6, 1, 7, b.light, b.light, false);
        }

        if !me.open[WEST] {
            f.generate_box(lv, 0, 3, 1, 0, 3, 6, b.light, b.light, false);
            f.generate_box(lv, 0, 2, 1, 0, 2, 6, b.gray, b.gray, false);
            f.generate_box(lv, 0, 1, 1, 0, 1, 6, b.light, b.light, false);
        }

        if !me.open[EAST] {
            f.generate_box(lv, 7, 3, 1, 7, 3, 6, b.light, b.light, false);
            f.generate_box(lv, 7, 2, 1, 7, 2, 6, b.gray, b.gray, false);
            f.generate_box(lv, 7, 1, 1, 7, 1, 6, b.light, b.light, false);
        }
    } else if main_design == 2 {
        f.generate_box(lv, 0, 1, 0, 0, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 7, 1, 0, 7, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 0, 6, 1, 0, b.light, b.light, false);
        f.generate_box(lv, 1, 1, 7, 6, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 0, 2, 0, 0, 2, 7, b.black, b.black, false);
        f.generate_box(lv, 7, 2, 0, 7, 2, 7, b.black, b.black, false);
        f.generate_box(lv, 1, 2, 0, 6, 2, 0, b.black, b.black, false);
        f.generate_box(lv, 1, 2, 7, 6, 2, 7, b.black, b.black, false);
        f.generate_box(lv, 0, 3, 0, 0, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 7, 3, 0, 7, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 1, 3, 0, 6, 3, 0, b.light, b.light, false);
        f.generate_box(lv, 1, 3, 7, 6, 3, 7, b.light, b.light, false);
        f.generate_box(lv, 0, 1, 3, 0, 2, 4, b.black, b.black, false);
        f.generate_box(lv, 7, 1, 3, 7, 2, 4, b.black, b.black, false);
        f.generate_box(lv, 3, 1, 0, 4, 2, 0, b.black, b.black, false);
        f.generate_box(lv, 3, 1, 7, 4, 2, 7, b.black, b.black, false);
        if me.open[SOUTH] {
            water_box(f, lv, 3, 1, 0, 4, 2, 0);
        }

        if me.open[NORTH] {
            water_box(f, lv, 3, 1, 7, 4, 2, 7);
        }

        if me.open[WEST] {
            water_box(f, lv, 0, 1, 3, 0, 2, 4);
        }

        if me.open[EAST] {
            water_box(f, lv, 7, 1, 3, 7, 2, 4);
        }
    }

    if center_pillar {
        f.generate_box(lv, 3, 1, 3, 4, 1, 4, b.light, b.light, false);
        f.generate_box(lv, 3, 2, 3, 4, 2, 4, b.gray, b.gray, false);
        f.generate_box(lv, 3, 3, 3, 4, 3, 4, b.light, b.light, false);
    }
}

fn simple_top_room(
    f: &Frame,
    lv: &mut Level<'_, '_>,
    b: &Blocks,
    random: &mut WorldgenRandom,
    me: &Room,
) {
    if me.index / 25 > 0 {
        default_floor(f, lv, b, 0, 0, me.open[DOWN]);
    }

    if me.conn[UP].is_none() {
        fill_only(f, lv, b, 1, 4, 1, 6, 4, 6, b.gray);
    }

    for x in 1..=6 {
        for z in 1..=6 {
            if random.next_int_bound(3) != 0 {
                let y0 = 2 + (if random.next_int_bound(4) == 0 { 0 } else { 1 });
                let sponge = b.sponge;
                f.generate_box(lv, x, y0, z, x, 3, z, sponge, sponge, false);
            }
        }
    }

    f.generate_box(lv, 0, 1, 0, 0, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 7, 1, 0, 7, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 0, 6, 1, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 1, 7, 6, 1, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 2, 0, 0, 2, 7, b.black, b.black, false);
    f.generate_box(lv, 7, 2, 0, 7, 2, 7, b.black, b.black, false);
    f.generate_box(lv, 1, 2, 0, 6, 2, 0, b.black, b.black, false);
    f.generate_box(lv, 1, 2, 7, 6, 2, 7, b.black, b.black, false);
    f.generate_box(lv, 0, 3, 0, 0, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 7, 3, 0, 7, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 0, 6, 3, 0, b.light, b.light, false);
    f.generate_box(lv, 1, 3, 7, 6, 3, 7, b.light, b.light, false);
    f.generate_box(lv, 0, 1, 3, 0, 2, 4, b.black, b.black, false);
    f.generate_box(lv, 7, 1, 3, 7, 2, 4, b.black, b.black, false);
    f.generate_box(lv, 3, 1, 0, 4, 2, 0, b.black, b.black, false);
    f.generate_box(lv, 3, 1, 7, 4, 2, 7, b.black, b.black, false);
    if me.open[SOUTH] {
        water_box(f, lv, 3, 1, 0, 4, 2, 0);
    }
}

fn wing_room(f: &Frame, lv: &mut Level<'_, '_>, b: &Blocks, main_design: i32) {
    if main_design == 0 {
        for i in 0..4 {
            f.generate_box(
                lv,
                10 - i,
                3 - i,
                20 - i,
                12 + i,
                3 - i,
                20,
                b.light,
                b.light,
                false,
            );
        }

        f.generate_box(lv, 7, 0, 6, 15, 0, 16, b.light, b.light, false);
        f.generate_box(lv, 6, 0, 6, 6, 3, 20, b.light, b.light, false);
        f.generate_box(lv, 16, 0, 6, 16, 3, 20, b.light, b.light, false);
        f.generate_box(lv, 7, 1, 7, 7, 1, 20, b.light, b.light, false);
        f.generate_box(lv, 15, 1, 7, 15, 1, 20, b.light, b.light, false);
        f.generate_box(lv, 7, 1, 6, 9, 3, 6, b.light, b.light, false);
        f.generate_box(lv, 13, 1, 6, 15, 3, 6, b.light, b.light, false);
        f.generate_box(lv, 8, 1, 7, 9, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 13, 1, 7, 14, 1, 7, b.light, b.light, false);
        f.generate_box(lv, 9, 0, 5, 13, 0, 5, b.light, b.light, false);
        f.generate_box(lv, 10, 0, 7, 12, 0, 7, b.black, b.black, false);
        f.generate_box(lv, 8, 0, 10, 8, 0, 12, b.black, b.black, false);
        f.generate_box(lv, 14, 0, 10, 14, 0, 12, b.black, b.black, false);

        for z in (7..=18).rev().step_by(3) {
            f.place_block(lv, b.lamp, 6, 3, z);
            f.place_block(lv, b.lamp, 16, 3, z);
        }

        f.place_block(lv, b.lamp, 10, 0, 10);
        f.place_block(lv, b.lamp, 12, 0, 10);
        f.place_block(lv, b.lamp, 10, 0, 12);
        f.place_block(lv, b.lamp, 12, 0, 12);
        f.place_block(lv, b.lamp, 8, 3, 6);
        f.place_block(lv, b.lamp, 14, 3, 6);
        f.place_block(lv, b.light, 4, 2, 4);
        f.place_block(lv, b.lamp, 4, 1, 4);
        f.place_block(lv, b.light, 4, 0, 4);
        f.place_block(lv, b.light, 18, 2, 4);
        f.place_block(lv, b.lamp, 18, 1, 4);
        f.place_block(lv, b.light, 18, 0, 4);
        f.place_block(lv, b.light, 4, 2, 18);
        f.place_block(lv, b.lamp, 4, 1, 18);
        f.place_block(lv, b.light, 4, 0, 18);
        f.place_block(lv, b.light, 18, 2, 18);
        f.place_block(lv, b.lamp, 18, 1, 18);
        f.place_block(lv, b.light, 18, 0, 18);
        f.place_block(lv, b.light, 9, 7, 20);
        f.place_block(lv, b.light, 13, 7, 20);
        f.generate_box(lv, 6, 0, 21, 7, 4, 21, b.light, b.light, false);
        f.generate_box(lv, 15, 0, 21, 16, 4, 21, b.light, b.light, false);
        spawn_elder(f, lv, 11, 2, 16);
    } else if main_design == 1 {
        f.generate_box(lv, 9, 3, 18, 13, 3, 20, b.light, b.light, false);
        f.generate_box(lv, 9, 0, 18, 9, 2, 18, b.light, b.light, false);
        f.generate_box(lv, 13, 0, 18, 13, 2, 18, b.light, b.light, false);
        let mut x = 9;

        for _ in 0..2 {
            f.place_block(lv, b.light, x, 6, 20);
            f.place_block(lv, b.lamp, x, 5, 20);
            f.place_block(lv, b.light, x, 4, 20);
            x = 13;
        }

        f.generate_box(lv, 7, 3, 7, 15, 3, 14, b.light, b.light, false);
        let mut var14 = 10;

        for _ in 0..2 {
            f.generate_box(lv, var14, 0, 10, var14, 6, 10, b.light, b.light, false);
            f.generate_box(lv, var14, 0, 12, var14, 6, 12, b.light, b.light, false);
            f.place_block(lv, b.lamp, var14, 0, 10);
            f.place_block(lv, b.lamp, var14, 0, 12);
            f.place_block(lv, b.lamp, var14, 4, 10);
            f.place_block(lv, b.lamp, var14, 4, 12);
            var14 = 12;
        }

        var14 = 8;

        for _ in 0..2 {
            f.generate_box(lv, var14, 0, 7, var14, 2, 7, b.light, b.light, false);
            f.generate_box(lv, var14, 0, 14, var14, 2, 14, b.light, b.light, false);
            var14 = 14;
        }

        f.generate_box(lv, 8, 3, 8, 8, 3, 13, b.black, b.black, false);
        f.generate_box(lv, 14, 3, 8, 14, 3, 13, b.black, b.black, false);
        spawn_elder(f, lv, 11, 5, 13);
    }
}
