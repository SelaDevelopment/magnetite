// Mineshafts, normal and mesa.

use super::mineshaft_place::{Mineshaft, Part};
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Direction};
use crate::structure::{GenCtx, Piece, PieceData, PiecesBuilder, Stub};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const MAX_DEPTH: i32 = 8;

type P3 = (i32, i32, i32);

fn new_piece(
    kind: &'static str,
    bbox: BoundingBox,
    dir: Option<Direction>,
    depth: i32,
    mesa: bool,
    part: Part,
) -> Piece {
    let mut p = Piece::new(kind, bbox);
    p.orientation = dir;
    p.gen_depth = depth;
    p.data = PieceData::Custom(Arc::new(Mineshaft { mesa, part }));
    p
}

fn bx(a: [i32; 6], (x, y, z): P3) -> BoundingBox {
    BoundingBox::new(a[0], a[1], a[2], a[3], a[4], a[5]).moved(x, y, z)
}

fn find_corridor(
    b: &PiecesBuilder,
    r: &mut impl RandomSource,
    foot: P3,
    dir: Direction,
) -> Option<BoundingBox> {
    let mut len = r.next_int_bound(3) + 2;
    while len > 0 {
        let n = len * 5;
        let a = match dir {
            Direction::South => [0, 0, 0, 2, 2, n - 1],
            Direction::West => [-(n - 1), 0, 0, 0, 2, 2],
            Direction::East => [0, 0, 0, n - 1, 2, 2],
            _ => [0, 0, -(n - 1), 2, 2, 0],
        };
        let bb = bx(a, foot);
        if b.find_collision(&bb).is_none() {
            return Some(bb);
        }
        len -= 1;
    }
    None
}

fn find_crossing(
    b: &PiecesBuilder,
    r: &mut impl RandomSource,
    foot: P3,
    dir: Direction,
) -> Option<BoundingBox> {
    let y1 = if r.next_int_bound(4) == 0 { 6 } else { 2 };
    let a = match dir {
        Direction::South => [-1, 0, 0, 3, y1, 4],
        Direction::West => [-4, 0, -1, 0, y1, 3],
        Direction::East => [0, 0, -1, 4, y1, 3],
        _ => [-1, 0, -4, 3, y1, 0],
    };
    let bb = bx(a, foot);
    b.find_collision(&bb).is_none().then_some(bb)
}

fn find_stairs(b: &PiecesBuilder, foot: P3, dir: Direction) -> Option<BoundingBox> {
    let a = match dir {
        Direction::South => [0, -5, 0, 2, 2, 8],
        Direction::West => [-8, -5, 0, 0, 2, 2],
        Direction::East => [0, -5, 0, 8, 2, 2],
        _ => [0, -5, -8, 2, 2, 0],
    };
    let bb = bx(a, foot);
    b.find_collision(&bb).is_none().then_some(bb)
}

struct Gen<'r, R: RandomSource> {
    b: PiecesBuilder,
    r: &'r mut R,
    start_x: i32,
    start_z: i32,
    mesa: bool,
}

