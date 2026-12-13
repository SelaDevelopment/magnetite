// Numbered item slots of players, other entities and container blocks, for the item command, slot sources and slots loot.

use crate::game::{Game, GameEntity, PlayerSim};
use magnetite_entity::mob::equip;
use magnetite_entity::slot_source::SlotOwner;
use magnetite_entity::{Effect, NEUTRAL, PLAYERS, item_from_nbt, item_to_nbt};
use magnetite_nbt::Compound;
use magnetite_protocol::packets::play::SetPlayerInventory;
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;

// Inventory index of a held or worn numbered slot of a player.
fn player_worn(slot: i32, selected: usize) -> Option<usize> {
    Some(match slot {
        98 => selected,
        99 => 40,
        100 => 36,
        101 => 37,
        102 => 38,
        103 => 39,
        _ => return None,
    })
}

// Equipment slot name of a worn numbered slot.
fn worn_name(slot: i32) -> Option<&'static str> {
    Some(match slot {
        100 => "feet",
        101 => "legs",
        102 => "chest",
        105 => "body",
        106 => "saddle",
        _ => return None,
    })
}

// Equipment index of a numbered equipment slot of a mob.
fn mob_index(slot: i32) -> Option<usize> {
    Some(match slot {
        98 => equip::MAINHAND,
        99 => equip::OFFHAND,
        100 => equip::FEET,
        101 => equip::LEGS,
        102 => equip::CHEST,
        103 => equip::HEAD,
        105 => equip::BODY,
        106 => equip::SADDLE,
        _ => return None,
    })
}

/// Stack in a numbered slot of a player, like Player getSlot.
fn player_slot(p: &PlayerSim, slot: i32) -> Option<ItemStack> {
    match slot {
        499 => Some(crate::containers::carried(p)),
        500..=503 => Some(crate::containers::craft_slot(p, (slot - 500) as usize)),
        0..=35 => p.inventory.slots.get(slot as usize).cloned(),
        200..=226 => Some(crate::containers::ender_slot(p, (slot - 200) as usize)),
        105 | 106 => Some(crate::containers::extra_worn(p, (slot - 105) as usize)),
        _ => {
            player_worn(slot, p.inventory.selected).and_then(|i| p.inventory.slots.get(i).cloned())
        }
    }
}

/// Copies out every numbered slot an entity has, for loot rolled away from the game.
pub(crate) fn snapshot(e: &GameEntity) -> magnetite_entity::SlotSnapshot {
    match e.player() {
        Some(p) => magnetite_entity::SlotSnapshot::of(e.id, |n| player_slot(p, n)),
        None => e.slot_snapshot(),
    }
}

// Writes an inventory slot of a player and tells its client.
fn set_inventory(p: &mut PlayerSim, i: usize, s: ItemStack) {
    if i >= p.inventory.slots.len() {
        return;
    }
    p.inventory.slots[i] = s.clone();
    p.host.inventory.lock()[i] = s.clone();
    p.link.send(&SetPlayerInventory {
        slot: i as i32,
        item: s,
    });
}

// Puts a stack in a numbered slot of a player, like the slot accesses of Player getSlot.
fn set_player_slot(e: &mut GameEntity, slot: i32, item: ItemStack, fx: &mut Vec<Effect>) -> bool {
    let seed = e.rng.next_long();
    let Some(p) = e.player_mut() else {
        return false;
    };
    match slot {
        499 => crate::containers::set_carried(p, item),
        500..=503 => crate::containers::set_craft_slot(p, (slot - 500) as usize, item),
        0..=35 => set_inventory(p, slot as usize, item),
        200..=226 => crate::containers::set_ender_slot(p, (slot - 200) as usize, item),
        _ => {
            // Worn slots only take items that go there, like createEquipmentSlotAccess.
            if let Some(name) = worn_name(slot)
                && !item.is_empty()
                && magnetite_entity::worn_slot(&item) != Some(name)
            {
                return false;
            }
            if matches!(slot, 105 | 106) {
                let i = (slot - 105) as usize;
                let old = crate::containers::extra_worn(p, i);
                let quiet = p.game_mode == magnetite_command::GameMode::Spectator;
                crate::containers::set_extra_worn(p, i, item.clone());
                if !quiet {
                    fx.extend(equip_sound(e, 6 + i, &old, &item, PLAYERS));
                }
                return true;
            }
            let Some(i) = player_worn(slot, p.inventory.selected) else {
                return false;
            };
            let old = p.inventory.slots[i].clone();
            set_inventory(p, i, item);
            fx.extend(crate::player_equip::equip_sound(e, i, &old, seed));
        }
    }
    true
}

// The equip sound a living entity makes when a worn stack changes, like LivingEntity onEquipItem.
fn equip_sound(
    e: &mut GameEntity,
    index: usize,
    old: &ItemStack,
    new: &ItemStack,
    source: i32,
) -> Option<Effect> {
    let same = old.item == new.item && old.components == new.components;
    if same || new.is_empty() || e.is_silent() {
        return None;
    }
    let name = magnetite_entity::worn_slot(new)?;
    let names = [
        "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
    ];
    if names.get(index) != Some(&name) {
        return None;
    }
    let sound = crate::dispense_entity::equip_sound(e, index, new);
    let seed = e.rng.next_long();
    let packet = magnetite_entity::sound_packet(&sound, source, e.pos, 1.0, 1.0, seed)?;
    Some(Effect::Sound { pos: e.pos, packet })
}

