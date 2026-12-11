// Room graph of ocean monuments, the vanilla MonumentBuilding constructor.

use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Direction, shuffle};
use crate::structure::ops::Frame;

/// Direction indexes like the vanilla 3d data values.
pub const DOWN: usize = 0;
pub const UP: usize = 1;
pub const NORTH: usize = 2;
pub const SOUTH: usize = 3;
pub const WEST: usize = 4;
pub const EAST: usize = 5;

const STEPS: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

const SOURCE_INDEX: usize = 2;
const TOP_CONNECT_INDEX: usize = 2 * 25 + 2;
const LEFT_WING_CONNECT_INDEX: usize = 25;
const RIGHT_WING_CONNECT_INDEX: usize = 25 + 4;

/// One room of the monument grid.
#[derive(Debug, Clone)]
pub struct Room {
    /// Grid index or a special index of wings and roof.
    pub index: i32,
    /// Neighbour rooms by direction.
    pub conn: [Option<usize>; 6],
    /// Open passages by direction.
    pub open: [bool; 6],
    claimed: bool,
    is_source: bool,
    scan_index: i32,
}

impl Room {
    fn new(index: i32) -> Room {
        Room {
            index,
            conn: [None; 6],
            open: [false; 6],
            claimed: false,
            is_source: false,
            scan_index: 0,
        }
    }

    /// Number of open passages.
    pub fn count_openings(&self) -> i32 {
        self.open.iter().filter(|o| **o).count() as i32
    }
}

fn set_connection(rooms: &mut [Room], a: usize, dir: usize, b: usize) {
    rooms[a].conn[dir] = Some(b);
    rooms[b].conn[dir ^ 1] = Some(a);
}

fn update_openings(r: &mut Room) {
    for (o, c) in r.open.iter_mut().zip(r.conn.iter()) {
        *o = c.is_some();
    }
}

fn find_source(rooms: &mut [Room], id: usize, scan: i32) -> bool {
    if rooms[id].is_source {
        return true;
    }
    rooms[id].scan_index = scan;
    for i in 0..6 {
        if let Some(c) = rooms[id].conn[i]
            && rooms[id].open[i]
            && rooms[c].scan_index != scan
            && find_source(rooms, c, scan)
        {
            return true;
        }
    }
    false
}

fn link(rooms: &[Room], id: usize, dir: usize) -> usize {
    rooms[id].conn[dir].expect("monument room link")
}

fn room_index(x: usize, y: usize, z: usize) -> usize {
    y * 25 + z * 5 + x
}

/// Kind of a monument child piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Entry,
    Core,
    DoubleX,
    DoubleXY,
    DoubleY,
    DoubleYZ,
    DoubleZ,
    SimpleRoom,
    SimpleTop,
    Wing,
    Penthouse,
}

/// A child piece of the monument building.
#[derive(Debug, Clone)]
pub struct Child {
    /// Piece kind.
    pub kind: Kind,
    /// Bounding box in the world.
    pub bbox: BoundingBox,
    /// Arena index of the room, unused for wings and the penthouse.
    pub room: usize,
    /// Random design choice of simple rooms and wings.
    pub design: i32,
}

/// The generated rooms and child pieces.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Room arena.
    pub rooms: Vec<Room>,
    /// Child pieces in vanilla order.
    pub children: Vec<Child>,
}

fn room_box(dir: Direction, index: i32, w: i32, h: i32, d: i32) -> BoundingBox {
    let rx = index % 5;
    let rz = index / 5 % 5;
    let ry = index / 25;
    let mut b = BoundingBox::make(0, 0, 0, dir, w * 8, h * 4, d * 8);
    match dir {
        Direction::North => b.move_by(rx * 8, ry * 4, -(rz + d) * 8 + 1),
        Direction::South => b.move_by(rx * 8, ry * 4, rz * 8),
        Direction::West => b.move_by(-(rz + d) * 8 + 1, ry * 4, rx * 8),
        _ => b.move_by(rz * 8, ry * 4, rx * 8),
    }
    b
}

struct Graph {
    rooms: Vec<Room>,
    source: usize,
    core: usize,
    defs: Vec<usize>,
}

