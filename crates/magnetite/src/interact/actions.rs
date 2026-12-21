// Work blocks ask of the game.

use super::player;
use crate::packets::PlayerCtx;
use magnetite_block::UseAction;
use magnetite_entity::{Effect, GameOp};
use magnetite_inventory::stack::same_stack;
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

/// Runs the actions a block interaction collected.
pub(super) fn run(ctx: &mut PlayerCtx<'_, '_, '_>, actions: Vec<UseAction>) {
    for a in actions {
        match a {
            UseAction::OpenMenu { pos } => crate::containers::open_block(ctx, pos),
            UseAction::EditSign { pos, front, placed } => {
                super::sign::player_edits(ctx, pos, front, placed)
            }
            UseAction::ClickSign { pos, front } => super::sign::click(ctx, pos, front),
            UseAction::Sleep { pos } => crate::survival::sleep(ctx, pos, false),
            UseAction::BedTaken { pos } => ctx.out.effects.push(Effect::Game(GameOp::BedTaken {
                player: ctx.id,
                bed: pos,
            })),
            UseAction::SetSpawn { pos } => crate::survival::set_spawn(ctx, pos, "RESPAWN_ANCHOR"),
            UseAction::Give(item) => give(ctx, item),
            UseAction::Fill(item) => {
                let has = |s: &ItemStack| !s.is_empty() && same_stack(s, &item);
                let p = ctx.player.player();
                if !p.is_some_and(|p| p.inventory.slots.iter().any(has)) {
                    give(ctx, item);
                }
            }
            UseAction::Broke { item, hand } => {
                let slot = if hand == 1 { "offhand" } else { "mainhand" };
                crate::wear::broke(ctx.player, item, slot, &mut ctx.out.effects);
            }
            UseAction::Experience(n) => {
                let tick = ctx.shared.tick;
                crate::survival::give_experience_points(ctx.player, n, tick, &mut ctx.out.effects);
            }
            UseAction::Eat {
                nutrition,
                saturation,
            } => {
                crate::survival::food::eat(ctx.player, nutrition, saturation);
                if let Some(st) = crate::survival::state(ctx.player) {
                    st.sent.food = -1;
                }
            }
            UseAction::Resync => {
                crate::player_events::resync_hands(ctx.player);
                if let Some(st) = crate::survival::state(ctx.player) {
                    st.sent.food = -1;
                }
            }
            UseAction::ShelfSwap { pos } => shelf_swap(ctx, pos),
            UseAction::OpenCommandBlock { pos } => crate::command_blocks::open_editor(ctx, pos),
            UseAction::Stat(name) => crate::stats::custom(ctx.player, name, 1),
            UseAction::Overlay(key, texts) => overlay(ctx, key, texts),
            UseAction::TooHigh(limit) => super::place::build_limit_message(ctx.player, true, limit),
        }
    }
}

/// Shows a translated message above the hotbar.
pub(super) fn overlay(ctx: &PlayerCtx<'_, '_, '_>, key: &str, texts: Vec<String>) {
    let args = texts.into_iter().map(Component::text).collect();
    if let Some(p) = ctx.player.player() {
        p.link.send(&SystemChat {
            message: Component::translate(key, args),
            overlay: true,
        });
    }
}

// Swaps the hotbar with a powered shelf chain.
fn shelf_swap(ctx: &mut PlayerCtx<'_, '_, '_>, pos: magnetite_block::Pos) {
    let Some(p) = ctx.player.player() else {
        return;
    };
    let before: Vec<ItemStack> = p.inventory.slots[..9].to_vec();
    let mut hotbar = before.clone();
    {
        let mut level = player::level(ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        magnetite_block::blocks::shelf_swap_hotbar(&mut level, pos, &mut hotbar);
    }
    for (i, (old, new)) in before.iter().zip(hotbar).enumerate() {
        if *old != new {
            player::set_slot(ctx.player, i, new);
        }
    }
}

/// Gives an item to the player.
pub(super) fn give(ctx: &mut PlayerCtx<'_, '_, '_>, mut item: ItemStack) {
    let creative = ctx.player.player().is_some_and(|p| p.creative);
    let changed = match ctx.player.player_mut() {
        Some(p) => p.inventory.add(&mut item, creative),
        None => return,
    };
    for slot in changed {
        let stack = ctx
            .player
            .player()
            .map(|p| p.inventory.slots[slot].clone())
            .unwrap_or_default();
        player::set_slot(ctx.player, slot, stack);
    }
    if !item.is_empty() && !creative {
        super::inv::throw(ctx, item, false);
    }
}
