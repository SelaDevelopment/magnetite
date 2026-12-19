// Op 149 of the host call.

use crate::game::Game;
use crate::host_loot_env::{Biomes, Facts, JavaRandom, People, PluginEnv, facts_of, kind};
use crate::plugin_events::{item, parse_item};
use magnetite_entity::loot::{
    LootAttack, LootExtra, loot_table, mob_env, place_in_slots, roll_table_raw, split_stacks,
};
use magnetite_entity::loot_fill::{Source, draw_from_fill};
use magnetite_entity::{LootContext, Rng};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::ItemStack;
use serde_json::Value;

/// Modes of the loot op.
mod mode {
    /// Rolls the table with a context and answers every stack.
    pub const ROLL: i32 = 0;
    /// Spreads stacks over free slots and answers slot and stack pairs.
    pub const PLACE: i32 = 1;
    /// Answers the context keys the table needs and takes.
    pub const KEYS: i32 = 2;
    /// Draws from the random of a running loot event or of the table.
    pub const DRAW: i32 = 3;
    /// Answers whether the server has the table.
    pub const KNOWN: i32 = 4;
}

/// Error answer for data that was not extracted.
const NO_DATA: i32 = -3;

/// Answers one loot request.
pub(crate) fn call(dim: Option<u8>, r: &mut WireReader, w: &mut WireWriter) -> Result<(), i32> {
    let table = r.str().ok_or(-1)?.to_owned();
    match r.int().ok_or(-1)? {
        mode::ROLL => {
            let random = JavaRandom::at(r.long().ok_or(-1)?);
            let facts = Facts::read(r).ok_or(-1)?;
            let dim = dim.ok_or(-1)?;
            let rolled = crate::world_access::game_mut(|g| {
                g.with_dim(dim, |g| roll_named(Some(g), dim, &table, &facts, random))
            });
            // Inside a tile stage only blocks and biomes can be read, entities keep id and type.
            let stacks = match rolled {
                Some(s) => s.ok_or(-1)?,
                None => roll_named(None, dim, &table, &facts, random),
            };
            items(w, &stacks);
            Ok(())
        }
        mode::PLACE => place(&table, r, w).ok_or(-1),
        mode::KEYS => keys(&table, w),
        mode::DRAW => draw(&table, r, w),
        mode::KNOWN => {
            w.int(i32::from(loot_table(&table).is_some()));
            Ok(())
        }
        _ => Err(-1),
    }
}

fn items(w: &mut WireWriter, stacks: &[ItemStack]) {
    w.int(stacks.len() as i32);
    for s in stacks {
        item(w, s);
    }
}

fn read_items(r: &mut WireReader) -> Option<Vec<ItemStack>> {
    let n = r.int()?.max(0);
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(parse_item(r.bytes()?));
    }
    Some(out)
}

/// A random like the one of a level.
pub(crate) fn fresh() -> Rng {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    Rng::new(nanos)
}

// Rolls a table with a plugin context.
fn roll_named(
    g: Option<&Game>,
    dim: u8,
    table: &str,
    facts: &Facts,
    random: Option<JavaRandom>,
) -> Vec<ItemStack> {
    loot_table(table).map_or_else(Vec::new, |t| roll(g, dim, &t, facts, random))
}

