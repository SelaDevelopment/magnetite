use std::collections::HashMap;
use std::sync::OnceLock;

/// Static info for one entity type.
#[derive(Debug)]
pub struct EntityTypeInfo {
    /// Entity type id.
    pub name: &'static str,
    /// Registry id.
    pub id: u32,
    /// Bounding box width.
    pub width: f32,
    /// Bounding box height.
    pub height: f32,
    /// Eye height above the feet.
    pub eye_height: f32,
    /// Client tracking range in chunks.
    pub client_tracking_range: i32,
    /// Ticks between position updates, or i32 max for never.
    pub update_interval: i32,
    /// True if velocity is sent to trackers.
    pub track_deltas: bool,
    /// Mob category name.
    pub category: &'static str,
    /// True if fire does not hurt it.
    pub fire_immune: bool,
    /// True if the summon command may create it.
    pub summonable: bool,
    /// Default attribute base values for living entities.
    pub attributes: &'static [(&'static str, f64)],
}

impl EntityTypeInfo {
    /// Base value of a default attribute, with or without the namespace.
    pub fn attribute(&self, name: &str) -> Option<f64> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        self.attributes
            .iter()
            .find(|(k, _)| k.strip_prefix("minecraft:") == Some(short))
            .map(|&(_, v)| v)
    }

    /// True if position updates are sent periodically.
    pub fn has_update_interval(&self) -> bool {
        self.update_interval != i32::MAX
    }

    /// True for living entities, which have default attributes.
    pub fn is_living(&self) -> bool {
        !self.attributes.is_empty()
    }
}

include!(concat!(env!("OUT_DIR"), "/entity_types.rs"));

/// Entity type by id, with or without the namespace.
pub fn by_name(name: &str) -> Option<&'static EntityTypeInfo> {
    static MAP: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        ENTITY_TYPES
            .iter()
            .enumerate()
            .map(|(i, t)| (t.name, i))
            .collect()
    });
    map.get(name)
        .or_else(|| map.get(format!("minecraft:{name}").as_str()))
        .map(|&i| &ENTITY_TYPES[i])
}

/// Entity type by registry id.
pub fn by_id(id: u32) -> Option<&'static EntityTypeInfo> {
    ENTITY_TYPES.get(id as usize)
}
