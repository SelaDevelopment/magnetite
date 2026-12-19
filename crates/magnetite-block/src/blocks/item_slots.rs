// Numbered item slots of container block entities.

use super::attached::in_item_tag;
use super::containers::set_the_item;
use super::util::item_name;
use crate::level::{Level, Pos};
use crate::state::{self, with_flag};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Slots of a container block entity type.
pub fn item_container_size(kind: &str) -> Option<usize> {
    Some(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chest" | "trapped_chest" | "copper_chest" | "barrel" | "shulker_box" => 27,
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" | "brewing_stand" => 5,
        "furnace" | "blast_furnace" | "smoker" | "shelf" => 3,
        "chiseled_bookshelf" => 6,
        "decorated_pot" | "jukebox" => 1,
        _ => return None,
    })
}

// Key of the single stack of a one item container.
fn single_key(kind: &str) -> Option<&'static str> {
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "decorated_pot" => Some("item"),
        "jukebox" => Some("RecordItem"),
        "lectern" => Some("Book"),
        _ => None,
    }
}

// Largest stack a slot takes.
fn container_max(kind: &str) -> i32 {
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chiseled_bookshelf" | "jukebox" => 1,
        _ => 99,
    }
}

/// Stack in a slot of a container block entity.
pub fn container_slot(be: &BlockEntity, slot: usize) -> Option<ItemStack> {
    if slot >= item_container_size(&be.kind)? {
        return None;
    }
    plugin_slot(be, slot)
}

/// Stack in a slot as plugins number them.
pub fn plugin_slot(be: &BlockEntity, slot: usize) -> Option<ItemStack> {
    if slot >= slot_count(&be.kind)? {
        return None;
    }
    if let Some(key) = single_key(&be.kind) {
        return Some(
            be.data
                .get(key)
                .and_then(Tag::as_compound)
                .and_then(item_from_nbt)
                .unwrap_or_else(ItemStack::empty),
        );
    }
    let found = match be.data.get("Items") {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(Tag::as_compound)
            .find(|c| c.get("Slot").and_then(Tag::as_i64) == Some(slot as i64))
            .and_then(item_from_nbt),
        _ => None,
    };
    Some(found.unwrap_or_else(ItemStack::empty))
}

/// Slots plugins see in a block entity type.
pub fn slot_count(kind: &str) -> Option<usize> {
    if kind == "minecraft:lectern" {
        return Some(1);
    }
    item_container_size(kind)
}

/// Writes a stack into the data of a container block entity without any effect on its block.
pub fn put_container_slot(be: &mut BlockEntity, slot: usize, item: &ItemStack) {
    let Some(key) = single_key(&be.kind) else {
        write_slot(be, slot, item);
        return;
    };
    if item.is_empty() {
        be.data.shift_remove(key);
    } else {
        be.data.insert(key.into(), Tag::Compound(item_to_nbt(item)));
    }
}

// Writes one slot into the item list of a block entity.
fn write_slot(be: &mut BlockEntity, slot: usize, item: &ItemStack) {
    let mut list = match be.data.shift_remove("Items") {
        Some(Tag::List(l)) => l,
        _ => Vec::new(),
    };
    list.retain(|t| {
        t.as_compound()
            .and_then(|c| c.get("Slot"))
            .and_then(Tag::as_i64)
            != Some(slot as i64)
    });
    if !item.is_empty() {
        let mut c = item_to_nbt(item);
        c.insert("Slot".into(), Tag::Byte(slot as i8));
        let at = list
            .iter()
            .position(|t| {
                t.as_compound()
                    .and_then(|c| c.get("Slot"))
                    .and_then(Tag::as_i64)
                    .is_some_and(|s| s > slot as i64)
            })
            .unwrap_or(list.len());
        list.insert(at, Tag::Compound(c));
    }
    be.data.insert("Items".into(), Tag::List(list));
}

