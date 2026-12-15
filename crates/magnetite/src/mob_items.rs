// Items a player uses on any mob and not on one kind alone.

use crate::game::GameEntity;
use crate::interact::place::{egg_kind, egg_stack_config};
use magnetite_data::entity_data::entity;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::item_info::patched;
use magnetite_entity::mob::state::breed_child;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_entity::{Effect, entity_rng, is_living_kind, new_mob};
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue};
use magnetite_text::Component;

/// The text of a name tag.
pub(crate) fn tag_name(held: &ItemStack) -> Option<Component> {
    if held.is_empty() || crate::mobs::item_name(held.item) != "name_tag" {
        return None;
    }
    match patched(held, "minecraft:custom_name")? {
        ComponentValue::Text(name) => Some(name.clone()),
        _ => None,
    }
}

/// A player names a living entity. False when a plugin stops it or the entity takes no name.
pub(crate) fn name_entity(player: i32, e: &mut GameEntity, name: Component) -> bool {
    if e.is_player() || !e.is_alive() || !is_living_kind(e.kind.id) {
        return false;
    }
    let mut name = Some(name);
    let mut persistent = true;
    if let Some(mut a) = hooks::fire(ids::NAME_ENTITY, |p| {
        let text = name.as_ref().map(|n| n.to_json().to_string());
        p.int(player)
            .entity(e.id, e.kind.name, e.pos.to_array())
            .str(&text.unwrap_or_default());
    }) {
        if a.cancelled() {
            return false;
        }
        if let (Some(other), Some(text), Some(keep)) = (a.int(), a.str(), a.int()) {
            // The plugin side already named another entity.
            if other != 0 {
                return true;
            }
            name = (!text.is_empty()).then(|| Component::from_json_str(&text));
            persistent = keep != 0;
        }
    }
    e.meta.set(
        entity::DATA_CUSTOM_NAME.index,
        MetaValue::OptionalComponent(name),
    );
    if let Some(m) = e.mob_mut() {
        m.x.persistent |= persistent;
    }
    true
}

/// True when a plugin stops a golden dandelion.
pub(crate) fn age_lock_stopped(player: i32, e: &GameEntity, held: &ItemStack) -> bool {
    hooks::cancelled(ids::AGE_LOCK, |p| {
        p.int(player)
            .entity(e.id, e.kind.name, e.pos.to_array())
            .item(held)
            .int(i32::from(!e.age_locked()));
    })
}

/// A spawn egg on a mob of its own kind brings a baby. False when it has none.
pub(crate) fn egg_baby(e: &GameEntity, egg: &ItemStack, op: bool, fx: &mut Vec<Effect>) -> bool {
    if egg_kind(egg) != Some(e.kind.name) || e.kind.name == "minecraft:parrot" {
        return false;
    }
    let made = breed_child(e, e).or_else(|| new_mob(0, e.kind, e.pos, entity_rng()));
    let Some(mut child) = made else {
        return false;
    };
    if !child.make_baby() {
        return false;
    }
    child.pos = e.pos;
    child.yaw = 0.0;
    child.pitch = 0.0;
    let mut child = egg_stack_config(child, egg, e.kind.name, op);
    child.birth.reason = SpawnReason::SpawnerEgg;
    if let Some(child) = crate::spawn_hooks::ask(child, e.dim) {
        fx.push(Effect::Spawn(Box::new(child)));
    }
    true
}

#[cfg(test)]
#[path = "mob_items_tests.rs"]
mod tests;
