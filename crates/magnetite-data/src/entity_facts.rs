#![doc = "Sounds, experience and defaults of every entity type."]
use crate::facts::entry;
use serde_json::Value;
use std::sync::OnceLock;

const PLAYERS: i32 = 7;
// The sound categories in the order of their ids.
const SOURCES: [&str; 11] = [
    "MASTER", "MUSIC", "RECORDS", "WEATHER", "BLOCKS", "HOSTILE", "NEUTRAL", "PLAYERS", "AMBIENT",
    "VOICE", "UI",
];

/// Number of kinds of blocks that paths tell apart.
pub const PATH_KINDS: usize = 27;

/// How a mob gets around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    /// Walks.
    Ground,
    /// Walks and climbs walls.
    Climb,
    /// Walks and swims.
    Amphibious,
    /// Walks and swims close to the surface.
    Frog,
    /// Flies.
    Fly,
    /// Only swims.
    Water,
}

/// Sounds, experience and defaults of an entity type.
#[derive(Debug, Clone, Copy)]
pub struct EntityFacts {
    /// Sound it makes now and then.
    pub ambient: Option<&'static str>,
    /// Ticks between two ambient sounds.
    pub ambient_interval: i32,
    /// Sound of a hit.
    pub hurt: Option<&'static str>,
    /// Sound of its death.
    pub death: Option<&'static str>,
    /// Sound of a short fall.
    pub small_fall: &'static str,
    /// Sound of a long fall.
    pub big_fall: &'static str,
    /// Sound of swimming.
    pub swim: &'static str,
    /// Sound of falling into water.
    pub splash: &'static str,
    /// Sound of falling into water at speed.
    pub fast_splash: &'static str,
    /// Its own step sound and the volume.
    pub step: Option<(&'static str, f32)>,
    /// Walks without a sound.
    pub silent_steps: bool,
    /// Volume of its voice.
    pub volume: f32,
    /// Id of its sound category.
    pub source: i32,
    /// Experience of a kill.
    pub xp: i32,
    /// Gives one to three points by chance.
    pub xp_by_chance: bool,
    /// A grown one gives experience.
    pub gives_xp: bool,
    /// A baby gives experience.
    pub baby_gives_xp: bool,
    /// Golems and shulkers of a team fight it.
    pub enemy: bool,
    /// Rabbits and worried pandas flee from it.
    pub monster: bool,
    /// Passes through blocks and entities.
    pub no_physics: bool,
    /// Text of the data that a new one saves.
    pub saved: &'static str,
    /// How it gets around.
    pub path_style: PathStyle,
    /// Cost of every kind of block on its way.
    pub path_costs: [f32; PATH_KINDS],
    /// Blocks it looks for a way at least.
    pub path_length: f32,
    /// It stays at the surface of water.
    pub floats: bool,
    /// It opens wooden doors.
    pub opens_doors: bool,
    /// It walks through open doors.
    pub passes_doors: bool,
    /// It steps over fences.
    pub over_fences: bool,
}

fn read(name: &str) -> EntityFacts {
    let facts = entry("entity_type", name);
    let get = |key: &str| facts.and_then(|f| f.get(key));
    let text = |key: &str| get(key).and_then(Value::as_str);
    let flag = |key: &str| get(key).and_then(Value::as_bool).unwrap_or(false);
    let int = |key: &str| get(key).and_then(Value::as_i64).unwrap_or(0) as i32;
    let float = |key: &str| get(key).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    let source = text("source").and_then(|s| SOURCES.iter().position(|n| *n == s));
    EntityFacts {
        ambient: text("ambient"),
        ambient_interval: int("ambient_interval"),
        hurt: text("hurt"),
        death: text("death"),
        small_fall: text("small_fall").unwrap_or("minecraft:entity.player.small_fall"),
        big_fall: text("big_fall").unwrap_or("minecraft:entity.player.big_fall"),
        swim: text("swim").unwrap_or("minecraft:entity.player.swim"),
        splash: text("splash").unwrap_or("minecraft:entity.player.splash"),
        fast_splash: text("fast_splash").unwrap_or("minecraft:entity.player.splash.high_speed"),
        step: text("step").map(|s| (s, float("step_volume"))),
        silent_steps: flag("silent_steps"),
        volume: float("volume"),
        source: source.map_or(PLAYERS, |i| i as i32),
        xp: int("xp"),
        xp_by_chance: flag("xp_by_chance"),
        gives_xp: flag("gives_xp"),
        baby_gives_xp: flag("baby_gives_xp"),
        enemy: flag("enemy"),
        monster: flag("monster"),
        no_physics: flag("no_physics"),
        saved: text("saved").unwrap_or("{}"),
        path_style: match text("path_style") {
            Some("climb") => PathStyle::Climb,
            Some("amphibious") => PathStyle::Amphibious,
            Some("frog") => PathStyle::Frog,
            Some("fly") => PathStyle::Fly,
            Some("water") => PathStyle::Water,
            _ => PathStyle::Ground,
        },
        path_costs: std::array::from_fn(|i| {
            let cost = get("path_costs").and_then(|c| c.get(i));
            cost.and_then(Value::as_f64).unwrap_or(0.0) as f32
        }),
        path_length: get("path_length").and_then(Value::as_f64).unwrap_or(16.0) as f32,
        floats: flag("floats"),
        opens_doors: flag("opens_doors"),
        passes_doors: flag("passes_doors"),
        over_fences: flag("over_fences"),
    }
}

/// The facts of an entity type.
pub fn of(kind: u32) -> &'static EntityFacts {
    static ALL: OnceLock<Vec<EntityFacts>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        (0..crate::registries::ENTITY_TYPE.len() as u32)
            .map(|id| read(crate::registries::ENTITY_TYPE.name(id).unwrap_or_default()))
            .collect()
    });
    &all[(kind as usize).min(all.len() - 1)]
}

#[cfg(test)]
mod tests {}
