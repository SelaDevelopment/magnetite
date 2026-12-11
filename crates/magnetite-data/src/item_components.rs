use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

static RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/item_components.json"));

fn table() -> &'static HashMap<String, Value> {
    static T: OnceLock<HashMap<String, Value>> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(RAW).expect("embedded item components"))
}

/// All default components of an item as a JSON object, by name with or without the namespace.
pub fn of(item: &str) -> Option<&'static Value> {
    let t = table();
    t.get(item)
        .or_else(|| t.get(format!("minecraft:{item}").as_str()))
}

/// One default component of an item, such as minecraft:food, in vanilla codec JSON.
pub fn get(item: &str, component: &str) -> Option<&'static Value> {
    of(item)?.get(component)
}

/// Default component of an item by registry id.
pub fn by_id(item: i32, component: &str) -> Option<&'static Value> {
    let name = *crate::registries::ITEM
        .names
        .get(usize::try_from(item).ok()?)?;
    get(name, component)
}

/// Default max damage of an item by registry id, zero when it has no durability.
pub fn max_damage(item: i32) -> i32 {
    by_id(item, "minecraft:max_damage")
        .and_then(Value::as_i64)
        .unwrap_or(0) as i32
}

/// Class facts of one item.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ItemInfo {
    /// Simple Java class name.
    pub class: String,
    /// Superclass names up to Item.
    #[serde(default)]
    pub supers: Vec<String>,
    /// Block a block item places.
    #[serde(default)]
    pub block: Option<String>,
    /// Wall block of a standing and wall block item.
    #[serde(default)]
    pub wall_block: Option<String>,
    /// Attachment direction of the standing block, down or up.
    #[serde(default)]
    pub attachment: Option<String>,
}

impl ItemInfo {
    /// True when the class or a superclass has this simple name.
    pub fn is_a(&self, class: &str) -> bool {
        self.class == class || self.supers.iter().any(|s| s == class)
    }
}

static INFO_RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/item_info.json"));

/// Class facts of an item by registry id.
pub fn info(item: i32) -> Option<&'static ItemInfo> {
    static T: OnceLock<Vec<ItemInfo>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let map: HashMap<String, ItemInfo> =
            serde_json::from_str(INFO_RAW).expect("embedded item info");
        crate::registries::ITEM
            .names
            .iter()
            .map(|n| map.get(*n).cloned().unwrap_or_default())
            .collect()
    });
    t.get(usize::try_from(item).ok()?)
}

static XP_RAW: &str = include_str!(concat!(env!("OUT_DIR"), "/block_xp.json"));

/// Experience range of a block mined by hand, from the vanilla ore classes.
pub fn block_xp(block: &str) -> Option<(i32, i32)> {
    static T: OnceLock<HashMap<String, (i32, i32)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        let v: HashMap<String, Value> = serde_json::from_str(XP_RAW).expect("embedded block xp");
        v.into_iter()
            .map(|(k, v)| {
                (
                    k,
                    (
                        v["min"].as_i64().unwrap_or(0) as i32,
                        v["max"].as_i64().unwrap_or(0) as i32,
                    ),
                )
            })
            .collect()
    });
    t.get(block).copied()
}
