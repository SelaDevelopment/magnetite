// Riding jumps of camels and horses. Forward stands a sitting camel up.

use crate::packets::PlayerCtx;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_protocol::read_varint;
use magnetite_world::ChunkPos;

/// Riding jump commands and movement keys of a player on a camel or horse.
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
    // Safe because the mount sits in a chunk of this lease and is not the player.
    let Some(v) = (unsafe { ctx.shared.entities.get_unchecked(vid) }) else {
        return;
    };
    // Only the controlling rider.
    let horse = v.horse_driven();
    if !(horse || v.camel_driven()) || v.passengers.first() != Some(&ctx.id) {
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
            // Start riding jump.
            if action == 3 && horse {
                v.horse_start_jump(data, &mut fx);
            } else if action == 3 {
                v.camel_start_jump(data, now, &mut fx);
            }
        }
        sb::PLAYER_INPUT if !horse => v.camel_forward(now, &mut fx),
        _ => {}
    }
    ctx.out.effects.extend(fx);
}
