// The interact events of clicks that reach the server without a dig or a block use.

use super::player;
use crate::combat::{self, Aim};
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use crate::plugin_events::RightClick;
use magnetite_api::event::InteractAction;
use magnetite_block::{Dir, Pos};
use magnetite_command::GameMode;
use magnetite_protocol::types::ItemStack;

/// A right click on a block plugins heard of.
#[derive(Debug)]
pub(super) struct UsedOn {
    pos: Pos,
    hand: u8,
    item: ItemStack,
    denied: bool,
}

/// Remembers a right click on a block.
pub(super) fn told(e: &mut GameEntity, pos: Pos, hand: u8, item: &ItemStack, denied: bool) {
    if let Some(p) = e.player_mut() {
        p.actions.used_on = Some(UsedOn {
            pos,
            hand,
            item: item.clone(),
            denied,
        });
    }
}

/// Also denies the item use that follows the last right click on a block.
pub(super) fn deny_use(e: &mut GameEntity) {
    if let Some(u) = e.player_mut().and_then(|p| p.actions.used_on.as_mut()) {
        u.denied = true;
    }
}

/// True when the last right click on a block denied only the item.
pub(super) fn item_denied(e: &GameEntity) -> bool {
    e.player()
        .and_then(|p| p.actions.used_on.as_ref())
        .is_some_and(|u| u.denied)
}

fn listening() -> bool {
    crate::plugin_events::listening(magnetite_jvm::events::PLAYER_INTERACT)
        || crate::native_plugins::current().is_some_and(|n| n.interact_listening())
}

// Native plugins first. True when one of them cancelled the click.
fn native(id: i32, action: InteractAction, pos: Option<Pos>, hand: u8) -> bool {
    crate::native_plugins::current().is_some_and(|n| n.interact(id, action, pos, hand).cancelled)
}

/// Tells plugins about a left click on a block that breaks nothing.
pub(super) fn left_on_block(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos, face: Dir) {
    let held = player::held(ctx.player, 0);
    if !native(ctx.id, InteractAction::LeftClickBlock, Some(pos), 0) {
        crate::plugin_events::punched(ctx.id, &held, Some((pos, face)));
    }
}

/// Tells plugins about a left click no dig or attack packet stands for.
pub(super) fn punch(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    let mode = p.game_mode;
    let dug = p.actions.dug.take();
    if dug.is_some_and(|t| ctx.shared.tick.saturating_sub(t) <= 1) || !listening() {
        return;
    }
    let (blocks, entities) = combat::click_reach(ctx.player);
    let reach = blocks.max(entities);
    match combat::aim(ctx, reach, reach) {
        // The client sends no dig for a block its game mode may not break.
        Aim::Block(pos, face) if mode == GameMode::Adventure => left_on_block(ctx, pos, face),
        Aim::Block(..) => {}
        Aim::Entity(_, far) if mode == GameMode::Creative || far <= entities => {}
        Aim::Air | Aim::Entity(..) => {
            let held = player::held(ctx.player, 0);
            if !native(ctx.id, InteractAction::LeftClickAir, None, 0) {
                crate::plugin_events::punched(ctx.id, &held, None);
            }
        }
    }
}

/// Tells plugins about an item use. True when one of them denied it.
pub(super) fn use_denied(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8, item: &ItemStack) -> bool {
    let told = ctx
        .player
        .player_mut()
        .and_then(|p| p.actions.used_on.take());
    if !listening() {
        return false;
    }
    let (reach, _) = combat::click_reach(ctx.player);
    let mut click = RightClick {
        hand,
        target: combat::aimed_block(ctx, reach),
        ..RightClick::default()
    };
    let Some((pos, ..)) = click.target else {
        return native(ctx.id, InteractAction::RightClickAir, None, hand)
            || crate::plugin_events::right_click(ctx.id, item, &click).item;
    };
    // Only the item is used now.
    click.denied.block = true;
    if let Some(u) = told
        && u.pos == pos
        && u.hand == hand
        && u.item.item == item.item
        && u.item.components == item.components
    {
        return u.denied;
    }
    native(ctx.id, InteractAction::RightClickBlock, Some(pos), hand)
        || crate::plugin_events::right_click(ctx.id, item, &click).item
}
