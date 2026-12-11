use crate::math::string_hash;
use md5::{Digest, Md5};

const GOLDEN_RATIO_64: i64 = -7046029254386353131;
const SILVER_RATIO_64: i64 = 7640891576956012809;
const FLOAT_UNIT: f32 = 5.9604645E-8;
const DOUBLE_UNIT: f64 = 1.1102230246251565E-16;
const LEGACY_MASK: i64 = 281474976710655;
const LEGACY_MULT: i64 = 25214903917;

/// Mixes a 64 bit value with the Stafford variant 13 finalizer.
pub fn mix_stafford13(z: i64) -> i64 {
    let mut z = z as u64;
    z = (z ^ (z >> 30)).wrapping_mul(-4658895280553007687i64 as u64);
    z = (z ^ (z >> 27)).wrapping_mul(-7723592293110705685i64 as u64);
    (z ^ (z >> 31)) as i64
}

/// A 128 bit seed split in two halves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed128 {
    /// Low half.
    pub lo: i64,
    /// High half.
    pub hi: i64,
}

impl Seed128 {
    /// Xors both halves.
    pub fn xor(self, lo: i64, hi: i64) -> Self {
        Self {
            lo: self.lo ^ lo,
            hi: self.hi ^ hi,
        }
    }

    /// Applies the Stafford mixer to both halves.
    pub fn mixed(self) -> Self {
        Self {
            lo: mix_stafford13(self.lo),
            hi: mix_stafford13(self.hi),
        }
    }
}

/// Widens a 64 bit seed without mixing.
pub fn upgrade_seed_to_128_unmixed(seed: i64) -> Seed128 {
    let lo = seed ^ SILVER_RATIO_64;
    Seed128 {
        lo,
        hi: lo.wrapping_add(GOLDEN_RATIO_64),
    }
}

/// Widens a 64 bit seed and mixes it.
pub fn upgrade_seed_to_128(seed: i64) -> Seed128 {
    upgrade_seed_to_128_unmixed(seed).mixed()
}

/// Seed from the MD5 hash of a string.
pub fn seed_from_hash_of(name: &str) -> Seed128 {
    let d = Md5::digest(name.as_bytes());
    let lo = i64::from_be_bytes(d[0..8].try_into().expect("md5 half"));
    let hi = i64::from_be_bytes(d[8..16].try_into().expect("md5 half"));
    Seed128 { lo, hi }
}

/// Block position seed used by positional factories.
pub fn mth_get_seed(x: i32, y: i32, z: i32) -> i64 {
    let mut seed =
        (x.wrapping_mul(3129871) as i64) ^ (z as i64).wrapping_mul(116129781) ^ (y as i64);
    seed = seed
        .wrapping_mul(seed)
        .wrapping_mul(42317861)
        .wrapping_add(seed.wrapping_mul(11));
    seed >> 16
}

/// Common random number interface.
pub trait RandomSource {
    /// Forks a new generator.
    fn fork(&mut self) -> Random;
    /// Forks a positional factory.
    fn fork_positional(&mut self) -> PositionalRandomFactory;
    /// Reseeds the generator.
    fn set_seed(&mut self, seed: i64);
    /// Next 32 bit int.
    fn next_int(&mut self) -> i32;
    /// Next int below the bound.
    fn next_int_bound(&mut self, bound: i32) -> i32;
    /// Next 64 bit int.
    fn next_long(&mut self) -> i64;
    /// Next boolean.
    fn next_bool(&mut self) -> bool;
    /// Next float in zero to one.
    fn next_float(&mut self) -> f32;
    /// Next double in zero to one.
    fn next_double(&mut self) -> f64;
    /// Next gaussian value.
    fn next_gaussian(&mut self) -> f64;

    /// Discards a number of values.
    fn consume_count(&mut self, rounds: i32) {
        for _ in 0..rounds {
            self.next_int();
        }
    }

