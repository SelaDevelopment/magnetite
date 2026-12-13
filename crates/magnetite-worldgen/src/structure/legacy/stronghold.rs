// Strongholds.

use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Direction};
use crate::structure::{GenCtx, Piece, PieceData, PiecesBuilder, Stub};
use std::sync::Arc;

#[path = "stronghold_place.rs"]
mod place;
use place::{Door, Placer};

const STRAIGHT: usize = 0;
const PRISON: usize = 1;
const LEFT: usize = 2;
const RIGHT: usize = 3;
const ROOM: usize = 4;
const STRAIGHT_STAIRS: usize = 5;
const STAIRS: usize = 6;
const FIVE: usize = 7;
const CHEST: usize = 8;
const LIBRARY: usize = 9;
const PORTAL: usize = 10;

// Weight and max count per piece class.
const WEIGHTS: [(i32, i32); 11] = [
    (40, 0),
    (5, 5),
    (20, 0),
    (20, 0),
    (10, 6),
    (5, 5),
    (5, 5),
    (5, 4),
    (5, 4),
    (10, 2),
    (20, 1),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    Start,
    Straight(bool, bool),
    Prison,
    Left,
    Right,
    Room(i32),
    StraightStairs,
    Stairs,
    Five(bool, bool, bool, bool),
    Chest,
    Library,
    Portal,
    Filler,
}

struct St<'b> {
    b: &'b mut PiecesBuilder,
    kinds: Vec<K>,
    count: [i32; 11],
    cur: Vec<usize>,
    imposed: Option<usize>,
    prev: Option<usize>,
    pending: Vec<usize>,
    start_x: i32,
    start_z: i32,
    portal: bool,
}

fn ok_box(b: &BoundingBox) -> bool {
    b.min_y > 10
}

fn has_room(st: &St, id: usize) -> bool {
    let max = WEIGHTS[id].1;
    max == 0 || st.count[id] < max
}

fn do_place(st: &St, id: usize, depth: i32) -> bool {
    let base = has_room(st, id);
    match id {
        LIBRARY => base && depth > 4,
        PORTAL => base && depth > 5,
        _ => base,
    }
}

fn update_weight(st: &St) -> Option<i32> {
    let mut any = false;
    let mut total = 0;
    for &id in &st.cur {
        let (w, max) = WEIGHTS[id];
        if max > 0 && st.count[id] < max {
            any = true;
        }
        total += w;
    }
    any.then_some(total)
}

fn small_door(r: &mut impl RandomSource) -> Door {
    Door::from_roll(r.next_int_bound(5))
}

fn kind_name(k: K) -> &'static str {
    match k {
        K::Start => "shstart",
        K::Straight(..) => "shs",
        K::Prison => "shph",
        K::Left => "shlt",
        K::Right => "shrt",
        K::Room(_) => "shrc",
        K::StraightStairs => "shssd",
        K::Stairs => "shsd",
        K::Five(..) => "sh5c",
        K::Chest => "shcc",
        K::Library => "shli",
        K::Portal => "shpr",
        K::Filler => "shfc",
    }
}

/// Piece data of a saved stronghold piece.
pub(in crate::structure) fn load(kind: &str, tag: &magnetite_nbt::Compound) -> Option<PieceData> {
    use crate::structure::load::{flag, int};
    let door = match tag.get("EntryDoor").and_then(|t| t.as_str())? {
        "OPENING" => Door::Opening,
        "WOOD_DOOR" => Door::Wood,
        "GRATES" => Door::Grates,
        "IRON_DOOR" => Door::Iron,
        _ => return None,
    };
    let k = match kind {
        "shstart" => K::Start,
        "shs" => K::Straight(flag(tag, "Left"), flag(tag, "Right")),
        "shph" => K::Prison,
        "shlt" => K::Left,
        "shrt" => K::Right,
        "shrc" => K::Room(int(tag, "Type")),
        "shssd" => K::StraightStairs,
        "shsd" => K::Stairs,
        "sh5c" => K::Five(
            flag(tag, "leftLow"),
            flag(tag, "leftHigh"),
            flag(tag, "rightLow"),
            flag(tag, "rightHigh"),
        ),
        "shcc" => K::Chest,
        "shli" => K::Library,
        "shpr" => K::Portal,
        _ => K::Filler,
    };
    Some(PieceData::Custom(Arc::new(Placer { k, door })))
}

