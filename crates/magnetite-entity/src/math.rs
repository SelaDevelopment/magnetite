use std::ops::{Add, Mul, Neg, Sub};
use std::sync::OnceLock;

/// Three part vector of doubles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    /// The zero vector.
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);

    /// New vector.
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// From an array.
    pub fn from_array(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    /// As an array.
    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    /// Squared length.
    pub fn length_sqr(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    pub fn length(self) -> f64 {
        self.length_sqr().sqrt()
    }

    /// Squared length on the horizontal plane.
    pub fn horizontal_distance_sqr(self) -> f64 {
        self.x * self.x + self.z * self.z
    }

    /// Unit vector.
    pub fn normalize(self) -> Self {
        let len = self.length();
        if len < 1.0e-5 {
            Self::ZERO
        } else {
            Self::new(self.x / len, self.y / len, self.z / len)
        }
    }

    /// Squared distance to another point.
    pub fn distance_sqr(self, o: Vec3) -> f64 {
        (self - o).length_sqr()
    }

    /// Dot product.
    pub fn dot(self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Component wise product.
    pub fn multiply(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(self.x * x, self.y * y, self.z * z)
    }

    /// Value on one axis.
    pub fn axis(self, a: Axis) -> f64 {
        match a {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }

    /// Copy with one axis replaced.
    pub fn with_axis(mut self, a: Axis, v: f64) -> Self {
        match a {
            Axis::X => self.x = v,
            Axis::Y => self.y = v,
            Axis::Z => self.z = v,
        }
        self
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, k: f64) -> Vec3 {
        Vec3::new(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

/// A coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// The two other axes.
    pub fn others(self) -> (Axis, Axis) {
        match self {
            Axis::X => (Axis::Y, Axis::Z),
            Axis::Y => (Axis::X, Axis::Z),
            Axis::Z => (Axis::X, Axis::Y),
        }
    }

    /// Order in which vanilla resolves movement.
    pub fn step_order(movement: Vec3) -> [Axis; 3] {
        if movement.x.abs() < movement.z.abs() {
            [Axis::Y, Axis::Z, Axis::X]
        } else {
            [Axis::Y, Axis::X, Axis::Z]
        }
    }
}

/// Axis aligned box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

impl Aabb {
    /// Box from two corners.
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// Box of an entity standing at a position.
    pub fn of_entity(pos: Vec3, width: f32, height: f32) -> Self {
        let w = width as f64 / 2.0;
        let h = height as f64;
        Self::new(
            Vec3::new(pos.x - w, pos.y, pos.z - w),
            Vec3::new(pos.x + w, pos.y + h, pos.z + w),
        )
    }

    /// Minimum on an axis.
    pub fn min(&self, a: Axis) -> f64 {
        self.min.axis(a)
    }

    /// Maximum on an axis.
    pub fn max(&self, a: Axis) -> f64 {
        self.max.axis(a)
    }

    /// Shifted box.
    pub fn move_by(&self, d: Vec3) -> Self {
        Self::new(self.min + d, self.max + d)
    }

    /// True when a point lies in the box or on its lower sides.
    pub fn contains(&self, p: Vec3) -> bool {
        let inside = |v: f64, low: f64, high: f64| v >= low && v < high;
        inside(p.x, self.min.x, self.max.x)
            && inside(p.y, self.min.y, self.max.y)
            && inside(p.z, self.min.z, self.max.z)
    }

    /// Box grown toward a direction.
    pub fn expand_towards(&self, d: Vec3) -> Self {
        let mut b = *self;
        for a in [Axis::X, Axis::Y, Axis::Z] {
            let v = d.axis(a);
            if v < 0.0 {
                b.min = b.min.with_axis(a, b.min.axis(a) + v);
            } else if v > 0.0 {
                b.max = b.max.with_axis(a, b.max.axis(a) + v);
            }
        }
        b
    }

    /// Box grown on every side.
    pub fn inflate(&self, x: f64, y: f64, z: f64) -> Self {
        Self::new(self.min - Vec3::new(x, y, z), self.max + Vec3::new(x, y, z))
    }

    /// Box shrunk on every side.
    pub fn deflate(&self, v: f64) -> Self {
        self.inflate(-v, -v, -v)
    }

    /// True if the boxes overlap with positive volume.
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x
            && self.max.x > o.min.x
            && self.min.y < o.max.y
            && self.max.y > o.min.y
            && self.min.z < o.max.z
            && self.max.z > o.min.z
    }

    /// Squared distance from a point to the box.
    pub fn distance_sqr(&self, p: Vec3) -> f64 {
        let dx = (self.min.x - p.x).max(p.x - self.max.x).max(0.0);
        let dy = (self.min.y - p.y).max(p.y - self.max.y).max(0.0);
        let dz = (self.min.z - p.z).max(p.z - self.max.z).max(0.0);
        dx * dx + dy * dy + dz * dz
    }
}

/// Vanilla random source.
#[derive(Debug, Clone)]
pub struct Rng {
    // The legacy seed in s0.
    s0: u64,
    s1: u64,
    legacy: bool,
    // Second value of the polar gaussian method.
    gauss: Option<f64>,
}

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const SILVER: u64 = 0x6A09_E667_F3BC_C909;
const LEGACY_MULT: u64 = 0x5_DEEC_E66D;
const LEGACY_MASK: u64 = (1 << 48) - 1;
const FLOAT_UNIT: f32 = 5.960_464_5E-8;
const DOUBLE_UNIT: f64 = 1.110_223_024_625_156_5E-16;

fn stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Rng {
    /// Legacy random source of a seed.
    pub fn new(seed: u64) -> Self {
        Self {
            s0: (seed ^ LEGACY_MULT) & LEGACY_MASK,
            s1: 0,
            legacy: true,
            gauss: None,
        }
    }

    /// Xoroshiro random source of a seed.
    pub fn xoroshiro(seed: i64) -> Self {
        let lo = seed as u64 ^ SILVER;
        Self::from_state(stafford13(lo), stafford13(lo.wrapping_add(GOLDEN)))
    }

    /// Xoroshiro random source with a raw state.
    pub fn from_state(s0: u64, s1: u64) -> Self {
        let (s0, s1) = if s0 | s1 == 0 {
            (GOLDEN, SILVER)
        } else {
            (s0, s1)
        };
        Self {
            s0,
            s1,
            legacy: false,
            gauss: None,
        }
    }

    /// Raw Xoroshiro state.
    pub fn state(&self) -> (u64, u64) {
        (self.s0, self.s1)
    }

    // The top bits of the next legacy step.
    fn next_bits(&mut self, bits: u32) -> i32 {
        self.s0 = self.s0.wrapping_mul(LEGACY_MULT).wrapping_add(11) & LEGACY_MASK;
        ((self.s0 as i64) >> (48 - bits)) as i32
    }

    fn xoro_long(&mut self) -> u64 {
        let (s0, mut s1) = (self.s0, self.s1);
        let r = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);
        s1 ^= s0;
        self.s0 = s0.rotate_left(49) ^ s1 ^ (s1 << 21);
        self.s1 = s1.rotate_left(28);
        r
    }

    /// Random long.
    pub fn next_long(&mut self) -> i64 {
        if self.legacy {
            let hi = i64::from(self.next_bits(32));
            let lo = i64::from(self.next_bits(32));
            (hi << 32).wrapping_add(lo)
        } else {
            self.xoro_long() as i64
        }
    }

    /// Random int without a bound.
    pub fn next_int_any(&mut self) -> i32 {
        if self.legacy {
            self.next_bits(32)
        } else {
            self.xoro_long() as i32
        }
    }

    /// Integer from zero up to but not including the bound.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if self.legacy {
            if bound & (bound - 1) == 0 {
                return ((i64::from(bound) * i64::from(self.next_bits(31))) >> 31) as i32;
            }
            loop {
                let bits = self.next_bits(31);
                let val = bits % bound;
                if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                    return val;
                }
            }
        }
        let b = i64::from(bound);
        let mut m = i64::from(self.xoro_long() as u32) * b;
        if (m & 0xFFFF_FFFF) < b {
            let start = i64::from((!bound).wrapping_add(1) as u32 % bound as u32);
            while (m & 0xFFFF_FFFF) < start {
                m = i64::from(self.xoro_long() as u32) * b;
            }
        }
        (m >> 32) as i32
    }

    /// Integer in an inclusive range.
    pub fn int_between(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            min
        } else {
            self.next_int(max - min + 1) + min
        }
    }

    /// Float from zero up to one.
    pub fn next_float(&mut self) -> f32 {
        if self.legacy {
            self.next_bits(24) as f32 * FLOAT_UNIT
        } else {
            (self.xoro_long() >> 40) as f32 * FLOAT_UNIT
        }
    }

    /// Double from zero up to one.
    pub fn next_double(&mut self) -> f64 {
        if self.legacy {
            let hi = i64::from(self.next_bits(26));
            let lo = i64::from(self.next_bits(27));
            ((hi << 27) + lo) as f64 * DOUBLE_UNIT
        } else {
            (self.xoro_long() >> 11) as f64 * DOUBLE_UNIT
        }
    }

    /// Fair coin.
    pub fn next_bool(&mut self) -> bool {
        if self.legacy {
            self.next_bits(1) != 0
        } else {
            self.xoro_long() & 1 != 0
        }
    }

    /// Normal distribution with mean zero and deviation one.
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.gauss.take() {
            return g;
        }
        loop {
            let x = 2.0 * self.next_double() - 1.0;
            let y = 2.0 * self.next_double() - 1.0;
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                let m = (-2.0 * r.ln() / r).sqrt();
                self.gauss = Some(y * m);
                return x * m;
            }
        }
    }

    /// Triangular distribution around a mode.
    pub fn triangle(&mut self, mode: f64, deviation: f64) -> f64 {
        mode + deviation * (self.next_double() - self.next_double())
    }
}

