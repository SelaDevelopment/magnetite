// Dimension ids, keys and types shared by every crate. Ids index a fixed table.

use serde_json::Value;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Id of the overworld.
pub const OVERWORLD: u8 = 0;
/// Id of the nether.
pub const NETHER: u8 = 1;
/// Id of the end.
pub const END: u8 = 2;
/// Number of dimension ids.
pub const MAX: usize = 256;

/// Lowest min_y a vanilla dimension type allows.
pub const LOWEST_Y: i32 = -2032;
/// One above the highest block y a vanilla dimension type allows.
pub const TOP_Y: i32 = 2032;
/// Largest height a vanilla dimension type allows.
pub const MAX_HEIGHT: i32 = 4064;

const VANILLA: [(&str, &str); 3] = [
    ("minecraft:overworld", "minecraft:overworld"),
    ("minecraft:the_nether", "minecraft:the_nether"),
    ("minecraft:the_end", "minecraft:the_end"),
];

/// A dimension type.
#[derive(Debug)]
pub struct DimType {
    /// Registry key.
    pub key: &'static str,
    /// Lowest block y.
    pub min_y: i32,
    /// Build height in blocks.
    pub height: i32,
    /// Height portals and chorus fruit stay below.
    pub logical_height: i32,
    /// Sky light exists.
    pub has_skylight: bool,
    /// A bedrock ceiling exists.
    pub has_ceiling: bool,
    /// Coordinate scale for portal travel.
    pub coordinate_scale: f64,
    /// An ender dragon fight runs.
    pub dragon_fight: bool,
    /// The time of day never moves.
    pub fixed_time: bool,
    /// The type as data pack JSON.
    pub json: Value,
    /// Clock the time of day follows.
    pub default_clock: Option<String>,
    /// Id in the dimension type registry clients get.
    pub network_id: u32,
    /// Network NBT for types the client does not know.
    pub nbt: Option<Vec<u8>>,
}

impl DimType {
    /// Parses a type from data pack JSON.
    pub fn parse(key: &str, json: Value, network_id: u32, nbt: Option<Vec<u8>>) -> Self {
        let int = |k: &str, d: i64| json.get(k).and_then(Value::as_i64).unwrap_or(d) as i32;
        let flag = |k: &str| json.get(k).and_then(Value::as_bool).unwrap_or(false);
        let min_y = int("min_y", 0);
        let height = int("height", 256);
        Self {
            key: leak(key),
            min_y,
            height,
            logical_height: int("logical_height", i64::from(height)),
            has_skylight: flag("has_skylight"),
            has_ceiling: flag("has_ceiling"),
            coordinate_scale: json
                .get("coordinate_scale")
                .and_then(Value::as_f64)
                .unwrap_or(1.0),
            dragon_fight: flag("has_ender_dragon_fight"),
            fixed_time: flag("has_fixed_time"),
            default_clock: json.get("default_clock").and_then(Value::as_str).map(|c| {
                if c.contains(':') {
                    c.to_owned()
                } else {
                    format!("minecraft:{c}")
                }
            }),
            network_id,
            nbt,
            json,
        }
    }

    /// An environment attribute of the type.
    pub fn attribute(&self, name: &str) -> Option<&Value> {
        self.json.get("attributes")?.get(name)
    }

    /// A true or false environment attribute.
    pub fn attribute_flag(&self, name: &str, default: bool) -> bool {
        self.attribute(name)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    /// Section y of the lowest section.
    pub fn min_section(&self) -> i32 {
        self.min_y >> 4
    }

    /// Number of sections in the build height.
    pub fn sections(&self) -> usize {
        (self.height >> 4) as usize
    }

    /// Highest block y inside the build height.
    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }

    /// True when blocks can stand at a height.
    pub fn holds_height(&self, y: i32) -> bool {
        (self.min_y..=self.max_y()).contains(&y)
    }
}

