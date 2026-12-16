// Inventories of mobs as plugins see them.

use super::Val;
use crate::game::GameEntity;
use crate::plugin_events::{item as put_item, parse_item};
use magnetite_entity::mob::equip::{BODY, MAINHAND, SADDLE};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::ItemStack;

/// Key prefix of a slot write that waits for the main window.
pub(super) const SLOT: &str = "slot:";

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

/// The slots of the inventory of a mob.
pub(super) fn slots(e: &GameEntity) -> Option<Vec<ItemStack>> {
    if e.mount_columns().is_some() {
        let mut out = vec![e.equipment(SADDLE), e.equipment(BODY)];
        out.extend(e.mount_items());
        return Some(out);
    }
    let name = kind(e);
    match name {
        "villager" => Some(e.villager_brain()?.inventory.clone()),
        "allay" => {
            // An allay carries more of the item it holds.
            let carry = e.mob()?.x.carry;
            let mut held = e.equipment(MAINHAND);
            held.count = carry;
            Some(vec![if carry > 0 && !held.is_empty() {
                held
            } else {
                ItemStack::empty()
            }])
        }
        _ => e.carried_items(),
    }
}

/// Sets one slot of the inventory of a mob.
pub(super) fn set_slot(e: &mut GameEntity, slot: usize, stack: ItemStack) -> Option<()> {
    if e.mount_columns().is_some() {
        match slot {
            0 => e.set_equipment(SADDLE, stack),
            1 => e.set_equipment(BODY, stack),
            _ => {
                let mut items = e.mount_items();
                *items.get_mut(slot - 2)? = stack;
                e.set_mount_items(items);
            }
        }
        return Some(());
    }
    let name = kind(e);
    match name {
        "villager" => {
            *e.villager_brain_mut()?.inventory.get_mut(slot)? = stack;
        }
        "allay" => {
            let held = e.equipment(MAINHAND);
            let same = !held.is_empty() && held.item == stack.item;
            if slot != 0 || !stack.is_empty() && !same {
                return None;
            }
            e.mob_mut()?.x.carry = if stack.is_empty() { 0 } else { stack.count };
        }
        _ => {
            if !e.set_carried_item(slot, stack) {
                return None;
            }
        }
    }
    Some(())
}

// A sulfur cube swallows a stack. An empty stack spits the old one out.
fn swallow(e: &mut GameEntity, stack: &ItemStack, fx: &mut Vec<magnetite_entity::Effect>) -> bool {
    if !stack.is_empty() {
        return e.sulfur_swallow(stack, fx);
    }
    let old = e.equipment(BODY);
    if old.is_empty() || e.mob().is_none_or(|m| m.x.age < 0) {
        return false;
    }
    let h = f64::from(e.size().height) * 0.5;
    crate::dispense_entity::drop_at(e, old, h, fx);
    e.set_equipment(BODY, ItemStack::empty());
    true
}

/// A queued slot write as a property.
pub(super) fn slot_write(key: &str, v: &Val, e: &mut GameEntity) -> Option<()> {
    let slot = key.strip_prefix(SLOT)?.parse().ok()?;
    match v {
        Val::Item(stack) => set_slot(e, slot, stack.clone()),
        _ => None,
    }
}

impl crate::host::GameHost {
    /// Reads every slot of a mob inventory.
    pub(crate) fn mob_items(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        use crate::host_ops::Pending;
        let id = r.int().ok_or(-1)?;
        let mode = r.int().ok_or(-1)?;
        if mode == 0 {
            let live = crate::world_access::game(|g| g.ent(id).map(slots)).ok_or(-2)?;
            // An entity a plugin spawned this tick waits in the queue.
            let items = live
                .unwrap_or_else(|| self.edit_queued(id, |_, e| slots(e)).flatten())
                .ok_or(-1)?;
            w.int(items.len() as i32);
            for s in &items {
                put_item(w, s);
            }
            return Ok(());
        }
        if mode == 2 {
            let stack = parse_item(r.bytes().ok_or(-1)?);
            let done = crate::world_access::game_mut(|g| {
                g.land_spawns(&[id]);
                let e = g.entities.get_mut(id)?;
                if kind(e) != "sulfur_cube" {
                    return None;
                }
                let mut fx = Vec::new();
                let done = swallow(e, &stack, &mut fx);
                g.apply_effects(fx);
                Some(done)
            })
            .ok_or(-3)?
            .ok_or(-1)?;
            w.int(i32::from(done));
            return Ok(());
        }
        let slot = r.int().ok_or(-1)?;
        let stack = parse_item(r.bytes().ok_or(-1)?);
        let at = usize::try_from(slot).map_err(|_| -1)?;
        let queued = self.edit_queued(id, |_, e| set_slot(e, at, stack.clone()).is_some());
        if let Some(done) = queued {
            return if done { Ok(()) } else { Err(-1) };
        }
        let key = format!("{SLOT}{slot}");
        let v = Val::Item(stack);
        match crate::world_access::game_mut(|g| super::apply(g, id, &key, &v)) {
            Some(Some(())) => Ok(()),
            Some(None) => Err(-1),
            None => {
                self.ops.lock().pending.push(Pending::MobState(id, key, v));
                Ok(())
            }
        }
    }
}
