// Biome ids and names, vanilla first so network ids stay valid, then data pack biomes.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

/// A data pack biome with its JSON and the network NBT clients get.
#[derive(Debug)]
pub struct Custom {
    /// Registry key.
    pub key: &'static str,
    /// The biome as data pack JSON.
    pub json: Value,
    /// Network NBT for the registry sync.
    pub nbt: Vec<u8>,
}

struct Snapshot {
    generation: u64,
    vanilla: usize,
    names: Vec<&'static str>,
    index: HashMap<&'static str, u32>,
    custom: Vec<&'static Custom>,
    // Network NBT of vanilla biomes a data pack replaced.
    replaced: HashMap<&'static str, &'static [u8]>,
}

static SNAP: AtomicPtr<Snapshot> = AtomicPtr::new(std::ptr::null_mut());
static WRITE: Mutex<()> = Mutex::new(());

fn vanilla() -> Snapshot {
    let names: Vec<&'static str> = crate::network::registry("minecraft:worldgen/biome")
        .map(|r| r.entries.iter().map(|e| e.id.as_str()).collect())
        .unwrap_or_default();
    let index = names
        .iter()
        .enumerate()
        .map(|(i, n)| (*n, i as u32))
        .collect();
    Snapshot {
        generation: 0,
        vanilla: names.len(),
        names,
        index,
        custom: Vec::new(),
        replaced: HashMap::new(),
    }
}

fn snap() -> &'static Snapshot {
    let p = SNAP.load(Ordering::Acquire);
    if !p.is_null() {
        // Safe because snapshots are leaked boxes that are never freed.
        return unsafe { &*p };
    }
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let p = SNAP.load(Ordering::Acquire);
    if !p.is_null() {
        // Safe because snapshots are leaked boxes that are never freed.
        return unsafe { &*p };
    }
    let s: &'static Snapshot = Box::leak(Box::new(vanilla()));
    SNAP.store(s as *const Snapshot as *mut Snapshot, Ordering::Release);
    s
}

/// A biome key with the minecraft namespace added when it has none.
pub fn full(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// Data path of a biome file, with keys outside minecraft named like the data pack overlay.
pub fn data_path(name: &str) -> String {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    format!("worldgen/biome/{short}.json")
}

/// Number of biomes, vanilla and data pack ones.
pub fn count() -> usize {
    snap().names.len()
}

/// Number of vanilla biomes.
pub fn vanilla_count() -> usize {
    snap().vanilla
}

/// Network id of a biome by key, the minecraft namespace assumed when missing.
pub fn id_of(name: &str) -> Option<u32> {
    let s = snap();
    s.index.get(name).copied().or_else(|| {
        if name.contains(':') {
            return None;
        }
        s.index.get(full(name).as_str()).copied()
    })
}

/// Key of a biome id.
pub fn name_of(id: u32) -> Option<&'static str> {
    snap().names.get(id as usize).copied()
}

/// Every biome key in id order.
pub fn names() -> &'static [&'static str] {
    &snap().names
}

/// The data pack biome of an id, none for vanilla ids.
pub fn custom(id: u32) -> Option<&'static Custom> {
    let s = snap();
    s.custom.get((id as usize).checked_sub(s.vanilla)?).copied()
}

/// The JSON of a biome, from the data files for vanilla ids.
pub fn json(id: u32) -> Option<Value> {
    if let Some(c) = custom(id) {
        return Some(c.json.clone());
    }
    crate::files::data_json(&data_path(name_of(id)?))
}

/// The JSON of a biome by key.
pub fn json_named(name: &str) -> Option<Value> {
    json(id_of(name)?)
}

/// Data pack biomes in id order with their network NBT.
pub fn custom_entries() -> Vec<(&'static str, &'static [u8])> {
    snap()
        .custom
        .iter()
        .map(|c| (c.key, c.nbt.as_slice()))
        .collect()
}

/// Changes whenever a biome was added.
pub fn generation() -> u64 {
    snap().generation
}

/// Network NBT of a vanilla biome a data pack replaced, which clients then need.
pub fn replaced_nbt(key: &str) -> Option<&'static [u8]> {
    snap().replaced.get(key).copied()
}

// Publishes a changed copy of the registry under the write lock.
fn update(change: impl FnOnce(&Snapshot, &mut Snapshot) -> u32) -> u32 {
    snap();
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    // Safe because the pointer was set above and snapshots are never freed.
    let old = unsafe { &*SNAP.load(Ordering::Acquire) };
    let mut new = Snapshot {
        generation: old.generation + 1,
        vanilla: old.vanilla,
        names: old.names.clone(),
        index: old.index.clone(),
        custom: old.custom.clone(),
        replaced: old.replaced.clone(),
    };
    let id = change(old, &mut new);
    if new.generation != old.generation {
        let s: &'static Snapshot = Box::leak(Box::new(new));
        SNAP.store(s as *const Snapshot as *mut Snapshot, Ordering::Release);
    }
    id
}