/// A registered dimension.
#[derive(Debug)]
pub struct DimDesc {
    /// Id of the dimension.
    pub id: u8,
    /// Namespaced key such as minecraft:overworld.
    pub key: &'static str,
    /// Dimension type.
    pub ty: &'static DimType,
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

struct State {
    types: Vec<&'static DimType>,
    live: [bool; MAX],
    // Registration order of each id.
    freed_at: [u64; MAX],
    clock: u64,
}

static SLOTS: [AtomicPtr<DimDesc>; MAX] = [const { AtomicPtr::new(std::ptr::null_mut()) }; MAX];
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let reg = crate::network::registry("minecraft:dimension_type");
        let mut types = Vec::new();
        if let Some(r) = reg {
            for (i, e) in r.entries.iter().enumerate() {
                let short = e.id.strip_prefix("minecraft:").unwrap_or(&e.id);
                let json = crate::files::data_json(&format!("dimension_type/{short}.json"))
                    .unwrap_or(Value::Null);
                types.push(&*Box::leak(Box::new(DimType::parse(
                    &e.id, json, i as u32, None,
                ))));
            }
        }
        let mut live = [false; MAX];
        for (i, (key, ty)) in VANILLA.iter().enumerate() {
            let ty = types
                .iter()
                .find(|t| t.key == *ty)
                .copied()
                .unwrap_or_else(|| Box::leak(Box::new(DimType::parse(ty, Value::Null, 0, None))));
            let desc = Box::leak(Box::new(DimDesc {
                id: i as u8,
                key: leak(key),
                ty,
            }));
            SLOTS[i].store(desc, Ordering::Release);
            live[i] = true;
        }
        Mutex::new(State {
            types,
            live,
            freed_at: [0; MAX],
            clock: 0,
        })
    })
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    state().lock().unwrap_or_else(|e| e.into_inner())
}

fn ready() {
    static R: OnceLock<()> = OnceLock::new();
    R.get_or_init(|| {
        state();
    });
}

/// The dimension with an id.
pub fn get(id: u8) -> Option<&'static DimDesc> {
    ready();
    let p = SLOTS[id as usize].load(Ordering::Acquire);
    // Safe because entries are leaked boxes that are never freed.
    (!p.is_null()).then(|| unsafe { &*p })
}

/// Key of a dimension id.
pub fn key_of(id: u8) -> &'static str {
    get(id).map_or(VANILLA[0].0, |d| d.key)
}

/// Id of a key.
pub fn id_of(key: &str) -> Option<u8> {
    ready();
    (0..MAX).find_map(|i| {
        let p = SLOTS[i].load(Ordering::Acquire);
        // Safe because entries are leaked boxes that are never freed.
        (!p.is_null() && unsafe { &*p }.key == key).then_some(i as u8)
    })
}

/// Dimension type of an id.
pub fn type_of(id: u8) -> &'static DimType {
    get(id)
        .or_else(|| get(OVERWORLD))
        .map(|d| d.ty)
        .unwrap_or_else(|| {
            // Only reachable when the overworld itself is missing.
            Box::leak(Box::new(DimType::parse(VANILLA[0].1, Value::Null, 0, None)))
        })
}

/// Dimension type by key.
pub fn dim_type(key: &str) -> Option<&'static DimType> {
    lock().types.iter().find(|t| t.key == key).copied()
}

/// Adds a data pack dimension type with its network NBT.
pub fn add_type(key: &str, json: Value, nbt: Vec<u8>) -> &'static DimType {
    let mut s = lock();
    if let Some(t) = s.types.iter().find(|t| t.key == key) {
        return t;
    }
    let id = s.types.len() as u32;
    let t: &'static DimType = Box::leak(Box::new(DimType::parse(key, json, id, Some(nbt))));
    s.types.push(t);
    GENERATION.fetch_add(1, Ordering::Relaxed);
    t
}

/// Types clients do not know.
pub fn custom_types() -> Vec<(&'static str, &'static [u8])> {
    lock()
        .types
        .iter()
        .filter_map(|t| t.nbt.as_deref().map(|n| (t.key, n)))
        .collect()
}

/// Changes whenever a type was added.
pub fn types_generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Registers a dimension or brings back a retired one.
pub fn register(key: &str, type_key: &str) -> Result<u8, String> {
    let ty = dim_type(type_key).ok_or_else(|| format!("unknown dimension type {type_key}"))?;
    let mut s = lock();
    let existing = id_of(key);
    let id = match existing {
        Some(i) => i,
        None => {
            let free = (0..MAX).filter(|&i| !s.live[i]);
            // Never used ids come first.
            let never = free
                .clone()
                .find(|&i| SLOTS[i].load(Ordering::Acquire).is_null());
            let id = never
                .or_else(|| free.min_by_key(|&i| s.freed_at[i]))
                .ok_or("no free dimension id left")?;
            id as u8
        }
    };
    let same = get(id).is_some_and(|d| d.key == key && std::ptr::eq(d.ty, ty));
    if !same {
        let desc = Box::leak(Box::new(DimDesc {
            id,
            key: leak(key),
            ty,
        }));
        SLOTS[id as usize].store(desc, Ordering::Release);
    }
    s.live[id as usize] = true;
    Ok(id)
}

