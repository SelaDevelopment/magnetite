// End cities.

use super::template_piece::{Ignore, Special, TemplatePiece};
use crate::random::RandomSource;
use crate::structure::geom::{Mirror, Pos, Rotation, transform};
use crate::structure::{BoundingBox, GenCtx, Piece, Stub};

#[derive(Clone)]
struct Ec {
    name: String,
    pos: Pos,
    rot: Rotation,
    overwrite: bool,
    bbox: BoundingBox,
    gen_depth: i32,
}

impl Ec {
    fn new(name: &str, pos: Pos, rot: Rotation, overwrite: bool) -> Ec {
        let tp = TemplatePiece::new(&format!("end_city/{name}"), pos, rot);
        Ec {
            name: name.to_owned(),
            pos,
            rot,
            overwrite,
            bbox: tp.bounding_box(),
            gen_depth: 0,
        }
    }

    fn mv(&mut self, d: Pos) {
        self.pos = (self.pos.0 + d.0, self.pos.1 + d.1, self.pos.2 + d.2);
        self.bbox.move_by(d.0, d.1, d.2);
    }

    fn into_piece(self) -> Piece {
        let mut tp = TemplatePiece::new(&format!("end_city/{}", self.name), self.pos, self.rot);
        tp.ignore = if self.overwrite {
            Ignore::StructureBlock
        } else {
            Ignore::StructureAndAir
        };
        tp.special = Special::EndCity(self.overwrite);
        let mut p = tp.into_piece("ecp");
        p.bbox = self.bbox;
        p.gen_depth = self.gen_depth;
        p
    }
}

fn add_piece(parent: &Ec, offset: Pos, name: &str, rot: Rotation, overwrite: bool) -> Ec {
    let mut child = Ec::new(name, parent.pos, rot, overwrite);
    let origin = transform(offset, Mirror::None, parent.rot, (0, 0, 0));
    child.mv(origin);
    child
}

fn add(pieces: &mut Vec<Ec>, p: Ec) -> Ec {
    pieces.push(p.clone());
    p
}

#[derive(Clone, Copy, PartialEq)]
enum Gen {
    HouseTower,
    Tower,
    TowerBridge,
    FatTower,
}

struct State {
    ship_created: bool,
}

const TOWER_BRIDGES: [(Rotation, Pos); 4] = [
    (Rotation::None, (1, -1, 0)),
    (Rotation::Cw90, (6, -1, 1)),
    (Rotation::Ccw90, (0, -1, 5)),
    (Rotation::Cw180, (5, -1, 6)),
];

const FAT_TOWER_BRIDGES: [(Rotation, Pos); 4] = [
    (Rotation::None, (4, -1, 0)),
    (Rotation::Cw90, (12, -1, 4)),
    (Rotation::Ccw90, (0, -1, 8)),
    (Rotation::Cw180, (8, -1, 12)),
];

#[allow(clippy::too_many_arguments)]
fn recursive_children(
    st: &mut State,
    g: Gen,
    depth: i32,
    parent: &Ec,
    offset: Option<Pos>,
    pieces: &mut Vec<Ec>,
    r: &mut impl RandomSource,
) -> bool {
    if depth > 8 {
        return false;
    }
    let mut children: Vec<Ec> = Vec::new();
    if generate(st, g, depth, parent, offset, &mut children, r) {
        let mut collision = false;
        let tag = r.next_int();
        for c in &mut children {
            c.gen_depth = tag;
            if let Some(p) = pieces.iter().find(|p| p.bbox.intersects(&c.bbox))
                && p.gen_depth != parent.gen_depth
            {
                collision = true;
                break;
            }
        }
        if !collision {
            pieces.extend(children);
            return true;
        }
    }
    false
}