    /// Next int in an inclusive range.
    fn next_int_between_inclusive(&mut self, min: i32, max_inclusive: i32) -> i32 {
        self.next_int_bound(max_inclusive - min + 1) + min
    }

    /// Next int in a half open range.
    fn next_int_range(&mut self, origin: i32, bound: i32) -> i32 {
        origin + self.next_int_bound(bound - origin)
    }

    /// Triangular distribution.
    fn triangle(&mut self, mean: f64, spread: f64) -> f64 {
        let a = self.next_double();
        let b = self.next_double();
        mean + spread * (a - b)
    }
}

/// Polar gaussian generator state.
#[derive(Debug, Clone, Default)]
pub struct MarsagliaPolarGaussian {
    next_next: f64,
    have_next: bool,
}

impl MarsagliaPolarGaussian {
    /// Forgets the cached value.
    pub fn reset(&mut self) {
        self.have_next = false;
    }

    /// Next gaussian using the given double source.
    pub fn next_gaussian(&mut self, mut next_double: impl FnMut() -> f64) -> f64 {
        if self.have_next {
            self.have_next = false;
            return self.next_next;
        }
        let (mut x, mut y, mut r);
        loop {
            x = 2.0 * next_double() - 1.0;
            y = 2.0 * next_double() - 1.0;
            r = x * x + y * y;
            if !(r >= 1.0 || r == 0.0) {
                break;
            }
        }
        let m = (-2.0 * r.ln() / r).sqrt();
        self.next_next = y * m;
        self.have_next = true;
        x * m
    }
}

/// Xoroshiro128 plus plus core generator.
#[derive(Debug, Clone)]
pub struct Xoroshiro128PlusPlus {
    lo: i64,
    hi: i64,
}

impl Xoroshiro128PlusPlus {
    /// Creates from two seed halves.
    pub fn new(lo: i64, hi: i64) -> Self {
        if (lo | hi) == 0 {
            Self {
                lo: GOLDEN_RATIO_64,
                hi: SILVER_RATIO_64,
            }
        } else {
            Self { lo, hi }
        }
    }

    /// Next 64 bit value.
    pub fn next_long(&mut self) -> i64 {
        let s0 = self.lo;
        let mut s1 = self.hi;
        let result = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);
        s1 ^= s0;
        self.lo = s0.rotate_left(49) ^ s1 ^ (s1 << 21);
        self.hi = s1.rotate_left(28);
        result
    }
}

/// Vanilla xoroshiro random source.
#[derive(Debug, Clone)]
pub struct XoroshiroRandomSource {
    rng: Xoroshiro128PlusPlus,
    gauss: MarsagliaPolarGaussian,
}

impl XoroshiroRandomSource {
    /// Creates from a 64 bit seed.
    pub fn new(seed: i64) -> Self {
        let s = upgrade_seed_to_128(seed);
        Self::from_halves(s.lo, s.hi)
    }

    /// Creates from a 128 bit seed.
    pub fn from_seed128(seed: Seed128) -> Self {
        Self::from_halves(seed.lo, seed.hi)
    }

    /// Creates from two seed halves.
    pub fn from_halves(lo: i64, hi: i64) -> Self {
        Self {
            rng: Xoroshiro128PlusPlus::new(lo, hi),
            gauss: MarsagliaPolarGaussian::default(),
        }
    }

    fn next_bits(&mut self, bits: u32) -> i64 {
        ((self.rng.next_long() as u64) >> (64 - bits)) as i64
    }
}

impl RandomSource for XoroshiroRandomSource {
    fn fork(&mut self) -> Random {
        let lo = self.rng.next_long();
        let hi = self.rng.next_long();
        Random::Xoroshiro(Self::from_halves(lo, hi))
    }

    fn fork_positional(&mut self) -> PositionalRandomFactory {
        let lo = self.rng.next_long();
        let hi = self.rng.next_long();
        PositionalRandomFactory::Xoroshiro { lo, hi }
    }

