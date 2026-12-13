// Rolls the loot table of a container block on first access, like RandomizableContainerBlockEntity.

use crate::level::{Dir, Level, Pos, offset};
use crate::redstone::container::{Cont, chest_partner, read_items, write_items};
use crate::redstone::is_conductor;
use crate::state::block_id;
use magnetite_entity::Rng;
use magnetite_entity::loot::{LootContext, LootExtra, LootWorld, fill_loot, take_table};
use magnetite_nbt::Tag;
use std::cell::RefCell;

// Biomes of a level for the location checks of loot tables.
struct Biomes<'a, 'b>(&'a RefCell<&'b mut dyn Level>);

impl LootWorld for Biomes<'_, '_> {
    fn biome(&self, pos: [i32; 3]) -> Option<String> {
        self.0.try_borrow().ok()?.biome(pos)
    }
}

// Slots of the block entity types that hold a loot table, the subclasses of RandomizableContainer.
fn loot_slots(kind: &str) -> Option<usize> {
    Some(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "chest" | "trapped_chest" | "copper_chest" | "barrel" | "shulker_box" => 27,
        "dispenser" | "dropper" | "crafter" => 9,
        "hopper" => 5,
        "decorated_pot" => 1,
        _ => return None,
    })
}

/// Fills a container whose loot table was not rolled yet and names the table, like unpackLootTable.
pub fn unpack(level: &mut dyn Level, pos: Pos, luck: f32) -> Option<String> {
    if !level.block_entity(pos)?.data.contains_key("LootTable") {
        return None;
    }
    let be = level.block_entity_mut(pos)?;
    let size = loot_slots(&be.kind)?;
    let (table, seed) = take_table(&mut be.data)?;
    let mut items = read_items(be, size);
    let level = RefCell::new(level);
    let biomes = Biomes(&level);
    let ctx = LootContext {
        origin: Some(pos.map(|v| f64::from(v) + 0.5)),
        world: Some(&biomes),
        ..Default::default()
    };
    let extra = LootExtra {
        luck,
        ..Default::default()
    };
    let free: Vec<usize> = (0..size).filter(|&i| items[i].is_empty()).collect();
    // A zero seed rolls with the random sequence of the table, the level random without one.
    let placed = fill_loot(&table, &ctx, &extra, seed, &free, &mut || {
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

// Rolls the loot of a container, for a chest of both halves.
fn unpack_whole(level: &mut dyn Level, pos: Pos) {
    unpack(level, pos, 0.0);
    let chest = |b: &magnetite_world::BlockEntity| b.kind.ends_with("chest");
    if level.block_entity(pos).is_some_and(chest)
        && let Some(other) = chest_partner(level.block(pos), pos)
    {
        unpack(level, other, 0.0);
    }
}

/// Container at a position with its loot rolled first, like the slot access of vanilla containers.
pub fn opened(level: &mut dyn Level, pos: Pos) -> Option<Cont> {
    unpack_whole(level, pos);
    Cont::at(level, pos)
}

/// Rolls the loot of the container a comparator reads, right behind it or past a solid block.
pub(crate) fn unpack_behind(level: &mut dyn Level, pos: Pos, facing: Dir) {
    let near = offset(pos, facing);
    if level.block_entity(near).is_some() {
        unpack_whole(level, near);
    } else if is_conductor(level.block(near)) {
        unpack_whole(level, offset(near, facing));
    }
}

#[cfg(test)]
#[path = "container_loot_tests.rs"]
mod tests;
