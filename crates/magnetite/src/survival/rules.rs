// Game rules and world settings that survival code reads, set by the main thread.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::Relaxed};

static DIFFICULTY: AtomicU8 = AtomicU8::new(2);
static KEEP_INVENTORY: AtomicBool = AtomicBool::new(false);
static NATURAL_REGEN: AtomicBool = AtomicBool::new(true);
static IMMEDIATE_RESPAWN: AtomicBool = AtomicBool::new(false);
static DROWNING: AtomicBool = AtomicBool::new(true);
static FALL: AtomicBool = AtomicBool::new(true);
static FIRE: AtomicBool = AtomicBool::new(true);
static FREEZE: AtomicBool = AtomicBool::new(true);
static SHOW_DEATH: AtomicBool = AtomicBool::new(true);
static PVP: AtomicBool = AtomicBool::new(true);
static MOB_DROPS: AtomicBool = AtomicBool::new(true);
static SLEEP_PERCENT: AtomicI32 = AtomicI32::new(100);

/// Sets the world difficulty, zero peaceful to three hard.
pub(crate) fn set_difficulty(d: u8) {
    DIFFICULTY.store(d.min(3), Relaxed);
}

/// World difficulty, zero peaceful to three hard.
pub(crate) fn difficulty() -> u8 {
    DIFFICULTY.load(Relaxed)
}

/// Keep inventory and experience on death.
pub(crate) fn keep_inventory() -> bool {
    KEEP_INVENTORY.load(Relaxed)
}

/// Natural health regeneration from food.
pub(crate) fn natural_regen() -> bool {
    NATURAL_REGEN.load(Relaxed)
}

/// Respawn without the death screen wait.
pub(crate) fn immediate_respawn() -> bool {
    IMMEDIATE_RESPAWN.load(Relaxed)
}

/// Drowning damage enabled.
pub(crate) fn drowning() -> bool {
    DROWNING.load(Relaxed)
}

/// Fall damage enabled.
pub(crate) fn fall() -> bool {
    FALL.load(Relaxed)
}

/// Fire and lava damage enabled.
pub(crate) fn fire() -> bool {
    FIRE.load(Relaxed)
}

/// Freezing damage enabled.
pub(crate) fn freeze() -> bool {
    FREEZE.load(Relaxed)
}

/// Death messages shown in chat.
pub(crate) fn show_death_messages() -> bool {
    SHOW_DEATH.load(Relaxed)
}

/// Players may hurt other players.
pub(crate) fn pvp() -> bool {
    PVP.load(Relaxed)
}

/// Mobs and players drop what their loot tables give.
pub(crate) fn mob_drops() -> bool {
    MOB_DROPS.load(Relaxed)
}

/// Percent of players that must sleep to skip the night.
pub(crate) fn sleep_percent() -> i32 {
    SLEEP_PERCENT.load(Relaxed)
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
    match name {
        "keep_inventory" | "keepInventory" => flag(&KEEP_INVENTORY),
        "natural_health_regeneration" | "naturalRegeneration" => flag(&NATURAL_REGEN),
        "immediate_respawn" | "doImmediateRespawn" => flag(&IMMEDIATE_RESPAWN),
        "drowning_damage" | "drowningDamage" => flag(&DROWNING),
        "fall_damage" | "fallDamage" => flag(&FALL),
        "fire_damage" | "fireDamage" => flag(&FIRE),
        "freeze_damage" | "freezeDamage" => flag(&FREEZE),
        "show_death_messages" | "showDeathMessages" => flag(&SHOW_DEATH),
        "pvp" => flag(&PVP),
        "mob_drops" | "doMobLoot" => flag(&MOB_DROPS),
        "players_sleeping_percentage" | "playersSleepingPercentage" => match value.parse::<i32>() {
            Ok(n) => {
                SLEEP_PERCENT.store(n, Relaxed);
                true
            }
            Err(_) => false,
        },
        _ => false,
    }
}
