// Damage type facts and names, read from the vanilla data.

use magnetite_data::files;
use magnetite_data::network;
use std::sync::OnceLock;

/// Facts of one damage type.
#[derive(Debug, Clone)]
pub(crate) struct DamageInfo {
    /// Registry name without namespace.
    pub name: String,
    /// Death message id.
    pub message_id: String,
    /// Scaling with difficulty, never, always or when caused by a living non player.
    pub scaling: String,
    /// Food exhaustion of one hit.
    pub exhaustion: f32,
    /// Special effect, such as burning or freezing.
    pub effects: String,
    /// Death message style, such as fall variants.
    pub death_type: String,
}

fn table() -> &'static Vec<DamageInfo> {
    static T: OnceLock<Vec<DamageInfo>> = OnceLock::new();
    T.get_or_init(|| {
        let Some(reg) = network::registry("minecraft:damage_type") else {
            return Vec::new();
        };
        reg.entries
            .iter()
            .map(|e| {
                let name = e.id.trim_start_matches("minecraft:").to_owned();
                let v = files::data_json(&format!("damage_type/{name}.json"));
                let s = |k: &str, d: &str| {
                    v.as_ref()
                        .and_then(|v| v.get(k))
                        .and_then(|v| v.as_str())
                        .unwrap_or(d)
                        .to_owned()
                };
                DamageInfo {
                    message_id: s("message_id", "generic"),
                    scaling: s("scaling", "never"),
                    effects: s("effects", ""),
                    death_type: s("death_message_type", "default"),
                    exhaustion: v
                        .as_ref()
                        .and_then(|v| v.get("exhaustion"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32,
                    name,
                }
            })
            .collect()
    })
}

/// Facts of a damage type by registry id.
pub(crate) fn damage_info(kind: i32) -> DamageInfo {
    table()
        .get(kind.max(0) as usize)
        .cloned()
        .unwrap_or(DamageInfo {
            name: "generic".into(),
            message_id: "generic".into(),
            scaling: "never".into(),
            exhaustion: 0.0,
            effects: String::new(),
            death_type: "default".into(),
        })
}

/// Facts of a damage type by registry name, with or without the namespace.
pub(crate) fn damage_info_named(name: &str) -> Option<DamageInfo> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    table().iter().find(|d| d.name == short).cloned()
}
