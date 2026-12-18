// Food a player offers to an animal.

use crate::game::GameEntity;
use crate::mobs::{consume, fall_in_love, item_name};
use magnetite_block::items::stack::in_tag;
use magnetite_data::registries::ITEM;
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::gameevent::GameEvent;
use magnetite_entity::mob::HORSES;
use magnetite_entity::mob::feed::mount_meal;
use magnetite_entity::{Effect, EffectSpec, item_info};
use magnetite_protocol::types::ItemStack;

// The type name of a mob.
fn name_of(e: &GameEntity) -> &'static str {
    e.mob().map_or("", |m| m.x.name)
}

// True when the mob empties a bucket and leaves the water.
fn from_bucket(name: &str, held: &ItemStack) -> bool {
    match name {
        "axolotl" => item_name(held.item) == "tropical_fish_bucket",
        "nautilus" | "zombie_nautilus" => {
            magnetite_entity::mob::nautilus::nautilus_bucket_food(held)
        }
        _ => false,
    }
}

/// Takes one of the held item and hands out what it leaves behind.
pub(crate) fn eat_up(p: &mut GameEntity, held: &ItemStack, fx: &mut Vec<Effect>) {
    match item_info::remainder(held) {
        Some(_) if p.player().is_some_and(|s| s.creative) => {}
        Some(r) => crate::mobs::filled_result(p, held, r, fx),
        None => consume(p, held),
    }
}

/// The mob eats one of the held item.
pub(crate) fn use_food(p: &mut GameEntity, e: &GameEntity, held: &ItemStack, fx: &mut Vec<Effect>) {
    if !from_bucket(name_of(e), held) {
        eat_up(p, held, fx);
        return;
    }
    if let Some(water) = ITEM.id("water_bucket") {
        crate::mobs::filled_result(p, held, ItemStack::new(water as i32, 1), fx);
    }
}

/// A dolphin takes a fish and grows or leads to treasure. True when it ate.
pub(crate) fn dolphin(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    fx: &mut Vec<Effect>,
) -> bool {
    if name_of(e) != "dolphin" || !in_tag("minecraft:item", "minecraft:fishes", held.item) {
        return false;
    }
    e.play_sound("minecraft:entity.dolphin.eat", 1.0, 1.0, fx);
    consume(p, held);
    if e.can_age_up() {
        e.age_up(e.bite_seconds(), true);
    } else {
        e.set_got_fish(true);
    }
    true
}

/// Food puts a grown animal in love and lets a baby grow. True when it ate.
pub(crate) fn feed(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    drops: bool,
    fx: &mut Vec<Effect>,
) -> bool {
    let name = name_of(e);
    if !e.eats(held) {
        return false;
    }
    if e.mob().is_some_and(|m| m.x.age == 0) && e.can_fall_in_love() {
        use_food(p, e, held, fx);
        fall_in_love(p, e, held, fx);
    } else if e.can_age_up() {
        use_food(p, e, held, fx);
        e.age_up(e.bite_seconds(), true);
        // A turtle that grew up sheds its scute with the bite.
        e.turtle_scute_now(drops, fx);
    } else {
        return false;
    }
    e.eating_sound(fx);
    match name {
        // Goats and sniffers chew twice.
        "goat" | "sniffer" => e.eating_sound(fx),
        "strider" => e.bite_sound("minecraft:entity.strider.eat", fx),
        "hoglin" => {
            if let Some(m) = e.mob_mut() {
                m.x.persistent = true;
            }
        }
        _ => {}
    }
    true
}

/// A horse or llama or camel eats from a hand. None when the click is not a meal.
pub(crate) fn feed_mount(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    drops: bool,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    let (name, item) = (name_of(e), item_name(held.item));
    let camel = matches!(name, "camel" | "camel_husk");
    if !camel && !HORSES.contains(&name) || name == "skeleton_horse" && !e.horse_tamed() {
        return None;
    }
    if !e.eats(held) {
        return None;
    }
    if !camel && (name == "skeleton_horse" || !e.passengers.is_empty()) {
        return feed(p, e, held, drops, fx).then_some(true);
    }
    let meal = mount_meal(name, item);
    let (age, tamed) = (e.mob()?.x.age, e.horse_tamed());
    let mut ate = false;
    if meal.love && tamed && age == 0 && e.can_fall_in_love() {
        fall_in_love(p, e, held, fx);
        ate = true;
    }
    if meal.heal > 0.0 && e.can_heal() {
        e.heal_by_food(meal.heal);
        ate = true;
    }
    if meal.grow > 0 && e.can_age_up() {
        e.age_up(meal.grow, false);
        ate = true;
    }
    if meal.temper > 0 && (ate || !tamed) && e.horse_temper() < e.max_temper() {
        e.add_temper(meal.temper);
        ate = true;
    }
    if !ate {
        return Some(false);
    }
    let sound = match name {
        "trader_llama" => "minecraft:entity.llama.eat".to_owned(),
        "horse" if age < 0 => "minecraft:entity.baby_horse.eat".to_owned(),
        _ => format!("minecraft:entity.{name}.eat"),
    };
    e.bite_sound(&sound, fx);
    if !name.ends_with("llama") {
        e.game_event(GameEvent::Eat, fx);
    }
    if !camel && !name.ends_with("llama") {
        e.open_mouth();
    }
    consume(p, held);
    Some(true)
}

/// A bee suffers from some flowers. True when it took one.
pub(crate) fn poison_bee(p: &mut GameEntity, e: &mut GameEntity, held: &ItemStack) -> bool {
    if name_of(e) != "bee" || !in_tag("minecraft:item", "minecraft:bee_food", held.item) {
        return false;
    }
    let (effect, ticks) = match item_name(held.item) {
        "wither_rose" => ("wither", 40),
        "open_eyeblossom" | "closed_eyeblossom" => ("poison", 25),
        _ => return false,
    };
    consume(p, held);
    if let Some(effect) = EffectSpec::named(effect, 0, ticks) {
        e.add_mob_effect_by(effect, EffectCause::of(cause::FOOD));
    }
    true
}

/// A click on a panda. None when it does not care.
pub(crate) fn panda(
    p: &mut GameEntity,
    e: &mut GameEntity,
    held: &ItemStack,
    thunder: bool,
    creative: bool,
    fx: &mut Vec<Effect>,
) -> Option<bool> {
    if name_of(e) != "panda" {
        return None;
    }
    if thunder && e.panda_worried() {
        return Some(false);
    }
    if e.panda_on_back() {
        e.panda_stand_up();
        return Some(true);
    }
    if !e.eats(held) {
        return Some(false);
    }
    if let Some(m) = e.mob_mut()
        && m.x.target.is_some()
    {
        // Bamboo calms an angry panda.
        m.x.struck_back = true;
    }
    if feed(p, e, held, false, fx) {
        return Some(true);
    }
    if e.mob().is_some_and(|m| m.x.age < 0) {
        return Some(false);
    }
    let took = e.panda_takes_food(ItemStack::new(held.item, 1), creative, fx);
    if took {
        consume(p, held);
    }
    Some(took)
}

#[cfg(test)]
#[path = "feeding_tests.rs"]
mod tests;
