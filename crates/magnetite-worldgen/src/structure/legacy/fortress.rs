// Nether fortress piece generation.

use super::fortress_place::Fort;
use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Direction};
use crate::structure::{GenCtx, Piece, PieceData, PiecesBuilder, Stub};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    MonsterThrone,
    CastleEntrance,
    SmallCorridor,
    SmallCorridorCrossing,
    RightTurn,
    LeftTurn,
    CorridorStairs,
    TBalcony,
    StalkRoom,
    EndFiller,
}

impl Class {
    // Piece id, offsets and size.
    fn spec(self) -> (&'static str, [i32; 6]) {
        match self {
            Class::BridgeStraight => ("nebs", [-1, -3, 0, 5, 10, 19]),
            Class::BridgeCrossing => ("nebcr", [-8, -3, 0, 19, 10, 19]),
            Class::RoomCrossing => ("nerc", [-2, 0, 0, 7, 9, 7]),
            Class::StairsRoom => ("nesr", [-2, 0, 0, 7, 11, 7]),
            Class::MonsterThrone => ("nemt", [-2, 0, 0, 7, 8, 9]),
            Class::CastleEntrance => ("nece", [-5, -3, 0, 13, 14, 13]),
            Class::SmallCorridor => ("nesc", [-1, 0, 0, 5, 7, 5]),
            Class::SmallCorridorCrossing => ("nescsc", [-1, 0, 0, 5, 7, 5]),
            Class::RightTurn => ("nescrt", [-1, 0, 0, 5, 7, 5]),
            Class::LeftTurn => ("nesclt", [-1, 0, 0, 5, 7, 5]),
            Class::CorridorStairs => ("neccs", [-1, -7, 0, 5, 14, 10]),
            Class::TBalcony => ("nectb", [-3, 0, 0, 9, 7, 9]),
            Class::StalkRoom => ("necsr", [-5, -3, 0, 13, 14, 13]),
            Class::EndFiller => ("nebef", [-1, -3, 0, 5, 10, 8]),
        }
    }
}

struct Weight {
    class: Class,
    weight: i32,
    placed: i32,
    max: i32,
    in_row: bool,
}

fn w(class: Class, weight: i32, max: i32, in_row: bool) -> Weight {
    Weight {
        class,
        weight,
        placed: 0,
        max,
        in_row,
    }
}

type Foot = (i32, i32, i32);

struct State {
    bridge: Vec<Weight>,
    castle: Vec<Weight>,
    previous: Option<Class>,
    pending: Vec<usize>,
    start_min_x: i32,
    start_min_z: i32,
}

fn create_piece(
    class: Class,
    b: &PiecesBuilder,
    r: &mut impl RandomSource,
    foot: Foot,
    dir: Direction,
    depth: i32,
) -> Option<Piece> {
    let (kind, s) = class.spec();
    let bbox = BoundingBox::orient(
        foot.0, foot.1, foot.2, s[0], s[1], s[2], s[3], s[4], s[5], dir,
    );
    if bbox.min_y <= 10 || b.find_collision(&bbox).is_some() {
        return None;
    }
    let mut fort = Fort::default();
    match class {
        Class::EndFiller => fort.seed = r.next_int(),
        Class::RightTurn | Class::LeftTurn => fort.chest = r.next_int_bound(3) == 0,
        _ => {}
    }
    let mut p = Piece::new(kind, bbox);
    p.data = PieceData::Custom(Arc::new(fort));
    p.orientation = Some(dir);
    p.gen_depth = depth;
    Some(p)
}

fn generate_piece(
    st: &mut State,
    castle: bool,
    b: &PiecesBuilder,
    r: &mut impl RandomSource,
    foot: Foot,
    dir: Direction,
    depth: i32,
) -> Option<Piece> {
    let list = if castle { &st.castle } else { &st.bridge };
    let mut has_any = false;
    let mut total = 0;
    for p in list {
        if p.max > 0 && p.placed < p.max {
            has_any = true;
        }
        total += p.weight;
    }
    let total = if has_any { total } else { -1 };
    let mut attempts = 0;
    while attempts < 5 && total > 0 && depth <= 30 {
        attempts += 1;
        let mut sel = r.next_int_bound(total);
        let n = if castle {
            st.castle.len()
        } else {
            st.bridge.len()
        };
        for i in 0..n {
            let l = if castle { &st.castle } else { &st.bridge };
            let (class, wt, ok, in_row) = {
                let p = &l[i];
                (p.class, p.weight, p.max == 0 || p.placed < p.max, p.in_row)
            };
            sel -= wt;
            if sel < 0 {
                if !ok || (st.previous == Some(class) && !in_row) {
                    break;
                }
                if let Some(piece) = create_piece(class, b, r, foot, dir, depth) {
                    let l = if castle {
                        &mut st.castle
                    } else {
                        &mut st.bridge
                    };
                    l[i].placed += 1;
                    st.previous = Some(class);
                    if !(l[i].max == 0 || l[i].placed < l[i].max) {
                        l.remove(i);
                    }
                    return Some(piece);
                }
            }
        }
    }
    create_piece(Class::EndFiller, b, r, foot, dir, depth)
}

fn generate_and_add(
    st: &mut State,
    b: &mut PiecesBuilder,
    r: &mut impl RandomSource,
    foot: Foot,
    dir: Direction,
    depth: i32,
    castle: bool,
) {
    if (foot.0 - st.start_min_x).abs() <= 112 && (foot.2 - st.start_min_z).abs() <= 112 {
        if let Some(p) = generate_piece(st, castle, b, r, foot, dir, depth + 1) {
            b.add(p);
            st.pending.push(b.pieces.len() - 1);
        }
    } else {
        create_piece(Class::EndFiller, b, r, foot, dir, depth);
    }
}

