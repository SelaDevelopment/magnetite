// Woodland mansions.

use super::template_piece::{Ignore, Special, TemplatePiece};
use crate::random::RandomSource;
use crate::structure::geom::BoundingBox;
use crate::structure::geom::{Direction, Mirror, Pos, Rotation, shuffle, transform};
use crate::structure::level::Level;
use crate::structure::states;
use crate::structure::{GenCtx, Piece, Stub};
use Direction::{East, North, South, West};

const CLEAR: i32 = 0;
const CORRIDOR: i32 = 1;
const ROOM: i32 = 2;
const START_ROOM: i32 = 3;
const BLOCKED: i32 = 5;
const ROOM_1X1: i32 = 65536;
const ROOM_1X2: i32 = 131072;
const ROOM_2X2: i32 = 262144;
const ROOM_ORIGIN_FLAG: i32 = 1048576;
const ROOM_DOOR_FLAG: i32 = 2097152;
const ROOM_STAIRS_FLAG: i32 = 4194304;
const ROOM_CORRIDOR_FLAG: i32 = 8388608;
const ROOM_TYPE_MASK: i32 = 983040;
const ROOM_ID_MASK: i32 = 65535;

fn from_2d(v: i32) -> Direction {
    match v {
        0 => South,
        1 => West,
        2 => North,
        _ => East,
    }
}

struct SimpleGrid {
    cells: Vec<i32>,
    width: i32,
    height: i32,
    outside: i32,
}

impl SimpleGrid {
    fn new(width: i32, height: i32, outside: i32) -> SimpleGrid {
        SimpleGrid {
            cells: vec![0; (width * height) as usize],
            width,
            height,
            outside,
        }
    }

    fn set(&mut self, x: i32, y: i32, v: i32) {
        if x >= 0 && x < self.width && y >= 0 && y < self.height {
            self.cells[(x * self.height + y) as usize] = v;
        }
    }

    fn set_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, v);
            }
        }
    }

    fn get(&self, x: i32, y: i32) -> i32 {
        if x >= 0 && x < self.width && y >= 0 && y < self.height {
            self.cells[(x * self.height + y) as usize]
        } else {
            self.outside
        }
    }

    fn set_if(&mut self, x: i32, y: i32, if_value: i32, v: i32) {
        if self.get(x, y) == if_value {
            self.set(x, y, v);
        }
    }

    fn edges_to(&self, x: i32, y: i32, v: i32) -> bool {
        self.get(x - 1, y) == v
            || self.get(x + 1, y) == v
            || self.get(x, y + 1) == v
            || self.get(x, y - 1) == v
    }
}

fn is_house(g: &SimpleGrid, x: i32, y: i32) -> bool {
    matches!(g.get(x, y), 1..=4)
}

struct MansionGrid {
    base: SimpleGrid,
    third: SimpleGrid,
    rooms: [SimpleGrid; 3],
    entrance_x: i32,
    entrance_y: i32,
}

fn recursive_corridor(
    r: &mut impl RandomSource,
    grid: &mut SimpleGrid,
    x: i32,
    y: i32,
    heading: Direction,
    depth: i32,
) {
    if depth <= 0 {
        return;
    }
    grid.set(x, y, CORRIDOR);
    grid.set_if(x + heading.step_x(), y + heading.step_z(), CLEAR, CORRIDOR);
    for _ in 0..8 {
        let next = from_2d(r.next_int_bound(4));
        if next != heading.opposite() && (next != East || !r.next_bool()) {
            let nx = x + heading.step_x();
            let ny = y + heading.step_z();
            if grid.get(nx + next.step_x(), ny + next.step_z()) == 0
                && grid.get(nx + next.step_x() * 2, ny + next.step_z() * 2) == 0
            {
                recursive_corridor(
                    r,
                    grid,
                    x + heading.step_x() + next.step_x(),
                    y + heading.step_z() + next.step_z(),
                    next,
                    depth - 1,
                );
                break;
            }
        }
    }
    let cw = heading.clockwise();
    let ccw = heading.counter_clockwise();
    grid.set_if(x + cw.step_x(), y + cw.step_z(), CLEAR, ROOM);
    grid.set_if(x + ccw.step_x(), y + ccw.step_z(), CLEAR, ROOM);
    grid.set_if(
        x + heading.step_x() + cw.step_x(),
        y + heading.step_z() + cw.step_z(),
        CLEAR,
        ROOM,
    );
    grid.set_if(
        x + heading.step_x() + ccw.step_x(),
        y + heading.step_z() + ccw.step_z(),
        CLEAR,
        ROOM,
    );
    grid.set_if(
        x + heading.step_x() * 2,
        y + heading.step_z() * 2,
        CLEAR,
        ROOM,
    );
    grid.set_if(x + cw.step_x() * 2, y + cw.step_z() * 2, CLEAR, ROOM);
    grid.set_if(x + ccw.step_x() * 2, y + ccw.step_z() * 2, CLEAR, ROOM);
}