/// Vanilla math helpers with the same rounding as the game.
pub mod mth {
    use super::OnceLock;

    /// Degrees to radians as a float.
    pub const DEG_TO_RAD: f32 = 0.017_453_292;
    /// Degrees per radian.
    pub const RAD_TO_DEG: f32 = 57.295_776;

    const SIN_SCALE: f64 = 10430.378350470453;

    fn table() -> &'static [f32] {
        static T: OnceLock<Vec<f32>> = OnceLock::new();
        T.get_or_init(|| {
            let mut t: Vec<f32> = (0..65536)
                .map(|i| (i as f64 / SIN_SCALE).sin() as f32)
                .collect();
            // Vanilla pins the quarter turns to exact values.
            t[0] = 0.0;
            t[16384] = 1.0;
            t[32768] = 0.0;
            t[49152] = -1.0;
            t
        })
    }

    /// Table sine.
    pub fn sin(v: f64) -> f32 {
        if v >= 0.0 {
            table()[((v * SIN_SCALE + 0.5) as i64 & 65535) as usize]
        } else {
            -table()[((-v * SIN_SCALE + 0.5) as i64 & 65535) as usize]
        }
    }

    /// Table cosine.
    pub fn cos(v: f64) -> f32 {
        table()[((v.abs() * SIN_SCALE + 16384.0 + 0.5) as i64 & 65535) as usize]
    }

    /// A value held between two bounds that may cross.
    pub fn clamp<T: PartialOrd>(v: T, min: T, max: T) -> T {
        let v = if v > max { max } else { v };
        if v < min { min } else { v }
    }

    /// Angle wrapped into the half open range around zero.
    pub fn wrap_degrees(angle: f32) -> f32 {
        let mut a = angle % 360.0;
        if a >= 180.0 {
            a -= 360.0;
        }
        if a < -180.0 {
            a += 360.0;
        }
        a
    }

    /// Signed shortest turn between two angles.
    pub fn degrees_difference(from: f32, to: f32) -> f32 {
        wrap_degrees(to - from)
    }

    /// Keeps an angle within a maximum turn of a target.
    pub fn rotate_if_necessary(base: f32, target: f32, max: f32) -> f32 {
        let delta = degrees_difference(base, target).clamp(-max.max(0.0), max.max(0.0));
        target - delta
    }

    /// Turns toward a target angle by at most a step.
    pub fn rotate_towards(from: f32, to: f32, max: f32) -> f32 {
        from + degrees_difference(from, to).clamp(-max.max(0.0), max.max(0.0))
    }

    /// True if two doubles are equal within vanilla tolerance.
    pub fn equal(a: f64, b: f64) -> bool {
        (b - a).abs() < 1.0e-5
    }

    /// Look direction of a yaw and pitch.
    pub fn view_vector(yaw: f32, pitch: f32) -> super::Vec3 {
        let f = (pitch * DEG_TO_RAD) as f64;
        let g = (-yaw * DEG_TO_RAD) as f64;
        let (h, i) = (cos(g) as f64, sin(g) as f64);
        let (j, k) = (cos(f) as f64, sin(f) as f64);
        super::Vec3::new(i * j, -k, h * j)
    }

    /// Direction of a throw whose height follows a pitch turned by some degrees.
    pub fn throw_vector(yaw: f32, pitch: f32, turn: f32) -> super::Vec3 {
        let [y, p, t] = [yaw, pitch, pitch + turn].map(|v| f64::from(v * DEG_TO_RAD));
        let side = -sin(y) * cos(p);
        let ahead = cos(y) * cos(p);
        super::Vec3::new(f64::from(side), f64::from(-sin(t)), f64::from(ahead))
    }

    /// Floor to an integer.
    pub fn floor(v: f64) -> i32 {
        v.floor() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_held_between_any_bounds() {
        assert_eq!([-1, 3, 9].map(|v| mth::clamp(v, 0, 5)), [0, 3, 5]);
        assert_eq!(mth::clamp(3, 0, -5), 0);
        assert_eq!(mth::clamp(3.0, 2.0, f64::NEG_INFINITY), 2.0);
        assert_eq!(mth::clamp(f32::INFINITY, 0.0, 1.0), 1.0);
        assert_eq!(mth::clamp(7.0, f64::NAN, f64::NAN), 7.0);
        assert!(mth::clamp(f64::NAN, 0.0, 1.0).is_nan());
    }

    #[test]
    fn rng_ranges() {
        let mut r = Rng::new(7);
        for _ in 0..1000 {
            let f = r.next_float();
            assert!((0.0..1.0).contains(&f));
            let i = r.next_int(10);
            assert!((0..10).contains(&i));
            assert!((3..=5).contains(&r.int_between(3, 5)));
        }
    }

    #[test]
    fn table_trig() {
        assert!((mth::sin(std::f64::consts::FRAC_PI_2) - 1.0).abs() < 1e-4);
        assert!((mth::cos(0.0) - 1.0).abs() < 1e-6);
        // Rounded lookups hit the exact quarter turns and mirror around zero like 26.4.
        assert_eq!(mth::sin(std::f64::consts::PI), 0.0);
        assert_eq!(mth::cos(std::f64::consts::FRAC_PI_2), 0.0);
        assert_eq!(mth::sin(-0.3), -mth::sin(0.3));
        assert_eq!(mth::cos(-0.3), mth::cos(0.3));
        assert_eq!(mth::wrap_degrees(190.0), -170.0);
        assert_eq!(mth::rotate_towards(0.0, 90.0, 10.0), 10.0);
    }

    #[test]
    fn boxes() {
        let a = Aabb::of_entity(Vec3::ZERO, 1.0, 1.0);
        assert!(a.intersects(&a.move_by(Vec3::new(0.5, 0.0, 0.0))));
        assert!(!a.intersects(&a.move_by(Vec3::new(1.0, 0.0, 0.0))));
        let e = a.expand_towards(Vec3::new(-2.0, 1.0, 0.0));
        assert_eq!(e.min.x, -2.5);
        assert_eq!(e.max.y, 2.0);
    }
}
