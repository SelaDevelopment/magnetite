// Rolls the loot table of a container block on first access.

use crate::blocks::container_slot;
use crate::level::{Dir, Level, Pos, offset};
use crate::redstone::container::{Cont, chest_partner, write_items};
use crate::redstone::is_conductor;
use crate::state::block_id;
use magnetite_entity::Rng;
use magnetite_entity::loot::{KillerGear, LootContext, LootExtra, LootWorld};
use magnetite_entity::loot_fill::{Holder, fill};
use magnetite_entity::loot_refill::{self, Due};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use serde_json::Value;
use std::cell::RefCell;

// Biomes of a level for the location checks of loot tables.
struct Biomes<'a, 'b>(&'a RefCell<&'b mut dyn Level>);

impl LootWorld for Biomes<'_, '_> {
    fn biome(&self, pos: [i32; 3]) -> Option<String> {
        self.0.try_borrow().ok()?.biome(pos)
    }

    fn attribute_check(&self, check: &Value, at: Option<[f64; 3]>) -> Option<bool> {
        self.0.try_borrow().ok()?.attribute_check(check, at?)
    }
}

// Slots of the block entity types that hold a loot table.
fn loot_slots(kind: &str) -> Option<usize> {
    Some(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chest" | "trapped_chest" | "copper_chest" | "barrel" | "shulker_box" => 27,
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" => 5,
        "decorated_pot" => 1,
        _ => return None,
    })
}

/// Fills a container that is due for loot and names the table.
pub fn unpack(level: &mut dyn Level, pos: Pos, who: Option<&KillerGear>) -> Option<String> {
    let player = who.and_then(|w| w.player);
    let be = level.block_entity(pos)?;
    let size = loot_slots(&be.kind)?;
    match (loot_refill::due(&be.data, player), who) {
        (Due::First, _) => {}
        (Due::Again { refused }, Some(who)) => {
            let at = pos.map(|v| f64::from(v) + 0.5);
            if !loot_refill::allowed(who, Holder::Block(pos), at, refused) {
                return None;
            }
        }
        _ => return None,
    }
    let be = level.block_entity_mut(pos)?;
    // The container notes the fill first.
    let (table, seed) = loot_refill::take_table(&mut be.data, player)?;
    let mut items: Vec<ItemStack> = (0..size).filter_map(|i| container_slot(be, i)).collect();
    let level = RefCell::new(level);
    let biomes = Biomes(&level);
    let ctx = LootContext {
        this: who.map(|w| &w.entity),
        origin: Some(pos.map(|v| f64::from(v) + 0.5)),
        world: Some(&biomes),
        ..Default::default()
    };
    let extra = LootExtra {
        luck: who.map_or(0.0, |w| w.luck),
        ..Default::default()
    };
    let free: Vec<usize> = (0..size).filter(|&i| items[i].is_empty()).collect();
    let holder = Holder::Block(pos);
    let placed = fill(&table, &ctx, &extra, holder, seed, &free, &mut || {
        let mut level = level.borrow_mut();
        let high = i64::from(level.next_int(i32::MAX)) << 16;
        Rng::new((high ^ i64::from(level.next_int(65536))) as u64)
    });
    let level = level.into_inner();
    let any = !placed.is_empty();
    for (slot, s) in placed {
        items[slot] = s;
    }
    if let Some(be) = level.block_entity_mut(pos) {
        if size > 1 {
            write_items(be, &items);
        } else if let Some(s) = items.first().filter(|s| !s.is_empty()) {
            // A decorated pot keeps its one stack under its own key.
            let saved = Tag::Compound(magnetite_entity::item_to_nbt(s));
            be.data.insert("item".into(), saved);
        }
    }
    if any {
        let id = block_id(level.block(pos));
        crate::update::update_neighbour_for_output_signal(level, pos, id);
    }
    Some(table)
}

// Rolls the loot of a container.
fn unpack_whole(level: &mut dyn Level, pos: Pos) {
    unpack(level, pos, None);
    let chest = |b: &BlockEntity| b.kind.ends_with("chest");
    if level.block_entity(pos).is_some_and(chest)
        && let Some(other) = chest_partner(level.block(pos), pos)
    {
        unpack(level, other, None);
    }
}

/// Container at a position with its loot rolled first.
pub fn opened(level: &mut dyn Level, pos: Pos) -> Option<Cont> {
    unpack_whole(level, pos);
    Cont::at(level, pos)
}

/// Container at a position with only the half that holds a slot rolled.
pub fn opened_at(level: &mut dyn Level, pos: Pos, slot: usize) -> Option<Cont> {
    if let Some(half) = Cont::at(level, pos)?.half_of(slot) {
        unpack(level, half, None);
    }
    Cont::at(level, pos)
}

/// Rolls the loot of the container a comparator reads.
pub(crate) fn unpack_behind(level: &mut dyn Level, pos: Pos, facing: Dir) {
    let near = offset(pos, facing);
    if level.block_entity(near).is_some() {
        unpack_whole(level, near);
    } else if crate::state::is(level.block(near), "minecraft:detector_rail") {
        crate::redstone::rail::unpack_carts(level, near);
    } else if is_conductor(level.block(near)) {
        unpack_whole(level, offset(near, facing));
    }
}

#[cfg(test)]
#[path = "container_loot_tests.rs"]
mod tests;