impl<R: RandomSource> Gen<'_, R> {
    fn add(&mut self, pos: P3, dir: Direction, depth: i32) -> Option<BoundingBox> {
        if depth > MAX_DEPTH {
            return None;
        }
        if (pos.0 - self.start_x).abs() > 80 || (pos.2 - self.start_z).abs() > 80 {
            return None;
        }
        let mesa = self.mesa;
        let d = depth + 1;
        let sel = self.r.next_int_bound(100);
        let piece = if sel >= 80 {
            find_crossing(&self.b, self.r, pos, dir).map(|bb| {
                let part = Part::Crossing {
                    two_floored: bb.y_span() > 3,
                };
                new_piece("mscrossing", bb, None, d, mesa, part)
            })
        } else if sel >= 70 {
            find_stairs(&self.b, pos, dir)
                .map(|bb| new_piece("msstairs", bb, Some(dir), d, mesa, Part::Stairs))
        } else {
            find_corridor(&self.b, self.r, pos, dir).map(|bb| {
                let rails = self.r.next_int_bound(3) == 0;
                let spider = !rails && self.r.next_int_bound(23) == 0;
                let span = if matches!(dir, Direction::North | Direction::South) {
                    bb.z_span()
                } else {
                    bb.x_span()
                };
                let part = Part::Corridor {
                    rails,
                    spider,
                    spider_placed: AtomicBool::new(false),
                    sections: span / 5,
                };
                new_piece("mscorridor", bb, Some(dir), d, mesa, part)
            })
        };
        let p = piece?;
        let (bb, kind, orient) = (p.bbox, p.kind, p.orientation);
        self.b.add(p);
        match kind {
            "mscorridor" => self.corridor(bb, orient.unwrap_or(Direction::North), d),
            "mscrossing" => self.crossing(bb, dir, d),
            _ => self.stairs(bb, orient.unwrap_or(Direction::North), d),
        }
        Some(bb)
    }

    fn corridor(&mut self, bb: BoundingBox, o: Direction, depth: i32) {
        let end = self.r.next_int_bound(4);
        let (x0, x1, z0, z1) = (bb.min_x, bb.max_x, bb.min_z, bb.max_z);
        // Foot x, foot z and direction for the straight and both side exits.
        let (straight, side_a, side_b) = match o {
            Direction::South => (
                (x0, z1 + 1, o),
                (x0 - 1, z1 - 3, Direction::West),
                (x1 + 1, z1 - 3, Direction::East),
            ),
            Direction::West => (
                (x0 - 1, z0, o),
                (x0, z0 - 1, Direction::North),
                (x0, z1 + 1, Direction::South),
            ),
            Direction::East => (
                (x1 + 1, z0, o),
                (x1 - 3, z0 - 1, Direction::North),
                (x1 - 3, z1 + 1, Direction::South),
            ),
            _ => (
                (x0, z0 - 1, o),
                (x0 - 1, z0, Direction::West),
                (x1 + 1, z0, Direction::East),
            ),
        };
        let pick = if end <= 1 {
            straight
        } else if end == 2 {
            side_a
        } else {
            side_b
        };
        let y = bb.min_y - 1 + self.r.next_int_bound(3);
        self.add((pick.0, y, pick.1), pick.2, depth);
        if depth >= MAX_DEPTH {
            return;
        }
        if o != Direction::North && o != Direction::South {
            let mut x = x0 + 3;
            while x + 3 <= x1 {
                let s = self.r.next_int_bound(5);
                if s == 0 {
                    self.add((x, bb.min_y, z0 - 1), Direction::North, depth + 1);
                } else if s == 1 {
                    self.add((x, bb.min_y, z1 + 1), Direction::South, depth + 1);
                }
                x += 5;
            }
        } else {
            let mut z = z0 + 3;
            while z + 3 <= z1 {
                let s = self.r.next_int_bound(5);
                if s == 0 {
                    self.add((x0 - 1, bb.min_y, z), Direction::West, depth + 1);
                } else if s == 1 {
                    self.add((x1 + 1, bb.min_y, z), Direction::East, depth + 1);
                }
                z += 5;
            }
        }
    }

    fn crossing(&mut self, bb: BoundingBox, dir: Direction, depth: i32) {
        let y = bb.min_y;
        let north = ((bb.min_x + 1, bb.min_z - 1), Direction::North);
        let south = ((bb.min_x + 1, bb.max_z + 1), Direction::South);
        let west = ((bb.min_x - 1, bb.min_z + 1), Direction::West);
        let east = ((bb.max_x + 1, bb.min_z + 1), Direction::East);
        let list = match dir {
            Direction::South => [south, west, east],
            Direction::West => [north, south, west],
            Direction::East => [north, south, east],
            _ => [north, west, east],
        };
        for ((x, z), d) in list {
            self.add((x, y, z), d, depth);
        }
        if bb.y_span() > 3 {
            let y = bb.min_y + 4;
            for ((x, z), d) in [north, west, east, south] {
                if self.r.next_bool() {
                    self.add((x, y, z), d, depth);
                }
            }
        }
    }

    fn stairs(&mut self, bb: BoundingBox, o: Direction, depth: i32) {
        let (x, z) = match o {
            Direction::South => (bb.min_x, bb.max_z + 1),
            Direction::West => (bb.min_x - 1, bb.min_z),
            Direction::East => (bb.max_x + 1, bb.min_z),
            _ => (bb.min_x, bb.min_z - 1),
        };
        self.add((x, bb.min_y, z), o, depth);
    }

    fn room(&mut self, bb: BoundingBox, depth: i32) -> Vec<BoundingBox> {
        let h = (bb.y_span() - 4).max(1);
        let mut entrances = Vec::new();
        for side in 0..4 {
            let span = if side < 2 { bb.x_span() } else { bb.z_span() };
            let mut pos = 0;
            while pos < span {
                pos += self.r.next_int_bound(span);
                if pos + 3 > span {
                    break;
                }
                let y = bb.min_y + self.r.next_int_bound(h) + 1;
                let child = match side {
                    0 => self.add((bb.min_x + pos, y, bb.min_z - 1), Direction::North, depth),
                    1 => self.add((bb.min_x + pos, y, bb.max_z + 1), Direction::South, depth),
                    2 => self.add((bb.min_x - 1, y, bb.min_z + pos), Direction::West, depth),
                    _ => self.add((bb.max_x + 1, y, bb.min_z + pos), Direction::East, depth),
                };
                if let Some(c) = child {
                    entrances.push(match side {
                        0 => BoundingBox::new(
                            c.min_x,
                            c.min_y,
                            bb.min_z,
                            c.max_x,
                            c.max_y,
                            bb.min_z + 1,
                        ),
                        1 => BoundingBox::new(
                            c.min_x,
                            c.min_y,
                            bb.max_z - 1,
                            c.max_x,
                            c.max_y,
                            bb.max_z,
                        ),
                        2 => BoundingBox::new(
                            bb.min_x,
                            c.min_y,
                            c.min_z,
                            bb.min_x + 1,
                            c.max_y,
                            c.max_z,
                        ),
                        _ => BoundingBox::new(
                            bb.max_x - 1,
                            c.min_y,
                            c.min_z,
                            bb.max_x,
                            c.max_y,
                            c.max_z,
                        ),
                    });
                }
                pos += 4;
            }
        }
        entrances
    }
}