fn clean_edges(grid: &mut SimpleGrid) -> bool {
    let mut touched = false;
    for y in 0..grid.height {
        for x in 0..grid.width {
            if grid.get(x, y) == 0 {
                let direct = i32::from(is_house(grid, x + 1, y))
                    + i32::from(is_house(grid, x - 1, y))
                    + i32::from(is_house(grid, x, y + 1))
                    + i32::from(is_house(grid, x, y - 1));
                if direct >= 3 {
                    grid.set(x, y, ROOM);
                    touched = true;
                } else if direct == 2 {
                    let diag = i32::from(is_house(grid, x + 1, y + 1))
                        + i32::from(is_house(grid, x - 1, y + 1))
                        + i32::from(is_house(grid, x + 1, y - 1))
                        + i32::from(is_house(grid, x - 1, y - 1));
                    if diag <= 1 {
                        grid.set(x, y, ROOM);
                        touched = true;
                    }
                }
            }
        }
    }
    touched
}

fn identify_rooms(r: &mut impl RandomSource, from: &SimpleGrid, rooms: &mut SimpleGrid) {
    let mut list: Vec<(i32, i32)> = Vec::new();
    for y in 0..from.height {
        for x in 0..from.width {
            if from.get(x, y) == ROOM {
                list.push((x, y));
            }
        }
    }
    shuffle(&mut list, r);
    let mut room_id = 10;
    for (x, y) in list {
        if rooms.get(x, y) != 0 {
            continue;
        }
        let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
        let mut ty = ROOM_1X1;
        if rooms.get(x + 1, y) == 0
            && rooms.get(x, y + 1) == 0
            && rooms.get(x + 1, y + 1) == 0
            && from.get(x + 1, y) == ROOM
            && from.get(x, y + 1) == ROOM
            && from.get(x + 1, y + 1) == ROOM
        {
            x1 += 1;
            y1 += 1;
            ty = ROOM_2X2;
        } else if rooms.get(x - 1, y) == 0
            && rooms.get(x, y + 1) == 0
            && rooms.get(x - 1, y + 1) == 0
            && from.get(x - 1, y) == ROOM
            && from.get(x, y + 1) == ROOM
            && from.get(x - 1, y + 1) == ROOM
        {
            x0 -= 1;
            y1 += 1;
            ty = ROOM_2X2;
        } else if rooms.get(x - 1, y) == 0
            && rooms.get(x, y - 1) == 0
            && rooms.get(x - 1, y - 1) == 0
            && from.get(x - 1, y) == ROOM
            && from.get(x, y - 1) == ROOM
            && from.get(x - 1, y - 1) == ROOM
        {
            x0 -= 1;
            y0 -= 1;
            ty = ROOM_2X2;
        } else if rooms.get(x + 1, y) == 0 && from.get(x + 1, y) == ROOM {
            x1 += 1;
            ty = ROOM_1X2;
        } else if rooms.get(x, y + 1) == 0 && from.get(x, y + 1) == ROOM {
            y1 += 1;
            ty = ROOM_1X2;
        } else if rooms.get(x - 1, y) == 0 && from.get(x - 1, y) == ROOM {
            x0 -= 1;
            ty = ROOM_1X2;
        } else if rooms.get(x, y - 1) == 0 && from.get(x, y - 1) == ROOM {
            y0 -= 1;
            ty = ROOM_1X2;
        }
        let mut door_x = if r.next_bool() { x0 } else { x1 };
        let mut door_y = if r.next_bool() { y0 } else { y1 };
        let mut door_flag = ROOM_DOOR_FLAG;
        if !from.edges_to(door_x, door_y, CORRIDOR) {
            door_x = if door_x == x0 { x1 } else { x0 };
            door_y = if door_y == y0 { y1 } else { y0 };
            if !from.edges_to(door_x, door_y, CORRIDOR) {
                door_y = if door_y == y0 { y1 } else { y0 };
                if !from.edges_to(door_x, door_y, CORRIDOR) {
                    door_x = if door_x == x0 { x1 } else { x0 };
                    door_y = if door_y == y0 { y1 } else { y0 };
                    if !from.edges_to(door_x, door_y, CORRIDOR) {
                        door_flag = 0;
                        door_x = x0;
                        door_y = y0;
                    }
                }
            }
        }
        for ry in y0..=y1 {
            for rx in x0..=x1 {
                if rx == door_x && ry == door_y {
                    rooms.set(rx, ry, ROOM_ORIGIN_FLAG | door_flag | ty | room_id);
                } else {
                    rooms.set(rx, ry, ty | room_id);
                }
            }
        }
        room_id += 1;
    }
}