    fn set_seed(&mut self, seed: i64) {
        let s = upgrade_seed_to_128(seed);
        self.rng = Xoroshiro128PlusPlus::new(s.lo, s.hi);
        self.gauss.reset();
    }

    fn next_int(&mut self) -> i32 {
        self.rng.next_long() as i32
    }

    fn next_int_bound(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "Bound must be positive");
        let bound_u = bound as u32 as u64;
        let mut bits = self.next_int() as u32 as u64;
        let mut mult = bits * bound_u;
        let mut frac = mult & 0xFFFF_FFFF;
        if frac < bound_u {
            let threshold = (!bound).wrapping_add(1) as u32 % bound as u32;
            let threshold = threshold as u64;
            while frac < threshold {
                bits = self.next_int() as u32 as u64;
                mult = bits * bound_u;
                frac = mult & 0xFFFF_FFFF;
            }
        }
        (mult >> 32) as i32
    }

    fn next_long(&mut self) -> i64 {
        self.rng.next_long()
    }

    fn next_bool(&mut self) -> bool {
        (self.rng.next_long() & 1) != 0
    }

    fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 * FLOAT_UNIT
    }

    fn next_double(&mut self) -> f64 {
        self.next_bits(53) as f64 * DOUBLE_UNIT
    }

    fn next_gaussian(&mut self) -> f64 {
        let mut g = std::mem::take(&mut self.gauss);
        let r = g.next_gaussian(|| self.next_double());
        self.gauss = g;
        r
    }

    fn consume_count(&mut self, rounds: i32) {
        for _ in 0..rounds {
            self.rng.next_long();
        }
    }
}

/// Vanilla linear congruential random source.
#[derive(Debug, Clone)]
pub struct LegacyRandomSource {
    seed: i64,
    gauss: MarsagliaPolarGaussian,
}

impl LegacyRandomSource {
    /// Creates from a seed.
    pub fn new(seed: i64) -> Self {
        Self {
            seed: (seed ^ LEGACY_MULT) & LEGACY_MASK,
            gauss: MarsagliaPolarGaussian::default(),
        }
    }

    /// Advances and returns the top bits.
    pub fn next(&mut self, bits: u32) -> i32 {
        let new = self.seed.wrapping_mul(LEGACY_MULT).wrapping_add(11) & LEGACY_MASK;
        self.seed = new;
        (new >> (48 - bits)) as i32
    }
}

fn bit_next_int_bound(bound: i32, mut next: impl FnMut(u32) -> i32) -> i32 {
    assert!(bound > 0, "Bound must be positive");
    if bound & (bound - 1) == 0 {
        return ((bound as i64 * next(31) as i64) >> 31) as i32;
    }
    loop {
        let sample = next(31);
        let modulo = sample % bound;
        if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
            return modulo;
        }
    }
}

fn bit_next_long(mut next: impl FnMut(u32) -> i32) -> i64 {
    let upper = next(32);
    let lower = next(32);
    ((upper as i64) << 32).wrapping_add(lower as i64)
}

fn bit_next_double(mut next: impl FnMut(u32) -> i32) -> f64 {
    let upper = next(26);
    let lower = next(27);
    let combined = ((upper as i64) << 27) + lower as i64;
    combined as f64 * DOUBLE_UNIT
}

impl RandomSource for LegacyRandomSource {
    fn fork(&mut self) -> Random {
        let s = self.next_long();
        Random::Legacy(Self::new(s))
    }

    fn fork_positional(&mut self) -> PositionalRandomFactory {
        PositionalRandomFactory::Legacy {
            seed: self.next_long(),
        }
    }

    fn set_seed(&mut self, seed: i64) {
        self.seed = (seed ^ LEGACY_MULT) & LEGACY_MASK;
        self.gauss.reset();
    }

    fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    fn next_int_bound(&mut self, bound: i32) -> i32 {
        bit_next_int_bound(bound, |b| self.next(b))
    }

    fn next_long(&mut self) -> i64 {
        bit_next_long(|b| self.next(b))
    }

    fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }

    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_UNIT
    }

    fn next_double(&mut self) -> f64 {
        bit_next_double(|b| self.next(b))
    }

    fn next_gaussian(&mut self) -> f64 {
        let mut g = std::mem::take(&mut self.gauss);
        let r = g.next_gaussian(|| self.next_double());
        self.gauss = g;
        r
    }
}

/// Either vanilla random source.
#[derive(Debug, Clone)]
pub enum Random {
    /// Xoroshiro based.
    Xoroshiro(XoroshiroRandomSource),
    /// Linear congruential.
    Legacy(LegacyRandomSource),
}

impl Random {
    /// New random of the requested kind.
    pub fn new(legacy: bool, seed: i64) -> Self {
        if legacy {
            Random::Legacy(LegacyRandomSource::new(seed))
        } else {
            Random::Xoroshiro(XoroshiroRandomSource::new(seed))
        }
    }
}

macro_rules! delegate {
    ($self:ident, $m:ident $(, $a:expr)*) => {
        match $self {
            Random::Xoroshiro(r) => r.$m($($a),*),
            Random::Legacy(r) => r.$m($($a),*),
        }
    };
}

impl RandomSource for Random {
    fn fork(&mut self) -> Random {
        delegate!(self, fork)
    }
    fn fork_positional(&mut self) -> PositionalRandomFactory {
        delegate!(self, fork_positional)
    }
    fn set_seed(&mut self, seed: i64) {
        delegate!(self, set_seed, seed)
    }
    fn next_int(&mut self) -> i32 {
        delegate!(self, next_int)
    }
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        delegate!(self, next_int_bound, bound)
    }
    fn next_long(&mut self) -> i64 {
        delegate!(self, next_long)
    }
    fn next_bool(&mut self) -> bool {
        delegate!(self, next_bool)
    }
    fn next_float(&mut self) -> f32 {
        delegate!(self, next_float)
    }
    fn next_double(&mut self) -> f64 {
        delegate!(self, next_double)
    }
    fn next_gaussian(&mut self) -> f64 {
        delegate!(self, next_gaussian)
    }
    fn consume_count(&mut self, rounds: i32) {
        delegate!(self, consume_count, rounds)
    }
}

/// Creates random sources keyed by position, name or seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionalRandomFactory {
    /// Xoroshiro factory.
    Xoroshiro {
        /// Low seed half.
        lo: i64,
        /// High seed half.
        hi: i64,
    },
    /// Legacy factory.
    Legacy {
        /// Factory seed.
        seed: i64,
    },
}

impl PositionalRandomFactory {
    /// Random source at a position.
    pub fn at(&self, x: i32, y: i32, z: i32) -> Random {
        let p = mth_get_seed(x, y, z);
        match *self {
            Self::Xoroshiro { lo, hi } => {
                Random::Xoroshiro(XoroshiroRandomSource::from_halves(p ^ lo, hi))
            }
            Self::Legacy { seed } => Random::Legacy(LegacyRandomSource::new(p ^ seed)),
        }
    }

    /// Random source derived from a name.
    pub fn from_hash_of(&self, name: &str) -> Random {
        match *self {
            Self::Xoroshiro { lo, hi } => Random::Xoroshiro(XoroshiroRandomSource::from_seed128(
                seed_from_hash_of(name).xor(lo, hi),
            )),
            Self::Legacy { seed } => {
                Random::Legacy(LegacyRandomSource::new((string_hash(name) as i64) ^ seed))
            }
        }
    }

