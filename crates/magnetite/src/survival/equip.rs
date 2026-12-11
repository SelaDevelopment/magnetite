// Armor and held items change attributes, kept in step with the inventory.

use super::state;
use crate::game::GameEntity;
use magnetite_entity::{Modifier, item_info};

/// Re applies item attribute modifiers when worn or held items changed.
pub(crate) fn sync(e: &mut GameEntity) {
    // Enchantment modifiers and location effects follow every change of a worn stack.
    let changed = crate::combat::sync_worn(e);
    let Some(p) = e.player() else {
        return;
    };
    let sel = p.inventory.selected;
    let slots = [
        ("feet", 36),
        ("legs", 37),
        ("chest", 38),
        ("head", 39),
        ("mainhand", sel),
        ("offhand", 40),
    ];
    let mut sig = [0i32; 6];
    for (i, &(_, idx)) in slots.iter().enumerate() {
        let s = &p.inventory.slots[idx];
        sig[i] = if s.is_empty() { 0 } else { s.item + 1 };
    }
    if state(e).is_none_or(|s| s.equip_sig == sig) && !changed {
        return;
    }
    let mut add = Vec::new();
    if let Some(p) = e.player() {
        for &(name, idx) in &slots {
            let s = &p.inventory.slots[idx];
            if s.is_empty() {
                continue;
            }
            for m in item_info::attribute_modifiers(s) {
                if item_info::slot_matches(&m.slot, name) {
                    add.push((m.attribute, m.id, m.amount, m.op));
                }
            }
        }
    }
    let Some(st) = state(e) else {
        return;
    };
    st.equip_sig = sig;
    for (attr, id) in std::mem::take(&mut st.equip_mods) {
        st.attrs.remove_modifier(&attr, &id);
    }
    for (attr, id, amount, op) in add {
        st.attrs.add_modifier(
            &attr,
            Modifier {
                id: id.clone(),
                amount,
                op,
            },
        );
        st.equip_mods.push((attr, id));
    }
}

/// Damage of a hit with the held item, from the attack damage attribute.
pub(crate) fn attack_damage(e: &mut GameEntity) -> f32 {
    sync(e);
    state(e).map_or(1.0, |s| s.attrs.value("attack_damage") as f32)
}
