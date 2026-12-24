// Digging, break progress, timing, drops and tool wear.

use super::adventure::listed;
use super::player::{self, Me, bpos, me, set_hand, tracking};
use crate::deeds::Tired;
use crate::game::GameEntity;
use crate::mobs::item_name;
use crate::packets::PlayerCtx;
use magnetite_block::items::{debug_stick, stack};
use magnetite_block::loot::{LootParams, block_xp, drops_with, pop_xp};
use magnetite_block::redstone::disarm_tripwire;
use magnetite_block::state::{block_id, is_air, name};
use magnetite_block::{BeesOut, Dir, Level, Pos, behaviour, flags, set_block};
use magnetite_command::GameMode;
use magnetite_data::block_data;
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_entity::enchant_fx::attribute_mods;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::{BlockView, Effect, Vec3, entity_rng, new_item};
use magnetite_protocol::packets::play::BlockDestruction;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Break progress of one player.
#[derive(Debug)]
pub(crate) struct Dig {
    destroying: bool,
    start: i32,
    pos: Pos,
    dir: Dir,
    ticks: i32,
    delayed: bool,
    delayed_pos: Pos,
    delayed_start: i32,
    last_sent: i32,
}

impl Default for Dig {
    fn default() -> Self {
        Self {
            destroying: false,
            start: 0,
            pos: [0; 3],
            dir: Dir::Down,
            ticks: 0,
            delayed: false,
            delayed_pos: [0; 3],
            delayed_start: 0,
            last_sent: -1,
        }
    }
}

fn dig(e: &mut GameEntity) -> Option<&mut Dig> {
    e.player_mut().map(|p| &mut p.actions.dig)
}

/// True when the game mode forbids changing the block.
pub(super) fn restricted(
    me: &Me,
    held: &ItemStack,
    state: u32,
    data: Option<&BlockEntity>,
) -> bool {
    match me.mode {
        GameMode::Spectator => true,
        GameMode::Adventure => !listed(held, "minecraft:can_break", state, data),
        _ => false,
    }
}

// Block reads of a closure.
struct Blocks<'a>(&'a dyn Fn(Pos) -> u32);

impl BlockView for Blocks<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        (self.0)([x, y, z])
    }
}

// Mining speed of the held item on a block with every player modifier.
fn destroy_speed(
    block: &dyn Fn(Pos) -> u32,
    p: &GameEntity,
    me: &Me,
    held: &ItemStack,
    state: u32,
) -> f32 {
    let attribute = |name| p.player().map_or(0.0, |s| s.survival.attrs.value(name)) as f32;
    let mut speed = tool_speed(held, state, false);
    if speed > 1.0 {
        speed += attribute("mining_efficiency");
    }
    speed *= crate::survival::dig_speed_factor(p) * attribute("block_break_speed");
    if p.eyes_in_water(&Blocks(block)) {
        speed *= attribute("submerged_mining_speed");
    }
    if !me.on_ground {
        speed /= 5.0;
    }
    speed
}

/// Mining speed of a tool on a block with or without its enchantments.
pub(super) fn tool_speed(held: &ItemStack, state: u32, enchanted: bool) -> f32 {
    let speed = stack::tool(held).map_or(1.0, |t| t.speed(block_id(state)));
    if !enchanted || speed <= 1.0 {
        return speed;
    }
    let faster = attribute_mods(held, "mainhand").into_iter();
    let faster = faster.filter(|m| m.attribute == "mining_efficiency");
    speed + faster.map(|m| m.amount as f32).sum::<f32>()
}

/// True when the tool gets drops from the block.
pub(super) fn correct_tool(held: &ItemStack, state: u32) -> bool {
    !block_data::requires_tool(state)
        || stack::tool(held).is_some_and(|t| t.correct_for_drops(block_id(state)))
}

/// Break progress per tick of a block for a player.
pub(super) fn destroy_progress(
    level: &dyn Level,
    p: &GameEntity,
    me: &Me,
    held: &ItemStack,
    state: u32,
) -> f32 {
    progress_in(&|pos| level.block(pos), p, me, held, state)
}

/// True when a player breaks a block at once or is about to finish it.
pub(super) fn breaks_now(p: &GameEntity, me: &Me, held: &ItemStack, pos: Pos, state: u32) -> bool {
    let dig = p.player().map(|s| &s.actions.dig);
    let busy = dig.is_some_and(|d| d.destroying && d.pos == pos);
    busy && block_data::destroy_time(state) >= 0.0 || progress_in(&|_| 0, p, me, held, state) >= 1.0
}