/// Adds a data pack biome after the others and returns its id. A known key keeps its id.
pub fn add(key: &str, json: Value, nbt: Vec<u8>) -> u32 {
    update(|old, new| {
        if let Some(&i) = old.index.get(key) {
            new.generation = old.generation;
            return i;
        }
        let c: &'static Custom = Box::leak(Box::new(Custom {
            key: Box::leak(key.to_owned().into_boxed_str()),
            json,
            nbt,
        }));
        let id = new.names.len() as u32;
        new.names.push(c.key);
        new.index.insert(c.key, id);
        new.custom.push(c);
        id
    })
}

/// Marks a vanilla biome as replaced by a data pack, returning its id, none if not vanilla.
pub fn replace_vanilla(key: &str, nbt: Vec<u8>) -> Option<u32> {
    let id = update(|old, new| match old.index.get(key) {
        Some(&i) if (i as usize) < old.vanilla => {
            let k = old.names[i as usize];
            new.replaced.insert(k, Box::leak(nbt.into_boxed_slice()));
            i
        }
        _ => {
            new.generation = old.generation;
            u32::MAX
        }
    });
    (id != u32::MAX).then_some(id)
}

/// Applies one environment attribute entry to a flag below it, like vanilla.
pub fn apply_flag(entry: Option<&Value>, below: bool) -> bool {
    let Some(e) = entry else {
        return below;
    };
    if let Some(b) = e.as_bool() {
        return b;
    }
    let Some(arg) = e.get("argument").and_then(Value::as_bool) else {
        return below;
    };
    let op = e
        .get("modifier")
        .and_then(Value::as_str)
        .unwrap_or("override");
    match op.strip_prefix("minecraft:").unwrap_or(op) {
        "and" => arg && below,
        "nand" => !arg || !below,
        "or" => arg || below,
        "nor" => !arg && !below,
        "xor" => arg ^ below,
        "xnor" => arg == below,
        _ => arg,
    }
}

/// A value built from the biome registry, built again after biomes are added.
pub struct Table<T>(AtomicPtr<(u64, T)>);

impl<T> Table<T> {
    /// An empty table.
    pub const fn new() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + Sync> Table<T> {
    /// The value for the current biomes, built on first use and after each added biome.
    pub fn get(&'static self, build: impl FnOnce() -> T) -> &'static T {
        let g = generation();
        let p = self.0.load(Ordering::Acquire);
        if !p.is_null() {
            // Safe because entries are leaked boxes that are never freed.
            let e = unsafe { &*p };
            if e.0 == g {
                return &e.1;
            }
        }
        let e: &'static (u64, T) = Box::leak(Box::new((g, build())));
        self.0
            .store(e as *const (u64, T) as *mut (u64, T), Ordering::Release);
        &e.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_ids_and_custom_biomes() {
        let plains = id_of("minecraft:plains").unwrap();
        assert_eq!(id_of("plains"), Some(plains));
        assert_eq!(name_of(plains), Some("minecraft:plains"));
        assert!(vanilla_count() > 60);
        assert!(json(plains).unwrap().get("temperature").is_some());
        let before = generation();
        let id = add(
            "biomes_test:glade",
            serde_json::json!({"temperature": 0.3}),
            vec![10, 0],
        );
        assert!(id as usize >= vanilla_count());
        assert!(generation() > before);
        assert_eq!(add("biomes_test:glade", Value::Null, Vec::new()), id);
        assert_eq!(name_of(id), Some("biomes_test:glade"));
        assert_eq!(json(id).unwrap()["temperature"], 0.3);
        assert!(count() > id as usize);
        assert!(
            custom_entries()
                .iter()
                .any(|(k, n)| *k == "biomes_test:glade" && *n == [10, 0])
        );
        assert_eq!(id_of("minecraft:plains"), Some(plains));
        assert_eq!(replace_vanilla("biomes_test:glade", vec![1]), None);
        assert_eq!(
            replace_vanilla("minecraft:plains", vec![10, 0]),
            Some(plains)
        );
        assert_eq!(replaced_nbt("minecraft:plains"), Some(&[10u8, 0][..]));
        assert_eq!(id_of("minecraft:plains"), Some(plains));
    }

    #[test]
    fn attribute_modifiers() {
        let v = serde_json::json!({"modifier": "and", "argument": false});
        assert!(!apply_flag(Some(&v), true));
        assert!(apply_flag(None, true));
        assert!(!apply_flag(Some(&Value::Bool(false)), true));
        let or = serde_json::json!({"modifier": "or", "argument": true});
        assert!(apply_flag(Some(&or), false));
        let xor = serde_json::json!({"modifier": "xor", "argument": true});
        assert!(!apply_flag(Some(&xor), true));
    }

    #[test]
    fn tables_follow_the_registry() {
        static T: Table<usize> = Table::new();
        assert!(*T.get(count) >= vanilla_count());
        let id = add("biomes_test:table", Value::Null, Vec::new());
        assert!(*T.get(count) > id as usize);
    }
}