impl MansionGrid {
    fn new(r: &mut impl RandomSource) -> MansionGrid {
        let ex = 7;
        let ey = 4;
        let mut base = SimpleGrid::new(11, 11, BLOCKED);
        base.set_rect(ex, ey, ex + 1, ey + 1, START_ROOM);
        base.set_rect(ex - 1, ey, ex - 1, ey + 1, ROOM);
        base.set_rect(ex + 2, ey - 2, ex + 3, ey + 3, BLOCKED);
        base.set_rect(ex + 1, ey - 2, ex + 1, ey - 1, CORRIDOR);
        base.set_rect(ex + 1, ey + 2, ex + 1, ey + 3, CORRIDOR);
        base.set(ex - 1, ey - 1, CORRIDOR);
        base.set(ex - 1, ey + 2, CORRIDOR);
        base.set_rect(0, 0, 11, 1, BLOCKED);
        base.set_rect(0, 9, 11, 11, BLOCKED);
        recursive_corridor(r, &mut base, ex, ey - 2, West, 6);
        recursive_corridor(r, &mut base, ex, ey + 3, West, 6);
        recursive_corridor(r, &mut base, ex - 2, ey - 1, West, 3);
        recursive_corridor(r, &mut base, ex - 2, ey + 2, West, 3);
        while clean_edges(&mut base) {}
        let mut rooms = [
            SimpleGrid::new(11, 11, BLOCKED),
            SimpleGrid::new(11, 11, BLOCKED),
            SimpleGrid::new(11, 11, BLOCKED),
        ];
        identify_rooms(r, &base, &mut rooms[0]);
        identify_rooms(r, &base, &mut rooms[1]);
        rooms[0].set_rect(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR_FLAG);
        rooms[1].set_rect(ex + 1, ey, ex + 1, ey + 1, ROOM_CORRIDOR_FLAG);
        let third = SimpleGrid::new(base.width, base.height, BLOCKED);
        let mut g = MansionGrid {
            base,
            third,
            rooms,
            entrance_x: ex,
            entrance_y: ey,
        };
        g.setup_third_floor(r);
        let MansionGrid { third, rooms, .. } = &mut g;
        identify_rooms(r, third, &mut rooms[2]);
        g
    }

    fn is_room_id(&self, x: i32, y: i32, floor: usize, id: i32) -> bool {
        self.rooms[floor].get(x, y) & ROOM_ID_MASK == id
    }

    fn room_1x2_direction(&self, x: i32, y: i32, floor: usize, id: i32) -> Option<Direction> {
        Direction::HORIZONTAL
            .into_iter()
            .find(|d| self.is_room_id(x + d.step_x(), y + d.step_z(), floor, id))
    }

