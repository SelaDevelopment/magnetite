// Routes play packets the core loop does not handle to the subsystem that owns them.

use crate::entities::TileOut;
use crate::game::{GameEntity, Shared};
use magnetite_data::packets::play::serverbound as sb;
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

/// Whether the server ignores a packet of a player that is dead or still loading the world.
pub(crate) fn dropped(e: &GameEntity, id: i32) -> bool {
    match id {
        sb::PLAYER_ACTION
        | sb::USE_ITEM_ON
        | sb::USE_ITEM
        | sb::MOVE_VEHICLE
        | sb::SPECTATOR_ACTION => !crate::player_events::ready(e),
        sb::CONTAINER_CLICK => !e.is_alive(),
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
