// Numbered item slots of entities.

use crate::entity::{Body, Effect, Entity};
use crate::ext::Ext;
use crate::item_nbt::{item_from_nbt, item_to_nbt};
use crate::mob::equip;
use crate::thing::ThingKind;
use magnetite_data::entity_data::{abstract_chested_horse, fireball};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

// Equipment index behind a numbered slot.
fn equipment_index(slot: i32) -> Option<usize> {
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

// Equipment slot names in index order.
const NAMES: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

/// Equipment slot name an item is worn in.
pub fn worn_slot(stack: &ItemStack) -> Option<&'static str> {
    crate::item_info::equip_slot(stack)
}

// Mobs that keep picked up items in an inventory.
fn carried_size(name: &str) -> Option<usize> {
    match name {
        "minecraft:piglin" | "minecraft:wandering_trader" => Some(8),
        "minecraft:pillager" => Some(5),
        "minecraft:allay" => Some(1),
        _ => None,
    }
}

// Donkeys, mules and llamas.
fn chested(name: &str) -> bool {
    matches!(
        name,
        "minecraft:donkey" | "minecraft:mule" | "minecraft:llama" | "minecraft:trader_llama"
    )
}

// How a thing keeps the stack of its slots.
enum Held {
    Arrow,
    Fireball,
    Display,
    Frame,
    Chest,
    Other,
}

fn stack_of(name: &str) -> ItemStack {
    magnetite_data::registries::ITEM
        .id(name)
        .map_or_else(ItemStack::empty, |i| ItemStack::new(i as i32, 1))
}

// Stack cut to what a simple container slot holds.
fn limited(mut s: ItemStack) -> ItemStack {
    if !s.is_empty() {
        s.count = s
            .count
            .min(magnetite_data::items::max_stack_size(s.item).min(99));
    }
    s
}

impl<P> Entity<P> {
    /// Whether an entity may use an equipment slot by index.
    fn can_use_slot(&self, index: usize) -> bool {
        let short = self
            .kind
            .name
            .strip_prefix("minecraft:")
            .unwrap_or(self.kind.name);
        let grown = || self.is_alive() && !self.is_young();
        match short {
            "armor_stand" => {
                index != equip::BODY && index != equip::SADDLE && !self.stand_slot_locked(index)
            }
            "horse" | "llama" | "trader_llama" | "skeleton_horse" | "zombie_horse" => true,
            "donkey" | "mule" | "camel" | "camel_husk" if index == equip::SADDLE => {
                grown() && self.horse_tamed()
            }
            "nautilus" | "zombie_nautilus" if index == equip::SADDLE || index == equip::BODY => {
                grown() && self.nautilus_tame()
            }
            "pig" | "strider" if index == equip::SADDLE => grown(),
            "happy_ghast" | "sulfur_cube" if index == equip::BODY => grown(),
            _ => true,
        }
    }

    /// Equipment slot an item goes to on this entity.
    pub(crate) fn slot_for_item(&self, stack: &ItemStack) -> usize {
        crate::item_info::equip_slot(stack)
            .and_then(|n| NAMES.iter().position(|s| *s == n))
            .filter(|&i| self.can_use_slot(i))
            .unwrap_or(equip::MAINHAND)
    }

    fn worn(&self, index: usize) -> Option<ItemStack> {
        if self.kind.name == "minecraft:armor_stand" {
            return Some(if index < 6 {
                self.stand_item(index).unwrap_or_else(ItemStack::empty)
            } else {
                ItemStack::empty()
            });
        }
        self.mob().map(|_| self.equipment(index))
    }

    /// Items of the inventory of a piglin, pillager or wandering trader.
    pub fn carried_items(&self) -> Option<Vec<ItemStack>> {
        let size = carried_size(self.kind.name)?;
        let mut v = self.mob()?.x.carried.clone();
        v.resize(size, ItemStack::empty());
        Some(v)
    }

    /// True when the inventory has room for some of a stack.
    pub(crate) fn carries_more(&self, stack: &ItemStack) -> bool {
        let max = magnetite_data::items::max_stack_size(stack.item).min(99);
        self.carried_items().is_some_and(|v| {
            v.iter().any(|s| {
                s.is_empty()
                    || s.item == stack.item && s.components == stack.components && s.count < max
            })
        })
    }

