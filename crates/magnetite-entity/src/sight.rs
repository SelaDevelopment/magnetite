// How well mobs see an entity, and draws from the level random.

use crate::entity::{Entity, Level};
use crate::item_info::{default_component, patched};
use crate::math::Rng;
use magnetite_protocol::types::{ComponentValue, HolderIdSet, ItemStack, MetaValue};
use serde_json::Value;

/// Equipment slot names in vanilla EquipmentSlot order.
const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

// True when an entity type set names a looker type, by id, name or tag.
fn json_names(v: &Value, looker: u32) -> bool {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => crate::ext::in_entity_tag(looker, tag),
            None => magnetite_data::entities::by_name(s).is_some_and(|k| k.id == looker),
        },
        Value::Array(list) => list.iter().any(|x| json_names(x, looker)),
        _ => false,
    }
}

// The equippable slot of a stack by name, patched first.
pub(crate) fn equip_slot(stack: &ItemStack) -> Option<&'static str> {
    if let Some(ComponentValue::Equippable(e)) = patched(stack, "equippable") {
        return SLOTS.get(usize::try_from(e.slot).ok()?).copied();
    }
    let slot = default_component(stack, "equippable")?
        .get("slot")?
        .as_str()?;
    SLOTS.iter().find(|s| **s == slot).copied()
}

/// True when an entity type may wear or hold a stack in a slot by its equippable component.
pub(crate) fn fits(stack: &ItemStack, slot: &str, kind: u32) -> bool {
    let Some(own) = equip_slot(stack) else {
        return slot == "mainhand";
    };
    if own != slot {
        return false;
    }
    if let Some(ComponentValue::Equippable(e)) = patched(stack, "equippable") {
        return match &e.allowed_entities {
            None => true,
            Some(HolderIdSet::Tag(t)) => crate::ext::in_entity_tag(kind, t.trim_start_matches('#')),
            Some(HolderIdSet::Ids(ids)) => ids.iter().any(|&i| i as u32 == kind),
        };
    }
    default_component(stack, "equippable")
        .and_then(|v| v.get("allowed_entities"))
        .is_none_or(|v| json_names(v, kind))
}

/// The visibility factor a stack worn in a slot gives a looker type. None when it does not apply.
pub fn worn_visibility(stack: &ItemStack, slot: &str, looker: u32) -> Option<f64> {
    if stack.is_empty() || equip_slot(stack) != Some(slot) {
        return None;
    }
    if let Some(ComponentValue::MobVisibility(m)) = patched(stack, "mob_visibility") {
        let names = match &m.entity_types {
            HolderIdSet::Tag(t) => crate::ext::in_entity_tag(looker, t.trim_start_matches('#')),
            HolderIdSet::Ids(ids) => ids.iter().any(|&i| i as u32 == looker),
        };
        return names.then_some(f64::from(m.visibility));
    }
    let v = default_component(stack, "mob_visibility")?;
    let names = v
        .get("targeting_entity_types")
        .is_some_and(|t| json_names(t, looker));
    let vis = v.get("visibility").and_then(Value::as_f64).unwrap_or(1.0);
    names.then_some(f64::from(vis as f32))
}

/// How far a looker type sees an entity. Gear lists worn stacks by slot.
pub fn visibility_percent(
    sneaking: bool,
    invisible: bool,
    gear: &[(&str, &ItemStack)],
    looker: u32,
) -> f64 {
    let mut v = 1.0;
    if sneaking {
        v *= 0.8;
    }
    if invisible {
        // The share of the four armor slots that hold something, at least a tenth.
        let worn = gear
            .iter()
            .filter(|(s, i)| matches!(*s, "feet" | "legs" | "chest" | "head") && !i.is_empty())
            .count();
        let cover = (worn as f32 / 4.0).max(0.1);
        v *= 0.7 * f64::from(cover);
    }
    for (slot, stack) in gear {
        if let Some(f) = worn_visibility(stack, slot, looker) {
            v *= f;
        }
    }
    v.clamp(0.0, 10.0)
}

impl<P> Entity<P> {
    /// How far a looker type sees this mob, from invisibility and its gear.
    pub fn mob_visibility(&self, looker: u32) -> f64 {
        let invisible = matches!(
            self.meta
                .get(magnetite_data::entity_data::entity::DATA_SHARED_FLAGS_ID.index),
            Some(MetaValue::Byte(b)) if b & 0x20 != 0
        );
        let Some(m) = self.mob() else {
            return visibility_percent(false, invisible, &[], looker);
        };
        let eq = &m.x.equip;
        let worn = eq.slots.iter().chain([&eq.body, &eq.saddle]);
        let gear: Vec<(&str, &ItemStack)> = SLOTS.iter().copied().zip(worn).collect();
        visibility_percent(false, invisible, &gear, looker)
    }

    /// Runs draws on the level random, or on the entity random when the world keeps none.
    pub(crate) fn level_draw<R>(&mut self, level: &impl Level, f: impl FnOnce(&mut Rng) -> R) -> R {
        match level.level_rng() {
            Some(r) => f(&mut r.borrow_mut()),
            None => f(&mut self.rng),
        }
    }
}

/// Runs draws on the level random, or on a stand in when the world keeps none.
pub(crate) fn level_draw_or<R>(
    level: &impl Level,
    stand_in: &mut Rng,
    f: impl FnOnce(&mut Rng) -> R,
) -> R {
    match level.level_rng() {
        Some(r) => f(&mut r.borrow_mut()),
        None => f(stand_in),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str) -> ItemStack {
        ItemStack::new(magnetite_data::registries::ITEM.id(name).unwrap() as i32, 1)
    }

    fn kind(name: &str) -> u32 {
        magnetite_data::entities::by_name(name).unwrap().id
    }

    #[test]
    fn sneaking_invisibility_and_heads_shrink_the_range_like_vanilla() {
        let empty = ItemStack::empty();
        let none: [(&str, &ItemStack); 0] = [];
        let villager = kind("minecraft:villager");
        assert_eq!(visibility_percent(false, false, &none, villager), 1.0);
        assert!((visibility_percent(true, false, &none, villager) - 0.8).abs() < 1e-12);
        // Invisible and bare counts a tenth of armor cover.
        let bare = visibility_percent(false, true, &none, villager);
        assert!((bare - 0.7 * f64::from(0.1f32)).abs() < 1e-12);
        let helmet = stack("iron_helmet");
        let boots = stack("iron_boots");
        let half = [("head", &helmet), ("feet", &boots), ("legs", &empty)];
        assert!((visibility_percent(false, true, &half, villager) - 0.35).abs() < 1e-9);
        // A zombie head hides from zombies only, and only when worn on the head.
        let head = stack("zombie_head");
        let zombie = kind("minecraft:zombie");
        let worn = [("head", &head)];
        assert_eq!(visibility_percent(false, false, &worn, zombie), 0.5);
        assert_eq!(visibility_percent(false, false, &worn, villager), 1.0);
        let held = [("mainhand", &head)];
        assert_eq!(visibility_percent(false, false, &held, zombie), 1.0);
        let all = visibility_percent(true, true, &[("head", &head)], zombie);
        assert!((all - 0.8 * 0.7 * 0.25 * 0.5).abs() < 1e-9);
    }
}
