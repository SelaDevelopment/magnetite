use base64::Engine;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

/// One synchronized registry in vanilla send order.
#[derive(Debug, Deserialize)]
pub struct SyncedRegistry {
    /// Registry id.
    pub registry: String,
    /// Entries in id order.
    pub entries: Vec<SyncedEntry>,
}

/// One registry entry.
#[derive(Debug, Deserialize)]
pub struct SyncedEntry {
    /// Entry id.
    pub id: String,
    /// True if a client with the core pack needs no data for it.
    pub known_pack_core: bool,
    /// Base64 network NBT.
    #[serde(default)]
    pub nbt: Option<String>,
}

impl SyncedEntry {
    /// Decoded network NBT bytes.
    pub fn nbt_bytes(&self) -> Option<Vec<u8>> {
        self.nbt.as_ref().map(|b| {
            base64::engine::general_purpose::STANDARD
                .decode(b)
                .expect("valid base64")
        })
    }
}

impl SyncedRegistry {
    /// Network id of an entry.
    pub fn id_of(&self, entry: &str) -> Option<u32> {
        self.entries
            .iter()
            .position(|e| e.id == entry)
            .map(|i| i as u32)
    }
}

/// Tag entry ids per tag per registry.
pub type Tags = BTreeMap<String, BTreeMap<String, Vec<i32>>>;

/// All synchronized registries in send order.
pub fn registries() -> &'static [SyncedRegistry] {
    static R: OnceLock<Vec<SyncedRegistry>> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/network_registries.json"
        )))
        .unwrap()
    })
}

/// Synchronized registry by id.
pub fn registry(id: &str) -> Option<&'static SyncedRegistry> {
    if let Some(p) = pack_regs()
        && let Some(r) = p.regs.iter().find(|r| r.registry == id)
    {
        return Some(r);
    }
    registries().iter().find(|r| r.registry == id)
}

// Registries that took data pack entries.
struct PackRegs {
    generation: u64,
    regs: Vec<&'static SyncedRegistry>,
    json: BTreeMap<(String, String), &'static serde_json::Value>,
}

static PACK_REGS: AtomicPtr<PackRegs> = AtomicPtr::new(std::ptr::null_mut());
static PACK_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn pack_regs() -> Option<&'static PackRegs> {
    let p = PACK_REGS.load(Ordering::Acquire);
    // Safe because the pointer comes from a leaked box that is never freed.
    (!p.is_null()).then(|| unsafe { &*p })
}

/// Adds a data pack entry to a synchronized registry and returns its network id.
pub fn add_pack_entry(
    registry: &str,
    key: &str,
    json: serde_json::Value,
    nbt: &[u8],
) -> Option<u32> {
    let _w = PACK_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let old = pack_regs();
    let base = old
        .and_then(|p| p.regs.iter().find(|r| r.registry == registry).copied())
        .or_else(|| registries().iter().find(|r| r.registry == registry))?;
    let data = Some(base64::engine::general_purpose::STANDARD.encode(nbt));
    let mut entries: Vec<SyncedEntry> = base
        .entries
        .iter()
        .map(|e| SyncedEntry {
            id: e.id.clone(),
            known_pack_core: e.known_pack_core,
            nbt: e.nbt.clone(),
        })
        .collect();
    let id = match entries.iter().position(|e| e.id == key) {
        Some(i) => {
            entries[i].known_pack_core = false;
            entries[i].nbt = data;
            i
        }
        None => {
            entries.push(SyncedEntry {
                id: key.to_owned(),
                known_pack_core: false,
                nbt: data,
            });
            entries.len() - 1
        }
    };
    let reg: &'static SyncedRegistry = Box::leak(Box::new(SyncedRegistry {
        registry: registry.to_owned(),
        entries,
    }));
    let mut regs: Vec<&'static SyncedRegistry> = old
        .map(|p| {
            p.regs
                .iter()
                .filter(|r| r.registry != registry)
                .copied()
                .collect()
        })
        .unwrap_or_default();
    regs.push(reg);
    let mut json_map = old.map(|p| p.json.clone()).unwrap_or_default();
    json_map.insert(
        (registry.to_owned(), key.to_owned()),
        Box::leak(Box::new(json)),
    );
    let next = PackRegs {
        generation: old.map_or(0, |p| p.generation) + 1,
        regs,
        json: json_map,
    };
    PACK_REGS.store(Box::into_raw(Box::new(next)), Ordering::Release);
    Some(id as u32)
}

/// The data pack JSON of a registry entry.
pub fn pack_json(registry: &str, key: &str) -> Option<&'static serde_json::Value> {
    pack_regs()?
        .json
        .get(&(registry.to_owned(), key.to_owned()))
        .copied()
}

/// Changes whenever a data pack entry was added to a registry.
pub fn registry_generation() -> u64 {
    pack_regs().map_or(0, |p| p.generation)
}

/// Tags with data pack tags merged in.
static PACK_TAGS: AtomicPtr<Tags> = AtomicPtr::new(std::ptr::null_mut());
static TAGS_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The update_tags payload.
pub fn tags() -> &'static Tags {
    let p = PACK_TAGS.load(Ordering::Acquire);
    if p.is_null() {
        return vanilla_tags();
    }
    // Safe because the pointer comes from a leaked box that is never freed.
    unsafe { &*p }
}

/// The vanilla tags only.
pub fn vanilla_tags() -> &'static Tags {
    static T: OnceLock<Tags> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/network_tags.json"))).unwrap()
    })
}

/// Replaces the tags for a data pack reload. Old sets stay allocated.
pub fn set_pack_tags(tags: Option<Tags>) {
    let p = tags.map_or(std::ptr::null_mut(), |t| Box::into_raw(Box::new(t)));
    PACK_TAGS.store(p, Ordering::Release);
    TAGS_GENERATION.fetch_add(1, Ordering::Release);
}

/// Changes whenever the tags were replaced.
pub fn tags_generation() -> u64 {
    TAGS_GENERATION.load(Ordering::Acquire)
}

/// A value read from the tags that is made again after they change.
#[derive(Debug)]
pub struct FromTags<T: 'static> {
    held: AtomicPtr<(u64, T)>,
}

impl<T: Send + Sync> FromTags<T> {
    /// Nothing is made before the first call.
    pub const fn new() -> Self {
        Self {
            held: AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    /// The value for the current tags. Old values stay allocated.
    pub fn get(&self, make: impl FnOnce() -> T) -> &'static T {
        let now = tags_generation();
        // Safe because the pointer comes from a leaked box that is never freed.
        let held = unsafe { self.held.load(Ordering::Acquire).as_ref() };
        if let Some((_, value)) = held.filter(|(at, _)| *at == now) {
            return value;
        }
        let fresh = Box::into_raw(Box::new((now, make())));
        self.held.store(fresh, Ordering::Release);
        // Safe for the same reason.
        unsafe { &(*fresh).1 }
    }
}

impl<T: Send + Sync> Default for FromTags<T> {
    fn default() -> Self {
        Self::new()
    }
}