    /// Adds a stack to the inventory and returns what does not fit.
    pub(crate) fn carry_more(&mut self, stack: ItemStack) -> ItemStack {
        let Some(mut items) = self.carried_items() else {
            return stack;
        };
        let left = if stack.is_empty() {
            stack
        } else {
            add_to(&mut items, stack)
        };
        if let Some(m) = self.mob_mut() {
            m.x.carried = items;
        }
        left
    }

    /// Sets one slot of that inventory.
    pub fn set_carried_item(&mut self, slot: usize, item: ItemStack) -> bool {
        let Some(mut v) = self.carried_items() else {
            return false;
        };
        let (Some(s), Some(m)) = (v.get_mut(slot), self.mob_mut()) else {
            return false;
        };
        *s = item;
        m.x.carried = v;
        true
    }

    /// Stack in a numbered slot. Players are left to the game.
    pub fn slot_item(&self, slot: i32) -> Option<ItemStack> {
        match &self.body {
            Body::Player(_) | Body::Orb(_) | Body::Falling(_) => None,
            Body::Item(i) => (slot == 0).then(|| i.stack.clone()),
            Body::Mob(_) => {
                if slot == 499 && chested(self.kind.name) {
                    return Some(if self.has_chest() {
                        stack_of("minecraft:chest")
                    } else {
                        ItemStack::empty()
                    });
                }
                if (500..).contains(&slot) && self.mount_columns().is_some() {
                    let items = self.mount_items();
                    if let Some(s) = items.get((slot - 500) as usize) {
                        return Some(s.clone());
                    }
                }
                if (300..).contains(&slot) {
                    let n = (slot - 300) as usize;
                    if let Some(b) = self.villager_brain() {
                        if let Some(s) = b.inventory.get(n) {
                            return Some(s.clone());
                        }
                    } else if let Some(s) = self.carried_items().and_then(|v| v.get(n).cloned()) {
                        return Some(s);
                    }
                }
                equipment_index(slot).and_then(|i| self.worn(i))
            }
            Body::Thing(t) => match &t.kind {
                ThingKind::Arrow { .. } => (slot == 0).then(|| t.arrow_item(self.kind.name)),
                ThingKind::Fireball { .. }
                    if matches!(
                        self.kind.name,
                        "minecraft:fireball" | "minecraft:small_fireball"
                    ) =>
                {
                    (slot == 0).then(|| self.fireball_item())
                }
                ThingKind::Static if self.kind.name == "minecraft:item_display" => (slot == 0)
                    .then(|| {
                        match self.meta.get(
                            magnetite_data::entity_data::display_item_display::DATA_ITEM_STACK_ID
                                .index,
                        ) {
                            Some(MetaValue::ItemStack(s)) => s.clone(),
                            _ => ItemStack::empty(),
                        }
                    }),
                ThingKind::Ext(x) => match &**x {
                    Ext::Frame(f) => (slot == 0).then(|| f.item.clone()),
                    Ext::Stand(_) => equipment_index(slot).and_then(|i| self.worn(i)),
                    Ext::Boat(b) if b.chest => b.items.get(usize::try_from(slot).ok()?).cloned(),
                    Ext::Cart(c) if c.has_inventory() => {
                        c.items.get(usize::try_from(slot).ok()?).cloned()
                    }
                    _ => None,
                },
                ThingKind::Static if self.kind.name == "minecraft:armor_stand" => {
                    equipment_index(slot).and_then(|i| self.worn(i))
                }
                _ => None,
            },
        }
    }

