// Geometry helpers shared by all structure code.

use crate::random::RandomSource;

/// A block position.
pub type Pos = (i32, i32, i32);

/// Axis aligned box with inclusive bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoundingBox {
    /// Lowest x.
    pub min_x: i32,
    /// Lowest y.
    pub min_y: i32,
    /// Lowest z.
    pub min_z: i32,
    /// Highest x.
    pub max_x: i32,
    /// Highest y.
    pub max_y: i32,
    /// Highest z.
    pub max_z: i32,
}

impl BoundingBox {
    /// Box from bounds, swapping inverted ones like vanilla.
    pub fn new(x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> Self {
        Self {
            min_x: x0.min(x1),
            min_y: y0.min(y1),
            min_z: z0.min(z1),
            max_x: x0.max(x1),
            max_y: y0.max(y1),
            max_z: z0.max(z1),
        }
    }

    /// Box covering one block.
    pub fn of_pos(p: Pos) -> Self {
        Self::new(p.0, p.1, p.2, p.0, p.1, p.2)
    }

    /// Box spanning two corners.
    pub fn from_corners(a: Pos, b: Pos) -> Self {
        Self::new(a.0, a.1, a.2, b.0, b.1, b.2)
    }

    /// Box with an orientation like vanilla orientBox.
    #[allow(clippy::too_many_arguments)]
    pub fn orient(
        foot_x: i32,
        foot_y: i32,
        foot_z: i32,
        off_x: i32,
        off_y: i32,
        off_z: i32,
        width: i32,
        height: i32,
        depth: i32,
        dir: Direction,
    ) -> Self {
        match dir {
            Direction::North => Self::new(
                foot_x + off_x,
                foot_y + off_y,
                foot_z - depth + 1 + off_z,
                foot_x + width - 1 + off_x,
                foot_y + height - 1 + off_y,
                foot_z + off_z,
            ),
            Direction::West => Self::new(
                foot_x - depth + 1 + off_z,
                foot_y + off_y,
                foot_z + off_x,
                foot_x + off_z,
                foot_y + height - 1 + off_y,
                foot_z + width - 1 + off_x,
            ),
            Direction::East => Self::new(
                foot_x + off_z,
                foot_y + off_y,
                foot_z + off_x,
                foot_x + depth - 1 + off_z,
                foot_y + height - 1 + off_y,
                foot_z + width - 1 + off_x,
            ),
            _ => Self::new(
                foot_x + off_x,
                foot_y + off_y,
                foot_z + off_z,
                foot_x + width - 1 + off_x,
                foot_y + height - 1 + off_y,
                foot_z + depth - 1 + off_z,
            ),
        }
    }

    /// Box for a piece with a direction and local size.
    pub fn make(
        x: i32,
        y: i32,
        z: i32,
        dir: Direction,
        width: i32,
        height: i32,
        depth: i32,
    ) -> Self {
        if dir.is_z_axis() {
            Self::new(x, y, z, x + width - 1, y + height - 1, z + depth - 1)
        } else {
            Self::new(x, y, z, x + depth - 1, y + height - 1, z + width - 1)
        }
    }

    /// Moves the box in place.
    pub fn move_by(&mut self, dx: i32, dy: i32, dz: i32) {
        self.min_x += dx;
        self.min_y += dy;
        self.min_z += dz;
        self.max_x += dx;
        self.max_y += dy;
        self.max_z += dz;
    }

    /// Moved copy.
    pub fn moved(&self, dx: i32, dy: i32, dz: i32) -> Self {
        let mut b = *self;
        b.move_by(dx, dy, dz);
        b
    }

    /// Grows to include another box.
    pub fn encapsulate(&mut self, o: &BoundingBox) {
        self.min_x = self.min_x.min(o.min_x);
        self.min_y = self.min_y.min(o.min_y);
        self.min_z = self.min_z.min(o.min_z);
        self.max_x = self.max_x.max(o.max_x);
        self.max_y = self.max_y.max(o.max_y);
        self.max_z = self.max_z.max(o.max_z);
    }

    /// Grows to include a block.
    pub fn encapsulate_pos(&mut self, p: Pos) {
        self.encapsulate(&Self::of_pos(p));
    }

    /// Copy grown in every direction.
    pub fn inflated_by(&self, n: i32) -> Self {
        Self {
            min_x: self.min_x - n,
            min_y: self.min_y - n,
            min_z: self.min_z - n,
            max_x: self.max_x + n,
            max_y: self.max_y + n,
            max_z: self.max_z + n,
        }
    }

    /// True when the block is inside.
    pub fn is_inside(&self, x: i32, y: i32, z: i32) -> bool {
        x >= self.min_x
            && x <= self.max_x
            && z >= self.min_z
            && z <= self.max_z
            && y >= self.min_y
            && y <= self.max_y
    }

    /// True when the boxes overlap.
    pub fn intersects(&self, o: &BoundingBox) -> bool {
        self.max_x >= o.min_x
            && self.min_x <= o.max_x
            && self.max_z >= o.min_z
            && self.min_z <= o.max_z
            && self.max_y >= o.min_y
            && self.min_y <= o.max_y
    }

    /// True when the footprints overlap.
    pub fn intersects_xz(&self, min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> bool {
        self.max_x >= min_x && self.min_x <= max_x && self.max_z >= min_z && self.min_z <= max_z
    }

    /// Size along x.
    pub fn x_span(&self) -> i32 {
        self.max_x - self.min_x + 1
    }

    /// Size along y.
    pub fn y_span(&self) -> i32 {
        self.max_y - self.min_y + 1
    }

    /// Size along z.
    pub fn z_span(&self) -> i32 {
        self.max_z - self.min_z + 1
    }

    /// Center block like vanilla.
    pub fn center(&self) -> Pos {
        (
            self.min_x + (self.max_x - self.min_x + 1) / 2,
            self.min_y + (self.max_y - self.min_y + 1) / 2,
            self.min_z + (self.max_z - self.min_z + 1) / 2,
        )
    }
}

/// A block direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Negative y.
    Down,
    /// Positive y.
    Up,
    /// Negative z.
    North,
    /// Positive z.
    South,
    /// Negative x.
    West,
    /// Positive x.
    East,
}

impl Direction {
    /// All directions in vanilla order.
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];
    /// Horizontal directions in plane order.
    pub const HORIZONTAL: [Direction; 4] = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];

    /// Random horizontal direction.
    pub fn random_horizontal(r: &mut impl RandomSource) -> Direction {
        Self::HORIZONTAL[r.next_int_bound(4) as usize]
    }

    /// Step along x.
    pub fn step_x(self) -> i32 {
        match self {
            Direction::West => -1,
            Direction::East => 1,
            _ => 0,
        }
    }

    /// Step along y.
    pub fn step_y(self) -> i32 {
        match self {
            Direction::Down => -1,
            Direction::Up => 1,
            _ => 0,
        }
    }

    /// Step along z.
    pub fn step_z(self) -> i32 {
        match self {
            Direction::North => -1,
            Direction::South => 1,
            _ => 0,
        }
    }

    /// The opposite direction.
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }

    /// True for north and south.
    pub fn is_z_axis(self) -> bool {
        matches!(self, Direction::North | Direction::South)
    }

    /// True for horizontal directions.
    pub fn is_horizontal(self) -> bool {
        !matches!(self, Direction::Down | Direction::Up)
    }

    /// Clockwise horizontal neighbour.
    pub fn clockwise(self) -> Direction {
        match self {
            Direction::North => Direction::East,
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
            d => d,
        }
    }

    /// Counter clockwise horizontal neighbour.
    pub fn counter_clockwise(self) -> Direction {
        self.clockwise().clockwise().clockwise()
    }

    /// Value used by the 2D data, south is zero.
    pub fn data_2d(self) -> i32 {
        match self {
            Direction::South => 0,
            Direction::West => 1,
            Direction::North => 2,
            Direction::East => 3,
            _ => -1,
        }
    }

    /// Lower case name.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }

    /// Direction from its name.
    pub fn from_name(s: &str) -> Option<Direction> {
        Self::ALL.into_iter().find(|d| d.name() == s)
    }

    /// Rotates around the y axis.
    pub fn rotate(self, r: Rotation) -> Direction {
        match r {
            Rotation::None => self,
            Rotation::Cw90 => self.clockwise(),
            Rotation::Cw180 => {
                if self.is_horizontal() {
                    self.opposite()
                } else {
                    self
                }
            }
            Rotation::Ccw90 => self.counter_clockwise(),
        }
    }
}

