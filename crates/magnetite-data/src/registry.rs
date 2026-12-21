use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

// A fast hash of the names Magnetite looks up every tick.
#[derive(Default)]
struct NameHasher(u64);

impl NameHasher {
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for NameHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        for &b in rest {
            self.add(b.into());
        }
    }
}

/// A built-in registry with entry names in protocol id order.
pub struct Registry {
    /// Registry id.
    pub key: &'static str,
    /// Entry names indexed by protocol id.
    pub names: &'static [&'static str],
    index: OnceLock<HashMap<&'static str, u32, BuildHasherDefault<NameHasher>>>,
}

impl Registry {
    #[doc(hidden)]
    pub const fn new(key: &'static str, names: &'static [&'static str]) -> Self {
        Self {
            key,
            names,
            index: OnceLock::new(),
        }
    }

    /// Protocol id of a name.
    pub fn id(&self, name: &str) -> Option<u32> {
        let map = self.index.get_or_init(|| {
            self.names
                .iter()
                .enumerate()
                .map(|(i, n)| (*n, i as u32))
                .collect()
        });
        map.get(name).copied().or_else(|| {
            if name.contains(':') {
                None
            } else {
                map.get(format!("minecraft:{name}").as_str()).copied()
            }
        })
    }

    /// Name for a protocol id.
    pub fn name(&self, id: u32) -> Option<&'static str> {
        self.names.get(id as usize).copied()
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// True if empty.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}