fn forward(
    st: &mut State,
    b: &mut PiecesBuilder,
    r: &mut impl RandomSource,
    me: &Piece,
    off: (i32, i32),
    castle: bool,
) {
    let Some(o) = me.orientation else { return };
    let bb = me.bbox;
    let y = bb.min_y + off.1;
    let foot = match o {
        Direction::North => (bb.min_x + off.0, y, bb.min_z - 1),
        Direction::South => (bb.min_x + off.0, y, bb.max_z + 1),
        Direction::West => (bb.min_x - 1, y, bb.min_z + off.0),
        Direction::East => (bb.max_x + 1, y, bb.min_z + off.0),
        _ => return,
    };
    generate_and_add(st, b, r, foot, o, me.gen_depth, castle);
}

fn side(
    st: &mut State,
    b: &mut PiecesBuilder,
    r: &mut impl RandomSource,
    me: &Piece,
    off: (i32, i32),
    castle: bool,
    left: bool,
) {
    let Some(o) = me.orientation else { return };
    let bb = me.bbox;
    let y = bb.min_y + off.0;
    let z = off.1;
    let along_x = match o {
        Direction::North | Direction::South => true,
        Direction::West | Direction::East => false,
        _ => return,
    };
    let (foot, dir) = match (left, along_x) {
        (true, true) => ((bb.min_x - 1, y, bb.min_z + z), Direction::West),
        (true, false) => ((bb.min_x + z, y, bb.min_z - 1), Direction::North),
        (false, true) => ((bb.max_x + 1, y, bb.min_z + z), Direction::East),
        (false, false) => ((bb.min_x + z, y, bb.max_z + 1), Direction::South),
    };
    generate_and_add(st, b, r, foot, dir, me.gen_depth, castle);
}

fn add_children(st: &mut State, b: &mut PiecesBuilder, r: &mut impl RandomSource, me: &Piece) {
    match me.kind {
        "nebcr" => {
            forward(st, b, r, me, (8, 3), false);
            side(st, b, r, me, (3, 8), false, true);
            side(st, b, r, me, (3, 8), false, false);
        }
        "nebs" => forward(st, b, r, me, (1, 3), false),
        "nerc" => {
            forward(st, b, r, me, (2, 0), false);
            side(st, b, r, me, (0, 2), false, true);
            side(st, b, r, me, (0, 2), false, false);
        }
        "nesr" => side(st, b, r, me, (6, 2), false, false),
        "nece" => forward(st, b, r, me, (5, 3), true),
        "nesc" | "neccs" => forward(st, b, r, me, (1, 0), true),
        "nescsc" => {
            forward(st, b, r, me, (1, 0), true);
            side(st, b, r, me, (0, 1), true, true);
            side(st, b, r, me, (0, 1), true, false);
        }
        "nescrt" => side(st, b, r, me, (0, 1), true, false),
        "nesclt" => side(st, b, r, me, (0, 1), true, true),
        "nectb" => {
            let z_off = match me.orientation {
                Some(Direction::West | Direction::North) => 5,
                _ => 1,
            };
            let l = r.next_int_bound(8) > 0;
            side(st, b, r, me, (0, z_off), l, true);
            let rt = r.next_int_bound(8) > 0;
            side(st, b, r, me, (0, z_off), rt, false);
        }
        "necsr" => {
            forward(st, b, r, me, (5, 3), true);
            forward(st, b, r, me, (5, 11), true);
        }
        _ => {}
    }
}

/// Finds the generation point.
pub fn find<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    let pos = (ctx.min_block_x(), 64, ctx.min_block_z());
    Some(Stub {
        pos,
        build: Box::new(|ctx, b| {
            let (west, north) = (ctx.chunk_x * 16 + 2, ctx.chunk_z * 16 + 2);
            let r = &mut ctx.random;
            let dir = Direction::random_horizontal(r);
            let bbox = BoundingBox::make(west, 64, north, dir, 19, 10, 19);
            let mut start = Piece::new("nebcr", bbox);
            start.orientation = Some(dir);
            start.data = PieceData::Custom(Arc::new(Fort::default()));
            let mut st = State {
                bridge: vec![
                    w(Class::BridgeStraight, 30, 0, true),
                    w(Class::BridgeCrossing, 10, 4, false),
                    w(Class::RoomCrossing, 10, 4, false),
                    w(Class::StairsRoom, 10, 3, false),
                    w(Class::MonsterThrone, 5, 2, false),
                    w(Class::CastleEntrance, 5, 1, false),
                ],
                castle: vec![
                    w(Class::SmallCorridor, 25, 0, true),
                    w(Class::SmallCorridorCrossing, 15, 5, false),
                    w(Class::RightTurn, 5, 10, false),
                    w(Class::LeftTurn, 5, 10, false),
                    w(Class::CorridorStairs, 10, 3, true),
                    w(Class::TBalcony, 7, 2, false),
                    w(Class::StalkRoom, 5, 2, false),
                ],
                previous: None,
                pending: Vec::new(),
                start_min_x: bbox.min_x,
                start_min_z: bbox.min_z,
            };
            b.add(start.clone());
            add_children(&mut st, b, r, &start);
            while !st.pending.is_empty() {
                let i = r.next_int_bound(st.pending.len() as i32) as usize;
                let idx = st.pending.remove(i);
                let me = b.pieces[idx].clone();
                add_children(&mut st, b, r, &me);
            }
            b.move_inside_heights(r, 48, 70);
        }),
    })
}