fn generate_graph(random: &mut impl RandomSource) -> Graph {
    let mut rooms: Vec<Room> = Vec::new();
    let mut grid: [Option<usize>; 75] = [None; 75];
    let mut add = |rooms: &mut Vec<Room>, pos: usize| {
        rooms.push(Room::new(pos as i32));
        grid[pos] = Some(rooms.len() - 1);
    };
    for x in 0..5 {
        for z in 0..4 {
            add(&mut rooms, room_index(x, 0, z));
        }
    }
    for x in 0..5 {
        for z in 0..4 {
            add(&mut rooms, room_index(x, 1, z));
        }
    }
    for x in 1..4 {
        for z in 0..2 {
            add(&mut rooms, room_index(x, 2, z));
        }
    }
    let source = grid[SOURCE_INDEX].expect("source");
    for x in 0..5i32 {
        for z in 0..5i32 {
            for y in 0..3i32 {
                let pos = room_index(x as usize, y as usize, z as usize);
                let Some(a) = grid[pos] else { continue };
                for (d, (sx, sy, sz)) in STEPS.iter().enumerate() {
                    let (nx, ny, nz) = (x + sx, y + sy, z + sz);
                    if (0..5).contains(&nx) && (0..5).contains(&nz) && (0..3).contains(&ny) {
                        let npos = room_index(nx as usize, ny as usize, nz as usize);
                        if let Some(b) = grid[npos] {
                            let dir = if nz == z { d } else { d ^ 1 };
                            set_connection(&mut rooms, a, dir, b);
                        }
                    }
                }
            }
        }
    }
    let special = |rooms: &mut Vec<Room>, index: i32| {
        rooms.push(Room::new(index));
        rooms.len() - 1
    };
    let roof = special(&mut rooms, 1003);
    let left = special(&mut rooms, 1001);
    let right = special(&mut rooms, 1002);
    let at = |i: usize| grid[i].expect("grid room");
    set_connection(&mut rooms, at(TOP_CONNECT_INDEX), UP, roof);
    set_connection(&mut rooms, at(LEFT_WING_CONNECT_INDEX), SOUTH, left);
    set_connection(&mut rooms, at(RIGHT_WING_CONNECT_INDEX), SOUTH, right);
    rooms[roof].claimed = true;
    rooms[left].claimed = true;
    rooms[right].claimed = true;
    rooms[source].is_source = true;
    let core = at(room_index(random.next_int_bound(4) as usize, 0, 2));
    rooms[core].claimed = true;
    let east = link(&rooms, core, EAST);
    let north = link(&rooms, core, NORTH);
    let up = link(&rooms, core, UP);
    let east_north = link(&rooms, east, NORTH);
    let east_up = link(&rooms, east, UP);
    let north_up = link(&rooms, north, UP);
    let east_north_up = link(&rooms, east_north, UP);
    for r in [
        east,
        north,
        east_north,
        up,
        east_up,
        north_up,
        east_north_up,
    ] {
        rooms[r].claimed = true;
    }
    let mut defs: Vec<usize> = Vec::new();
    for g in grid.iter().flatten() {
        update_openings(&mut rooms[*g]);
        defs.push(*g);
    }
    update_openings(&mut rooms[roof]);
    shuffle(&mut defs, random);
    let mut scan = 1;
    for &d in &defs {
        let mut closed = 0;
        let mut attempts = 0;
        while closed < 2 && attempts < 5 {
            attempts += 1;
            let f = random.next_int_bound(6) as usize;
            if rooms[d].open[f] {
                let of = f ^ 1;
                let other = rooms[d].conn[f].expect("open link");
                rooms[d].open[f] = false;
                rooms[other].open[of] = false;
                let a = find_source(&mut rooms, d, scan);
                scan += 1;
                let ok = a && {
                    let r = find_source(&mut rooms, other, scan);
                    scan += 1;
                    r
                };
                if ok {
                    closed += 1;
                } else {
                    rooms[d].open[f] = true;
                    rooms[other].open[of] = true;
                }
            }
        }
    }
    defs.push(roof);
    defs.push(left);
    defs.push(right);
    Graph {
        rooms,
        source,
        core,
        defs,
    }
}

#[derive(Clone, Copy)]
enum Fitter {
    DoubleXY,
    DoubleYZ,
    DoubleZ,
    DoubleX,
    DoubleY,
    SimpleTop,
    Simple,
}

const FITTERS: [Fitter; 7] = [
    Fitter::DoubleXY,
    Fitter::DoubleYZ,
    Fitter::DoubleZ,
    Fitter::DoubleX,
    Fitter::DoubleY,
    Fitter::SimpleTop,
    Fitter::Simple,
];

fn free(rooms: &[Room], id: usize, dir: usize) -> bool {
    rooms[id].open[dir] && !rooms[link(rooms, id, dir)].claimed
}

fn fits(f: Fitter, rooms: &[Room], id: usize) -> bool {
    match f {
        Fitter::DoubleX => free(rooms, id, EAST),
        Fitter::DoubleXY => {
            free(rooms, id, EAST) && free(rooms, id, UP) && free(rooms, link(rooms, id, EAST), UP)
        }
        Fitter::DoubleY => free(rooms, id, UP),
        Fitter::DoubleYZ => {
            free(rooms, id, NORTH) && free(rooms, id, UP) && free(rooms, link(rooms, id, NORTH), UP)
        }
        Fitter::DoubleZ => free(rooms, id, NORTH),
        Fitter::Simple => true,
        Fitter::SimpleTop => ![WEST, EAST, NORTH, SOUTH, UP]
            .iter()
            .any(|d| rooms[id].open[*d]),
    }
}