    fn setup_third_floor(&mut self, r: &mut impl RandomSource) {
        let mut potential: Vec<(i32, i32)> = Vec::new();
        for y in 0..self.third.height {
            for x in 0..self.third.width {
                let data = self.rooms[1].get(x, y);
                if data & ROOM_TYPE_MASK == ROOM_1X2 && data & ROOM_DOOR_FLAG == ROOM_DOOR_FLAG {
                    potential.push((x, y));
                }
            }
        }
        let (w, h) = (self.third.width, self.third.height);
        if potential.is_empty() {
            self.third.set_rect(0, 0, w, h, BLOCKED);
            return;
        }
        let (px, py) = potential[r.next_int_bound(potential.len() as i32) as usize];
        let data = self.rooms[1].get(px, py);
        self.rooms[1].set(px, py, data | ROOM_STAIRS_FLAG);
        let dir = self
            .room_1x2_direction(px, py, 1, data & ROOM_ID_MASK)
            .unwrap_or(North);
        let ex = px + dir.step_x();
        let ey = py + dir.step_z();
        for y in 0..h {
            for x in 0..w {
                if !is_house(&self.base, x, y) {
                    self.third.set(x, y, BLOCKED);
                } else if x == px && y == py {
                    self.third.set(x, y, START_ROOM);
                } else if x == ex && y == ey {
                    self.third.set(x, y, START_ROOM);
                    self.rooms[2].set(x, y, ROOM_CORRIDOR_FLAG);
                }
            }
        }
        let corridors: Vec<Direction> = Direction::HORIZONTAL
            .into_iter()
            .filter(|d| self.third.get(ex + d.step_x(), ey + d.step_z()) == 0)
            .collect();
        if corridors.is_empty() {
            self.third.set_rect(0, 0, w, h, BLOCKED);
            self.rooms[1].set(px, py, data);
        } else {
            let cd = corridors[r.next_int_bound(corridors.len() as i32) as usize];
            recursive_corridor(
                r,
                &mut self.third,
                ex + cd.step_x(),
                ey + cd.step_z(),
                cd,
                4,
            );
            while clean_edges(&mut self.third) {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Floor {
    First,
    Second,
}

impl Floor {
    fn r1x1(self, r: &mut impl RandomSource) -> String {
        match self {
            Floor::First => format!("1x1_a{}", r.next_int_bound(5) + 1),
            Floor::Second => format!("1x1_b{}", r.next_int_bound(5) + 1),
        }
    }

    fn r1x1_secret(r: &mut impl RandomSource) -> String {
        format!("1x1_as{}", r.next_int_bound(4) + 1)
    }

    fn side(self, r: &mut impl RandomSource, stairs: bool) -> String {
        match self {
            Floor::First => format!("1x2_a{}", r.next_int_bound(9) + 1),
            Floor::Second if stairs => "1x2_c_stairs".to_owned(),
            Floor::Second => format!("1x2_c{}", r.next_int_bound(4) + 1),
        }
    }

    fn front(self, r: &mut impl RandomSource, stairs: bool) -> String {
        match self {
            Floor::First => format!("1x2_b{}", r.next_int_bound(5) + 1),
            Floor::Second if stairs => "1x2_d_stairs".to_owned(),
            Floor::Second => format!("1x2_d{}", r.next_int_bound(5) + 1),
        }
    }

    fn r1x2_secret(self, r: &mut impl RandomSource) -> String {
        match self {
            Floor::First => format!("1x2_s{}", r.next_int_bound(2) + 1),
            Floor::Second => format!("1x2_se{}", r.next_int_bound(1) + 1),
        }
    }

    fn r2x2(self, r: &mut impl RandomSource) -> String {
        match self {
            Floor::First => format!("2x2_a{}", r.next_int_bound(4) + 1),
            Floor::Second => format!("2x2_b{}", r.next_int_bound(5) + 1),
        }
    }
}

struct Data {
    rotation: Rotation,
    pos: Pos,
    wall: &'static str,
}

fn rel(p: Pos, d: Direction, n: i32) -> Pos {
    (
        p.0 + d.step_x() * n,
        p.1 + d.step_y() * n,
        p.2 + d.step_z() * n,
    )
}

fn above(p: Pos, n: i32) -> Pos {
    (p.0, p.1 + n, p.2)
}

fn rd(rot: Rotation, d: Direction) -> Direction {
    d.rotate(rot)
}

fn zero_position(zero: Pos, rot: Rotation, size_x: i32, size_z: i32) -> Pos {
    let sx = size_x - 1;
    let sz = size_z - 1;
    match rot {
        Rotation::Ccw90 => (zero.0, zero.1, zero.2 + sx),
        Rotation::Cw90 => (zero.0 + sz, zero.1, zero.2),
        Rotation::Cw180 => (zero.0 + sx, zero.1, zero.2 + sz),
        Rotation::None => zero,
    }
}

struct Placer<'r, R: RandomSource> {
    r: &'r mut R,
    out: Vec<TemplatePiece>,
    start_x: i32,
    start_y: i32,
}

impl<R: RandomSource> Placer<'_, R> {
    fn add(&mut self, name: &str, pos: Pos, rot: Rotation, mirror: Mirror) {
        let mut tp = TemplatePiece::new(&format!("woodland_mansion/{name}"), pos, rot);
        tp.mirror = mirror;
        tp.ignore = Ignore::StructureBlock;
        tp.special = Special::Mansion;
        self.out.push(tp);
    }

    fn put(&mut self, name: &str, pos: Pos, rot: Rotation) {
        self.add(name, pos, rot, Mirror::None);
    }

    fn grid_pos(&self, origin: Pos, rotation: Rotation, x: i32, y: i32) -> Pos {
        let p = rel(origin, rd(rotation, South), 8 + (y - self.start_y) * 8);
        rel(p, rd(rotation, East), (x - self.start_x) * 8)
    }

    fn create(&mut self, origin: Pos, rotation: Rotation, m: &MansionGrid) {
        let mut data = Data {
            rotation,
            pos: origin,
            wall: "wall_flat",
        };
        self.entrance(&mut data);
        let mut second = Data {
            rotation: data.rotation,
            pos: above(data.pos, 8),
            wall: "wall_window",
        };
        let base = &m.base;
        let third = &m.third;
        self.start_x = m.entrance_x + 1;
        self.start_y = m.entrance_y + 1;
        let end_x = m.entrance_x + 1;
        let end_y = m.entrance_y;
        let (sx, sy) = (self.start_x, self.start_y);
        self.outer_walls(&mut data, base, (sx, sy), (end_x, end_y));
        self.outer_walls(&mut second, base, (sx, sy), (end_x, end_y));
        let mut td = Data {
            rotation: data.rotation,
            pos: above(data.pos, 19),
            wall: "wall_window",
        };
        let mut done = false;
        let mut y = 0;
        while y < third.height && !done {
            let mut x = third.width - 1;
            while x >= 0 && !done {
                if is_house(third, x, y) {
                    td.pos = rel(td.pos, rd(rotation, South), 8 + (y - self.start_y) * 8);
                    td.pos = rel(td.pos, rd(rotation, East), (x - self.start_x) * 8);
                    self.wall_piece(&mut td);
                    self.outer_walls(&mut td, third, (x, y), (x, y));
                    done = true;
                }
                x -= 1;
            }
            y += 1;
        }
        self.roof(above(origin, 16), rotation, base, Some(third));
        self.roof(above(origin, 27), rotation, third, None);
        let floors = [Floor::First, Floor::Second, Floor::Second];
        let rs = rd(rotation, South);
        let re = rd(rotation, East);
        let rw = rd(rotation, West);
        let rn = rd(rotation, North);
        for (floor_num, &floor) in floors.iter().enumerate() {
            let floor_origin = above(
                origin,
                8 * floor_num as i32 + if floor_num == 2 { 3 } else { 0 },
            );
            let rooms = &m.rooms[floor_num];
            let grid = if floor_num == 2 { third } else { base };
            let (south_piece, west_piece) = if floor_num == 0 {
                ("carpet_south_1", "carpet_west_1")
            } else {
                ("carpet_south_2", "carpet_west_2")
            };
            let cflag = |x: i32, y: i32| rooms.get(x, y) & ROOM_CORRIDOR_FLAG == ROOM_CORRIDOR_FLAG;
            for y in 0..grid.height {
                for x in 0..grid.width {
                    if grid.get(x, y) != CORRIDOR {
                        continue;
                    }
                    let pos = self.grid_pos(floor_origin, rotation, x, y);
                    self.put("corridor_floor", pos, rotation);
                    if grid.get(x, y - 1) == CORRIDOR || cflag(x, y - 1) {
                        self.put("carpet_north", above(rel(pos, re, 1), 1), rotation);
                    }
                    if grid.get(x + 1, y) == CORRIDOR || cflag(x + 1, y) {
                        self.put(
                            "carpet_east",
                            above(rel(rel(pos, rs, 1), re, 5), 1),
                            rotation,
                        );
                    }
                    if grid.get(x, y + 1) == CORRIDOR || cflag(x, y + 1) {
                        self.put(south_piece, rel(rel(pos, rs, 5), rw, 1), rotation);
                    }
                    if grid.get(x - 1, y) == CORRIDOR || cflag(x - 1, y) {
                        self.put(west_piece, rel(rel(pos, rw, 1), rn, 1), rotation);
                    }
                }
            }
            let (wall_piece, door_piece) = if floor_num == 0 {
                ("indoors_wall_1", "indoors_door_1")
            } else {
                ("indoors_wall_2", "indoors_door_2")
            };
            let mut door_dirs: Vec<Direction> = Vec::new();
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let mut third_start = floor_num == 2 && grid.get(x, y) == START_ROOM;
                    if grid.get(x, y) != ROOM && !third_start {
                        continue;
                    }
                    let room_data = rooms.get(x, y);
                    let room_type = room_data & ROOM_TYPE_MASK;
                    let room_id = room_data & ROOM_ID_MASK;
                    third_start =
                        third_start && room_data & ROOM_CORRIDOR_FLAG == ROOM_CORRIDOR_FLAG;
                    door_dirs.clear();
                    if room_data & ROOM_DOOR_FLAG == ROOM_DOOR_FLAG {
                        for d in Direction::HORIZONTAL {
                            if grid.get(x + d.step_x(), y + d.step_z()) == CORRIDOR {
                                door_dirs.push(d);
                            }
                        }
                    }
                    let mut door_dir: Option<Direction> = None;
                    if !door_dirs.is_empty() {
                        door_dir =
                            Some(door_dirs[self.r.next_int_bound(door_dirs.len() as i32) as usize]);
                    } else if room_data & ROOM_ORIGIN_FLAG == ROOM_ORIGIN_FLAG {
                        door_dir = Some(Direction::Up);
                    }
                    let mut room_pos = rel(floor_origin, rs, 8 + (y - self.start_y) * 8);
                    room_pos = rel(room_pos, re, -1 + (x - self.start_x) * 8);
                    if is_house(grid, x - 1, y) && !m.is_room_id(x - 1, y, floor_num, room_id) {
                        let n = if door_dir == Some(West) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.put(n, room_pos, rotation);
                    }
                    if grid.get(x + 1, y) == CORRIDOR && !third_start {
                        let pos = rel(room_pos, re, 8);
                        let n = if door_dir == Some(East) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.put(n, pos, rotation);
                    }
                    if is_house(grid, x, y + 1) && !m.is_room_id(x, y + 1, floor_num, room_id) {
                        let pos = rel(rel(room_pos, rs, 7), re, 7);
                        let n = if door_dir == Some(South) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.put(n, pos, rotation.then(Rotation::Cw90));
                    }
                    if grid.get(x, y - 1) == CORRIDOR && !third_start {
                        let pos = rel(rel(room_pos, rn, 1), re, 7);
                        let n = if door_dir == Some(North) {
                            door_piece
                        } else {
                            wall_piece
                        };
                        self.put(n, pos, rotation.then(Rotation::Cw90));
                    }
                    if room_type == ROOM_1X1 {
                        self.room_1x1(room_pos, rotation, door_dir, floor);
                    } else if room_type == ROOM_1X2 && door_dir.is_some() {
                        let room_dir = m.room_1x2_direction(x, y, floor_num, room_id);
                        let stairs = room_data & ROOM_STAIRS_FLAG == ROOM_STAIRS_FLAG;
                        self.room_1x2(room_pos, rotation, room_dir, door_dir, floor, stairs);
                    } else if room_type == ROOM_2X2
                        && door_dir.is_some()
                        && door_dir != Some(Direction::Up)
                    {
                        let dd = door_dir.unwrap_or(North);
                        let mut room_dir = dd.clockwise();
                        if !m.is_room_id(
                            x + room_dir.step_x(),
                            y + room_dir.step_z(),
                            floor_num,
                            room_id,
                        ) {
                            room_dir = room_dir.opposite();
                        }
                        self.room_2x2(room_pos, rotation, room_dir, dd, floor);
                    } else if room_type == ROOM_2X2 && door_dir == Some(Direction::Up) {
                        let pos = rel(room_pos, re, 1);
                        self.put("2x2_s1", pos, rotation);
                    }
                }
            }
        }
    }