fn generate(
    st: &mut State,
    g: Gen,
    depth: i32,
    parent: &Ec,
    offset: Option<Pos>,
    pieces: &mut Vec<Ec>,
    r: &mut impl RandomSource,
) -> bool {
    let rot = parent.rot;
    match g {
        Gen::HouseTower => {
            if depth > 8 {
                return false;
            }
            let off = offset.unwrap_or((0, 0, 0));
            let p = add_piece(parent, off, "base_floor", rot, true);
            let mut last = add(pieces, p);
            let floors = r.next_int_bound(3);
            if floors == 0 {
                let p = add_piece(&last, (-1, 4, -1), "base_roof", rot, true);
                add(pieces, p);
            } else if floors == 1 {
                let p = add_piece(&last, (-1, 0, -1), "second_floor_2", rot, false);
                last = add(pieces, p);
                let p = add_piece(&last, (-1, 8, -1), "second_roof", rot, false);
                last = add(pieces, p);
                recursive_children(st, Gen::Tower, depth + 1, &last, None, pieces, r);
            } else if floors == 2 {
                let p = add_piece(&last, (-1, 0, -1), "second_floor_2", rot, false);
                last = add(pieces, p);
                let p = add_piece(&last, (-1, 4, -1), "third_floor_2", rot, false);
                last = add(pieces, p);
                let p = add_piece(&last, (-1, 8, -1), "third_roof", rot, true);
                last = add(pieces, p);
                recursive_children(st, Gen::Tower, depth + 1, &last, None, pieces, r);
            }
            true
        }
        Gen::Tower => {
            let a = 3 + r.next_int_bound(2);
            let b = 3 + r.next_int_bound(2);
            let p = add_piece(parent, (a, -3, b), "tower_base", rot, true);
            let mut last = add(pieces, p);
            let p = add_piece(&last, (0, 7, 0), "tower_piece", rot, true);
            last = add(pieces, p);
            let mut bridge_piece: Option<Ec> = if r.next_int_bound(3) == 0 {
                Some(last.clone())
            } else {
                None
            };
            let height = 1 + r.next_int_bound(3);
            for i in 0..height {
                let p = add_piece(&last, (0, 4, 0), "tower_piece", rot, true);
                last = add(pieces, p);
                if i < height - 1 && r.next_bool() {
                    bridge_piece = Some(last.clone());
                }
            }
            if let Some(bp) = bridge_piece {
                for (brot, bpos) in TOWER_BRIDGES {
                    if r.next_bool() {
                        let p = add_piece(&bp, bpos, "bridge_end", rot.then(brot), true);
                        let start = add(pieces, p);
                        recursive_children(
                            st,
                            Gen::TowerBridge,
                            depth + 1,
                            &start,
                            None,
                            pieces,
                            r,
                        );
                    }
                }
                let p = add_piece(&last, (-1, 4, -1), "tower_top", rot, true);
                add(pieces, p);
            } else {
                if depth != 7 {
                    return recursive_children(
                        st,
                        Gen::FatTower,
                        depth + 1,
                        &last,
                        None,
                        pieces,
                        r,
                    );
                }
                let p = add_piece(&last, (-1, 4, -1), "tower_top", rot, true);
                add(pieces, p);
            }
            true
        }
        Gen::TowerBridge => {
            let length = r.next_int_bound(4) + 1;
            let p = add_piece(parent, (0, 0, -4), "bridge_piece", rot, true);
            let mut last = add(pieces, p);
            if let Some(l) = pieces.last_mut() {
                l.gen_depth = -1;
            }
            last.gen_depth = -1;
            let mut next_y = 0;
            for _ in 0..length {
                if r.next_bool() {
                    let p = add_piece(&last, (0, next_y, -4), "bridge_piece", rot, true);
                    last = add(pieces, p);
                    next_y = 0;
                } else {
                    if r.next_bool() {
                        let p = add_piece(&last, (0, next_y, -4), "bridge_steep_stairs", rot, true);
                        last = add(pieces, p);
                    } else {
                        let p =
                            add_piece(&last, (0, next_y, -8), "bridge_gentle_stairs", rot, true);
                        last = add(pieces, p);
                    }
                    next_y = 4;
                }
            }
            if !st.ship_created && r.next_int_bound(10 - depth) == 0 {
                let a = -8 + r.next_int_bound(8);
                let b = -70 + r.next_int_bound(10);
                let p = add_piece(&last, (a, next_y, b), "ship", rot, true);
                add(pieces, p);
                st.ship_created = true;
            } else if !recursive_children(
                st,
                Gen::HouseTower,
                depth + 1,
                &last,
                Some((-3, next_y + 1, -11)),
                pieces,
                r,
            ) {
                return false;
            }
            let p = add_piece(
                &last,
                (4, next_y, 0),
                "bridge_end",
                rot.then(Rotation::Cw180),
                true,
            );
            let mut e = add(pieces, p);
            e.gen_depth = -1;
            if let Some(l) = pieces.last_mut() {
                l.gen_depth = -1;
            }
            true
        }
        Gen::FatTower => {
            let p = add_piece(parent, (-3, 4, -3), "fat_tower_base", rot, true);
            let mut last = add(pieces, p);
            let p = add_piece(&last, (0, 4, 0), "fat_tower_middle", rot, true);
            last = add(pieces, p);
            let mut i = 0;
            while i < 2 && r.next_int_bound(3) != 0 {
                let p = add_piece(&last, (0, 8, 0), "fat_tower_middle", rot, true);
                last = add(pieces, p);
                for (brot, bpos) in FAT_TOWER_BRIDGES {
                    if r.next_bool() {
                        let p = add_piece(&last, bpos, "bridge_end", rot.then(brot), true);
                        let start = add(pieces, p);
                        recursive_children(
                            st,
                            Gen::TowerBridge,
                            depth + 1,
                            &start,
                            None,
                            pieces,
                            r,
                        );
                    }
                }
                i += 1;
            }
            let p = add_piece(&last, (-2, 8, -2), "fat_tower_top", rot, true);
            add(pieces, p);
            true
        }
    }
}

/// Finds the generation point of an end city.
pub fn find<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    let x = ctx.min_block_x() + 7;
    let z = ctx.min_block_z() + 7;
    if !ctx.could_exist_in_terrain_column(x, z) {
        return None;
    }
    let rot = Rotation::random(&mut ctx.random);
    let start = ctx.lowest_y_in_5x5(x, z, rot);
    if start.1 < 60 {
        return None;
    }
    Some(Stub {
        pos: start,
        build: Box::new(move |ctx, b| {
            let mut st = State {
                ship_created: false,
            };
            let mut pieces: Vec<Ec> = Vec::new();
            let r = &mut ctx.random;
            let first = Ec::new("base_floor", start, rot, true);
            let mut last = add(&mut pieces, first);
            let p = add_piece(&last, (-1, 0, -1), "second_floor_1", rot, false);
            last = add(&mut pieces, p);
            let p = add_piece(&last, (-1, 4, -1), "third_floor_1", rot, false);
            last = add(&mut pieces, p);
            let p = add_piece(&last, (-1, 8, -1), "third_roof", rot, true);
            last = add(&mut pieces, p);
            recursive_children(&mut st, Gen::Tower, 1, &last, None, &mut pieces, r);
            for p in pieces {
                b.add(p.into_piece());
            }
        }),
    })
}
