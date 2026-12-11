use std::collections::HashMap;
use std::sync::OnceLock;

/// A built-in registry with entry names in protocol id order.
pub struct Registry {
    /// Registry id.
    pub key: &'static str,
    /// Entry names indexed by protocol id.
    pub names: &'static [&'static str],
    index: OnceLock<HashMap<&'static str, u32>>,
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

    /// Protocol id of a name, with or without the namespace.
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
