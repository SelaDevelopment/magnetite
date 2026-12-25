// Digging, placing, using items and blocks.

mod actions;
mod adventure;
mod click;
#[cfg(test)]
mod click_tests;
mod dig;
mod inv;
#[cfg(test)]
mod item_use_tests;
#[cfg(test)]
mod pick_tests;
pub(crate) mod place;
mod player;
#[cfg(test)]
mod rights_tests;
mod sign;
mod using;

use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_block::{Dir, Pos};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{BlockChangedAck, PlayerAction};

pub(crate) use inv::select;
pub(crate) use player::{Me, held, set_hand, shielded};
pub(crate) use using::{aimed_water, disable_shield, in_water_or_rain, use_ticks, vibrate};
#[cfg(test)]
pub(crate) use using::{hold_use, is_blocking, raise_shield};

/// Break progress per tick a player makes on a block state with its main hand.
pub(crate) fn break_speed(
    level: &dyn magnetite_block::Level,
    e: &GameEntity,
    state: u32,
) -> Option<f32> {
    let me = player::me(e)?;
    let held = player::held(e, 0);
    Some(dig::destroy_progress(level, e, &me, &held, state))
}

/// True when a player breaks a block at once or is about to finish it.
pub(crate) fn breaks_now(e: &GameEntity, pos: magnetite_block::Pos, state: u32) -> bool {
    player::me(e).is_some_and(|me| dig::breaks_now(e, &me, &player::held(e, 0), pos, state))
}

/// True when a tool gets the drops of a block state.
pub(crate) fn correct_tool(held: &magnetite_protocol::types::ItemStack, state: u32) -> bool {
    dig::correct_tool(held, state)
}

/// Mining speed of a tool on a block state.
pub(crate) fn tool_speed(
    held: &magnetite_protocol::types::ItemStack,
    state: u32,
    enchanted: bool,
) -> f32 {
    dig::tool_speed(held, state, enchanted)
}

/// Digging and item use progress of one player.
#[derive(Debug, Default)]
pub(crate) struct PlayerActions {
    dig: dig::Dig,
    using: Option<using::Using>,
    // Tick of the last left click a dig told plugins about.
    dug: Option<u64>,
    // The last right click on a block plugins heard of.
    used_on: Option<click::UsedOn>,
    /// Sign the player may edit now.
    pub(crate) sign: Option<Pos>,
    // Highest block change sequence seen this tick and the one to confirm next tick.
    ack: Option<i32>,
    ack_due: Option<i32>,
    // Item ids on cooldown with the tick they are ready again.
    cooldowns: Vec<(i32, u64)>,
    // Use cooldown groups that name no item.
    groups: Vec<(String, u64)>,
    /// A riptide spin attack in progress.
    pub(crate) spin: Option<crate::vehicles::Spin>,
    /// Ticks spent gliding.
    pub(crate) glide: i32,
    /// Tick of the last edit of a book.
    pub(crate) book_tick: Option<u64>,
    /// Tick of the last cast of a fishing rod.
    pub(crate) cast_tick: Option<u64>,
    // Tick of the last map made of an empty one.
    mapped: Option<u64>,
    // The tick of the last drop and how many came before it in that tick.
    drops: (u64, u32),
}

impl PlayerActions {
    /// Hand of the item in use.
    pub(crate) fn using_hand(&self) -> Option<u8> {
        self.using.as_ref().map(|u| u.hand)
    }

    /// Hand, start tick and duration of the item in use.
    pub(crate) fn using_state(&self) -> Option<(u8, u64, i32)> {
        self.using.as_ref().map(|u| (u.hand, u.start, u.duration))
    }

    /// Changes the ticks left on the item in use.
    pub(crate) fn set_use_left(&mut self, tick: u64, left: i32) {
        if let Some(u) = self.using.as_mut() {
            u.duration = tick.saturating_sub(u.start) as i32 + left.max(0);
        }
    }

    /// Ticks left on a cooldown group.
    pub(crate) fn cooldown_left(&self, group: &str, tick: u64) -> i32 {
        let until = match magnetite_data::registries::ITEM.id(group) {
            Some(item) => self
                .cooldowns
                .iter()
                .filter(|(i, _)| *i == item as i32)
                .map(|(_, u)| *u)
                .max(),
            None => self
                .groups
                .iter()
                .filter(|(g, _)| g == group)
                .map(|(_, u)| *u)
                .max(),
        };
        until.map_or(0, |u| u.saturating_sub(tick) as i32)
    }

    /// Starts a cooldown group for some ticks.
    pub(crate) fn set_cooldown(&mut self, group: &str, tick: u64, ticks: i32) {
        let until = tick + ticks.max(0) as u64;
        match magnetite_data::registries::ITEM.id(group) {
            Some(item) => {
                let item = item as i32;
                self.cooldowns.retain(|&(i, u)| i != item && u > tick);
                if ticks > 0 {
                    self.cooldowns.push((item, until));
                }
            }
            None => {
                self.groups.retain(|(g, u)| g != group && *u > tick);
                if ticks > 0 {
                    self.groups.push((group.to_owned(), until));
                }
            }
        }
    }
}