fn progress_in(
    block: &dyn Fn(Pos) -> u32,
    p: &GameEntity,
    me: &Me,
    held: &ItemStack,
    state: u32,
) -> f32 {
    let hardness = block_data::destroy_time(state);
    if hardness < 0.0 {
        return 0.0;
    }
    let modifier = if correct_tool(held, state) {
        30.0
    } else {
        100.0
    };
    destroy_speed(block, p, me, held, state) / hardness / modifier
}

fn progress_packet(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, progress: i32) {
    magnetite_block::asks::break_progress(ctx.id, pos, progress);
    let packet = BlockDestruction {
        id: ctx.id,
        pos: bpos(pos),
        progress: progress as i8 as u8,
    };
    ctx.out.effects.push(tracking(ctx.id, &packet));
}

// Updates the crack stage seen by others.
fn increment(ctx: &mut PlayerCtx<'_, '_, '_>, state: u32, pos: Pos, spent: i32) -> f32 {
    let Some(m) = me(ctx.player) else {
        return 0.0;
    };
    let held = player::held(ctx.player, 0);
    let progress = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        destroy_progress(&level, ctx.player, &m, &held, state) * (spent + 1) as f32
    };
    let stage = (progress * 10.0) as i32;
    if dig(ctx.player).is_some_and(|d| d.last_sent != stage) {
        progress_packet(ctx, pos, stage);
        if let Some(d) = dig(ctx.player) {
            d.last_sent = stage;
        }
    }
    progress
}

/// Handles one player action packet about digging.
pub(super) fn action(ctx: &mut PlayerCtx<'_, '_, '_>, action: i32, pos: Pos, face: Dir) {
    let Some(m) = me(ctx.player) else {
        return;
    };
    let destroying = dig(ctx.player).is_some_and(|d| d.destroying);
    if !m.in_reach(pos, 1.0) {
        if destroying && action == 2 {
            abort(ctx, pos);
        }
        return;
    }
    if !crate::dimension::in_build_height(ctx.player.dim, pos[1]) {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        player::send_block(ctx.player, &level, pos);
        return;
    }
    match action {
        0 => start(ctx, &m, pos, face),
        1 => {
            if let Some(d) = dig(ctx.player) {
                d.dir = face;
            }
        }
        3 => stop(ctx, pos),
        2 => abort(ctx, pos),
        _ => {}
    }
}

fn refuse(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) {
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    player::send_block(ctx.player, &level, pos);
}

fn start(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, pos: Pos, face: Dir) {
    if let Some(p) = ctx.player.player_mut() {
        p.actions.dug = Some(ctx.shared.tick);
    }
    // Spawn protection says why without resending the block.
    if player::under_spawn_protection(ctx, pos) {
        super::click::left_on_block(ctx, pos, face);
        super::place::spawn_protection_message(ctx.player, pos);
        return;
    }
    if !player::may_interact(ctx, pos) {
        super::click::left_on_block(ctx, pos, face);
        refuse(ctx, pos);
        return;
    }
    // Native plugin interact event first.
    if let Some(n) = crate::native_plugins::current()
        && n.interact(
            ctx.id,
            magnetite_api::event::InteractAction::LeftClickBlock,
            Some(pos),
            0,
        )
        .cancelled
    {
        refuse(ctx, pos);
        return;
    }
    let held = player::held(ctx.player, 0);
    let (state, restricted_now) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let s = level.block(pos);
        (s, restricted(m, &held, s, level.block_entity(pos)))
    };
    let denied = crate::plugin_events::punched(ctx.id, &held, Some((pos, face)));
    crate::plugins::adopt(ctx);
    if !crate::plugins::adopt_block(ctx, pos) && !is_air(state) || denied {
        refuse(ctx, pos);
        return;
    }
    let held = player::held(ctx.player, 0);
    let state = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks).block(pos);
    if magnetite_block::state::name(state) == "minecraft:note_block" && !restricted_now {
        crate::stats::custom(ctx.player, "minecraft:play_noteblock", 1);
    }
    if m.creative() {
        destroy_and_ack(ctx, pos);
        return;
    }
    if restricted_now {
        refuse(ctx, pos);
        return;
    }
    let ticks = dig(ctx.player).map_or(0, |d| d.ticks);
    if let Some(d) = dig(ctx.player) {
        d.start = ticks;
    }
    let mut progress = 1.0;
    if !is_air(state) {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        behaviour(state).attack(&mut level, state, pos, m.id);
        let state = level.block(pos);
        progress = destroy_progress(&level, ctx.player, m, &held, state);
        match crate::plugin_events::block_damage(ctx.id, &held, pos, face, progress >= 1.0) {
            None => {
                refuse(ctx, pos);
                return;
            }
            Some(true) => progress = progress.max(1.0),
            Some(false) => {}
        }
    }
    if !is_air(state) && progress >= 1.0 {
        destroy_and_ack(ctx, pos);
        return;
    }
    let old = dig(ctx.player).filter(|d| d.destroying).map(|d| d.pos);
    if let Some(old) = old {
        refuse(ctx, old);
    }
    let stage = (progress * 10.0) as i32;
    if let Some(d) = dig(ctx.player) {
        d.destroying = true;
        d.pos = pos;
        d.dir = face;
        d.last_sent = stage;
    }
    progress_packet(ctx, pos, stage);
}