    /// Puts a stack in a numbered slot.
    pub fn set_slot_item(&mut self, slot: i32, item: ItemStack, fx: &mut Vec<Effect>) -> bool {
        if self.slot_item(slot).is_none() {
            return false;
        }
        let name = self.kind.name;
        if let Body::Item(_) = self.body {
            self.set_item_stack(item);
            return true;
        }
        let held = match self.thing().map(|t| &t.kind) {
            Some(ThingKind::Arrow { .. }) => Held::Arrow,
            Some(ThingKind::Fireball { .. }) => Held::Fireball,
            Some(ThingKind::Static) if name == "minecraft:item_display" => Held::Display,
            Some(ThingKind::Ext(x)) => match &**x {
                Ext::Frame(_) => Held::Frame,
                Ext::Boat(_) | Ext::Cart(_) => Held::Chest,
                _ => Held::Other,
            },
            _ => Held::Other,
        };
        match held {
            Held::Arrow => {
                if let Some(t) = self.thing_mut() {
                    // An empty stack brings back the default pickup item.
                    t.api.item = (!item.is_empty()).then_some(item);
                }
                return true;
            }
            Held::Fireball => {
                let mut one = if item.is_empty() {
                    stack_of("minecraft:fire_charge")
                } else {
                    item
                };
                one.count = 1;
                self.meta
                    .set(fireball::DATA_ITEM_STACK.index, MetaValue::ItemStack(one));
                return true;
            }
            Held::Display => {
                self.meta.set(
                    magnetite_data::entity_data::display_item_display::DATA_ITEM_STACK_ID.index,
                    MetaValue::ItemStack(item),
                );
                return true;
            }
            Held::Frame => return self.set_frame_item(item, true, fx),
            Held::Chest => {
                if let Some(s) = self
                    .chest_items_mut()
                    .and_then(|l| l.get_mut(slot as usize))
                {
                    *s = item;
                }
                return true;
            }
            Held::Other => {}
        }
        if self.mob().is_some() {
            if slot == 499 && chested(name) {
                return self.set_chest_slot(&item);
            }
            if (500..).contains(&slot) && self.mount_columns().is_some() {
                let mut items = self.mount_items();
                if let Some(s) = items.get_mut((slot - 500) as usize) {
                    *s = limited(item);
                    self.set_mount_items(items);
                    return true;
                }
            }
            if (300..).contains(&slot) {
                let n = (slot - 300) as usize;
                if let Some(b) = self.villager_brain_mut() {
                    if let Some(s) = b.inventory.get_mut(n) {
                        *s = limited(item);
                        return true;
                    }
                } else if self.carried_items().is_some_and(|v| n < v.len()) {
                    return self.set_carried_item(n, limited(item));
                }
            }
        }
        let Some(index) = equipment_index(slot) else {
            return false;
        };
        // Worn slots only take items that go there.
        let checked = !matches!(index, equip::HEAD | equip::MAINHAND | equip::OFFHAND);
        if checked && !item.is_empty() && self.slot_for_item(&item) != index {
            return false;
        }
        if name == "minecraft:armor_stand" {
            if index < 6 {
                self.stand_put(index, item, fx);
            }
            return true;
        }
        self.set_equipment(index, item);
        true
    }

    // Adds or removes the chest of a donkey, mule or llama.
    fn set_chest_slot(&mut self, item: &ItemStack) -> bool {
        let chest = stack_of("minecraft:chest");
        let want = if item.is_empty() {
            false
        } else if item.item == chest.item {
            true
        } else {
            return false;
        };
        if self.has_chest() != want {
            let items = self.mount_items();
            self.meta.set(
                abstract_chested_horse::DATA_ID_CHEST.index,
                MetaValue::Boolean(want),
            );
            // The inventory is made again at its new size.
            let mut kept = items;
            kept.truncate(self.mount_columns().unwrap_or(0) * 3);
            self.set_mount_items(kept);
        }
        true
    }

    /// Item a fireball shows.
    pub fn fireball_item(&self) -> ItemStack {
        match self.meta.get(fireball::DATA_ITEM_STACK.index) {
            Some(MetaValue::ItemStack(s)) if !s.is_empty() => s.clone(),
            _ => stack_of("minecraft:fire_charge"),
        }
    }