    fn outer_walls(
        &mut self,
        data: &mut Data,
        grid: &SimpleGrid,
        start: (i32, i32),
        end: (i32, i32),
    ) {
        let (mut gx, mut gy) = start;
        let mut dir = South;
        let start_dir = dir;
        loop {
            if !is_house(grid, gx + dir.step_x(), gy + dir.step_z()) {
                self.turn(data);
                dir = dir.clockwise();
                if (gx, gy) != end || start_dir != dir {
                    self.wall_piece(data);
                }
            } else if is_house(
                grid,
                gx + dir.step_x() + dir.counter_clockwise().step_x(),
                gy + dir.step_z() + dir.counter_clockwise().step_z(),
            ) {
                self.inner_turn(data);
                gx += dir.step_x();
                gy += dir.step_z();
                dir = dir.counter_clockwise();
            } else {
                gx += dir.step_x();
                gy += dir.step_z();
                if (gx, gy) != end || start_dir != dir {
                    self.wall_piece(data);
                }
            }
            if (gx, gy) == end && start_dir == dir {
                break;
            }
        }
    }

    fn entrance(&mut self, data: &mut Data) {
        let west = rd(data.rotation, West);
        self.put("entrance", rel(data.pos, west, 9), data.rotation);
        data.pos = rel(data.pos, rd(data.rotation, South), 16);
    }

