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
mod tests {
    use super::*;

    fn named(name: &str) -> &'static EntityFacts {
        of(crate::registries::ENTITY_TYPE.id(name).expect("type"))
    }

    #[test]
    fn each_type_has_its_own_voice() {
        let allay = named("minecraft:allay");
        assert_eq!((allay.volume, allay.source), (0.4, 6));
        assert_eq!(
            allay.ambient,
            Some("minecraft:entity.allay.ambient_without_item")
        );
        assert_eq!(named("minecraft:creeper").ambient, None);
        assert_eq!(named("minecraft:zombie").source, 5);
        let donkey = named("minecraft:donkey").step;
        assert_eq!(donkey, Some(("minecraft:entity.horse.step", 0.15)));
        assert_eq!(named("minecraft:player").source, PLAYERS);
    }

    #[test]
    fn golems_know_their_enemies() {
        let kinds = |name: &str| (named(name).enemy, named(name).monster);
        assert_eq!(kinds("minecraft:zombie"), (true, true));
        assert_eq!(kinds("minecraft:slime"), (true, false));
        assert_eq!(kinds("minecraft:zombie_horse"), (false, false));
        assert_eq!(kinds("minecraft:cow"), (false, false));
    }

    #[test]
    fn experience_depends_on_the_type() {
        assert_eq!(named("minecraft:blaze").xp, 10);
        assert_eq!(named("minecraft:enderman").xp, 5);
        assert!(named("minecraft:cow").xp_by_chance);
        assert!(!named("minecraft:cow").baby_gives_xp);
        assert!(named("minecraft:zombie").baby_gives_xp);
        assert!(!named("minecraft:tadpole").gives_xp);
    }
}
