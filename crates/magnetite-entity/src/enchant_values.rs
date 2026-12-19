// Numbers and sounds enchantments change for shots, tools and experience.

use crate::enchant_fx::{EnchantContext, component, definition, modify_value, process};
use crate::item_info;
use crate::loot::LootEntity;
use crate::math::{Rng, Vec3};
use magnetite_protocol::types::ItemStack;
use serde_json::Value;

/// Seconds to load a crossbow without enchantments.
const LOAD_SECONDS: f32 = 1.25;

fn by(who: &LootEntity, at: Vec3) -> EnchantContext<'_> {
    EnchantContext {
        this: Some(who),
        origin: Some(at.to_array()),
        ..Default::default()
    }
}

fn with(tool: &ItemStack) -> EnchantContext<'_> {
    EnchantContext {
        tool: Some(tool),
        ..Default::default()
    }
}

/// How many projectiles a weapon shoots at once.
pub fn projectile_count(weapon: &ItemStack, who: &LootEntity, at: Vec3, rng: &mut Rng) -> i32 {
    (modify_value("projectile_count", weapon, by(who, at), 1.0, rng) as i32).max(0)
}

/// Degrees a weapon spreads a volley to each side.
pub fn projectile_spread(weapon: &ItemStack, who: &LootEntity, at: Vec3, rng: &mut Rng) -> f64 {
    f64::from(modify_value("projectile_spread", weapon, by(who, at), 0.0, rng).max(0.0))
}

/// How much of its ammo a shot uses up.
pub fn ammo_use(weapon: &ItemStack, ammo: &ItemStack, rng: &mut Rng) -> i32 {
    (modify_value("ammo_use", weapon, with(ammo), 1.0, rng) as i32).max(0)
}

/// How many entities a shot goes through.
pub fn piercing(weapon: &ItemStack, ammo: &ItemStack, rng: &mut Rng) -> i32 {
    (modify_value("projectile_piercing", weapon, with(ammo), 0.0, rng) as i32).max(0)
}

/// How fast a thrown trident returns to its owner.
pub fn return_speed(trident: &ItemStack, who: &LootEntity, at: Vec3, rng: &mut Rng) -> i32 {
    let speed = modify_value(
        "trident_return_acceleration",
        trident,
        by(who, at),
        0.0,
        rng,
    );
    (speed as i32).clamp(0, 127)
}

/// How much durability some experience repairs.
pub fn repaired(item: &ItemStack, points: i32, rng: &mut Rng) -> i32 {
    (modify_value("repair_with_xp", item, with(item), points as f32, rng) as i32).max(0)
}

/// Experience of a block broken with a tool.
pub fn block_experience(tool: &ItemStack, points: i32, rng: &mut Rng) -> i32 {
    modify_value("block_experience", tool, with(tool), points as f32, rng) as i32
}

// Runs a component that is one effect without conditions.
fn single(name: &str, item: &ItemStack, mut value: f32, rng: &mut Rng) -> f32 {
    for (enchantment, level) in item_info::enchantments(item) {
        if let Some(def) = definition(&enchantment)
            && let Some(effect) = component(&def, name)
        {
            value = process(effect, level, value, rng);
        }
    }
    value
}

/// Ticks to load a crossbow.
pub fn load_ticks(bow: &ItemStack, rng: &mut Rng) -> i32 {
    let seconds = single("crossbow_charge_time", bow, LOAD_SECONDS, rng).max(0.0);
    (seconds * 20.0).floor() as i32
}

/// How hard a trident throws its holder.
pub fn spin_strength(trident: &ItemStack, rng: &mut Rng) -> f32 {
    single("trident_spin_attack_strength", trident, 0.0, rng)
}

// The entry of the enchantment with the highest level that has a list.
fn highest(item: &ItemStack, name: &str) -> Option<Value> {
    let mut best: Option<(Value, i32)> = None;
    for (enchantment, level) in item_info::enchantments(item) {
        if best.as_ref().is_none_or(|b| b.1 < level)
            && let Some(def) = definition(&enchantment)
            && let Some(list) = component(&def, name)
        {
            best = Some((list.clone(), level));
        }
    }
    let (list, level) = best?;
    let list = list.as_array()?;
    let at = usize::try_from(level).ok()?.min(list.len());
    list.get(at.checked_sub(1)?).cloned()
}

// The name of a sound that is a plain name or has a range.
fn sound(v: &Value) -> Option<String> {
    let name = v.as_str().or_else(|| v.get("sound_id")?.as_str())?;
    Some(if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    })
}

/// The sounds of a string that is pulled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadSounds {
    /// The first creak.
    pub start: Option<String>,
    /// The creak at half the way.
    pub mid: Option<String>,
    /// The click of a loaded crossbow.
    pub end: Option<String>,
}

/// The sounds a crossbow makes while it is loaded.
pub fn load_sounds(bow: &ItemStack) -> LoadSounds {
    if let Some(v) = highest(bow, "crossbow_charging_sounds") {
        let part = |k: &str| v.get(k).and_then(sound);
        return LoadSounds {
            start: part("start"),
            mid: part("mid"),
            end: part("end"),
        };
    }
    let part = |k: &str| Some(format!("minecraft:item.crossbow.loading_{k}"));
    LoadSounds {
        start: part("start"),
        mid: part("middle"),
        end: part("end"),
    }
}

/// The sound of a trident that leaves the hand.
pub fn trident_sound(trident: &ItemStack) -> String {
    let own = highest(trident, "trident_sound").as_ref().and_then(sound);
    own.unwrap_or_else(|| "minecraft:item.trident.throw".to_owned())
}

#[cfg(test)]
#[path = "enchant_values_tests.rs"]
mod tests;