impl Game {
    /// Stack in a numbered slot of an entity or container block, none when there is no such slot, like getSlot.
    pub(crate) fn slot_stack(&self, owner: SlotOwner, slot: i32) -> Option<ItemStack> {
        match owner {
            SlotOwner::Entity(id) => {
                let e = self.ent(id)?;
                match e.player() {
                    Some(p) => player_slot(p, slot),
                    None => e.slot_item(slot),
                }
            }
            SlotOwner::Block(pos) => {
                let cell = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
                // Safe because commands run in the main window while no stage holds chunks.
                let chunk = unsafe { cell.get() };
                let be = chunk
                    .block_entities
                    .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))?;
                magnetite_block::blocks::container_slot(be, usize::try_from(slot).ok()?)
            }
        }
    }

    /// Rolls the loot of a container or chest vehicle nothing opened yet, like its slot access.
    pub(crate) fn open_slots(&mut self, owner: SlotOwner) {
        match owner {
            SlotOwner::Entity(id) => {
                if let Some(e) = self.entities.get_mut(id) {
                    crate::plugin_entity_ext::unpack(e, None);
                }
            }
            SlotOwner::Block(pos) => {
                let cell = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4));
                // Safe because commands run in the main window while no stage holds chunks.
                let sealed = cell.is_some_and(|c| {
                    let key = magnetite_world::local_key(pos[0], pos[1], pos[2]);
                    let be = unsafe { c.get() }.block_entities.get(&key);
                    be.is_some_and(|be| be.data.contains_key("LootTable"))
                });
                if sealed {
                    self.with_level(|l| {
                        magnetite_block::container_loot::unpack(l, pos, None);
                    });
                }
            }
        }
    }

    // Puts a stack in a numbered slot, false when the slot refuses it, and a quiet write makes no sound.
    fn write_slot(&mut self, owner: SlotOwner, slot: i32, item: ItemStack, sound: bool) -> bool {
        match owner {
            SlotOwner::Entity(id) => {
                let mut fx = Vec::new();
                let Some(e) = self.entities.get_mut(id) else {
                    return false;
                };
                let done = if e.is_player() {
                    set_player_slot(e, slot, item, &mut fx)
                } else {
                    let old = e.slot_item(slot);
                    if old.is_some() {
                        crate::plugin_entity_ext::unpack(e, None);
                    }
                    let done = e.set_slot_item(slot, item.clone(), &mut fx);
                    let worn = e.mob().is_some() || e.kind.name == "minecraft:armor_stand";
                    if done
                        && worn
                        && sound
                        && let (Some(i), Some(old)) = (mob_index(slot), old)
                    {
                        fx.extend(equip_sound(e, i, &old, &item, NEUTRAL));
                    }
                    done
                };
                if !sound {
                    fx.retain(|f| !matches!(f, Effect::Sound { .. }));
                }
                self.apply_effects(fx);
                done
            }
            SlotOwner::Block(pos) => {
                if self.slot_stack(owner, slot).is_none() {
                    return false;
                }
                let at = slot as usize;
                self.with_level(|l| magnetite_block::blocks::set_container_slot(l, pos, at, item))
            }
        }
    }

    /// True when the block entity at a position is a container, like the item command checks.
    pub(crate) fn is_container_at(&self, pos: [i32; 3]) -> bool {
        let Some(cell) = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4)) else {
            return false;
        };
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        chunk
            .block_entities
            .get(&magnetite_world::local_key(pos[0], pos[1], pos[2]))
            .is_some_and(|be| magnetite_block::blocks::item_container_size(&be.kind).is_some())
    }

    /// Saved form of a numbered slot, empty for an empty slot.
    pub(crate) fn slot_nbt(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        let s = self.slot_stack(owner, slot)?;
        Some(if s.is_empty() {
            Compound::new()
        } else {
            item_to_nbt(&s)
        })
    }

    /// Puts a saved stack in a numbered slot, false when it is no valid stack or the slot refuses it.
    pub(crate) fn set_slot_nbt(&mut self, owner: SlotOwner, slot: i32, item: &Compound) -> bool {
        self.write_slot_nbt(owner, slot, item, true)
    }

    /// Writes back a saved stack changed in place, quietly like a stack edited where it lies.
    pub(crate) fn put_slot_nbt(&mut self, owner: SlotOwner, slot: i32, item: &Compound) {
        self.write_slot_nbt(owner, slot, item, false);
    }

    fn write_slot_nbt(
        &mut self,
        owner: SlotOwner,
        slot: i32,
        item: &Compound,
        sound: bool,
    ) -> bool {
        let stack = if magnetite_entity::slot_source::is_empty(item) {
            ItemStack::empty()
        } else {
            match item_from_nbt(item) {
                Some(s) => s,
                None => return false,
            }
        };
        self.write_slot(owner, slot, stack, sound)
    }
}

/// The live slots of the game, for slots entries of loot the game rolls.
pub(crate) struct GameSlots<'a>(pub &'a Game);

impl magnetite_entity::loot::LootSlots for GameSlots<'_> {
    fn slot(&self, owner: SlotOwner, slot: i32) -> Option<Compound> {
        self.0.slot_nbt(owner, slot)
    }
}

#[cfg(test)]
#[path = "item_slots_tests.rs"]
mod tests;