fn make(k: K, door: Door, bbox: BoundingBox, dir: Direction, depth: i32) -> (Piece, K) {
    let mut p = Piece::new(kind_name(k), bbox);
    p.orientation = Some(dir);
    p.gen_depth = depth;
    p.data = PieceData::Custom(Arc::new(Placer { k, door }));
    (p, k)
}

#[allow(clippy::too_many_arguments)]
fn create(
    st: &St,
    id: usize,
    r: &mut impl RandomSource,
    x: i32,
    y: i32,
    z: i32,
    dir: Direction,
    depth: i32,
) -> Option<(Piece, K)> {
    let (ox, oy, w, h, d) = match id {
        STRAIGHT | CHEST => (-1, -1, 5, 5, 7),
        PRISON => (-1, -1, 9, 5, 11),
        LEFT | RIGHT => (-1, -1, 5, 5, 5),
        ROOM => (-4, -1, 11, 7, 11),
        STRAIGHT_STAIRS => (-1, -7, 5, 11, 8),
        STAIRS => (-1, -7, 5, 11, 5),
        FIVE => (-4, -3, 10, 9, 11),
        LIBRARY => (-4, -1, 14, 11, 15),
        _ => (-4, -1, 11, 8, 16),
    };
    let mut bx = BoundingBox::orient(x, y, z, ox, oy, 0, w, h, d, dir);
    let free = |b: &BoundingBox| ok_box(b) && st.b.find_collision(b).is_none();
    if !free(&bx) {
        if id != LIBRARY {
            return None;
        }
        bx = BoundingBox::orient(x, y, z, ox, oy, 0, w, 6, d, dir);
        if !free(&bx) {
            return None;
        }
    }
    Some(match id {
        STRAIGHT => {
            let d = small_door(r);
            let l = r.next_int_bound(2) == 0;
            let rt = r.next_int_bound(2) == 0;
            make(K::Straight(l, rt), d, bx, dir, depth)
        }
        PRISON => {
            let d = small_door(r);
            make(K::Prison, d, bx, dir, depth)
        }
        LEFT => {
            let d = small_door(r);
            make(K::Left, d, bx, dir, depth)
        }
        RIGHT => {
            let d = small_door(r);
            make(K::Right, d, bx, dir, depth)
        }
        ROOM => {
            let d = small_door(r);
            let t = r.next_int_bound(5);
            make(K::Room(t), d, bx, dir, depth)
        }
        STRAIGHT_STAIRS => {
            let d = small_door(r);
            make(K::StraightStairs, d, bx, dir, depth)
        }
        STAIRS => {
            let d = small_door(r);
            make(K::Stairs, d, bx, dir, depth)
        }
        FIVE => {
            let d = small_door(r);
            let a = r.next_bool();
            let b = r.next_bool();
            let c = r.next_bool();
            let e = r.next_int_bound(3) > 0;
            make(K::Five(a, b, c, e), d, bx, dir, depth)
        }
        CHEST => {
            let d = small_door(r);
            make(K::Chest, d, bx, dir, depth)
        }
        LIBRARY => {
            let d = small_door(r);
            make(K::Library, d, bx, dir, depth)
        }
        _ => make(K::Portal, Door::Opening, bx, dir, depth),
    })
}

