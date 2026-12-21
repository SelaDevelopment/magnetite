// Block transformers, the data driven hoe, axe and shovel uses.

use super::stack;
use crate::behaviour::{UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, center, flags, offset};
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

// The state a provider gives for the block at a position.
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

// Shape updates of a new state against its neighbours.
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

// The first transform that applies to a block clicked on a face.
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

// True when a transformer would change the block.
pub(crate) fn would_transform(level: &dyn Level, pos: Pos, face: Dir, table: &Value) -> bool {
    find(level, pos, level.block(pos), face, table).is_some()
}

// Who runs a transformer.
pub(crate) struct User<'a> {
    pub player: Option<i32>,
    pub hand: u8,
    pub creative: bool,
    pub item: &'a mut ItemStack,
}

// Runs a transformer on a block.
pub(crate) fn transform(
    level: &mut dyn Level,
    old: u32,
    pos: Pos,
    face: Dir,
    table: &Value,
    user: User<'_>,
) -> UseResult {
    let Some((t, new)) = find(level, pos, old, face, table) else {
        return UseResult::Pass;
    };
    let new = if t["update_from_neighbors"].as_bool().unwrap_or(true) {
        update_from_neighbours(level, pos, new)
    } else {
        new
    };
    if let Some(player) = user.player {
        if crate::plugin::player_change_block(player, pos, new) {
            return UseResult::Pass;
        }
        if level.refuses_item((player, user.hand), user.item, pos, pos, new) {
            return UseResult::Fail;
        }
        super::count_use(level, super::USED_ON, player, pos, user.item);
    }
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
        let from_face = t["drop_strategy"].as_str() == Some("clicked_face");
        for item in items {
            if from_face {
                crate::registry::pop_from_face(level, pos, face, &item);
            } else {
                crate::pop_resource(level, pos, item);
            }
        }
    }
    let stackable = magnetite_inventory::stack::max_stack(user.item) > 1
        && (!stack::is_damageable(&*user.item) || stack::damage(&*user.item) == 0);
    if stackable {
        if t["consume_on_use"].as_bool().unwrap_or(true) && !user.creative {
            user.item.count -= 1;
        }
    } else if !user.creative {
        let dmg = t["item_damage_per_use"].as_i64().unwrap_or(0) as i32;
        match user.player {
            Some(p) => {
                super::wear_item(level, p, user.item, dmg);
            }
            None => {
                stack::hurt(user.item, dmg, level);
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
        level.sound_by(user.player, center(pos), sound, 1.0, 1.0);
    }
    let particle = match t["particle"].as_str().unwrap_or("none") {
        "scrape" => Some(3005),
        "wax_on" => Some(3003),
        "wax_off" => Some(3004),
        _ => None,
    };
    if let Some(kind) = particle {
        level.level_event_by(user.player, kind, pos, 0);
    }
    // The other half of a copper chest changes too.
    if t["transform_type"].as_str() == Some("copper_chest")
        && magnetite_data::block_data::is_a(old, "CopperChestBlock")
        && let Some(half) = crate::redstone::container::chest_partner(old, pos)
    {
        let shown = level.block(half);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            half,
            user.player,
            Some(shown),
        );
        if let Some(kind) = particle {
            level.level_event_by(user.player, kind, half, 0);
        }
    }
    UseResult::Success
}

pub(super) fn apply(
    level: &mut dyn Level,
    old: u32,
    pos: Pos,
    ctx: &mut UseContext,
    name: &str,
) -> UseResult {
    // A shield in the other hand goes first unless the player sneaks.
    let shield = magnetite_inventory::stack::has(&ctx.clicker.other, "blocks_attacks");
    if ctx.hand == 0 && shield && !ctx.sneaking {
        return UseResult::Pass;
    }
    let Some(table) = table(&Value::String(name.to_owned())) else {
        return UseResult::Pass;
    };
    let tool = stack::is_damageable(&ctx.item).then_some(ctx.item.item);
    let user = User {
        player: Some(ctx.player),
        hand: ctx.hand,
        creative: ctx.creative,
        item: &mut ctx.item,
    };
    let result = transform(level, old, pos, ctx.face, &table, user);
    if result == UseResult::Fail {
        ctx.actions.push(UseAction::Resync);
    }
    if result == UseResult::Success
        && let Some(item) = tool.filter(|_| ctx.item.is_empty())
    {
        let hand = ctx.hand;
        ctx.actions.push(UseAction::Broke { item, hand });
    }
    result
}
