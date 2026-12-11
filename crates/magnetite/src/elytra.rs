// Elytra gliding, like Player.tryToStartFallFlying, LivingEntity.canGlide and updateFallFlying.

use crate::game::GameEntity;
use magnetite_inventory::stack as istack;
use magnetite_protocol::types::{ItemStack, MetaValue};

// Inventory slot and equipment slot name of every equipment slot a player has.
fn player_slots(e: &GameEntity) -> Vec<(usize, &'static str)> {
    let main = e.player().map_or(0, |p| p.inventory.selected);
    vec![
        (main, "mainhand"),
        (40, "offhand"),
        (36, "feet"),
        (37, "legs"),
        (38, "chest"),
        (39, "head"),
    ]
}

// A glider worn in its own slot that a use would not break, like canGlideUsing.
fn glides_with(item: &ItemStack, slot: &str) -> bool {
    if item.is_empty() || !istack::has(item, "glider") {
        return false;
    }
    let worn = magnetite_data::item_components::by_id(item.item, "minecraft:equippable")
        .and_then(|v| v.get("slot"))
        .and_then(|v| v.as_str())
        == Some(slot);
    let max = magnetite_block::items::stack::max_damage(item);
    let damage = magnetite_block::items::stack::damage(item);
    let breaks = magnetite_block::items::stack::is_damageable(item) && damage >= max - 1;
    worn && !breaks
}

/// True when the player may glide now, like canGlide.
pub(crate) fn can_glide(e: &GameEntity) -> bool {
    let Some(p) = e.player() else {
        return false;
    };
    if e.on_ground || e.vehicle.is_some() || crate::survival::effects::has_effect(e, "levitation") {
        return false;
    }
    player_slots(e)
        .into_iter()
        .any(|(i, slot)| glides_with(&p.inventory.slots[i], slot))
}

fn gliding(e: &GameEntity) -> bool {
    matches!(e.meta.get(0), Some(MetaValue::Byte(b)) if *b as u8 & 0x80 != 0)
}

/// The start fall flying command, like tryToStartFallFlying or else stopFallFlying.
pub(crate) fn try_start(e: &mut GameEntity) {
    let start = !gliding(e) && can_glide(e) && !e.in_water && !e.in_lava;
    crate::survival::set_flag_bit(e, 7, start);
}

/// One tick of gliding, it stops without a glider and wears the glider, like updateFallFlying.
pub(crate) fn tick(e: &mut GameEntity) {
    if !gliding(e) {
        if let Some(p) = e.player_mut() {
            p.actions.glide = 0;
        }
        return;
    }
    if !can_glide(e) {
        crate::survival::set_flag_bit(e, 7, false);
        return;
    }
    let ticks = e.player().map_or(0, |p| p.actions.glide) + 1;
    if let Some(p) = e.player_mut() {
        p.actions.glide = ticks;
    }
    let creative = e.player().is_some_and(|p| p.creative);
    if ticks % 10 != 0 || (ticks / 10) % 2 != 0 || creative {
        return;
    }
    let slots: Vec<usize> = {
        let Some(p) = e.player() else {
            return;
        };
        player_slots(e)
            .into_iter()
            .filter(|(i, slot)| glides_with(&p.inventory.slots[*i], slot))
            .map(|(i, _)| i)
            .collect()
    };
    if slots.is_empty() {
        return;
    }
    let pick = slots[e.rng.next_int(slots.len() as i32) as usize];
    let Some(mut item) = e.player().map(|p| p.inventory.slots[pick].clone()) else {
        return;
    };
    let (pid, rng) = (e.id, &mut e.rng);
    magnetite_entity::player_hooks::hurt(pid, &mut item, 1, &mut |b| rng.next_int(b));
    crate::mobs::set_slot(e, pick, item);
}