fn create(
    f: Fitter,
    dir: Direction,
    rooms: &mut [Room],
    id: usize,
    random: &mut impl RandomSource,
) -> Child {
    let build = |rooms: &[Room], kind, r: usize, w, h, d, design| Child {
        kind,
        bbox: room_box(dir, rooms[r].index, w, h, d),
        room: r,
        design,
    };
    match f {
        Fitter::DoubleX => {
            let e = link(rooms, id, EAST);
            rooms[id].claimed = true;
            rooms[e].claimed = true;
            build(rooms, Kind::DoubleX, id, 2, 1, 1, 0)
        }
        Fitter::DoubleXY => {
            let e = link(rooms, id, EAST);
            let u = link(rooms, id, UP);
            let eu = link(rooms, e, UP);
            for r in [id, e, u, eu] {
                rooms[r].claimed = true;
            }
            build(rooms, Kind::DoubleXY, id, 2, 2, 1, 0)
        }
        Fitter::DoubleY => {
            let u = link(rooms, id, UP);
            rooms[id].claimed = true;
            rooms[u].claimed = true;
            build(rooms, Kind::DoubleY, id, 1, 2, 1, 0)
        }
        Fitter::DoubleYZ => {
            let n = link(rooms, id, NORTH);
            let u = link(rooms, id, UP);
            let nu = link(rooms, n, UP);
            for r in [id, n, u, nu] {
                rooms[r].claimed = true;
            }
            build(rooms, Kind::DoubleYZ, id, 1, 2, 2, 0)
        }
        Fitter::DoubleZ => {
            let mut source = id;
            if !rooms[id].open[NORTH] || rooms[link(rooms, id, NORTH)].claimed {
                source = link(rooms, id, SOUTH);
            }
            let n = link(rooms, source, NORTH);
            rooms[source].claimed = true;
            rooms[n].claimed = true;
            build(rooms, Kind::DoubleZ, source, 1, 1, 2, 0)
        }
        Fitter::Simple => {
            rooms[id].claimed = true;
            let design = random.next_int_bound(3);
            build(rooms, Kind::SimpleRoom, id, 1, 1, 1, design)
        }
        Fitter::SimpleTop => {
            rooms[id].claimed = true;
            build(rooms, Kind::SimpleTop, id, 1, 1, 1, 0)
        }
    }
}

/// Generates the rooms and child pieces of a monument from the start random.
pub fn generate(random: &mut impl RandomSource, west: i32, north: i32, dir: Direction) -> Layout {
    let parent = BoundingBox::make(west, 39, north, dir, 58, 23, 58);
    let pf = Frame::with(parent, Some(dir), &parent);
    let mut g = generate_graph(random);
    g.rooms[g.source].claimed = true;
    let mut children = Vec::new();
    let room_child = |rooms: &[Room], kind, r: usize, w, h, d| Child {
        kind,
        bbox: room_box(dir, rooms[r].index, w, h, d),
        room: r,
        design: 0,
    };
    children.push(room_child(&g.rooms, Kind::Entry, g.source, 1, 1, 1));
    children.push(room_child(&g.rooms, Kind::Core, g.core, 2, 2, 2));
    for d in g.defs.clone() {
        if !g.rooms[d].claimed && g.rooms[d].index < 75 {
            for fit in FITTERS {
                if fits(fit, &g.rooms, d) {
                    children.push(create(fit, dir, &mut g.rooms, d, random));
                    break;
                }
            }
        }
    }
    let off = pf.world_pos(9, 0, 22);
    for c in &mut children {
        c.bbox.move_by(off.0, off.1, off.2);
    }
    let corners = |a: (i32, i32, i32), b: (i32, i32, i32)| {
        BoundingBox::from_corners(pf.world_pos(a.0, a.1, a.2), pf.world_pos(b.0, b.1, b.2))
    };
    let left = corners((1, 1, 1), (23, 8, 21));
    let right = corners((34, 1, 1), (56, 8, 21));
    let penthouse = corners((22, 13, 22), (35, 17, 35));
    let wing_random = random.next_int();
    let wing = |bbox, design: i32| Child {
        kind: Kind::Wing,
        bbox,
        room: usize::MAX,
        design: design & 1,
    };
    children.push(wing(left, wing_random));
    children.push(wing(right, wing_random.wrapping_add(1)));
    children.push(Child {
        kind: Kind::Penthouse,
        bbox: penthouse,
        room: usize::MAX,
        design: 0,
    });
    Layout {
        rooms: g.rooms,
        children,
    }
}
