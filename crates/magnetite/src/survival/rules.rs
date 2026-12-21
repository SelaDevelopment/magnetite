// Game rules and world settings that survival code reads.

use magnetite_command::rules::{GameRules, id};
use magnetite_entity::drop_rules;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::Relaxed};

struct Rules {
    difficulty: AtomicU8,
    keep_inventory: AtomicBool,
    natural_regen: AtomicBool,
    immediate_respawn: AtomicBool,
    drowning: AtomicBool,
    fall: AtomicBool,
    fire: AtomicBool,
    freeze: AtomicBool,
    show_death: AtomicBool,
    pvp: AtomicBool,
    mob_drops: AtomicBool,
    sleep_percent: AtomicI32,
}

impl Rules {
    const fn new() -> Self {
        Self {
            difficulty: AtomicU8::new(2),
            keep_inventory: AtomicBool::new(false),
            natural_regen: AtomicBool::new(true),
            immediate_respawn: AtomicBool::new(false),
            drowning: AtomicBool::new(true),
            fall: AtomicBool::new(true),
            fire: AtomicBool::new(true),
            freeze: AtomicBool::new(true),
            show_death: AtomicBool::new(true),
            pvp: AtomicBool::new(true),
            mob_drops: AtomicBool::new(true),
            sleep_percent: AtomicI32::new(100),
        }
    }
}

#[cfg(not(test))]
fn rules() -> &'static Rules {
    static RULES: Rules = Rules::new();
    &RULES
}

// Tests run many servers in one process.
#[cfg(test)]
fn rules() -> &'static Rules {
    thread_local! {
        static RULES: &'static Rules = Box::leak(Box::new(Rules::new()));
    }
    RULES.with(|r| *r)
}

/// Sets the world difficulty.
pub(crate) fn set_difficulty(d: u8) {
    rules().difficulty.store(d.min(3), Relaxed);
}

/// World difficulty.
pub(crate) fn difficulty() -> u8 {
    rules().difficulty.load(Relaxed)
}

/// Keep inventory and experience on death.
pub(crate) fn keep_inventory() -> bool {
    rules().keep_inventory.load(Relaxed)
}

/// Natural health regeneration from food.
pub(crate) fn natural_regen() -> bool {
    rules().natural_regen.load(Relaxed)
}

/// Respawn without the death screen wait.
pub(crate) fn immediate_respawn() -> bool {
    rules().immediate_respawn.load(Relaxed)
}

/// Drowning damage enabled.
pub(crate) fn drowning() -> bool {
    rules().drowning.load(Relaxed)
}

/// Fall damage enabled.
pub(crate) fn fall() -> bool {
    rules().fall.load(Relaxed)
}

/// Fire and lava damage enabled.
pub(crate) fn fire() -> bool {
    rules().fire.load(Relaxed)
}

/// Freezing damage enabled.
pub(crate) fn freeze() -> bool {
    rules().freeze.load(Relaxed)
}

/// Death messages shown in chat.
pub(crate) fn show_death_messages() -> bool {
    rules().show_death.load(Relaxed)
}

/// Players may hurt other players.
pub(crate) fn pvp() -> bool {
    rules().pvp.load(Relaxed)
}

/// Mobs and players drop what their loot tables give.
pub(crate) fn mob_drops() -> bool {
    rules().mob_drops.load(Relaxed)
}

/// Percent of players that must sleep to skip the night.
pub(crate) fn sleep_percent() -> i32 {
    rules().sleep_percent.load(Relaxed)
}

/// Loads every rule of the active world.
pub(crate) fn apply(of: &GameRules, difficulty: u8) {
    let r = rules();
    for (flag, rule) in [
        (&r.keep_inventory, id::KEEP_INVENTORY),
        (&r.natural_regen, id::NATURAL_HEALTH_REGENERATION),
        (&r.immediate_respawn, id::IMMEDIATE_RESPAWN),
        (&r.drowning, id::DROWNING_DAMAGE),
        (&r.fall, id::FALL_DAMAGE),
        (&r.fire, id::FIRE_DAMAGE),
        (&r.freeze, id::FREEZE_DAMAGE),
        (&r.show_death, id::SHOW_DEATH_MESSAGES),
        (&r.pvp, id::PVP),
        (&r.mob_drops, id::MOB_DROPS),
    ] {
        flag.store(of.bool(rule), Relaxed);
    }
    let percent = of.int(id::PLAYERS_SLEEPING_PERCENTAGE);
    r.sleep_percent.store(percent, Relaxed);
    drop_rules::set_entity_drops(of.bool(id::ENTITY_DROPS));
    drop_rules::set_mob_griefing(of.bool(id::MOB_GRIEFING));
    drop_rules::set_tnt_explodes(of.bool(id::TNT_EXPLODES));
    set_difficulty(difficulty);
}

/// Sets a vanilla game rule by name. False if it is not a survival rule or the value is bad.
pub(crate) fn set_rule(name: &str, value: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let flag = |v: &AtomicBool| match value {
        "true" => {
            v.store(true, Relaxed);
            true
        }
        "false" => {
            v.store(false, Relaxed);
            true
        }
        _ => false,
    };
    let r = rules();
    match name {
        "keep_inventory" | "keepInventory" => flag(&r.keep_inventory),
        "natural_health_regeneration" | "naturalRegeneration" => flag(&r.natural_regen),
        "immediate_respawn" | "doImmediateRespawn" => flag(&r.immediate_respawn),
        "drowning_damage" | "drowningDamage" => flag(&r.drowning),
        "fall_damage" | "fallDamage" => flag(&r.fall),
        "fire_damage" | "fireDamage" => flag(&r.fire),
        "freeze_damage" | "freezeDamage" => flag(&r.freeze),
        "show_death_messages" | "showDeathMessages" => flag(&r.show_death),
        "pvp" => flag(&r.pvp),
        "entity_drops" | "doEntityDrops" => match value.parse() {
            Ok(on) => {
                drop_rules::set_entity_drops(on);
                true
            }
            Err(_) => false,
        },
        "mob_griefing" | "mobGriefing" => match value.parse() {
            Ok(on) => {
                drop_rules::set_mob_griefing(on);
                true
            }
            Err(_) => false,
        },
        "tnt_explodes" | "tntExplodes" => match value.parse() {
            Ok(on) => {
                drop_rules::set_tnt_explodes(on);
                true
            }
            Err(_) => false,
        },
        "mob_drops" | "doMobLoot" => flag(&r.mob_drops),
        "players_sleeping_percentage" | "playersSleepingPercentage" => match value.parse::<i32>() {
            Ok(n) => {
                r.sleep_percent.store(n, Relaxed);
                true
            }
            Err(_) => false,
        },
        _ => false,
    }
}