/// Rolls a table with every fact of its context.
pub(crate) fn roll(
    g: Option<&Game>,
    dim: u8,
    t: &Value,
    facts: &Facts,
    random: Option<JavaRandom>,
) -> Vec<ItemStack> {
    let people = People::of(facts, g);
    let person = |n: &str| people.get(n).cloned();
    let kill = LootAttack {
        damage: facts
            .damage
            .as_ref()
            .map(|d| d.kind.clone())
            .unwrap_or_default(),
        source: facts
            .damage
            .as_ref()
            .and_then(|d| Some(facts_of(d.causing.as_ref()?, g))),
        direct: facts
            .damage
            .as_ref()
            .and_then(|d| Some(facts_of(d.direct.as_ref()?, g))),
        attacker: person("attacker"),
        direct_attacker: person("direct_attacker"),
        player: person("attacking_player"),
    };
    let biomes = Biomes(dim);
    let ctx = LootContext {
        killed_by_player: kill.player.is_some(),
        this: people.get("this"),
        origin: facts.origin,
        world: Some(&biomes),
        ..Default::default()
    };
    let extra = LootExtra {
        luck: facts.luck,
        ..Default::default()
    };
    let mut out = Vec::new();
    let mut run = |r: &mut Rng| {
        let env = &mut PluginEnv {
            mob: &mut mob_env(&ctx, &extra, Some(&kill), r),
            facts,
            people: &people,
            game: g,
            dim,
            random,
            head: None,
        };
        roll_table_raw(env, t, &mut out);
    };
    if random.is_some() {
        // Every draw goes to the plugin random.
        run(&mut Rng::new(0));
    } else {
        Source::default().with(t, &mut fresh, &mut run);
    }
    split_stacks(out)
}

// Spreads stacks over free slots with the random the table rolled with.
fn place(table: &str, r: &mut WireReader, w: &mut WireWriter) -> Option<()> {
    let random = JavaRandom::at(r.long()?);
    let mut free = Vec::new();
    for _ in 0..r.int()?.max(0) {
        free.push(usize::try_from(r.int()?).ok()?);
    }
    let stacks = read_items(r)?;
    let mut placed = Vec::new();
    if let Some(mut random) = random {
        placed = place_in_slots(stacks, free, &mut random);
    } else {
        let t = loot_table(table);
        let none = Value::Null;
        Source::default().with(t.as_deref().unwrap_or(&none), &mut fresh, &mut |r| {
            placed = place_in_slots(stacks.clone(), free.clone(), r);
        });
    }
    w.int(placed.len() as i32);
    for (slot, s) in &placed {
        w.int(*slot as i32);
        item(w, s);
    }
    Some(())
}

// The context keys of the param set a table names.
fn keys(table: &str, w: &mut WireWriter) -> Result<(), i32> {
    use magnetite_data::loot_params;
    if !loot_params::known() {
        return Err(NO_DATA);
    }
    // An unknown table acts like the empty one.
    let set = match loot_table(table) {
        Some(t) => loot_params::of_type(t.get("type").and_then(Value::as_str)),
        None => loot_params::empty(),
    };
    let set = set.ok_or(NO_DATA)?;
    w.str(&set.name);
    for list in [&set.required, &set.allowed] {
        w.int(list.len() as i32);
        for k in list {
            w.str(k);
        }
    }
    Ok(())
}

// One draw of the context random of a loot event.
fn draw(table: &str, r: &mut WireReader, w: &mut WireWriter) -> Result<(), i32> {
    let (id, kind, arg) = (|| Some((r.int()?, r.int()?, r.long()?)))().ok_or(-1)?;
    let t = loot_table(table).ok_or(-1)?;
    let mut answer = 0i64;
    let mut run = |r: &mut Rng| answer = one_draw(r, kind, arg);
    if id == 0 {
        Source::default().with(&t, &mut fresh, &mut run);
    } else if !draw_from_fill(id, &t, &mut fresh, &mut run) {
        return Err(-1);
    }
    w.long(answer);
    Ok(())
}

fn one_draw(r: &mut Rng, kind: i32, arg: i64) -> i64 {
    match kind {
        kind::BOUNDED => i64::from(r.next_int(arg as i32)),
        kind::FLOAT => i64::from(r.next_float().to_bits()),
        kind::BOOL => i64::from(r.next_bool()),
        kind::INT => i64::from(r.next_int_any()),
        kind::LONG => r.next_long(),
        kind::DOUBLE => r.next_double().to_bits() as i64,
        kind::GAUSSIAN => r.next_gaussian().to_bits() as i64,
        kind::SEED => {
            // Only sequences keep a second state word.
            *r = match r.state() {
                (_, 0) => Rng::new(arg as u64),
                _ => Rng::xoroshiro(arg),
            };
            0
        }
        _ => 0,
    }
}

#[cfg(test)]
#[path = "host_loot_tests.rs"]
mod tests;