    /// Random source derived from a seed.
    pub fn from_seed(&self, s: i64) -> Random {
        match *self {
            Self::Xoroshiro { lo, hi } => {
                Random::Xoroshiro(XoroshiroRandomSource::from_halves(s ^ lo, s ^ hi))
            }
            Self::Legacy { .. } => Random::Legacy(LegacyRandomSource::new(s)),
        }
    }
}

/// Random source with the world generation seeding helpers.
#[derive(Debug, Clone)]
pub struct WorldgenRandom {
    inner: Random,
    count: i32,
    gauss: MarsagliaPolarGaussian,
}

impl WorldgenRandom {
    /// Wraps a random source.
    pub fn new(inner: Random) -> Self {
        Self {
            inner,
            count: 0,
            gauss: MarsagliaPolarGaussian::default(),
        }
    }

    /// Number of values drawn so far.
    pub fn count(&self) -> i32 {
        self.count
    }

    /// Advances and returns the top bits.
    pub fn next(&mut self, bits: u32) -> i32 {
        self.count += 1;
        match &mut self.inner {
            Random::Legacy(l) => l.next(bits),
            Random::Xoroshiro(x) => ((x.next_long() as u64) >> (64 - bits)) as i32,
        }
    }

    /// Seeds for decoration of a chunk, returns the seed used.
    pub fn set_decoration_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) -> i64 {
        self.set_seed(seed);
        let x_scale = self.next_long() | 1;
        let z_scale = self.next_long() | 1;
        let result = (chunk_x as i64)
            .wrapping_mul(x_scale)
            .wrapping_add((chunk_z as i64).wrapping_mul(z_scale))
            ^ seed;
        self.set_seed(result);
        result
    }

    /// Seeds for a feature index in a generation step.
    pub fn set_feature_seed(&mut self, seed: i64, index: i32, step: i32) {
        let result = seed
            .wrapping_add(index as i64)
            .wrapping_add(10000i64.wrapping_mul(step as i64));
        self.set_seed(result);
    }

    /// Seeds for large features such as carvers.
    pub fn set_large_feature_seed(&mut self, seed: i64, chunk_x: i32, chunk_z: i32) {
        self.set_seed(seed);
        let x_scale = self.next_long();
        let z_scale = self.next_long();
        let result =
            (chunk_x as i64).wrapping_mul(x_scale) ^ (chunk_z as i64).wrapping_mul(z_scale) ^ seed;
        self.set_seed(result);
    }

    /// Seeds for structure placement with a salt.
    pub fn set_large_feature_with_salt(&mut self, seed: i64, x: i32, z: i32, salt: i32) {
        let result = (x as i64)
            .wrapping_mul(341873128712)
            .wrapping_add((z as i64).wrapping_mul(132897987541))
            .wrapping_add(seed)
            .wrapping_add(salt as i64);
        self.set_seed(result);
    }
}

impl RandomSource for WorldgenRandom {
    fn fork(&mut self) -> Random {
        self.inner.fork()
    }

    fn fork_positional(&mut self) -> PositionalRandomFactory {
        self.inner.fork_positional()
    }

    fn set_seed(&mut self, seed: i64) {
        self.inner.set_seed(seed);
    }

    fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    fn next_int_bound(&mut self, bound: i32) -> i32 {
        bit_next_int_bound(bound, |b| self.next(b))
    }

    fn next_long(&mut self) -> i64 {
        bit_next_long(|b| self.next(b))
    }

    fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }

    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_UNIT
    }

    fn next_double(&mut self) -> f64 {
        bit_next_double(|b| self.next(b))
    }

    fn next_gaussian(&mut self) -> f64 {
        let mut g = std::mem::take(&mut self.gauss);
        let r = g.next_gaussian(|| self.next_double());
        self.gauss = g;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_matches_java_util_random() {
        let mut r = LegacyRandomSource::new(0);
        assert_eq!(r.next_int(), -1155484576);
    }

    #[test]
    fn string_hash_matches_java() {
        assert_eq!(string_hash("hello"), 99162322);
    }
}
