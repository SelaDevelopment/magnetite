// Experience levels and points with the vanilla formulas.

use super::state;
use crate::game::GameEntity;
use magnetite_entity::enchant_fx::{SLOTS, count_in_slot};
use magnetite_entity::enchant_values::repaired;
use magnetite_entity::{Effect, Rng, item_info, mth, sound_packet};
use magnetite_protocol::packets::play::SetPlayerInventory;
use magnetite_protocol::types::ComponentValue;

/// Points needed to finish a level.
pub(crate) fn needed(level: i32) -> i32 {
    if level >= 30 {
        112 + (level - 30) * 9
    } else if level >= 15 {
        37 + (level - 15) * 5
    } else {
        7 + level * 2
    }
}

/// Adds levels.
pub(crate) fn give_levels(e: &mut GameEntity, amount: i32, tick: u64, fx: &mut Vec<Effect>) {
    if amount == 0 {
        return;
    }
    let Some(st) = state(e) else {
        return;
    };
    st.xp_level = st.xp_level.saturating_add(amount);
    if st.xp_level < 0 {
        st.xp_level = 0;
        st.xp_progress = 0.0;
        st.xp_total = 0;
    }
    let level = st.xp_level;
    if amount > 0 && level % 5 == 0 && st.last_levelup + 100 < tick as i64 {
        st.last_levelup = tick as i64;
        let vol = if level > 30 { 1.0 } else { level as f32 / 30.0 };
        if let Some(packet) = sound_packet(
            "minecraft:entity.player.levelup",
            magnetite_entity::PLAYERS,
            e.pos,
            vol * 0.75,
            1.0,
            tick as i64,
        ) {
            fx.push(Effect::Sound { pos: e.pos, packet });
        }
    }
}

/// Adds points.
pub(crate) fn give_experience_points(
    e: &mut GameEntity,
    amount: i32,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    let Some(st) = state(e) else {
        return;
    };
    st.score = st.score.saturating_add(amount);
    st.xp_progress += amount as f32 / needed(st.xp_level) as f32;
    st.xp_total = st.xp_total.saturating_add(amount).max(0);
    while state(e).is_some_and(|s| s.xp_progress < 0.0) {
        let Some(st) = state(e) else { return };
        let remaining = st.xp_progress * needed(st.xp_level) as f32;
        let had_level = st.xp_level > 0;
        give_levels(e, -1, tick, fx);
        let Some(st) = state(e) else { return };
        st.xp_progress = if had_level {
            1.0 + remaining / needed(st.xp_level) as f32
        } else {
            0.0
        };
    }
    while state(e).is_some_and(|s| s.xp_progress >= 1.0) {
        let Some(st) = state(e) else { return };
        st.xp_progress = (st.xp_progress - 1.0) * needed(st.xp_level) as f32;
        give_levels(e, 1, tick, fx);
        let Some(st) = state(e) else { return };
        st.xp_progress /= needed(st.xp_level) as f32;
    }
}

/// Sets the points inside the current level.
pub(crate) fn set_points(e: &mut GameEntity, amount: i32) {
    if let Some(st) = state(e) {
        let limit = needed(st.xp_level) as f32;
        let max = (limit - 1.0) / limit;
        st.xp_progress = mth::clamp(amount as f32 / limit, 0.0, max);
    }
}

/// Sets the level without touching the progress.
pub(crate) fn set_levels(e: &mut GameEntity, level: i32) {
    if let Some(st) = state(e) {
        st.xp_level = level;
    }
}

// Rust equipment index of a mending slot.
fn equipment_index(slot: usize) -> usize {
    match slot {
        40 => 1,
        36..=39 => slot - 34,
        _ => 0,
    }
}

/// Repairs mending items with orb experience and returns the leftover points.
pub(crate) fn repair_with_xp(e: &mut GameEntity, mut amount: i32, orb: (i32, [f64; 3])) -> i32 {
    let pid = e.id;
    while amount > 0 {
        let Some(p) = e.player() else {
            return amount;
        };
        let sel = p.inventory.selected;
        let slots = [sel, 40, 36, 37, 38, 39];
        // An item counts once for each enchantment that repairs it.
        let candidates: Vec<usize> = slots
            .into_iter()
            .zip(SLOTS)
            .flat_map(|(i, slot)| {
                let s = &p.inventory.slots[i];
                let hurt = !s.is_empty() && item_info::damage(s) > 0;
                let times = if hurt {
                    count_in_slot(s, "repair_with_xp", slot)
                } else {
                    0
                };
                std::iter::repeat_n(i, times)
            })
            .collect();
        if candidates.is_empty() {
            return amount;
        }
        let pick = candidates[e.rng.next_int(candidates.len() as i32) as usize];
        let mut rng = Rng::new(e.rng.next_long() as u64);
        let Some(p) = e.player_mut() else {
            return amount;
        };
        let stack = &mut p.inventory.slots[pick];
        let to_repair = repaired(stack, amount, &mut rng);
        let mut repair = to_repair.min(item_info::damage(stack));
        if crate::player_events::mend_listening() {
            let consumed = if repair > 0 {
                repair * amount / to_repair
            } else {
                0
            };
            let slot = equipment_index(pick);
            match crate::player_events::item_mend(pid, stack, slot, orb, repair, consumed) {
                Some(r) => repair = r,
                None => return amount,
            }
        }
        let left = (item_info::damage(stack) - repair).max(0);
        if let Some(id) = magnetite_data::registries::DATA_COMPONENT_TYPE.id("damage") {
            magnetite_entity::put_component(stack, id as i32, ComponentValue::VarInt(left));
        }
        let now = stack.clone();
        p.host.inventory.lock()[pick] = now.clone();
        p.link.send(&SetPlayerInventory {
            slot: pick as i32,
            item: now,
        });
        if repair <= 0 {
            return 0;
        }
        amount -= repair * amount / to_repair;
        if amount <= 0 {
            return 0;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::needed;

    #[test]
    fn level_costs() {
        assert_eq!(needed(0), 7);
        assert_eq!(needed(14), 35);
        assert_eq!(needed(15), 37);
        assert_eq!(needed(30), 112);
    }
}
