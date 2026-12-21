// Furnaces, brewing stands and campfires at work with their plugin events.

use crate::plugin_events::{furnace_burn, furnace_smelt};
use magnetite_block::state as bs;
use magnetite_block::{Level, flags};
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_inventory::furnace::{Brewing, Burn, Campfire, Furnace, Watch};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;

/// Ticks a furnace, brewing stand or campfire. False for other block entities.
pub(crate) fn tick(level: &mut dyn Level, pos: [i32; 3], kind: &str) -> bool {
    match kind {
        "minecraft:furnace" => furnace(level, pos, 0),
        "minecraft:blast_furnace" => furnace(level, pos, 1),
        "minecraft:smoker" => furnace(level, pos, 2),
        "minecraft:brewing_stand" => brewing_stand(level, pos),
        "minecraft:campfire" | "minecraft:soul_campfire" => campfire(level, pos),
        _ => return false,
    }
    true
}

// Asks plugins about the work of one block.
struct Asks {
    dim: u8,
    pos: [i32; 3],
    campfire: bool,
}

impl Asks {
    fn new(level: &dyn Level, pos: [i32; 3]) -> Asks {
        Asks {
            dim: crate::dimension::from_name(level.dimension()).unwrap_or(0),
            pos,
            campfire: false,
        }
    }
}

impl Watch for Asks {
    fn burn(&mut self, fuel: &ItemStack, ticks: i32) -> Option<Burn> {
        furnace_burn(self.dim, self.pos, fuel, ticks)
    }

    fn smelt(&mut self, source: &ItemStack, recipe: &str, ticks: i32) -> Option<i32> {
        let mut a = hooks::fire(ids::SMELT_START, |p| {
            p.pos(self.pos).item(source).str(recipe).int(ticks);
        })?;
        Some(a.int().unwrap_or(ticks))
    }

    fn cooked(&mut self, source: &ItemStack, recipe: &str, result: ItemStack) -> Option<ItemStack> {
        if !self.campfire {
            return furnace_smelt(self.dim, self.pos, source, &result, recipe);
        }
        let Some(mut a) = hooks::fire(ids::CAMPFIRE_COOK, |p| {
            p.pos(self.pos).item(source).item(&result).str(recipe);
        }) else {
            return Some(result);
        };
        (!a.cancelled()).then(|| a.item().unwrap_or(result))
    }

    fn brewing_fuel(&mut self, fuel: &ItemStack, uses: i32) -> Option<(i32, bool)> {
        let Some(mut a) = hooks::fire(ids::BREW_FUEL, |p| {
            p.pos(self.pos).item(fuel).int(uses);
        }) else {
            return Some((uses, true));
        };
        if a.cancelled() {
            return None;
        }
        Some((a.int().unwrap_or(uses), a.int() != Some(0)))
    }

    fn brew(&mut self, reagent: &ItemStack, ticks: i32) -> (i32, i32) {
        let Some(mut a) = hooks::fire(ids::BREW_START, |p| {
            p.pos(self.pos).item(reagent).int(ticks);
        }) else {
            return (ticks, ticks);
        };
        (a.int().unwrap_or(ticks), a.int().unwrap_or(ticks))
    }

    fn brewed(&mut self, results: Vec<ItemStack>, fuel: i32) -> Option<Vec<ItemStack>> {
        let Some(mut a) = hooks::fire(ids::BREW, |p| {
            p.pos(self.pos).int(fuel).int(results.len() as i32);
            for stack in &results {
                p.item(stack);
            }
        }) else {
            return Some(results);
        };
        if a.cancelled() {
            return None;
        }
        let Some(n) = a.int() else {
            return Some(results);
        };
        (0..n).map(|_| a.item()).collect()
    }
}

// Drops what a fuel or a reagent left behind above a block.
fn drop_rest(level: &mut dyn Level, pos: [i32; 3], drops: Vec<ItemStack>) {
    let [x, y, z] = pos.map(f64::from);
    for stack in drops {
        level.spawn_item([x + 0.5, y + 1.0, z + 0.5], stack);
    }
}

fn furnace(level: &mut dyn Level, pos: [i32; 3], kind: u8) {
    let mut asks = Asks::new(level, pos);
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    let mut f = Furnace::load(&be.data);
    let counters = |f: &Furnace| (f.lit_time, f.cook, f.cook_total);
    let before = counters(&f);
    let t = f.tick_with(kind, &mut asks);
    // The burn and cook counters live in the block entity.
    if t.changed || before != counters(&f) {
        f.save(&mut be.data);
    }
    drop_rest(level, pos, t.drops);
    if let Some(lit) = t.lit {
        let st = level.block(pos);
        if bs::has(st, "lit") {
            let new = bs::with_flag(st, "lit", lit);
            magnetite_block::set_block(level, pos, new, flags::ALL);
        }
    }
}

/// The key of the brewed ingredient in the saved data of a stand.
const INGREDIENT: &str = "ingredient_item";

// Block state flags of the three bottle slots.
const BOTTLES: [&str; 3] = ["has_bottle_0", "has_bottle_1", "has_bottle_2"];

fn brewing_stand(level: &mut dyn Level, pos: [i32; 3]) {
    let mut asks = Asks::new(level, pos);
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    let mut b = Brewing::load(&be.data);
    // The ingredient being brewed is kept in the data so it survives between ticks.
    b.ingredient = be.data.get(INGREDIENT).and_then(Tag::as_i64).unwrap_or(0) as i32;
    let t = b.tick_with(&mut asks);
    if t.changed {
        b.save(&mut be.data);
        be.data.insert(INGREDIENT.into(), Tag::Int(b.ingredient));
    }
    drop_rest(level, pos, t.drops);
    if t.finished {
        level.level_event(1035, pos, 0);
    }
    // The stand shows the bottles it holds.
    let shown = level.block(pos);
    let mut st = shown;
    for (key, on) in BOTTLES.iter().zip(b.bottles()) {
        st = bs::with_flag(st, key, on);
    }
    if st != shown {
        magnetite_block::set_block(level, pos, st, flags::CLIENTS);
    }
}

fn campfire(level: &mut dyn Level, pos: [i32; 3]) {
    let lit = bs::flag(level.block(pos), "lit");
    let mut asks = Asks {
        campfire: true,
        ..Asks::new(level, pos)
    };
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    let mut fire = Campfire::load(&be.data);
    let (done, changed) = fire.tick_with(lit, &mut asks);
    if changed || lit || fire.times.iter().any(|t| *t > 0) {
        fire.save(&mut be.data);
    }
    for stack in done {
        magnetite_block::blocks::drop_items(level, pos, vec![stack]);
        let state = level.block(pos);
        let event = magnetite_entity::gameevent::GameEvent::BlockChange;
        magnetite_block::game_event(level, event, pos, None, Some(state));
    }
}

#[cfg(test)]
#[path = "cooking_tests.rs"]
mod tests;