fn filler_box(st: &St, x: i32, y: i32, z: i32, dir: Direction) -> Option<BoundingBox> {
    let bx = BoundingBox::orient(x, y, z, -1, -1, 0, 5, 5, 4, dir);
    let hit = st.b.find_collision(&bx)?;
    let hb = st.b.pieces[hit].bbox;
    if hb.min_y == bx.min_y {
        for depth in (1..=2).rev() {
            let t = BoundingBox::orient(x, y, z, -1, -1, 0, 5, 5, depth, dir);
            if !hb.intersects(&t) {
                return Some(BoundingBox::orient(
                    x,
                    y,
                    z,
                    -1,
                    -1,
                    0,
                    5,
                    5,
                    depth + 1,
                    dir,
                ));
            }
        }
    }
    None
}

fn from_small_door(
    st: &mut St,
    r: &mut impl RandomSource,
    pos: (i32, i32, i32),
    dir: Direction,
    depth: i32,
) -> Option<(Piece, K)> {
    let (x, y, z) = pos;
    let total = update_weight(st)?;
    if let Some(id) = st.imposed {
        let p = create(st, id, r, x, y, z, dir, depth);
        st.imposed = None;
        if p.is_some() {
            return p;
        }
    }
    for _ in 0..5 {
        let mut sel = r.next_int_bound(total);
        for i in 0..st.cur.len() {
            let id = st.cur[i];
            sel -= WEIGHTS[id].0;
            if sel < 0 {
                if !do_place(st, id, depth) || st.prev == Some(id) {
                    break;
                }
                if let Some(p) = create(st, id, r, x, y, z, dir, depth) {
                    st.count[id] += 1;
                    st.prev = Some(id);
                    if !has_room(st, id) {
                        st.cur.remove(i);
                    }
                    return Some(p);
                }
            }
        }
    }
    let bx = filler_box(st, x, y, z, dir)?;
    (bx.min_y > 1).then(|| make(K::Filler, Door::Opening, bx, dir, depth))
}

fn generate_and_add(
    st: &mut St,
    r: &mut impl RandomSource,
    pos: (i32, i32, i32),
    dir: Direction,
    depth: i32,
) {
    if depth > 50 || (pos.0 - st.start_x).abs() > 112 || (pos.2 - st.start_z).abs() > 112 {
        return;
    }
    if let Some((p, k)) = from_small_door(st, r, pos, dir, depth + 1) {
        st.pending.push(st.b.pieces.len());
        st.kinds.push(k);
        st.b.add(p);
    }
}

#[derive(Clone, Copy)]
struct Me {
    bbox: BoundingBox,
    dir: Direction,
    depth: i32,
}

fn forward(st: &mut St, m: Me, r: &mut impl RandomSource, x_off: i32, y_off: i32) {
    let b = m.bbox;
    let y = b.min_y + y_off;
    let (x, z) = match m.dir {
        Direction::North => (b.min_x + x_off, b.min_z - 1),
        Direction::South => (b.min_x + x_off, b.max_z + 1),
        Direction::West => (b.min_x - 1, b.min_z + x_off),
        _ => (b.max_x + 1, b.min_z + x_off),
    };
    generate_and_add(st, r, (x, y, z), m.dir, m.depth);
}

fn left(st: &mut St, m: Me, r: &mut impl RandomSource, y_off: i32, z_off: i32) {
    let b = m.bbox;
    let y = b.min_y + y_off;
    if m.dir.is_z_axis() {
        generate_and_add(
            st,
            r,
            (b.min_x - 1, y, b.min_z + z_off),
            Direction::West,
            m.depth,
        );
    } else {
        generate_and_add(
            st,
            r,
            (b.min_x + z_off, y, b.min_z - 1),
            Direction::North,
            m.depth,
        );
    }
}

fn right(st: &mut St, m: Me, r: &mut impl RandomSource, y_off: i32, z_off: i32) {
    let b = m.bbox;
    let y = b.min_y + y_off;
    if m.dir.is_z_axis() {
        generate_and_add(
            st,
            r,
            (b.max_x + 1, y, b.min_z + z_off),
            Direction::East,
            m.depth,
        );
    } else {
        generate_and_add(
            st,
            r,
            (b.min_x + z_off, y, b.max_z + 1),
            Direction::South,
            m.depth,
        );
    }
}

