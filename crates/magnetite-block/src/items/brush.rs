// Brushing suspicious sand and gravel.

use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

fn int(c: &Compound, key: &str) -> i64 {
    c.get(key).and_then(Tag::as_i64).unwrap_or(0)
}

// Dusted level of the block for a brush count.
fn completion(count: i64) -> i32 {
    match count {
        0 => 0,
        1..=2 => 1,
        3..=5 => 2,
        _ => 3,
    }
}

/// Sound name of brushing a block.
pub fn sounds(s: u32) -> (&'static str, &'static str) {
    match state::name(s) {
        "minecraft:suspicious_sand" => (
            "minecraft:item.brush.brushing.sand",
            "minecraft:item.brush.brushing.sand.complete",
        ),
        "minecraft:suspicious_gravel" => (
            "minecraft:item.brush.brushing.gravel",
            "minecraft:item.brush.brushing.gravel.complete",
        ),
        _ => (
            "minecraft:item.brush.brushing.generic",
            "minecraft:item.brush.brushing.generic",
        ),
    }
}

/// What a stroke of the brush did.
#[derive(Debug, Default)]
pub struct Stroke {
    /// The block is clean now.
    pub done: bool,
    /// The item that came out and its place.
    pub found: Option<([f64; 3], ItemStack)>,
}

/// Brushes a block once. None when there is nothing to brush.
pub fn brush(
    level: &mut dyn Level,
    (pos, face): (Pos, Dir),
    tool: &ItemStack,
    user: i32,
    now: i64,
) -> Option<Stroke> {
    let s = level.block(pos);
    let turns = match state::name(s) {
        "minecraft:suspicious_sand" => "minecraft:sand",
        "minecraft:suspicious_gravel" => "minecraft:gravel",
        _ => return None,
    };
    if level.block_entity(pos).is_none() {
        level.set_block_entity(pos, BlockEntity::new("minecraft:brushable_block"));
    }
    let mut data = level.block_entity(pos)?.data.clone();
    let mut count = int(&data, "brush_count");
    if !data.contains_key("hit_direction") || count == 0 {
        data.insert("hit_direction".into(), Tag::Int(face.id() as i32));
    }
    data.insert("brush_reset".into(), Tag::Long(now + 40));
    if now < int(&data, "brush_cooldown") {
        data.insert("brush_count".into(), Tag::Long(count));
        level.block_entity_mut(pos)?.data = data;
        return Some(Stroke::default());
    }
    data.insert("brush_cooldown".into(), Tag::Long(now + 10));
    let before = completion(count);
    let after = completion(count + 1);
    let done = count + 1 >= 10;
    if done || before != after {
        let next = if done {
            state::default_of(turns)
        } else {
            state::with_int(s, "dusted", after)
        };
        // A refused stroke does not count.
        if crate::plugin::player_change_block(user, pos, next) {
            data.insert("brush_count".into(), Tag::Long(count));
            level.block_entity_mut(pos)?.data = data;
            return Some(Stroke::default());
        }
    }
    // Loot is rolled on the first brush stroke.
    if let Some(Tag::String(table)) = data.get("LootTable").cloned() {
        let path = format!(
            "loot_table/{}.json",
            table.strip_prefix("minecraft:").unwrap_or(&table)
        );
        let params = crate::loot::LootParams {
            tool: Some(tool),
            entity: Some(user),
            ..Default::default()
        };
        // A saved seed rolls with a random of that seed.
        let seed = data.get("LootTableSeed").and_then(Tag::as_i64).unwrap_or(0);
        let got = if seed == 0 {
            crate::loot::roll_path(level, &path, s, pos, &params)
        } else {
            let mut rng = magnetite_entity::Rng::new(seed as u64);
            crate::loot::roll_path_with(level, &path, s, pos, &params, &mut rng)
        };
        let who = crate::Audience::Player(user);
        let rolled = vec![("loot_tables", magnetite_entity::TArg::Str(table))];
        level.trigger(who, "minecraft:player_generates_container_loot", rolled);
        data.shift_remove("LootTable");
        data.shift_remove("LootTableSeed");
        match got.first() {
            Some(item) => {
                data.insert(
                    "item".into(),
                    Tag::Compound(magnetite_entity::item_to_nbt(item)),
                );
            }
            None => {
                data.shift_remove("item");
            }
        }
    }
    count += 1;
    if done {
        let dir = data
            .get("hit_direction")
            .and_then(Tag::as_i64)
            .and_then(|d| Dir::from_id(d as i32))
            .unwrap_or(Dir::Up);
        let mut found = None;
        if let Some(Tag::Compound(c)) = data.get("item")
            && let Some(item) = magnetite_entity::item_from_nbt(c)
        {
            let at = offset(pos, dir);
            let n = (level.next_int(21) + 10).min(item.count);
            let mut drop = item;
            drop.count = n;
            let [x, y, z] = at.map(f64::from);
            found = Some(([x + 0.5, y + 0.625, z + 0.5], drop));
        }
        level.level_event(3008, pos, s as i32);
        let new = state::default_of(turns);
        crate::set_block(level, pos, new, flags::ALL);
        return Some(Stroke { done: true, found });
    }
    data.insert("brush_count".into(), Tag::Long(count));
    level.block_entity_mut(pos)?.data = data;
    level.schedule_tick(pos, state::block_id(s), 2, 0);
    if before != after {
        crate::set_block(level, pos, state::with_int(s, "dusted", after), flags::ALL);
    }
    Some(Stroke::default())
}

/// Scheduled tick of a brushable block.
pub fn check_reset(level: &mut dyn Level, s: u32, pos: Pos, now: i64) {
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let mut data = be.data.clone();
    let mut count = int(&data, "brush_count");
    if count != 0 && now >= int(&data, "brush_reset") {
        let before = completion(count);
        count = (count - 2).max(0);
        data.insert("brush_count".into(), Tag::Long(count));
        data.insert("brush_reset".into(), Tag::Long(now + 4));
        if before != completion(count) {
            crate::set_block(
                level,
                pos,
                state::with_int(s, "dusted", completion(count)),
                flags::ALL,
            );
        }
    }
    if count == 0 {
        data.shift_remove("hit_direction");
        data.insert("brush_reset".into(), Tag::Long(0));
        data.insert("brush_cooldown".into(), Tag::Long(0));
    } else {
        level.schedule_tick(pos, state::block_id(s), 2, 0);
    }
    if let Some(be) = level.block_entity_mut(pos) {
        be.data = data;
    }
}