/// Finds the generation point.
pub fn find<'a>(ctx: &mut GenCtx<'a>, mesa: bool) -> Option<Stub<'a>> {
    ctx.random.next_double();
    let west = ctx.min_block_x() + 2;
    let north = ctx.min_block_z() + 2;
    let (mid_x, min_z) = (ctx.middle_block_x(), ctx.min_block_z());
    let x1 = west + 7 + ctx.random.next_int_bound(6);
    let y1 = 54 + ctx.random.next_int_bound(6);
    let z1 = north + 7 + ctx.random.next_int_bound(6);
    let room = BoundingBox::new(west, 50, north, x1, y1, z1);
    let mut g = Gen {
        b: PiecesBuilder::default(),
        r: &mut ctx.random,
        start_x: room.min_x,
        start_z: room.min_z,
        mesa,
    };
    let part = Part::Room {
        entrances: Vec::new(),
    };
    g.b.add(new_piece("msroom", room, None, 0, mesa, part));
    let entrances = g.room(room, 0);
    let mut builder = g.b;
    let sea = ctx.sea_level();
    let dy = if mesa {
        let c = builder.bounding_box().center();
        let surface = ctx.first_free_height(c.0, c.2, HeightmapKind::WorldSurfaceWg);
        let target = if surface <= sea {
            sea
        } else {
            ctx.random.next_int_between_inclusive(sea, surface)
        };
        let dy = target - c.1;
        builder.offset_vertically(dy);
        dy
    } else {
        let min_y = ctx.min_y();
        builder.move_below_sea_level(sea, min_y, &mut ctx.random, 10)
    };
    let moved: Vec<BoundingBox> = entrances.iter().map(|e| e.moved(0, dy, 0)).collect();
    let part = Part::Room { entrances: moved };
    let first = builder.pieces[0].bbox;
    builder.pieces[0] = new_piece("msroom", first, None, 0, mesa, part);
    Some(Stub {
        pos: (mid_x, 50 + dy, min_z),
        build: Box::new(move |_, out| out.pieces.extend(builder.pieces)),
    })
}
