// Flint and steel, fire charges, shears and honeycomb on blocks.

use super::{PLACED, USED_ON, consume_held, count_use, hurt_held, refused};
use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::level::{Level, Pos, center, flags, offset};
use crate::state;
use magnetite_data::block_data;

// Asks plugins whether the player may light a fire here.
fn ignite_cancelled(at: Pos, cause: i32, ctx: &UseContext) -> bool {
    if !crate::plugin::listening(crate::plugin::kinds::BLOCK_IGNITE) {
        return false;
    }
    let feet = [ctx.eye[0], ctx.eye[1] - 1.62, ctx.eye[2]];
    let by = crate::plugin::Who {
        id: ctx.player,
        kind: "minecraft:player",
        pos: feet,
    };
    crate::plugin::ignite(at, cause, None, Some(by))
}

// Campfires, candles and candle cakes that can be lit.
fn can_light(s: u32) -> bool {
    let lit_target = block_data::is_a(s, "CampfireBlock")
        || block_data::is_a(s, "CandleBlock")
        || block_data::is_a(s, "CandleCakeBlock");
    lit_target && state::has(s, "lit") && !state::flag(s, "lit") && !state::flag(s, "waterlogged")
}

pub(super) fn flint_and_steel(
    level: &mut dyn Level,
    s: u32,
    pos: Pos,
    ctx: &mut UseContext,
) -> UseResult {
    let pitch = level.next_float() * 0.4 + 0.8;
    if can_light(s) {
        if ignite_cancelled(pos, crate::plugin::cause::FLINT_AND_STEEL, ctx) {
            hurt_held(level, ctx, 1);
            return UseResult::Pass;
        }
        let lit = state::with_flag(s, "lit", true);
        if refused(level, ctx, pos, pos, lit) {
            return UseResult::Fail;
        }
        level.sound(center(pos), "minecraft:item.flintandsteel.use", 1.0, pitch);
        crate::set_block(level, pos, lit, flags::ALL_IMMEDIATE);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            None,
        );
        hurt_held(level, ctx, 1);
        return UseResult::Success;
    }
    let at = offset(pos, ctx.face);
    if !crate::ticking::fire_can_be_lit_at(level, at) {
        return UseResult::Fail;
    }
    // A cancelled ignite still wears the flint and steel.
    if ignite_cancelled(at, crate::plugin::cause::FLINT_AND_STEEL, ctx) {
        hurt_held(level, ctx, 1);
        return UseResult::Pass;
    }
    let fire = crate::ticking::fire_state(level, at);
    if refused(level, ctx, pos, at, fire) {
        return UseResult::Fail;
    }
    level.sound(center(at), "minecraft:item.flintandsteel.use", 1.0, pitch);
    let by = ctx.player;
    crate::plugin::lit_by(by, || {
        crate::set_block(level, at, fire, flags::ALL_IMMEDIATE);
    });
    crate::game_event(
        level,
        crate::GameEvent::BlockPlace,
        pos,
        Some(ctx.player),
        None,
    );
    count_use(level, PLACED, by, at, &ctx.item);
    hurt_held(level, ctx, 1);
    UseResult::Success
}

pub(super) fn fire_charge(
    level: &mut dyn Level,
    s: u32,
    pos: Pos,
    ctx: &mut UseContext,
) -> UseResult {
    let pitch = (level.next_float() - level.next_float()) * 0.2 + 1.0;
    let used = if can_light(s) {
        if ignite_cancelled(pos, crate::plugin::cause::FIREBALL, ctx) {
            consume_held(ctx, 1);
            return UseResult::Pass;
        }
        let lit = state::with_flag(s, "lit", true);
        if refused(level, ctx, pos, pos, lit) {
            return UseResult::Fail;
        }
        level.sound(center(pos), "minecraft:item.firecharge.use", 1.0, pitch);
        crate::set_block(level, pos, lit, flags::ALL);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            None,
        );
        true
    } else {
        let at = offset(pos, ctx.face);
        if crate::ticking::fire_can_be_lit_at(level, at) {
            // A cancelled ignite still uses up the charge.
            if ignite_cancelled(at, crate::plugin::cause::FIREBALL, ctx) {
                consume_held(ctx, 1);
                return UseResult::Pass;
            }
            let fire = crate::ticking::fire_state(level, at);
            if refused(level, ctx, pos, at, fire) {
                return UseResult::Fail;
            }
            level.sound(center(at), "minecraft:item.firecharge.use", 1.0, pitch);
            crate::plugin::lit_by(ctx.player, || {
                crate::set_block(level, at, fire, flags::ALL);
            });
            crate::game_event(
                level,
                crate::GameEvent::BlockPlace,
                at,
                Some(ctx.player),
                None,
            );
            true
        } else {
            false
        }
    };
    if used {
        consume_held(ctx, 1);
        UseResult::Success
    } else {
        UseResult::Fail
    }
}