fn stop(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) {
    let Some(d) = dig(ctx.player) else {
        return;
    };
    if d.pos != pos {
        return;
    }
    let spent = d.ticks - d.start;
    let start = d.start;
    let state = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        level.block(pos)
    };
    if is_air(state) {
        return;
    }
    let Some(m) = me(ctx.player) else {
        return;
    };
    let held = player::held(ctx.player, 0);
    let progress = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        destroy_progress(&level, ctx.player, &m, &held, state) * (spent + 1) as f32
    };
    if progress >= 0.7 {
        if let Some(d) = dig(ctx.player) {
            d.destroying = false;
        }
        progress_packet(ctx, pos, -1);
        destroy_and_ack(ctx, pos);
        return;
    }
    if let Some(d) = dig(ctx.player)
        && !d.delayed
    {
        d.destroying = false;
        d.delayed = true;
        d.delayed_pos = pos;
        d.delayed_start = start;
    }
}

fn abort(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) {
    let Some(d) = dig(ctx.player) else {
        return;
    };
    d.destroying = false;
    let old = d.pos;
    if old != pos {
        progress_packet(ctx, old, -1);
    }
    progress_packet(ctx, pos, -1);
    let held = player::held(ctx.player, 0);
    magnetite_block::asks::damage_abort(ctx.id, pos, &held);
}

fn destroy_and_ack(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) {
    if !destroy(ctx, pos) {
        refuse(ctx, pos);
    }
}

// Block left behind when a block is removed.
fn remainder(state: u32) -> u32 {
    match fluid(state) {
        Fluid::Water => magnetite_block::state::default_of("minecraft:water"),
        Fluid::Lava => magnetite_block::state::default_of("minecraft:lava"),
        Fluid::None => 0,
    }
}

// Break particles and sound for everyone but the breaker.
fn push_break_event(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, state: u32) {
    let event = (2001, pos, state as i32, ctx.id);
    ctx.out.blocks.events_except.push(event);
}

// Asks plugins about the items that came out of a broken block.
fn ask_drops(ctx: &mut PlayerCtx<'_, '_, '_>, first: usize, pos: Pos, state: u32) {
    if !crate::life_events::hears_block_drops() {
        return;
    }
    let items = ctx.out.blocks.items.split_off(first);
    let drops = items
        .into_iter()
        .map(|(at, item)| {
            let id = ctx.shared.entities.reserve_id();
            new_item(id, Vec3::from_array(at), item, None, 10, entity_rng())
        })
        .collect();
    offer_drops(ctx, pos, state, drops);
}

/// Drops the items of a block that plugins leave.
pub(super) fn offer_drops(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    pos: Pos,
    state: u32,
    drops: Vec<Fresh>,
) {
    for e in crate::life_events::block_drops(ctx.id, pos, state, drops) {
        ctx.out.effects.push(Effect::Spawn(Box::new(e)));
    }
}

