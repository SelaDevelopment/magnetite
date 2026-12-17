// What an entity tells when it puts something on or takes it off.

use crate::entity::{Effect, Entity};
use crate::gameevent::GameEvent;
use crate::item_info::{SLOTS, equip_slot, equippable};
use crate::mob::equip::SADDLE;
use crate::sound::{packet_of, sound_id};
use magnetite_protocol::types::{Holder, ItemStack};

/// True when two stacks hold the same item with the same data.
pub fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.is_empty() && b.is_empty() || a.item == b.item && a.components == b.components
}

// The event of a stack that went in a slot.
pub(crate) fn event_of(stack: &ItemStack) -> GameEvent {
    if equippable(stack).is_some() {
        GameEvent::Equip
    } else {
        GameEvent::Unequip
    }
}

impl<P> Entity<P> {
    // The sound a plain saddle makes on this entity.
    fn saddle_sound(&self) -> Option<&'static str> {
        Some(match self.kind.name {
            "minecraft:pig" => "minecraft:entity.pig.saddle",
            "minecraft:strider" => "minecraft:entity.strider.saddle",
            "minecraft:camel" => "minecraft:entity.camel.saddle",
            "minecraft:camel_husk" => "minecraft:entity.camel_husk.saddle",
            _ if self.is_nautilus() => self.nautilus_saddle_sound(),
            _ => return None,
        })
    }

    /// The sound of a stack that went in an equipment slot.
    pub fn equip_sound(&self, slot: usize, stack: &ItemStack, seed: i64) -> Option<Effect> {
        if self.is_silent() || equip_slot(stack)? != *SLOTS.get(slot)? {
            return None;
        }
        let mut sound = equippable(stack)?.equip_sound.clone()?;
        let plain = sound_id("minecraft:entity.horse.saddle").map(Holder::Reference);
        if slot == SADDLE
            && plain.as_ref() == Some(&sound)
            && let Some(own) = self.saddle_sound()
        {
            sound = Holder::Reference(sound_id(own)?);
        }
        let source = magnetite_data::entity_facts::of(self.kind.id).source;
        Some(Effect::Sound {
            pos: self.pos,
            packet: packet_of(sound, source, self.pos, 1.0, 1.0, seed),
        })
    }

    /// The sound of a slot that took another stack.
    pub fn slot_sound(&mut self, slot: usize, old: &ItemStack) -> Option<Effect> {
        let new = self.equipment(slot);
        if same_item(old, &new) {
            return None;
        }
        let seed = self.rng.next_long();
        self.equip_sound(slot, &new, seed)
    }
}

#[cfg(test)]
#[path = "wear_tests.rs"]
mod tests;