    fn wall_piece(&mut self, data: &mut Data) {
        self.put(
            data.wall,
            rel(data.pos, rd(data.rotation, East), 7),
            data.rotation,
        );
        data.pos = rel(data.pos, rd(data.rotation, South), 8);
    }

    fn turn(&mut self, data: &mut Data) {
        data.pos = rel(data.pos, rd(data.rotation, South), -1);
        self.put("wall_corner", data.pos, data.rotation);
        data.pos = rel(data.pos, rd(data.rotation, South), -7);
        data.pos = rel(data.pos, rd(data.rotation, West), -6);
        data.rotation = data.rotation.then(Rotation::Cw90);
    }

    fn inner_turn(&mut self, data: &mut Data) {
        data.pos = rel(data.pos, rd(data.rotation, South), 6);
        data.pos = rel(data.pos, rd(data.rotation, East), 8);
        data.rotation = data.rotation.then(Rotation::Ccw90);
    }

    fn roof(
        &mut self,
        roof_origin: Pos,
        rotation: Rotation,
        grid: &SimpleGrid,
        above_grid: Option<&SimpleGrid>,
    ) {
        let rs = rd(rotation, South);
        let re = rd(rotation, East);
        let rw = rd(rotation, West);
        let rn = rd(rotation, North);
        let c90 = Rotation::Cw90;
        let c180 = Rotation::Cw180;
        let cc90 = Rotation::Ccw90;
        for y in 0..grid.height {
            for x in 0..grid.width {
                let position = self.grid_pos(roof_origin, rotation, x, y);
                let is_above = above_grid.is_some_and(|a| is_house(a, x, y));
                if is_house(grid, x, y) && !is_above {
                    self.put("roof", above(position, 3), rotation);
                    if !is_house(grid, x + 1, y) {
                        self.put("roof_front", rel(position, re, 6), rotation);
                    }
                    if !is_house(grid, x - 1, y) {
                        let p2 = rel(rel(position, re, 0), rs, 7);
                        self.put("roof_front", p2, rotation.then(c180));
                    }
                    if !is_house(grid, x, y - 1) {
                        self.put("roof_front", rel(position, rw, 1), rotation.then(cc90));
                    }
                    if !is_house(grid, x, y + 1) {
                        let p2 = rel(rel(position, re, 6), rs, 6);
                        self.put("roof_front", p2, rotation.then(c90));
                    }
                }
            }
        }
        if let Some(ag) = above_grid {
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let position = self.grid_pos(roof_origin, rotation, x, y);
                    if !(is_house(grid, x, y) && is_house(ag, x, y)) {
                        continue;
                    }
                    if !is_house(grid, x + 1, y) {
                        self.put("small_wall", rel(position, re, 7), rotation);
                    }
                    if !is_house(grid, x - 1, y) {
                        let p2 = rel(rel(position, rw, 1), rs, 6);
                        self.put("small_wall", p2, rotation.then(c180));
                    }
                    if !is_house(grid, x, y - 1) {
                        let p2 = rel(rel(position, rw, 0), rn, 1);
                        self.put("small_wall", p2, rotation.then(cc90));
                    }
                    if !is_house(grid, x, y + 1) {
                        let p2 = rel(rel(position, re, 6), rs, 7);
                        self.put("small_wall", p2, rotation.then(c90));
                    }
                    if !is_house(grid, x + 1, y) {
                        if !is_house(grid, x, y - 1) {
                            let p2 = rel(rel(position, re, 7), rn, 2);
                            self.put("small_wall_corner", p2, rotation);
                        }
                        if !is_house(grid, x, y + 1) {
                            let p2 = rel(rel(position, re, 8), rs, 7);
                            self.put("small_wall_corner", p2, rotation.then(c90));
                        }
                    }
                    if !is_house(grid, x - 1, y) {
                        if !is_house(grid, x, y - 1) {
                            let p2 = rel(rel(position, rw, 2), rn, 1);
                            self.put("small_wall_corner", p2, rotation.then(cc90));
                        }
                        if !is_house(grid, x, y + 1) {
                            let p2 = rel(rel(position, rw, 1), rs, 8);
                            self.put("small_wall_corner", p2, rotation.then(c180));
                        }
                    }
                }
            }
        }
        for y in 0..grid.height {
            for x in 0..grid.width {
                let position = self.grid_pos(roof_origin, rotation, x, y);
                let is_above = above_grid.is_some_and(|a| is_house(a, x, y));
                if !is_house(grid, x, y) || is_above {
                    continue;
                }
                if !is_house(grid, x + 1, y) {
                    let p2 = rel(position, re, 6);
                    if !is_house(grid, x, y + 1) {
                        self.put("roof_corner", rel(p2, rs, 6), rotation);
                    } else if is_house(grid, x + 1, y + 1) {
                        self.put("roof_inner_corner", rel(p2, rs, 5), rotation);
                    }
                    if !is_house(grid, x, y - 1) {
                        self.put("roof_corner", p2, rotation.then(cc90));
                    } else if is_house(grid, x + 1, y - 1) {
                        let p3 = rel(rel(position, re, 9), rn, 2);
                        self.put("roof_inner_corner", p3, rotation.then(c90));
                    }
                }
                if !is_house(grid, x - 1, y) {
                    let p2 = position;
                    if !is_house(grid, x, y + 1) {
                        self.put("roof_corner", rel(p2, rs, 6), rotation.then(c90));
                    } else if is_house(grid, x - 1, y + 1) {
                        let p3 = rel(rel(p2, rs, 8), rw, 3);
                        self.put("roof_inner_corner", p3, rotation.then(cc90));
                    }
                    if !is_house(grid, x, y - 1) {
                        self.put("roof_corner", p2, rotation.then(c180));
                    } else if is_house(grid, x - 1, y - 1) {
                        self.put("roof_inner_corner", rel(p2, rs, 1), rotation.then(c180));
                    }
                }
            }
        }
    }

    fn room_1x1(
        &mut self,
        room_pos: Pos,
        rotation: Rotation,
        door_dir: Option<Direction>,
        floor: Floor,
    ) {
        let mut piece_rot = Rotation::None;
        let mut name = floor.r1x1(self.r);
        if door_dir != Some(East) {
            match door_dir {
                Some(North) => piece_rot = piece_rot.then(Rotation::Ccw90),
                Some(West) => piece_rot = piece_rot.then(Rotation::Cw180),
                Some(South) => piece_rot = piece_rot.then(Rotation::Cw90),
                _ => name = Floor::r1x1_secret(self.r),
            }
        }
        let o = zero_position((1, 0, 0), piece_rot, 7, 7);
        piece_rot = piece_rot.then(rotation);
        let o = transform(o, Mirror::None, rotation, (0, 0, 0));
        let pos = (room_pos.0 + o.0, room_pos.1, room_pos.2 + o.2);
        self.put(&name, pos, piece_rot);
    }

    fn room_1x2(
        &mut self,
        room_pos: Pos,
        rotation: Rotation,
        room_dir: Option<Direction>,
        door_dir: Option<Direction>,
        floor: Floor,
        stairs: bool,
    ) {
        #[derive(Clone, Copy)]
        enum Kind {
            Side,
            Front,
            Secret,
        }
        use Direction::Up;
        use Kind::{Front, Secret, Side};
        let none = Rotation::None;
        let lr = Mirror::LeftRight;
        let fb = Mirror::FrontBack;
        let nm = Mirror::None;
        let (Some(dd), Some(rdir)) = (door_dir, room_dir) else {
            return;
        };
        let (kind, e, s, rot, mirror) = match (dd, rdir) {
            (East, South) => (Side, 1, 0, none, nm),
            (East, North) => (Side, 1, 6, none, lr),
            (West, North) => (Side, 7, 6, Rotation::Cw180, nm),
            (West, South) => (Side, 7, 0, none, fb),
            (South, East) => (Side, 1, 0, Rotation::Cw90, lr),
            (South, West) => (Side, 7, 0, Rotation::Cw90, nm),
            (North, West) => (Side, 7, 6, Rotation::Cw90, fb),
            (North, East) => (Side, 1, 6, Rotation::Ccw90, nm),
            (South, North) => (Front, 1, -8, none, nm),
            (North, South) => (Front, 7, 14, Rotation::Cw180, nm),
            (West, East) => (Front, 15, 0, Rotation::Cw90, nm),
            (East, West) => (Front, -7, 6, Rotation::Ccw90, nm),
            (Up, East) => (Secret, 15, 0, Rotation::Cw90, nm),
            (Up, South) => (Secret, 1, 0, none, nm),
            _ => return,
        };
        let pos = rel(rel(room_pos, rd(rotation, East), e), rd(rotation, South), s);
        let name = match kind {
            Side => floor.side(self.r, stairs),
            Front => floor.front(self.r, stairs),
            Secret => floor.r1x2_secret(self.r),
        };
        self.add(&name, pos, rotation.then(rot), mirror);
    }

    fn room_2x2(
        &mut self,
        room_pos: Pos,
        rotation: Rotation,
        room_dir: Direction,
        door_dir: Direction,
        floor: Floor,
    ) {
        let mut east = 0;
        let mut south = 0;
        let mut rot = rotation;
        let mut mirror = Mirror::None;
        match (door_dir, room_dir) {
            (East, South) => east = -7,
            (East, North) => {
                east = -7;
                south = 6;
                mirror = Mirror::LeftRight;
            }
            (North, East) => {
                east = 1;
                south = 14;
                rot = rotation.then(Rotation::Ccw90);
            }
            (North, West) => {
                east = 7;
                south = 14;
                rot = rotation.then(Rotation::Ccw90);
                mirror = Mirror::LeftRight;
            }
            (South, West) => {
                east = 7;
                south = -8;
                rot = rotation.then(Rotation::Cw90);
            }
            (South, East) => {
                east = 1;
                south = -8;
                rot = rotation.then(Rotation::Cw90);
                mirror = Mirror::LeftRight;
            }
            (West, North) => {
                east = 15;
                south = 6;
                rot = rotation.then(Rotation::Cw180);
            }
            (West, South) => {
                east = 15;
                mirror = Mirror::FrontBack;
            }
            _ => {}
        }
        let pos = rel(
            rel(room_pos, rd(rotation, East), east),
            rd(rotation, South),
            south,
        );
        let name = floor.r2x2(self.r);
        self.add(&name, pos, rot, mirror);
    }
}