/// Drops the held item for a plugin.
pub(crate) fn plugin_drop(ctx: &mut PlayerCtx<'_, '_, '_>, all: bool) {
    inv::drop_selected(ctx, all);
}

/// Breaks a block with the held tool for a plugin.
pub(crate) fn plugin_break(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) -> bool {
    dig::destroy(ctx, pos)
}

/// Opens the editor of a sign side for a plugin.
pub(crate) fn plugin_open_sign(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], front: bool) {
    sign::open_editor(ctx, pos, front, "PLUGIN");
}

/// Starts using the item in a hand for a plugin.
pub(crate) fn plugin_use_start(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) {
    using::plugin_start(ctx, hand);
}

/// Stops using the item without finishing it.
pub(crate) fn plugin_use_stop(ctx: &mut PlayerCtx<'_, '_, '_>) {
    using::stop(ctx.player, &mut ctx.out.effects);
}

/// Finishes the item in use for a plugin.
pub(crate) fn plugin_use_complete(ctx: &mut PlayerCtx<'_, '_, '_>) {
    using::plugin_complete(ctx);
}

// Records a block change sequence to confirm after this tick's block updates went out.
fn ack(e: &mut GameEntity, sequence: i32) {
    if sequence < 0 {
        crate::player_events::kick_illegal(e, "Expected packet sequence nr >= 0");
        return;
    }
    if let Some(p) = e.player_mut() {
        p.actions.ack = Some(p.actions.ack.map_or(sequence, |a| a.max(sequence)));
    }
}

/// Handles dig, place, use, swing, pick block and sign packets.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    match id {
        sb::PLAYER_ACTION => player_action(ctx, body),
        sb::USE_ITEM_ON => place::handle(ctx, body),
        sb::USE_ITEM => using::handle(ctx, body),
        sb::PUNCH => {
            click::punch(ctx);
            // Paper asks the arm swing event first.
            if crate::player_events::animation(ctx.id, false) {
                return;
            }
            // A swing resets the attack strength.
            place::punch(ctx);
            crate::combat::reset_strength(ctx.player);
        }
        sb::PICK_ITEM_FROM_BLOCK => inv::pick_block(ctx, body),
        sb::PICK_ITEM_FROM_ENTITY => inv::pick_entity(ctx, body),
        sb::SIGN_UPDATE => sign::update(ctx, body),
        _ => {}
    }
}

fn player_action(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = PlayerAction::decode(&mut &body[..]) else {
        return;
    };
    use magnetite_protocol::packets::play::player_action_kind as kind;
    match pkt.action {
        kind::START_DESTROY_BLOCK..=kind::STOP_DESTROY_BLOCK => {
            let face = Dir::from_id(pkt.face as i32).unwrap_or(Dir::Down);
            dig::action(ctx, pkt.action, player::pos_of(pkt.pos), face);
            ack(ctx.player, pkt.sequence);
        }
        kind::DROP_ALL_ITEMS => inv::drop_selected(ctx, true),
        kind::DROP_ITEM => inv::drop_selected(ctx, false),
        kind::RELEASE_USE_ITEM => using::release(ctx),
        kind::CANCEL_USE_ITEM => using::stop(ctx.player, &mut ctx.out.effects),
        kind::SWAP_ITEM_WITH_OFFHAND => inv::swap_hands(ctx),
        kind::STAB => crate::combat::stab_action(ctx),
        _ => {}
    }
}

/// The blocks a player may change.
pub(crate) fn level_of<'a, 'l>(
    ctx: &'a mut crate::packets::PlayerCtx<'_, 'l, '_>,
) -> crate::blocks::GameLevel<'a, magnetite_lattice::TileLease<'l>> {
    player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
}

/// The key of the player who edits a sign.
pub(crate) const SIGN_EDITOR: &str = sign::EDITOR;

/// Throws a stack from a player. A cancelled drop goes back to the player.
pub(crate) fn throw(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    item: magnetite_protocol::types::ItemStack,
    from_hand: bool,
) {
    inv::throw(ctx, item, from_hand);
}

/// Per tick work of one player.
pub(crate) fn player_tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let due = match ctx.player.player_mut() {
        Some(p) => {
            let due = p.actions.ack_due.take();
            p.actions.ack_due = p.actions.ack.take();
            due
        }
        None => return,
    };
    if let (Some(sequence), Some(p)) = (due, ctx.player.player()) {
        p.link.send(&BlockChangedAck { sequence });
    }
    dig::tick(ctx);
    using::tick(ctx);
    crate::elytra::tick(ctx.player, &mut ctx.out.effects);
}
