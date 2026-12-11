// A rider's jump makes a camel dash and forward stands a sitting one up, like handlePlayerCommand.

use crate::packets::PlayerCtx;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_protocol::read_varint;
use magnetite_world::ChunkPos;

/// Riding jump commands and movement keys of a player on a camel.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    let Some(vid) = ctx.player.vehicle else {
        return;
    };
    let Some(s) = ctx.shared.entities.published(vid).map(|p| p.read()) else {
        return;
    };
    if !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return;
    }
    // Safe because the camel sits in a chunk of this lease and is not the player.
    let Some(v) = (unsafe { ctx.shared.entities.get_unchecked(vid) }) else {
        return;
    };
    // Only the controlling rider, a player in the saddle, steers or jumps.
    if !v.camel_driven() || v.passengers.first() != Some(&ctx.id) {
        return;
    }
    let now = ctx.shared.world.game_time;
    let mut fx = Vec::new();
    match id {
        sb::PLAYER_COMMAND => {
            let r = &mut &body[..];
            let (Ok(action), Ok(data)) = (read_varint(r), read_varint(r)) else {
                return;
            };
            // Start riding jump, the stop needs nothing from a camel.
            if action == 3 {
                v.camel_start_jump(data, now, &mut fx);
            }
        }
        sb::PLAYER_INPUT => v.camel_forward(now, &mut fx),
        _ => {}
    }
    ctx.out.effects.extend(fx);
}
