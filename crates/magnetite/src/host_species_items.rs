// Inventories of mobs as plugins see them, such as a mount saddle, body armor and chest.

use super::Val;
use crate::game::GameEntity;
use crate::plugin_events::{item as put_item, parse_item};
use magnetite_entity::mob::equip::{BODY, MAINHAND, SADDLE};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

/// Key prefix of a slot write that waits for the main window.
pub(super) const SLOT: &str = "slot:";

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

// Size of a saved inventory the mob logic does not keep, like the SimpleContainer of each kind.
fn saved_size(name: &str) -> Option<usize> {
    Some(match name {
        "piglin" | "wandering_trader" => 8,
        "pillager" => 5,
        _ => return None,
    })
}

// The saved inventory, each stack in its slot when it has one, else in the first free slot.
fn saved_items(e: &GameEntity, size: usize) -> Vec<ItemStack> {
    let mut out = vec![ItemStack::empty(); size];
    let list = match super::table::tag(e, "Inventory") {
        Some(Tag::List(l)) => l.as_slice(),
        _ => &[],
    };
    for c in list.iter().filter_map(Tag::as_compound) {
        let Some(stack) = magnetite_entity::item_from_nbt(c) else {
            continue;
        };
        let at = c
            .get("Slot")
            .and_then(Tag::as_i64)
            .and_then(|s| usize::try_from(s).ok())
            .filter(|&s| s < size && out[s].is_empty())
            .or_else(|| out.iter().position(ItemStack::is_empty));
        if let Some(at) = at {
            out[at] = stack;
        }
    }
    out
}

// Keeps the saved inventory in slot order, like storeAsItemList, with the slot of each stack.
fn put_saved_items(e: &mut GameEntity, items: &[ItemStack]) {
    let list: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, s)| {
            let mut c: Compound = magnetite_entity::item_to_nbt(s);
            c.insert("Slot".into(), Tag::Byte(i as i8));
            Tag::Compound(c)
        })
        .collect();
    super::table::put_tag(e, "Inventory", Some(Tag::List(list)));
}

/// The slots of the inventory of a mob, none for mobs without one.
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
            // An allay carries more of the item it holds, kept as a count.
            let carry = e.mob()?.x.carry;
            let mut held = e.equipment(MAINHAND);
            held.count = carry;
            Some(vec![if carry > 0 && !held.is_empty() {
                held
            } else {
                ItemStack::empty()
            }])
        }
        _ => saved_size(name).map(|n| saved_items(e, n)),
    }
}

/// Sets one slot of the inventory of a mob, none when it has no such slot or cannot hold it.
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
            let mut items = saved_items(e, saved_size(name)?);
            *items.get_mut(slot)? = stack;
            put_saved_items(e, &items);
        }
    }
    Some(())
}

// A sulfur cube swallows a stack, like the Paper swallow. An empty stack spits the old one out.
fn swallow(e: &mut GameEntity, stack: &ItemStack, fx: &mut Vec<magnetite_entity::Effect>) -> bool {
    if !stack.is_empty() {
        return e.sulfur_swallow(stack, fx);
    }
    let old = e.equipment(BODY);
    if old.is_empty() || e.mob().is_none_or(|m| m.x.age < 0) {
        return false;
    }
    let h = f64::from(e.kind.height) * 0.5;
    crate::dispense_entity::drop_at(e, old, h, fx);
    e.set_equipment(BODY, ItemStack::empty());
    true
}

/// A queued slot write as a property, a slot key with the stack.
pub(super) fn slot_write(key: &str, v: &Val, e: &mut GameEntity) -> Option<()> {
    let slot = key.strip_prefix(SLOT)?.parse().ok()?;
    match v {
        Val::Item(stack) => set_slot(e, slot, stack.clone()),
        _ => None,
    }
}

impl crate::host::GameHost {
    /// Op 127, reads every slot of a mob inventory, sets one, or makes a sulfur cube swallow.
    pub(crate) fn mob_items(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        use crate::host_ops::Pending;
        let id = r.int().ok_or(-1)?;
        let mode = r.int().ok_or(-1)?;
        if mode == 0 {
            let items = crate::world_access::game(|g| g.ent(id).and_then(slots))
                .ok_or(-2)?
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
