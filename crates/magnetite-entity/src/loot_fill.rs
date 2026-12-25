// Container fills from loot tables.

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

const TABLE: &str = "LootTable";
const SEED: &str = "LootTableSeed";
const RECORD: &str = "Paper.LootableData";

/// True while nobody rolled the loot table of this saved data.
pub fn sealed(data: &Compound) -> bool {
    data.get(TABLE).and_then(Tag::as_str).is_some()
}

/// Takes the loot table and its seed out of saved data and notes the time of the fill.
pub fn take_table(data: &mut Compound) -> Option<(String, i64)> {
    let table = data.get(TABLE).and_then(Tag::as_str)?.to_owned();
    data.shift_remove(TABLE);
    let seed = data.shift_remove(SEED);
    let mut record = match data.shift_remove(RECORD) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    record.insert("lastFill".into(), Tag::Long(now));
    data.insert(RECORD.into(), Tag::Compound(record));
    Some((table, seed.as_ref().and_then(Tag::as_i64).unwrap_or(0)))
}

/// The container of a fill.
#[derive(Debug, Clone, Copy)]
pub enum Holder<'a> {
    /// A container block.
    Block([i32; 3]),
    /// A chest minecart or boat by id and type.
    Entity(i32, &'a str),
}

/// The random of one roll.
#[derive(Default)]
pub struct Source {
    own: Option<Rng>,
}

impl Source {
    /// The random of a saved seed.
    pub fn seeded(seed: i64) -> Self {
        Self {
            own: (seed != 0).then(|| Rng::new(seed as u64)),
        }
    }

    /// Runs some draws.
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

// Randoms of the fills whose event runs.
static FILLS: Mutex<Vec<(i32, Source)>> = Mutex::new(Vec::new());
static NEXT_FILL: AtomicI32 = AtomicI32::new(1);

fn fills() -> MutexGuard<'static, Vec<(i32, Source)>> {
    FILLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs draws on the random of a fill whose event runs.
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

/// Fills the free slots of a container.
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

// Fires the loot event of a fill.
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

impl<P> Entity<P> {
    /// Fills a chest vehicle whose loot table was not rolled yet and names the table.
    pub fn unpack_chest(
        &mut self,
        who: Option<&KillerGear>,
        world: Option<&dyn LootWorld>,
    ) -> Option<String> {
        if !self.has_sealed_loot() {
            return None;
        }
        let mut items = std::mem::take(self.chest_items_mut()?);
        let table = self.roll_items(&mut items, who, world);
        if let Some(list) = self.chest_items_mut() {
            *list = items;
        }
        table
    }

    /// Drops what a removed chest vehicle still holds.
    pub fn spill_chest(&mut self, fx: &mut Vec<crate::Effect>) {
        if !crate::drop_rules::entity_drops() || self.chest_items().is_none() {
            return;
        }
        self.unpack_chest(None, None);
        let Some(list) = self.chest_items_mut() else {
            return;
        };
        let items: Vec<ItemStack> = list.iter_mut().map(std::mem::take).collect();
        self.drop_items(&items, fx);
    }

    /// True while nobody rolled the loot table of this vehicle.
    pub fn has_sealed_loot(&self) -> bool {
        self.nbt_rest.as_ref().is_some_and(|saved| sealed(saved))
    }

    /// Rolls the loot nobody has seen yet into items that are lent out.
    pub(crate) fn unpack_items(&mut self, items: &mut [ItemStack]) {
        if self.has_sealed_loot() {
            self.roll_items(items, None, None);
        }
    }

    fn roll_items(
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
