// Block positions, directions and small helpers shared by the feature code.

use crate::random::RandomSource;

/// A block position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Shorthand constructor.
pub const fn p(x: i32, y: i32, z: i32) -> Pos {
    Pos { x, y, z }
}

impl Pos {
    /// Offset by deltas.
    pub fn off(self, dx: i32, dy: i32, dz: i32) -> Pos {
        p(self.x + dx, self.y + dy, self.z + dz)
    }
    /// One block up.
    pub fn above(self) -> Pos {
        self.off(0, 1, 0)
    }
    /// One block down.
    pub fn below(self) -> Pos {
        self.off(0, -1, 0)
    }
    /// Up by n blocks.
    pub fn above_n(self, n: i32) -> Pos {
        self.off(0, n, 0)
    }
    /// Down by n blocks.
    pub fn below_n(self, n: i32) -> Pos {
        self.off(0, -n, 0)
    }
    /// Same column at another y.
    pub fn at_y(self, y: i32) -> Pos {
        p(self.x, y, self.z)
    }
    /// One step in a direction.
    pub fn rel(self, d: Dir) -> Pos {
        let (dx, dy, dz) = d.step();
        self.off(dx, dy, dz)
    }
    /// Steps in a direction.
    pub fn rel_n(self, d: Dir, n: i32) -> Pos {
        let (dx, dy, dz) = d.step();
        self.off(dx * n, dy * n, dz * n)
    }
    /// Sum with another position.
    pub fn plus(self, o: Pos) -> Pos {
        self.off(o.x, o.y, o.z)
    }
    pub fn chunk_x(self) -> i32 {
        self.x >> 4
    }
    pub fn chunk_z(self) -> i32 {
        self.z >> 4
    }
    /// Squared distance to a position.
    pub fn dist_sqr(self, o: Pos) -> f64 {
        let (dx, dy, dz) = (
            (self.x - o.x) as f64,
            (self.y - o.y) as f64,
            (self.z - o.z) as f64,
        );
        dx * dx + dy * dy + dz * dz
    }
    /// Manhattan distance.
    pub fn manhattan(self, o: Pos) -> i32 {
        (self.x - o.x).abs() + (self.y - o.y).abs() + (self.z - o.z).abs()
    }
}

/// A block direction in vanilla order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// All directions in vanilla order.
pub const DIRS: [Dir; 6] = [
    Dir::Down,
    Dir::Up,
    Dir::North,
    Dir::South,
    Dir::West,
    Dir::East,
];
/// Horizontal directions in plane order.
pub const HORIZONTAL: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];

impl Dir {
    /// Unit step.
    pub fn step(self) -> (i32, i32, i32) {
        match self {
            Dir::Down => (0, -1, 0),
            Dir::Up => (0, 1, 0),
            Dir::North => (0, 0, -1),
            Dir::South => (0, 0, 1),
            Dir::West => (-1, 0, 0),
            Dir::East => (1, 0, 0),
        }
    }
    /// Opposite direction.
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }
    /// Lowercase name.
    pub fn name(self) -> &'static str {
        match self {
            Dir::Down => "down",
            Dir::Up => "up",
            Dir::North => "north",
            Dir::South => "south",
            Dir::West => "west",
            Dir::East => "east",
        }
    }
    /// Parses a lowercase name.
    pub fn parse(s: &str) -> Option<Dir> {
        DIRS.iter().copied().find(|d| d.name() == s)
    }
    /// Axis name.
    pub fn axis(self) -> &'static str {
        match self {
            Dir::Down | Dir::Up => "y",
            Dir::North | Dir::South => "z",
            Dir::West | Dir::East => "x",
        }
    }
    /// True for the four horizontal directions.
    pub fn is_horizontal(self) -> bool {
        !matches!(self, Dir::Down | Dir::Up)
    }
    /// Clockwise rotation around y.
    pub fn clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            d => d,
        }
    }
    /// Counter clockwise rotation around y.
    pub fn counter_clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::West,
            Dir::West => Dir::South,
            Dir::South => Dir::East,
            Dir::East => Dir::North,
            d => d,
        }
    }
    /// Random direction.
    pub fn random<R: RandomSource>(r: &mut R) -> Dir {
        DIRS[r.next_int_bound(6) as usize]
    }
    /// Random horizontal direction.
    pub fn random_horizontal<R: RandomSource>(r: &mut R) -> Dir {
        HORIZONTAL[r.next_int_bound(4) as usize]
    }
}

/// Shuffles a slice like the vanilla Util shuffle.
pub fn shuffle<T, R: RandomSource>(list: &mut [T], r: &mut R) {
    let mut i = list.len();
    while i > 1 {
        let j = r.next_int_bound(i as i32) as usize;
        list.swap(i - 1, j);
        i -= 1;
    }
}

/// Random int between two inclusive bounds.
pub fn between<R: RandomSource>(r: &mut R, min: i32, max: i32) -> i32 {
    r.next_int_bound(max - min + 1) + min
}

/// Mth next int which tolerates an empty range.
pub fn next_int<R: RandomSource>(r: &mut R, min: i32, max: i32) -> i32 {
    if min >= max {
        min
    } else {
        r.next_int_bound(max - min + 1) + min
    }
}

/// Random float between min and max exclusive.
pub fn between_f<R: RandomSource>(r: &mut R, min: f32, max: f32) -> f32 {
    r.next_float() * (max - min) + min
}

/// Normal distributed float.
pub fn normal<R: RandomSource>(r: &mut R, mean: f32, dev: f32) -> f32 {
    mean + r.next_gaussian() as f32 * dev
}

/// Vanilla table sine.
pub fn sin(x: f64) -> f32 {
    sin_table()[((x * 10430.378350470453) as i64 & 65535) as usize]
}

/// Vanilla table cosine.
pub fn cos(x: f64) -> f32 {
    sin_table()[((x * 10430.378350470453 + 16384.0) as i64 & 65535) as usize]
}

fn sin_table() -> &'static [f32] {
    static T: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        (0..65536)
            .map(|i| (i as f64 / 10430.378350470453).sin() as f32)
            .collect()
    })
}

/// Positions of a box in vanilla betweenClosed order, x fastest then y then z.
pub fn between_closed(a: Pos, b: Pos) -> Vec<Pos> {
    let (w, h, d) = (b.x - a.x + 1, b.y - a.y + 1, b.z - a.z + 1);
    let mut out = Vec::with_capacity((w.max(0) * h.max(0) * d.max(0)) as usize);
    for z in 0..d {
        for y in 0..h {
            for x in 0..w {
                out.push(p(a.x + x, a.y + y, a.z + z));
            }
        }
    }
    out
}