/// Fills the ground below the lowest layer with cobblestone after the pieces are placed.
pub fn after_place(level: &mut Level<'_, '_>, pieces: &[Piece], chunk_box: &BoundingBox) {
    let Some(first) = pieces.first() else {
        return;
    };
    let mut all = first.bbox;
    for p in pieces {
        all.encapsulate(&p.bbox);
    }
    let y_start = all.min_y;
    let cobble = states::state("minecraft:cobblestone");
    for x in chunk_box.min_x..=chunk_box.max_x {
        for z in chunk_box.min_z..=chunk_box.max_z {
            if states::is_air(level.get(x, y_start, z))
                || !all.is_inside(x, y_start, z)
                || !pieces.iter().any(|p| p.bbox.is_inside(x, y_start, z))
            {
                continue;
            }
            let mut y = y_start - 1;
            while y > level.min_y() {
                let s = level.get(x, y, z);
                if !states::is_air(s) && !is_liquid(s) {
                    break;
                }
                level.set(x, y, z, cobble);
                y -= 1;
            }
        }
    }
}

fn is_liquid(s: u32) -> bool {
    matches!(
        states::block_name(s),
        "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column"
    )
}

/// Finds the generation point of a woodland mansion.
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
            let grid = MansionGrid::new(&mut ctx.random);
            let mut placer = Placer {
                r: &mut ctx.random,
                out: Vec::new(),
                start_x: 0,
                start_y: 0,
            };
            placer.create(start, rot, &grid);
            for tp in placer.out {
                b.add(tp.into_piece("wmp"));
            }
        }),
    })
}