/// Breaks a block.
pub(super) fn destroy(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) -> bool {
    let Some(m) = me(ctx.player) else {
        return false;
    };
    let mut held = player::held(ctx.player, 0);
    let stick = stack::is_item(&held, "minecraft:debug_stick");
    if stick && m.debugs(ctx.shared) {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let state = level.block(pos);
        let note = debug_stick::select(state, m.sneaking, &mut held);
        player::set_hand(ctx.player, 0, held.clone());
        if let Some((key, texts)) = note {
            super::actions::overlay(ctx, key, texts);
        }
    }
    let mut tool_after = held.clone();
    let mut broke = false;
    let mut mined_with = false;
    let mut exhaustion = false;
    let first_item = ctx.out.blocks.items.len();
    // What plugins made of the drops.
    let (mut plugin_drops, mut plugin_xp) = (true, None);
    // Debug sticks and swords in creative mode break nothing unless a plugin lets them.
    let blunt = m.creative() && stack::tool(&held).is_some_and(|t| !t.creative_destroy);
    let mut spared = stick || blunt;
    if crate::plugin_events::listening(magnetite_jvm::events::BLOCK_BREAK) {
        let (state, xp) = {
            let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
            let state = level.block(pos);
            if restricted(&m, &held, state, level.block_entity(pos)) {
                return false;
            }
            let pays = !m.creative() && correct_tool(&held, state);
            let xp = if pays {
                block_xp(&mut level, state, &held)
            } else {
                0
            };
            (state, xp)
        };
        if !is_air(state)
            && let Some(v) = crate::plugin_events::fire(magnetite_jvm::events::BLOCK_BREAK, |w| {
                w.int(ctx.id)
                    .int(pos[0])
                    .int(pos[1])
                    .int(pos[2])
                    .int(state as i32)
                    .int(xp)
                    .int(i32::from(spared));
            })
        {
            if v.cancelled() {
                return false;
            }
            spared = false;
            let mut r = v.reader();
            plugin_drops = r.int().is_none_or(|d| d != 0);
            plugin_xp = r.int();
            crate::plugins::adopt(ctx);
            if !crate::plugins::adopt_block(ctx, pos) {
                return false;
            }
            held = player::held(ctx.player, 0);
            tool_after.clone_from(&held);
        }
    }
    let (mined_state, shown);
    {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .acting_for(ctx.player);
        let state = level.block(pos);
        mined_state = state;
        if is_air(state) {
            return false;
        }
        if spared {
            return false;
        }
        if crate::gm_blocks::denied(ctx.shared, ctx.player, state) {
            return false;
        }
        if restricted(&m, &held, state, level.block_entity(pos)) {
            return false;
        }
        if let Some(n) = crate::native_plugins::current().filter(|n| n.hears_breaking()) {
            let mut xp = match plugin_xp {
                Some(xp) => xp,
                None if !m.creative() && correct_tool(&held, state) => {
                    block_xp(&mut level, state, &held)
                }
                None => 0,
            };
            let fired = n.block_break(ctx.id, pos, state, &mut plugin_drops, &mut xp);
            if fired.cancelled {
                return false;
            }
            plugin_xp = Some(xp);
        }
        let be = level.block_entity(pos).cloned();
        if stack::is_item(&held, "minecraft:shears") {
            disarm_tripwire(&mut level, pos, m.id);
        }
        behaviour(state).player_will_destroy_tool(
            &mut level,
            state,
            pos,
            m.id,
            m.creative() || !correct_tool(&held, state),
        );
        // Piglins mind this even when they do not see it.
        if magnetite_block::ticking::in_tag(state, "minecraft:guarded_by_piglins") {
            let (player, seen) = (m.id, false);
            let op = magnetite_entity::GameOp::Robbery { player, seen };
            ctx.out.effects.push(Effect::Game(op));
        }
        magnetite_block::game_event(
            &mut level,
            magnetite_block::GameEvent::BlockDestroy,
            pos,
            Some(m.id),
            Some(state),
        );
        let state = magnetite_block::blocks::cracked_by(&mut level, state, pos, &held);
        let changed = set_block(&mut level, pos, remainder(state), flags::ALL);
        shown = state;
        if m.creative() {
            drop(level);
            push_break_event(ctx, pos, shown);
            ask_drops(ctx, first_item, pos, mined_state);
            return true;
        }
        let correct = correct_tool(&held, state);
        if let Some(t) = stack::tool(&held) {
            mined_with = true;
            if t.damage_per_block > 0 && wears(&held, state) {
                let wear = t.damage_per_block;
                broke = magnetite_block::items::wear_item(&mut level, m.id, &mut tool_after, wear);
            }
        }
        if changed && matches!(name(state), "minecraft:beehive" | "minecraft:bee_nest") {
            let keeps = stack::has_enchant_tag(&held, "minecraft:prevents_bee_spawns_when_mining");
            if let Some(hive) = be.as_ref().filter(|_| !keeps) {
                let broken = BeesOut::Broken {
                    player: Some(m.id),
                    state,
                    data: hive.data.clone(),
                };
                level.release_bees(pos, broken);
            }
            // Bees that left do not count.
            let bees = match be.as_ref().and_then(|b| b.data.get("bees")) {
                Some(magnetite_nbt::Tag::List(l)) if keeps => l.len(),
                _ => 0,
            };
            level.trigger(
                magnetite_block::Audience::Player(m.id),
                "minecraft:bee_nest_destroyed",
                vec![
                    (
                        "blocks",
                        magnetite_entity::TArg::Str(name(state).to_owned()),
                    ),
                    ("state", magnetite_entity::TArg::Loc(pos, state)),
                    ("item", magnetite_entity::TArg::Item(held.clone())),
                    ("num_bees_inside", magnetite_entity::TArg::Num(bees as f64)),
                ],
            );
        }
        if changed && correct {
            exhaustion = true;
            let params = LootParams {
                tool: Some(&held),
                entity: Some(ctx.id),
                be: be.as_ref(),
                ..Default::default()
            };
            if plugin_drops {
                let drops = drops_with(&mut level, state, pos, &params);
                for item in drops {
                    magnetite_block::pop_resource(&mut level, pos, item);
                }
                magnetite_block::blocks::spawn_after_break(&mut level, state, pos, &held);
            }
        }
        if changed {
            // The amount a plugin leaves counts for every tool.
            let xp = match plugin_xp {
                Some(xp) => xp,
                None if correct => block_xp(&mut level, state, &held),
                None => 0,
            };
            pop_xp(&mut level, pos, xp, Some(ctx.id));
        }
        if changed && correct {
            magnetite_block::ticking::ice_player_destroy(&mut level, state, pos, &held);
        }
        if changed {
            magnetite_block::ticking::fewer_eggs(&mut level, pos, state);
        }
    }
    push_break_event(ctx, pos, shown);
    ask_drops(ctx, first_item, pos, mined_state);
    if mined_with {
        crate::stats::item(ctx.player, crate::stats::Kind::Used, held.item, 1);
    }
    if exhaustion {
        crate::stats::mined(ctx.player, mined_state);
        crate::survival::add_exhaustion(ctx.player, 0.005, Tired::Mined);
    }
    if broke {
        set_hand(ctx.player, 0, ItemStack::empty());
        crate::wear::broke(ctx.player, held.item, "mainhand", &mut ctx.out.effects);
    } else if tool_after != held {
        set_hand(ctx.player, 0, tool_after);
    }
    true
}

