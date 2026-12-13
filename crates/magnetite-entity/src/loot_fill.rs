// Container fills from loot tables, with the plugin event between the roll and the placement.

use crate::loot::{
    KillerGear, LootContext, LootExtra, LootWorld, fill_loot, loot_table, mob_env, place_in_slots,
    roll_table_raw, roll_with_sequence, split_stacks,
};
use crate::plugin_hooks::{self as hooks, ids};
use crate::{Entity, Rng};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use serde_json::Value;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The container of a fill, which the loot event gives as its inventory holder.
#[derive(Debug, Clone, Copy)]
pub enum Holder<'a> {
    /// A container block.
    Block([i32; 3]),
    /// A chest minecart or boat by id and type.
    Entity(i32, &'a str),
}

/// The random of one roll, the random sequence of the table while it has none of its own.
#[derive(Default)]
pub struct Source {
    own: Option<Rng>,
}

impl Source {
    /// The random of a saved seed, where zero asks for the random sequence.
    pub fn seeded(seed: i64) -> Self {
        Self {
            own: (seed != 0).then(|| Rng::new(seed as u64)),
        }
    }

    /// Runs some draws, with the fallback random for a table without a random sequence.
    pub fn with(
        &mut self,
        table: &Value,
        fallback: &mut dyn FnMut() -> Rng,
        run: &mut dyn FnMut(&mut Rng),
    ) {
        if self.own.is_none() && roll_with_sequence(table, run) {
            return;
        }
        run(self.own.get_or_insert_with(fallback));
    }
}

// Randoms of the fills whose event runs, by the number the event carries.
static FILLS: Mutex<Vec<(i32, Source)>> = Mutex::new(Vec::new());
static NEXT_FILL: AtomicI32 = AtomicI32::new(1);

fn fills() -> MutexGuard<'static, Vec<(i32, Source)>> {
    FILLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs draws on the random of a fill whose event runs, false once the fill is over.
pub fn draw_from_fill(
    id: i32,
    table: &Value,
    fallback: &mut dyn FnMut() -> Rng,
    run: &mut dyn FnMut(&mut Rng),
) -> bool {
    let mut fills = fills();
    let Some((_, source)) = fills.iter_mut().find(|(i, _)| *i == id) else {
        return false;
    };
    source.with(table, fallback, run);
    true
}

/// Fills the free slots of a container like LootTable fill, with the loot event between roll and placement.
pub fn fill(
    table: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    holder: Holder<'_>,
    seed: i64,
    free: &[usize],
    fallback: &mut dyn FnMut() -> Rng,
) -> Vec<(usize, ItemStack)> {
    if !hooks::listening(ids::LOOT_GENERATE) {
        return fill_loot(table, ctx, extra, seed, free, fallback);
    }
    let Some(t) = loot_table(table) else {
        return Vec::new();
    };
    let mut source = Source::seeded(seed);
    let mut rolled = Vec::new();
    source.with(&t, fallback, &mut |r| {
        roll_table_raw(&mut mob_env(ctx, extra, None, r), &t, &mut rolled);
    });
    let id = NEXT_FILL.fetch_add(1, Ordering::Relaxed).max(1);
    fills().push((id, source));
    let loot = ask(table, ctx, extra, holder, id, split_stacks(rolled));
    let source = {
        let mut fills = fills();
        let at = fills.iter().position(|(i, _)| *i == id);
        at.map(|i| fills.swap_remove(i).1)
    };
    let (Some(loot), Some(mut source)) = (loot, source) else {
        return Vec::new();
    };
    let mut placed = Vec::new();
    source.with(&t, fallback, &mut |r| {
        placed = place_in_slots(loot.clone(), free.to_vec(), r);
    });
    placed
}

// Fires the loot event of a fill, none when a plugin cancelled it, else the stacks to place.
fn ask(
    table: &str,
    ctx: &LootContext<'_>,
    extra: &LootExtra<'_>,
    holder: Holder<'_>,
    id: i32,
    rolled: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let verdict = hooks::fire(ids::LOOT_GENERATE, |w| {
        let origin = ctx.origin.unwrap_or_default();
        w.str(table).int(id).int(ctx.this.map_or(-1, |e| e.id));
        match holder {
            Holder::Block(pos) => w.int(0).pos(pos),
            Holder::Entity(e, kind) => w.int(1).entity(e, kind, origin),
        };
        w.vec(origin).double(f64::from(extra.luck));
        w.int(rolled.len() as i32);
        for s in &rolled {
            w.item(s);
        }
    });
    let Some(mut v) = verdict else {
        return Some(rolled);
    };
    if v.cancelled() {
        return None;
    }
    let mut changed = || -> Option<Vec<ItemStack>> {
        let n = v.int()?.max(0);
        (0..n).map(|_| v.item()).collect()
    };
    // An answer without a list means Java could not run the event.
    Some(changed().unwrap_or(rolled))
}

/// Takes the loot table and its seed out of saved data, a container forgets both before its fill.
pub fn take_table(data: &mut Compound) -> Option<(String, i64)> {
    let table = data.get("LootTable").and_then(Tag::as_str)?.to_owned();
    data.shift_remove("LootTable");
    let seed = data.shift_remove("LootTableSeed");
    Some((table, seed.as_ref().and_then(Tag::as_i64).unwrap_or(0)))
}

impl<P> Entity<P> {
    /// Fills a chest vehicle whose loot table was not rolled yet and names the table, like unpackChestVehicleLootTable.
    pub fn unpack_chest(
        &mut self,
        who: Option<&KillerGear>,
        world: Option<&dyn LootWorld>,
    ) -> Option<String> {
        self.nbt_rest.as_ref()?.get("LootTable")?;
        let mut items = std::mem::take(self.chest_items_mut()?);
        let table = self.unpack_items(&mut items, who, world);
        if let Some(list) = self.chest_items_mut() {
            *list = items;
        }
        table
    }

    /// Rolls the loot table of this vehicle into its items while they are lent out.
    pub(crate) fn unpack_items(
        &mut self,
        items: &mut [ItemStack],
        who: Option<&KillerGear>,
        world: Option<&dyn LootWorld>,
    ) -> Option<String> {
        let (table, seed) = take_table(self.nbt_rest.as_deref_mut()?)?;
        let ctx = LootContext {
            this: who.map(|w| &w.entity),
            origin: Some([self.pos.x, self.pos.y, self.pos.z]),
            world,
            ..Default::default()
        };
        let extra = LootExtra {
            luck: who.map_or(0.0, |w| w.luck),
            ..Default::default()
        };
        let free: Vec<usize> = (0..items.len()).filter(|&i| items[i].is_empty()).collect();
        let holder = Holder::Entity(self.id, self.kind.name);
        let rng = &mut self.rng;
        let placed = fill(&table, &ctx, &extra, holder, seed, &free, &mut || {
            Rng::new(rng.next_long() as u64)
        });
        for (slot, s) in placed {
            items[slot] = s;
        }
        Some(table)
    }
}