fn add_children(st: &mut St, idx: usize, r: &mut impl RandomSource) {
    let p = &st.b.pieces[idx];
    let m = Me {
        bbox: p.bbox,
        dir: p.orientation.unwrap_or(Direction::North),
        depth: p.gen_depth,
    };
    let ne = matches!(m.dir, Direction::North | Direction::East);
    match st.kinds[idx] {
        K::Straight(l, rt) => {
            forward(st, m, r, 1, 1);
            if l {
                left(st, m, r, 1, 2);
            }
            if rt {
                right(st, m, r, 1, 2);
            }
        }
        K::Prison | K::StraightStairs | K::Stairs | K::Chest => forward(st, m, r, 1, 1),
        K::Start => {
            st.imposed = Some(FIVE);
            forward(st, m, r, 1, 1);
        }
        K::Left => {
            if ne {
                left(st, m, r, 1, 1);
            } else {
                right(st, m, r, 1, 1);
            }
        }
        K::Right => {
            if ne {
                right(st, m, r, 1, 1);
            } else {
                left(st, m, r, 1, 1);
            }
        }
        K::Room(_) => {
            forward(st, m, r, 4, 1);
            left(st, m, r, 1, 4);
            right(st, m, r, 1, 4);
        }
        K::Five(ll, lh, rl, rh) => {
            let flip = matches!(m.dir, Direction::West | Direction::North);
            let (a, b) = if flip { (5, 3) } else { (3, 5) };
            forward(st, m, r, 5, 1);
            if ll {
                left(st, m, r, a, 1);
            }
            if lh {
                left(st, m, r, b, 7);
            }
            if rl {
                right(st, m, r, a, 1);
            }
            if rh {
                right(st, m, r, b, 7);
            }
        }
        K::Portal => st.portal = true,
        K::Library | K::Filler => {}
    }
}

fn generate_pieces(ctx: &mut GenCtx<'_>, builder: &mut PiecesBuilder) {
    let seed = ctx.sg.seed();
    let (cx, cz) = (ctx.chunk_x, ctx.chunk_z);
    let sea = ctx.sea_level();
    let min_y = ctx.gen_min_y();
    let mut tries = 0i64;
    loop {
        builder.pieces.clear();
        ctx.random
            .set_large_feature_seed(seed.wrapping_add(tries), cx, cz);
        tries += 1;
        let dir = Direction::random_horizontal(&mut ctx.random);
        let bx = BoundingBox::make(cx * 16 + 2, 64, cz * 16 + 2, dir, 5, 11, 5);
        let (start, _) = make(K::Start, Door::Opening, bx, dir, 0);
        builder.add(start);
        let mut st = St {
            b: builder,
            kinds: vec![K::Start],
            count: [0; 11],
            cur: (0..11).collect(),
            imposed: None,
            prev: None,
            pending: Vec::new(),
            start_x: bx.min_x,
            start_z: bx.min_z,
            portal: false,
        };
        add_children(&mut st, 0, &mut ctx.random);
        while !st.pending.is_empty() {
            let pos = ctx.random.next_int_bound(st.pending.len() as i32) as usize;
            let idx = st.pending.remove(pos);
            add_children(&mut st, idx, &mut ctx.random);
        }
        let portal = st.portal;
        builder.move_below_sea_level(sea, min_y, &mut ctx.random, 10);
        if !builder.pieces.is_empty() && portal {
            break;
        }
    }
}

/// Finds the generation point of a stronghold.
pub fn find<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    let pos = (ctx.min_block_x(), 0, ctx.min_block_z());
    Some(Stub {
        pos,
        build: Box::new(generate_pieces),
    })
}
