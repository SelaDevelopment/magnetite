// Routes play packets the core loop does not handle to the subsystem that owns them.

use crate::entities::TileOut;
use crate::game::{GameEntity, Shared};
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::Vec3;
use magnetite_entity::own::method;
use magnetite_lattice::TileLease;

/// One player's packet work inside its tile lease.
pub(crate) struct PlayerCtx<'a, 'l, 's> {
    /// The tile lease of the player's chunk.
    pub lease: &'a mut TileLease<'l>,
    /// Shared tick context.
    pub shared: &'a Shared<'s>,
    /// Player entity id.
    pub id: i32,
    pub player: &'a mut GameEntity,
    /// Work for the commit phase.
    pub out: &'a mut TileOut,
}

/// Something a player does after moving.
pub(crate) enum Act {
    Attack(i32),
    /// The used entity with the hand and the hit position relative to it.
    Interact(i32, u8, [f64; 3]),
    /// The player selects a hotbar slot.
    Slot(usize),
    /// A packet by id with its raw body.
    Packet(i32, Vec<u8>),
}

/// Does what a player asked for.
pub(crate) fn act(ctx: &mut PlayerCtx<'_, '_, '_>, act: Act) {
    match act {
        Act::Attack(target) => attack(ctx, target),
        Act::Interact(target, hand, at) => interact(ctx, target, hand, at),
        Act::Slot(slot) => crate::interact::select(ctx, slot),
        Act::Packet(id, body) => route(ctx, id, &body),
    }
}

fn attack(ctx: &mut PlayerCtx<'_, '_, '_>, target: i32) {
    let (whole, _) = ctx.shared.dragons.owner(target);
    if ctx.shared.entities.published(whole).is_none() {
        crate::player_events::use_unknown(ctx.id, target, 0, None);
        return;
    }
    let fx = &mut ctx.out.effects;
    crate::entities::attack_target(ctx.lease, ctx.shared, ctx.id, ctx.player, target, fx);
}

fn interact(ctx: &mut PlayerCtx<'_, '_, '_>, target: i32, hand: u8, at: [f64; 3]) {
    let (id, shared) = (ctx.id, ctx.shared);
    let (known, part) = shared.dragons.owner(target);
    if !crate::player_events::may_click(shared, ctx.player, target) {
        return;
    }
    if shared.entities.published(known).is_none() {
        crate::player_events::use_unknown(id, target, hand, Some(at));
        return;
    }
    // Native plugin entity interact event first.
    if let Some(n) = crate::native_plugins::current()
        && n.interact_entity(id, target, hand).cancelled
    {
        return;
    }
    let refused = crate::player_events::interact_entity(id, target, hand, at);
    crate::plugins::adopt_player(shared.host, ctx.player);
    if refused {
        crate::player_events::resync_hands(ctx.player);
    }
    // A part of a dragon does nothing more.
    if refused || part.is_some() || crate::survival::is_spectator(ctx.player) {
        return;
    }
    let (lease, out) = (&mut *ctx.lease, &mut *ctx.out);
    if let Some(e) = crate::vehicles::grab(shared, lease, target)
        && crate::vehicles::own_click(
            shared,
            ctx.player,
            e,
            method::INTERACT,
            (hand, Vec3::from_array(at)),
        )
    {
        return;
    }
    crate::vehicles::with_hand(ctx.player, hand, |p| {
        crate::vehicles::click_entity(lease, shared, p, target, out);
    });
}

/// Whether the server ignores a packet of a player that is dead or asleep or still loading the world.
pub(crate) fn dropped(e: &GameEntity, id: i32) -> bool {
    match id {
        sb::PLAYER_ACTION
        | sb::USE_ITEM_ON
        | sb::USE_ITEM
        | sb::MOVE_VEHICLE
        | sb::SPECTATOR_ACTION => !crate::player_events::ready(e) || crate::player_events::still(e),
        sb::CONTAINER_CLICK
        | sb::CONTAINER_CLOSE
        | sb::CONTAINER_BUTTON_CLICK
        | sb::SIGN_UPDATE => crate::player_events::still(e),
        _ => false,
    }
}

/// Hands one packet to its owner.
pub(crate) fn route(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    match id {
        sb::PLAYER_ACTION
        | sb::USE_ITEM_ON
        | sb::USE_ITEM
        | sb::PUNCH
        | sb::PICK_ITEM_FROM_BLOCK
        | sb::PICK_ITEM_FROM_ENTITY
        | sb::SIGN_UPDATE => crate::interact::packet(ctx, id, body),
        sb::CONTAINER_CLICK
        | sb::CONTAINER_CLOSE
        | sb::CONTAINER_BUTTON_CLICK
        | sb::CONTAINER_SLOT_STATE_CHANGED
        | sb::PLACE_RECIPE
        | sb::RECIPE_BOOK_CHANGE_SETTINGS
        | sb::RECIPE_BOOK_SEEN_RECIPE
        | sb::RENAME_ITEM
        | sb::SELECT_TRADE
        | sb::SET_BEACON
        | sb::BUNDLE_ITEM_SELECTED
        | sb::SET_CREATIVE_MODE_SLOT
        | sb::EDIT_BOOK => crate::containers::packet(ctx, id, body),
        sb::MOVE_VEHICLE | sb::PADDLE_BOAT => crate::vehicles::packet(ctx, id, body),
        sb::PLAYER_COMMAND => {
            crate::mount_menu::command(ctx, body);
            crate::camels::packet(ctx, id, body);
            crate::nautilus::packet(ctx, body);
        }
        sb::PLAYER_INPUT => crate::camels::packet(ctx, id, body),
        sb::CLIENT_COMMAND => {
            crate::survival::packet(ctx, id, body);
            crate::cmd_host::rule_packet(ctx, id, body);
        }
        sb::SET_GAME_RULE => crate::cmd_host::rule_packet(ctx, id, body),
        sb::SET_COMMAND_BLOCK | sb::SET_COMMAND_MINECART => {
            crate::command_blocks::packet(ctx, id, body)
        }
        sb::SEEN_ADVANCEMENTS => crate::advancements::packet(ctx, body),
        sb::SPECTATOR_ACTION | sb::TELEPORT_TO_ENTITY => crate::spectate::packet(ctx, id, body),
        sb::CLIENT_INFORMATION => crate::admin::client_information(ctx, body),
        sb::CHANGE_DIFFICULTY | sb::LOCK_DIFFICULTY => {
            crate::admin::difficulty_packet(ctx, id, body)
        }
        sb::DEBUG_SUBSCRIPTION_REQUEST => crate::admin::debug_packet(ctx, body),
        sb::CUSTOM_CLICK_ACTION => crate::admin::custom_click_packet(ctx, body),
        sb::RESOURCE_PACK => crate::admin::pack_status_packet(ctx, body),
        sb::SET_STRUCTURE_BLOCK
        | sb::SET_JIGSAW_BLOCK
        | sb::JIGSAW_GENERATE
        | sb::SET_TEST_BLOCK
        | sb::TEST_INSTANCE_BLOCK_ACTION
        | sb::BLOCK_ENTITY_TAG_QUERY
        | sb::ENTITY_TAG_QUERY => crate::gm_blocks::packet(ctx, id, body),
        _ => {}
    }
}