/// Puts a stack in a slot of the container block at a position with the effects of its setItem.
pub fn set_container_slot(level: &mut dyn Level, pos: Pos, slot: usize, item: ItemStack) -> bool {
    crate::container_loot::unpack(level, pos, None);
    let Some(kind) = level.block_entity(pos).map(|b| b.kind.clone()) else {
        return false;
    };
    let Some(size) = slot_count(&kind) else {
        return false;
    };
    if slot >= size {
        return false;
    }
    let mut item = item;
    if !item.is_empty() {
        let max = magnetite_inventory::stack::max_stack(&item).min(container_max(&kind));
        item.count = item.count.min(max);
    }
    let short = kind.strip_prefix("minecraft:").unwrap_or(&kind).to_owned();
    match short.as_str() {
        "jukebox" => {
            set_the_item(level, pos, item);
            return true;
        }
        "decorated_pot" => {
            if let Some(be) = level.block_entity_mut(pos) {
                put_container_slot(be, slot, &item);
            }
        }
        "lectern" => {
            let full = !item.is_empty();
            if let Some(be) = level.block_entity_mut(pos) {
                put_container_slot(be, slot, &item);
                be.data.insert("Page".into(), Tag::Int(0));
            }
            // The block shows the book.
            let s = level.block(pos);
            let new = with_flag(with_flag(s, "powered", false), "has_book", full);
            if new != s {
                crate::update::set_block(level, pos, new, crate::flags::ALL);
                let below = crate::level::offset(pos, crate::level::Dir::Down);
                crate::update::update_neighbors_at(level, below, state::block_id(s));
            }
        }
        "chiseled_bookshelf" => {
            // Only books go in.
            let book =
                !item.is_empty() && in_item_tag(item_name(&item), "minecraft:bookshelf_books");
            if !book && !item.is_empty() {
                return true;
            }
            if let Some(be) = level.block_entity_mut(pos) {
                let was_empty = container_slot(be, slot).is_none_or(|s| s.is_empty());
                if item.is_empty() && was_empty {
                    return true;
                }
                write_slot(be, slot, &item);
                be.data
                    .insert("last_interacted_slot".into(), Tag::Int(slot as i32));
            }
            let s = level.block(pos);
            let mut new = s;
            for i in 0..6 {
                let full = level
                    .block_entity(pos)
                    .and_then(|b| container_slot(b, i))
                    .is_some_and(|st| !st.is_empty());
                new = with_flag(new, &format!("slot_{i}_occupied"), full);
            }
            if new != s {
                crate::update::set_block(level, pos, new, crate::flags::ALL);
            }
            crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(new));
        }
        "shelf" => {
            if let Some(be) = level.block_entity_mut(pos) {
                write_slot(be, slot, &item);
            }
            let shown = level.block(pos);
            let what = crate::GameEvent::BlockActivate;
            crate::game_event(level, what, pos, None, Some(shown));
        }
        "furnace" | "blast_furnace" | "smoker" => {
            let Some(be) = level.block_entity_mut(pos) else {
                return false;
            };
            let old = container_slot(be, slot).unwrap_or_else(ItemStack::empty);
            let same = !item.is_empty() && magnetite_inventory::stack::same_stack(&old, &item);
            write_slot(be, slot, &item);
            // A new input restarts the cook timer.
            if slot == 0 && !same {
                let station = match short.as_str() {
                    "furnace" => 0,
                    "blast_furnace" => 1,
                    _ => 2,
                };
                let mut f = magnetite_inventory::furnace::Furnace::load(&be.data);
                f.input_changed(station);
                f.save(&mut be.data);
            }
        }
        "crafter" => {
            if let Some(be) = level.block_entity_mut(pos) {
                // A filled slot is no longer disabled.
                if let Some(Tag::IntArray(off)) = be.data.get_mut("disabled_slots") {
                    off.retain(|&s| s != slot as i32);
                }
                write_slot(be, slot, &item);
            }
        }
        _ => {
            if let Some(be) = level.block_entity_mut(pos) {
                write_slot(be, slot, &item);
            }
        }
    }
    let id = state::block_id(level.block(pos));
    crate::update::update_neighbour_for_output_signal(level, pos, id);
    true
}