    /// Writes the inventory of a piglin, pillager or wandering trader.
    pub(crate) fn save_carried(&self, tag: &mut Compound) {
        let Some(items) = self.carried_items() else {
            return;
        };
        let list = items
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| Tag::Compound(item_to_nbt(s)))
            .collect();
        tag.insert("Inventory".into(), Tag::List(list));
    }

    /// Reads the inventory saved by save_carried.
    pub(crate) fn load_carried(&mut self, tag: &Compound) {
        let Some(size) = carried_size(self.kind.name) else {
            return;
        };
        let mut items = vec![ItemStack::empty(); size];
        if let Some(Tag::List(list)) = tag.get("Inventory") {
            for st in list
                .iter()
                .filter_map(Tag::as_compound)
                .filter_map(item_from_nbt)
            {
                add_to(&mut items, st);
            }
        }
        if let Some(m) = self.mob_mut() {
            m.x.carried = items;
        }
    }

    /// Drops the inventory of a piglin on death.
    pub(crate) fn drop_carried(&mut self, out: &mut Vec<ItemStack>) {
        self.carried_loot(out);
        self.lose_carried();
    }

    /// What a piglin would drop of the things it carries.
    pub(crate) fn carried_loot(&self, out: &mut Vec<ItemStack>) {
        if self.kind.name != "minecraft:piglin" {
            return;
        }
        if let Some(m) = self.mob() {
            out.extend(m.x.carried.iter().filter(|s| !s.is_empty()).cloned());
        }
    }

    /// Empties the pockets of a piglin or allay.
    pub(crate) fn lose_carried(&mut self) {
        if matches!(self.kind.name, "minecraft:piglin" | "minecraft:allay")
            && let Some(m) = self.mob_mut()
        {
            m.x.carried.clear();
        }
    }
}

/// The numbered slots of one entity copied out.
#[derive(Debug, Clone)]
pub struct SlotSnapshot {
    id: i32,
    slots: Vec<(i32, ItemStack)>,
}

impl SlotSnapshot {
    /// Copies every slot an entity has with a reader of its numbered slots.
    pub fn of(id: i32, read: impl Fn(i32) -> Option<ItemStack>) -> Self {
        let numbers = (0..54)
            .chain(98..107)
            .chain(200..227)
            .chain(300..308)
            .chain(499..515);
        Self {
            id,
            slots: numbers.filter_map(|n| Some((n, read(n)?))).collect(),
        }
    }
}

/// The copied slots of everyone in a loot roll.
pub struct PartySlots(pub Vec<std::sync::Arc<SlotSnapshot>>);

impl crate::loot::LootSlots for PartySlots {
    fn slot(&self, owner: crate::slot_source::SlotOwner, slot: i32) -> Option<Compound> {
        self.0.iter().find_map(|s| s.slot(owner, slot))
    }
}

impl<P> Entity<P> {
    /// Copies every numbered slot the entity has.
    pub fn slot_snapshot(&self) -> SlotSnapshot {
        SlotSnapshot::of(self.id, |n| self.slot_item(n))
    }
}

impl crate::loot::LootSlots for SlotSnapshot {
    fn slot(&self, owner: crate::slot_source::SlotOwner, slot: i32) -> Option<Compound> {
        if owner != crate::slot_source::SlotOwner::Entity(self.id) {
            return None;
        }
        let s = &self.slots.iter().find(|(n, _)| *n == slot)?.1;
        Some(if s.is_empty() {
            Compound::new()
        } else {
            item_to_nbt(s)
        })
    }
}

// Adds a stack to a list.
fn add_to(items: &mut [ItemStack], mut stack: ItemStack) -> ItemStack {
    let max = magnetite_data::items::max_stack_size(stack.item).min(99);
    for s in items.iter_mut() {
        if stack.count <= 0 {
            return ItemStack::empty();
        }
        if !s.is_empty() && s.item == stack.item && s.components == stack.components {
            let n = (max - s.count).min(stack.count).max(0);
            s.count += n;
            stack.count -= n;
        }
    }
    if let Some(s) = items.iter_mut().find(|s| s.is_empty())
        && stack.count > 0
    {
        *s = std::mem::replace(&mut stack, ItemStack::empty());
    }
    if stack.count > 0 {
        stack
    } else {
        ItemStack::empty()
    }
}

#[cfg(test)]
#[path = "entity_slots_tests.rs"]
mod tests;
