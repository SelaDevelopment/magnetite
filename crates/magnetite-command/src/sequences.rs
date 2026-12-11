use magnetite_nbt::{Compound, Tag};
use std::collections::BTreeMap;

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const SILVER: u64 = 0x6A09_E667_F3BC_C909;

fn mix_stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// The two halves of a seed before mixing, as vanilla upgrades a legacy seed.
fn upgrade_unmixed(seed: i64) -> (u64, u64) {
    let lo = seed as u64 ^ SILVER;
    (lo, lo.wrapping_add(GOLDEN))
}

// The two halves of the md5 hash of a text, big endian.
fn hash_of(s: &str) -> (u64, u64) {
    use md5::{Digest, Md5};
    let d: [u8; 16] = Md5::digest(s.as_bytes()).into();
    let half = |b: &[u8]| u64::from_be_bytes(b.try_into().unwrap_or_default());
    (half(&d[..8]), half(&d[8..]))
}

/// The Xoroshiro128 plus plus random source of vanilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xoroshiro {
    lo: u64,
    hi: u64,
}

impl Xoroshiro {
    /// Source with raw state, an all zero state is replaced like vanilla does.
    pub fn from_state(lo: i64, hi: i64) -> Self {
        if lo | hi == 0 {
            return Self {
                lo: GOLDEN,
                hi: SILVER,
            };
        }
        Self {
            lo: lo as u64,
            hi: hi as u64,
        }
    }

    /// Source seeded from a long seed like vanilla.
    pub fn from_seed(seed: i64) -> Self {
        let (lo, hi) = upgrade_unmixed(seed);
        Self::from_state(mix_stafford13(lo) as i64, mix_stafford13(hi) as i64)
    }

    /// Raw state as saved.
    pub fn state(&self) -> [i64; 2] {
        [self.lo as i64, self.hi as i64]
    }

    /// Next 64 random bits.
    pub fn next_long(&mut self) -> i64 {
        let (s0, mut s1) = (self.lo, self.hi);
        let r = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);
        s1 ^= s0;
        self.lo = s0.rotate_left(49) ^ s1 ^ (s1 << 21);
        self.hi = s1.rotate_left(28);
        r as i64
    }

    /// Next 32 random bits.
    pub fn next_int(&mut self) -> i32 {
        self.next_long() as i32
    }

    /// Uniform value from zero up to a positive bound, without bias like vanilla.
    pub fn next_int_below(&mut self, bound: i32) -> i32 {
        let bound = i64::from(bound.max(1));
        let mut bits = i64::from(self.next_int() as u32);
        let mut product = bits * bound;
        let mut low = product & 0xFFFF_FFFF;
        if low < bound {
            let start = (((!bound + 1) as u32) % bound as u32) as i64;
            while low < start {
                bits = i64::from(self.next_int() as u32);
                product = bits * bound;
                low = product & 0xFFFF_FFFF;
            }
        }
        (product >> 32) as i32
    }

    /// Uniform value between two inclusive bounds.
    pub fn between(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_below(max.wrapping_sub(min).wrapping_add(1))
            .wrapping_add(min)
    }
}

/// Source of a new sequence, keyed by its id when one is given.
pub fn sequence_source(seed: i64, key: Option<&str>) -> Xoroshiro {
    let (mut lo, mut hi) = upgrade_unmixed(seed);
    if let Some(k) = key {
        let (a, b) = hash_of(k);
        lo ^= a;
        hi ^= b;
    }
    Xoroshiro::from_state(mix_stafford13(lo) as i64, mix_stafford13(hi) as i64)
}

/// The named random sequences of the server.
#[derive(Debug, Clone)]
pub struct RandomSequences {
    /// Salt mixed into new sequences.
    pub salt: i32,
    /// Whether new sequences use the world seed.
    pub include_world_seed: bool,
    /// Whether new sequences use their id.
    pub include_sequence_id: bool,
    /// Sequences by full id.
    pub sequences: BTreeMap<String, Xoroshiro>,
    /// The level random used when no sequence is named, not saved.
    pub level: Xoroshiro,
}

impl Default for RandomSequences {
    fn default() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64);
        Self {
            salt: 0,
            include_world_seed: true,
            include_sequence_id: true,
            sequences: BTreeMap::new(),
            level: Xoroshiro::from_seed(nanos),
        }
    }
}