// Shears wear on everything but fire and other tools only on blocks that take time.
fn wears(held: &ItemStack, state: u32) -> bool {
    if item_name(held.item) == "shears" {
        return !magnetite_block::ticking::in_tag(state, "minecraft:fire");
    }
    block_data::destroy_time(state) != 0.0
}

/// Per tick work of the digging state.
pub(super) fn tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(d) = dig(ctx.player) else {
        return;
    };
    d.ticks += 1;
    let (delayed, destroying, dpos, dstart, pos, start, dir) = (
        d.delayed,
        d.destroying,
        d.delayed_pos,
        d.delayed_start,
        d.pos,
        d.start,
        d.dir,
    );
    let ticks = d.ticks;
    if delayed {
        let state = {
            let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
            level.block(dpos)
        };
        if is_air(state) {
            if let Some(d) = dig(ctx.player) {
                d.delayed = false;
            }
        } else {
            let progress = increment(ctx, state, dpos, ticks - dstart);
            if progress >= 1.0 {
                if let Some(d) = dig(ctx.player) {
                    d.delayed = false;
                }
                destroy_and_ack(ctx, dpos);
            }
        }
    } else if destroying {
        let state = {
            let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
            level.block(pos)
        };
        if is_air(state) {
            progress_packet(ctx, pos, -1);
            if let Some(d) = dig(ctx.player) {
                d.last_sent = -1;
                d.destroying = false;
            }
        } else {
            let spent = ticks - start;
            let event = if spent % 4 == 0 { 2020 } else { 2019 };
            increment(ctx, state, pos, spent);
            let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
            level.level_event(event, pos, dir.id() as i32);
        }
    }
}

#[cfg(test)]
#[path = "dig_tests.rs"]
mod tests;