// Shears finish growing plant heads like cave vines and kelp.
pub(super) fn shears(level: &mut dyn Level, s: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    if !block_data::is_a(s, "GrowingPlantHeadBlock") {
        return UseResult::Pass;
    }
    let Some((_, values)) = state::info(s).properties.iter().find(|(k, _)| *k == "age") else {
        return UseResult::Pass;
    };
    let Some(max) = values.last().copied() else {
        return UseResult::Pass;
    };
    if state::prop(s, "age") == Some(max) {
        return UseResult::Pass;
    }
    let cut = state::with(s, "age", max);
    if refused(level, ctx, pos, pos, cut) {
        return UseResult::Fail;
    }
    count_use(level, USED_ON, ctx.player, pos, &ctx.item);
    let cropped = "minecraft:block.growing_plant.crop";
    level.sound_by(Some(ctx.player), center(pos), cropped, 1.0, 1.0);
    crate::set_block(level, pos, cut, flags::ALL);
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        pos,
        Some(ctx.player),
        Some(cut),
    );
    hurt_held(level, ctx, 1);
    UseResult::Success
}

// The waxed block that goes with a copper block.
fn waxed(s: u32) -> Option<u32> {
    let name = state::name(s);
    if name.contains("waxed_") || !name.contains("copper") {
        return None;
    }
    let target = format!("minecraft:waxed_{}", name.trim_start_matches("minecraft:"));
    let default = magnetite_data::blocks::default_state(&target)?;
    Some(state::copy_props(s, default))
}

pub(super) fn honeycomb(
    level: &mut dyn Level,
    s: u32,
    pos: Pos,
    ctx: &mut UseContext,
) -> UseResult {
    let Some(new) = waxed(s) else {
        return UseResult::Pass;
    };
    if crate::plugin::player_change_block(ctx.player, pos, new) {
        ctx.actions.push(UseAction::Resync);
        return UseResult::Pass;
    }
    if refused(level, ctx, pos, pos, new) {
        return UseResult::Fail;
    }
    count_use(level, USED_ON, ctx.player, pos, &ctx.item);
    consume_held(ctx, 1);
    crate::set_block(level, pos, new, flags::ALL_IMMEDIATE);
    crate::game_event(
        level,
        crate::GameEvent::BlockChange,
        pos,
        Some(ctx.player),
        Some(new),
    );
    let by = Some(ctx.player);
    let wax = "minecraft:item.honeycomb.wax_on";
    level.level_event_by(by, 3003, pos, 0);
    level.sound_by(by, center(pos), wax, 1.0, 1.0);
    // Both halves of a double copper chest are waxed together.
    if state::name(s).ends_with("copper_chest")
        && matches!(state::prop(s, "type"), Some("left" | "right"))
        && let Some(facing) = state::prop(s, "facing").and_then(crate::level::Dir::from_name)
    {
        let dir = if state::prop(s, "type") == Some("left") {
            facing.clockwise()
        } else {
            facing.counter_clockwise()
        };
        let other = offset(pos, dir);
        let os = level.block(other);
        if let Some(w) = waxed(os) {
            crate::set_block(level, other, w, flags::ALL_IMMEDIATE);
        }
        let now = level.block(other);
        crate::game_event(level, crate::GameEvent::BlockChange, other, by, Some(now));
        level.level_event_by(by, 3003, other, 0);
        level.sound_by(by, center(pos), wax, 1.0, 1.0);
    }
    UseResult::Success
}