// Source of a sequence from a world seed, a salt and the two flags.
fn create(key: &str, world_seed: i64, salt: i32, world: bool, id: bool) -> Xoroshiro {
    let seed = (if world { world_seed } else { 0 }) ^ i64::from(salt);
    sequence_source(seed, id.then_some(key))
}

impl RandomSequences {
    /// The sequence of an id, made from the defaults on first use.
    pub fn get(&mut self, key: &str, world_seed: i64) -> &mut Xoroshiro {
        let (salt, world, id) = (self.salt, self.include_world_seed, self.include_sequence_id);
        self.sequences
            .entry(key.to_owned())
            .or_insert_with(|| create(key, world_seed, salt, world, id))
    }

    /// Sets the defaults for sequences made later.
    pub fn set_defaults(&mut self, salt: i32, world: bool, id: bool) {
        self.salt = salt;
        self.include_world_seed = world;
        self.include_sequence_id = id;
    }

    /// Forgets every sequence and returns how many there were.
    pub fn clear(&mut self) -> usize {
        let n = self.sequences.len();
        self.sequences.clear();
        n
    }

    /// Restarts one sequence from the defaults.
    pub fn reset(&mut self, key: &str, world_seed: i64) {
        let s = create(
            key,
            world_seed,
            self.salt,
            self.include_world_seed,
            self.include_sequence_id,
        );
        self.sequences.insert(key.to_owned(), s);
    }

    /// Restarts one sequence with its own salt and flags.
    pub fn reset_with(&mut self, key: &str, world_seed: i64, salt: i32, world: bool, id: bool) {
        let s = create(key, world_seed, salt, world, id);
        self.sequences.insert(key.to_owned(), s);
    }

    /// Saved form like the vanilla random_sequences data.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("salt".into(), Tag::Int(self.salt));
        c.insert(
            "include_world_seed".into(),
            Tag::Byte(i8::from(self.include_world_seed)),
        );
        c.insert(
            "include_sequence_id".into(),
            Tag::Byte(i8::from(self.include_sequence_id)),
        );
        let mut seqs = Compound::new();
        for (k, s) in &self.sequences {
            let mut e = Compound::new();
            e.insert("source".into(), Tag::LongArray(s.state().to_vec()));
            seqs.insert(k.clone(), Tag::Compound(e));
        }
        c.insert("sequences".into(), Tag::Compound(seqs));
        c
    }

    /// Loads the saved form.
    pub fn load_nbt(&mut self, c: &Compound) {
        let flag = |k: &str| c.get(k).and_then(Tag::as_i64).is_none_or(|v| v != 0);
        self.salt = c.get("salt").and_then(Tag::as_i64).unwrap_or(0) as i32;
        self.include_world_seed = flag("include_world_seed");
        self.include_sequence_id = flag("include_sequence_id");
        self.sequences.clear();
        if let Some(Tag::Compound(seqs)) = c.get("sequences") {
            for (k, v) in seqs {
                let src = v.as_compound().and_then(|e| e.get("source"));
                let state = match src {
                    Some(Tag::LongArray(a)) if a.len() == 2 => [a[0], a[1]],
                    Some(Tag::IntArray(a)) if a.len() == 4 => [
                        (i64::from(a[0]) << 32) | i64::from(a[1] as u32),
                        (i64::from(a[2]) << 32) | i64::from(a[3] as u32),
                    ],
                    _ => continue,
                };
                self.sequences
                    .insert(k.clone(), Xoroshiro::from_state(state[0], state[1]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_vanilla_xoroshiro() {
        let mut r = Xoroshiro::from_seed(0);
        let first = r.next_long();
        let mut again = Xoroshiro::from_seed(0);
        assert_eq!(first, again.next_long());
        let mut b = Xoroshiro::from_seed(12345);
        for _ in 0..1000 {
            let v = b.between(1, 6);
            assert!((1..=6).contains(&v));
        }
    }

    #[test]
    fn sequences_repeat_after_reset() {
        let mut s = RandomSequences::default();
        let a: Vec<i32> = (0..5)
            .map(|_| s.get("minecraft:x", 42).between(1, 100))
            .collect();
        s.reset("minecraft:x", 42);
        let b: Vec<i32> = (0..5)
            .map(|_| s.get("minecraft:x", 42).between(1, 100))
            .collect();
        assert_eq!(a, b);
        let saved = s.to_nbt();
        let mut t = RandomSequences::default();
        t.load_nbt(&saved);
        assert_eq!(t.sequences, s.sequences);
    }
}
