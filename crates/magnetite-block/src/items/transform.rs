// Block transformers, the data driven hoe, axe and shovel uses.

use super::stack;
use crate::behaviour::{UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::loot::{LootParams, roll_path};
use crate::state;
use magnetite_protocol::types::ItemStack;
use serde_json::Value;
use std::sync::Arc;

// State from a block state JSON object with id and properties.
fn state_from_json(v: &Value) -> Option<u32> {
    let name = stack::normalize(v["id"].as_str()?);
    let mut s = magnetite_data::blocks::default_state(&name)?;
    if let Some(props) = v["properties"].as_object() {
        for (k, val) in props {
            if let Some(val) = val.as_str() {
                s = state::with(s, k, val);
            }
        }
    }
    Some(s)
}

fn offset_of(v: &Value, pos: Pos) -> Pos {
    match v["offset"].as_array() {
        Some(a) if a.len() == 3 => {
            let n = |i: usize| a[i].as_i64().unwrap_or(0) as i32;
            [pos[0] + n(0), pos[1] + n(1), pos[2] + n(2)]
        }
        _ => pos,
    }
}

// Block predicates of the data pack that transformers use.
fn predicate(level: &dyn Level, pos: Pos, p: &Value) -> bool {
    match p["type"].as_str().unwrap_or("") {
        "minecraft:all_of" => p["predicates"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|x| predicate(level, pos, x)),
        "minecraft:any_of" => p["predicates"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| predicate(level, pos, x)),
        "minecraft:not" => !predicate(level, pos, &p["predicate"]),
        "minecraft:true" => true,
        "minecraft:matching_blocks" => {
            let at = level.block(offset_of(p, pos));
            stack::json_matches_block(&p["blocks"], state::block_id(at))
        }
        "minecraft:matching_block_tag" => {
            let at = level.block(offset_of(p, pos));
            p["tag"]
                .as_str()
                .is_some_and(|t| stack::block_in_tag(t, state::block_id(at)))
        }
        "minecraft:replaceable" => state::is_replaceable(level.block(offset_of(p, pos))),
        _ => false,
    }
}

// The state a provider gives for the block at a position, none when nothing applies.
fn provide(level: &dyn Level, pos: Pos, old: u32, v: &Value) -> Option<u32> {
    if v.get("id").is_some() {
        return state_from_json(v);
    }
    match v["type"].as_str().unwrap_or("") {
        "minecraft:rule_based" => {
            for rule in v["rules"].as_array()? {
                if predicate(level, pos, &rule["if_true"]) {
                    return provide(level, pos, old, &rule["then"]);
                }
            }
            None
        }
        "minecraft:copy_properties" => {
            let source = state_from_json(&v["source"])?;
            Some(state::copy_props(old, source))
        }
        "minecraft:simple_state_provider" => state_from_json(&v["state"]),
        _ => None,
    }
}

// Shape updates of a new state against its neighbours, like Block.updateFromNeighbourShapes.
fn update_from_neighbours(level: &mut dyn Level, pos: Pos, mut s: u32) -> u32 {
    for dir in Dir::UPDATE_ORDER {
        let npos = offset(pos, dir);
        let n = level.block(npos);
        s = behaviour(s).update_shape(level, s, pos, dir, npos, n);
    }
    s
}

// The block transformer of a registry id or an inline list.
pub(crate) fn table(v: &Value) -> Option<Arc<Value>> {
    match v {
        Value::String(id) => crate::loot::cached(&magnetite_entity::dispense::registry_path(
            "block_transformer",
            id,
        )),
        Value::Array(_) => Some(Arc::new(v.clone())),
        _ => None,
    }
}

// The first transform that applies to a block clicked on a face, with the state it makes.
fn find<'a>(
    level: &dyn Level,
    pos: Pos,
    old: u32,
    face: Dir,
    table: &'a Value,
) -> Option<(&'a Value, u32)> {
    for t in table.as_array().into_iter().flatten() {
        let disallowed = t["disallowed_faces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|f| f == face.name());
        if disallowed {
            continue;
        }
        if let Some(new) = provide(level, pos, old, &t["block_state_provider"]) {
            return Some((t, new));
        }
    }
    None
}

// True when a transformer would change the block, without changing anything.
pub(crate) fn would_transform(level: &dyn Level, pos: Pos, face: Dir, table: &Value) -> bool {
    find(level, pos, level.block(pos), face, table).is_some()
}

// Who runs a transformer, a player or a dispenser without one.
pub(crate) struct User<'a> {
    pub player: Option<i32>,
    pub creative: bool,
    pub item: &'a mut ItemStack,
}

// Runs a transformer on a block like BlockTransformer.transformBlock, true when it changed it.
pub(crate) fn transform(
    level: &mut dyn Level,
    old: u32,
    pos: Pos,
    face: Dir,
    table: &Value,
    user: User<'_>,
) -> bool {
    let Some((t, new)) = find(level, pos, old, face, table) else {
        return false;
    };
    let new = if t["update_from_neighbors"].as_bool().unwrap_or(true) {
        update_from_neighbours(level, pos, new)
    } else {
        new
    };
    if let Some(loot) = t["loot"].as_str() {
        let path = format!(
            "loot_table/{}.json",
            loot.strip_prefix("minecraft:").unwrap_or(loot)
        );
        let params = LootParams {
            tool: Some(&*user.item),
            interacting: user.player,
            ..Default::default()
        };
        let items = roll_path(level, &path, old, pos, &params);
        for item in items {
            crate::pop_resource(level, pos, item);
        }
    }
    let stackable = magnetite_data::items::max_stack_size(user.item.item) > 1
        && !stack::is_damageable(&*user.item);
    if stackable {
        if t["consume_on_use"].as_bool().unwrap_or(true) && !user.creative {
            user.item.count -= 1;
        }
    } else if !user.creative {
        let dmg = t["item_damage_per_use"].as_i64().unwrap_or(0) as i32;
        let mut roll = |b: i32| level.next_int(b);
        match user.player {
            Some(p) => {
                magnetite_entity::player_hooks::hurt(p, user.item, dmg, &mut roll);
            }
            None => {
                stack::hurt(user.item, dmg, &mut roll);
            }
        }
    }
    crate::set_block(level, pos, new, flags::ALL_IMMEDIATE);
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        pos,
        user.player,
        Some(new),
    );
    if let Some(sound) = t["sound"].as_str() {
        level.sound(
            [
                pos[0] as f64 + 0.5,
                pos[1] as f64 + 0.5,
                pos[2] as f64 + 0.5,
            ],
            sound,
            1.0,
            1.0,
        );
    }
    match t["particle"].as_str().unwrap_or("none") {
        "scrape" => level.level_event(3005, pos, 0),
        "wax_on" => level.level_event(3003, pos, 0),
        "wax_off" => level.level_event(3004, pos, 0),
        _ => {}
    }
    true
}

pub(super) fn apply(
    level: &mut dyn Level,
    old: u32,
    pos: Pos,
    ctx: &mut UseContext,
    name: &str,
) -> UseResult {
    let Some(table) = table(&Value::String(name.to_owned())) else {
        return UseResult::Pass;
    };
    let user = User {
        player: Some(ctx.player),
        creative: ctx.creative,
        item: &mut ctx.item,
    };
    if transform(level, old, pos, ctx.face, &table, user) {
        UseResult::Success
    } else {
        UseResult::Pass
    }
}