/// True when an id belongs to a registered dimension that was not retired.
pub fn is_live(id: u8) -> bool {
    lock().live[id as usize]
}

/// Retires an id so a later dimension may take it. The vanilla three stay.
pub fn retire(id: u8) {
    if id <= END {
        return;
    }
    let mut s = lock();
    s.clock += 1;
    let at = s.clock;
    s.live[id as usize] = false;
    s.freed_at[id as usize] = at;
}

/// Lowest and highest build y of a dimension.
pub fn y_range(id: u8) -> (i32, i32) {
    let t = type_of(id);
    (t.min_y, t.max_y())
}

/// Lowest build y and build height of a dimension.
pub fn height_of(id: u8) -> (i32, i32) {
    let t = type_of(id);
    (t.min_y, t.height)
}

/// Checks min_y, height and logical_height.
pub fn check_height(min_y: i32, height: i32, logical_height: i32) -> Result<(), String> {
    if height < 16 {
        return Err("height has to be at least 16".into());
    }
    if !(LOWEST_Y..TOP_Y).contains(&min_y) || height > MAX_HEIGHT {
        return Err(format!(
            "min_y has to be from {LOWEST_Y} to {} and height at most {MAX_HEIGHT}",
            TOP_Y - 1
        ));
    }
    if min_y + height > TOP_Y {
        return Err(format!("min_y + height cannot be higher than: {TOP_Y}"));
    }
    if !(0..=height).contains(&logical_height) {
        return Err("logical_height cannot be higher than height".into());
    }
    if height % 16 != 0 {
        return Err("height has to be multiple of 16".into());
    }
    if min_y % 16 != 0 {
        return Err("min_y has to be a multiple of 16".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_ids_and_layouts() {
        assert_eq!(key_of(OVERWORLD), "minecraft:overworld");
        assert_eq!(id_of("minecraft:the_nether"), Some(NETHER));
        assert_eq!(y_range(OVERWORLD), (-64, 319));
        assert_eq!(height_of(NETHER), (0, 256));
        assert_eq!(type_of(END).sections(), 16);
        assert_eq!(type_of(OVERWORLD).min_section(), -4);
        assert_eq!(type_of(NETHER).coordinate_scale, 8.0);
        assert_eq!(type_of(NETHER).logical_height, 128);
        assert!(type_of(END).dragon_fight);
    }

    #[test]
    fn custom_ids_grow_and_retire() {
        let json = serde_json::json!({"min_y": 0, "height": 128, "has_skylight": true});
        let t = add_type("test:low", json, vec![10, 0]);
        assert_eq!(t.sections(), 8);
        let a = register("test:one", "test:low").unwrap();
        assert!(a > END);
        assert_eq!(register("test:one", "test:low").unwrap(), a);
        assert_eq!(y_range(a), (0, 127));
        retire(a);
        assert_eq!(id_of("test:one"), Some(a));
        assert_eq!(register("test:one", "test:low").unwrap(), a);
        assert!(custom_types().iter().any(|(k, _)| *k == "test:low"));
    }

    #[test]
    fn heights_follow_vanilla_limits() {
        assert!(check_height(-64, 384, 384).is_ok());
        assert!(check_height(-2032, 4064, 0).is_ok());
        assert!(check_height(-128, 512, 512).is_ok());
        assert!(check_height(0, 256, 128).is_ok());
        assert!(check_height(-2048, 512, 0).is_err());
        assert!(check_height(-64, 4080, 0).is_err());
        assert!(check_height(0, 2048, 0).is_err());
        assert!(check_height(-8, 256, 0).is_err());
        assert!(check_height(0, 250, 0).is_err());
        assert!(check_height(0, 0, 0).is_err());
        assert!(check_height(0, 256, 257).is_err());
    }
}