/// A rotation around the y axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rotation {
    /// No rotation.
    None,
    /// Clockwise 90 degrees.
    Cw90,
    /// 180 degrees.
    Cw180,
    /// Counter clockwise 90 degrees.
    Ccw90,
}

impl Rotation {
    /// All rotations in vanilla order.
    pub const ALL: [Rotation; 4] = [
        Rotation::None,
        Rotation::Cw90,
        Rotation::Cw180,
        Rotation::Ccw90,
    ];

    /// Random rotation.
    pub fn random(r: &mut impl RandomSource) -> Rotation {
        Self::ALL[r.next_int_bound(4) as usize]
    }

    /// Shuffled copy of all rotations.
    pub fn shuffled(r: &mut impl RandomSource) -> [Rotation; 4] {
        let mut v = Self::ALL;
        shuffle(&mut v, r);
        v
    }

    /// Index in vanilla order.
    pub fn index(self) -> usize {
        match self {
            Rotation::None => 0,
            Rotation::Cw90 => 1,
            Rotation::Cw180 => 2,
            Rotation::Ccw90 => 3,
        }
    }

    /// Composition of two rotations.
    pub fn then(self, o: Rotation) -> Rotation {
        Self::ALL[(self.index() + o.index()) % 4]
    }

    /// Rotation from a name.
    pub fn from_name(s: &str) -> Option<Rotation> {
        match s {
            "none" => Some(Rotation::None),
            "clockwise_90" => Some(Rotation::Cw90),
            "180" | "clockwise_180" => Some(Rotation::Cw180),
            "counterclockwise_90" => Some(Rotation::Ccw90),
            _ => None,
        }
    }
}

/// A mirror mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mirror {
    /// No mirror.
    None,
    /// Mirror along z.
    LeftRight,
    /// Mirror along x.
    FrontBack,
}

/// In place shuffle like vanilla.
pub fn shuffle<T>(list: &mut [T], r: &mut impl RandomSource) {
    let mut i = list.len();
    while i > 1 {
        let swap_to = r.next_int_bound(i as i32) as usize;
        list.swap(i - 1, swap_to);
        i -= 1;
    }
}

/// Transforms a position like the structure template does.
pub fn transform(p: Pos, mirror: Mirror, rot: Rotation, pivot: Pos) -> Pos {
    let (mut x, y, mut z) = p;
    match mirror {
        Mirror::LeftRight => z = -z,
        Mirror::FrontBack => x = -x,
        Mirror::None => {}
    }
    let (px, pz) = (pivot.0, pivot.2);
    match rot {
        Rotation::Ccw90 => (px - pz + z, y, px + pz - x),
        Rotation::Cw90 => (px + pz - z, y, pz - px + x),
        Rotation::Cw180 => (px + px - x, y, pz + pz - z),
        Rotation::None => (x, y, z),
    }
}
