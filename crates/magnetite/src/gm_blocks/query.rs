// Tag queries of the debug screen, the data F3 and I copies for a block or an entity.

use super::{GAMEMASTER, chunk_of, op_level};
use crate::game::Game;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{BlockEntityTagQuery, EntityTagQuery, TagQuery};

fn reply(game: &Game, player: i32, transaction_id: i32, tag: Option<Compound>) {
    if let Some(v) = game.views.get(&player) {
        v.link.send(&TagQuery {
            transaction_id,
            tag: tag.map(Tag::Compound),
        });
    }
}

// Drops the fields only this server keeps, so the copy reads like vanilla data.
fn vanilla(mut c: Compound) -> Compound {
    c.retain(|k, _| !k.starts_with("mm_"));
    c
}

/// Answers a block entity query like handleBlockEntityTagQuery, with no data for no entity.
pub(super) fn block_entity(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = BlockEntityTagQuery::decode(&mut &body[..]) else {
        return;
    };
    if op_level(game, player) < GAMEMASTER {
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let tag = game.chunks.get(&chunk_of(pos)).and_then(|cell| {
        // Safe because this runs in the commit phase while no stage holds chunks.
        let be = unsafe { cell.get() }.block_entity(pos[0] & 15, pos[1], pos[2] & 15)?;
        Some(vanilla(be.data.clone()))
    });
    reply(game, player, p.transaction_id, tag);
}

/// Answers an entity query like handleEntityTagQuery, nothing when the entity is not here.
pub(super) fn entity(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = EntityTagQuery::decode(&mut &body[..]) else {
        return;
    };
    if op_level(game, player) < GAMEMASTER {
        return;
    }
    let Some(e) = game.ent(p.entity_id) else {
        return;
    };
    if e.dim != game.dims.active {
        return;
    }
    // Like saveWithoutId, riders included and the type left out.
    let tag = if e.is_player() {
        crate::storage::player_to_nbt(e)
    } else {
        game.entity_tree_nbt(p.entity_id)
    };
    let Some(mut tag) = tag else {
        return;
    };
    tag.shift_remove("id");
    reply(game, player, p.transaction_id, Some(vanilla(tag)));
}
