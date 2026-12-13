// Structure, jigsaw and test blocks, and the tag queries of the debug screen.

pub(crate) mod jigsaw;
pub(crate) mod live;
mod query;
pub(crate) mod structure;
mod test_blocks;
#[cfg(test)]
mod tests;

use crate::game::Game;
use crate::packets::PlayerCtx;
use magnetite_block::Pos;
use magnetite_block::blocks::MasterCall;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_nbt::Compound;
use magnetite_protocol::packets::play::SystemChat;
use magnetite_text::Component;
use magnetite_world::ChunkPos;

/// Permission level of the gamemaster commands, like Permissions COMMANDS_GAMEMASTER.
const GAMEMASTER: u8 = 2;

/// Work for the commit phase, where the whole world of the active dimension is at hand.
pub(crate) enum Work {
    /// Work a game master block asked for.
    Block(MasterCall),
    /// A packet of a player, by player id, packet id and body.
    Packet(i32, i32, Vec<u8>),
}

/// Queues a packet of a game master block or a tag query for the commit phase.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    ctx.out
        .blocks
        .master
        .push(Work::Packet(ctx.id, id, body.to_vec()));
}

/// Runs queued work in the order it came.
pub(crate) fn apply(game: &mut Game, work: Vec<Work>) {
    for w in work {
        match w {
            Work::Block(MasterCall::StructureTrigger(pos)) => structure::trigger(game, pos),
            Work::Block(MasterCall::StructureAuthor(pos, player)) => {
                structure::author(game, pos, player);
            }
            Work::Block(MasterCall::TestLog(pos)) => test_blocks::log(game, pos),
            Work::Packet(player, id, body) => run_packet(game, player, id, &body),
        }
    }
}

fn run_packet(game: &mut Game, player: i32, id: i32, body: &[u8]) {
    // The packet acts on the world the player is in, which is the active one here.
    if game.ent(player).is_none_or(|e| e.dim != game.dims.active) {
        return;
    }
    match id {
        sb::SET_STRUCTURE_BLOCK => structure::packet(game, player, body),
        sb::SET_JIGSAW_BLOCK => jigsaw::set(game, player, body),
        sb::JIGSAW_GENERATE => jigsaw::generate(game, player, body),
        sb::SET_TEST_BLOCK => test_blocks::set(game, player, body),
        sb::TEST_INSTANCE_BLOCK_ACTION => test_blocks::action(game, player, body),
        sb::BLOCK_ENTITY_TAG_QUERY => query::block_entity(game, player, body),
        sb::ENTITY_TAG_QUERY => query::entity(game, player, body),
        _ => {}
    }
}

/// Operator permission level of an online player.
fn op_level(game: &Game, player: i32) -> u8 {
    game.views
        .get(&player)
        .map_or(0, |v| game.lists.lock().level(v.link.uuid()))
}

/// Vanilla canUseGameMasterBlocks, a creative player with the gamemaster permission.
pub(crate) fn can_use_game_master_blocks(game: &Game, player: i32) -> bool {
    game.ent(player)
        .and_then(|e| e.player())
        .is_some_and(|p| p.creative)
        && op_level(game, player) >= GAMEMASTER
}

/// Sends a chat message to one player.
fn tell(game: &Game, player: i32, message: Component) {
    if let Some(v) = game.views.get(&player) {
        v.link.send(&SystemChat {
            message,
            overlay: false,
        });
    }
}

fn tr(key: &str, args: Vec<Component>) -> Component {
    Component::translate(key, args)
}

fn chunk_of(pos: Pos) -> ChunkPos {
    ChunkPos::new(pos[0] >> 4, pos[2] >> 4)
}

/// Saved data of a block entity of a kind, none when another or none is there.
fn be_data(game: &Game, pos: Pos, kind: &str) -> Option<Compound> {
    let cell = game.chunks.get(&chunk_of(pos))?;
    // Safe because this runs in the commit phase while no stage holds chunks.
    let chunk = unsafe { cell.get() };
    let be = chunk.block_entity(pos[0] & 15, pos[1], pos[2] & 15)?;
    (be.kind == kind).then(|| be.data.clone())
}

/// Replaces the data of a block entity of a kind, sending it to clients when asked.
fn put_be_data(game: &mut Game, pos: Pos, kind: &str, data: Compound, send: bool) -> bool {
    game.with_level(|level| {
        use magnetite_block::Level;
        let be = if send {
            level.block_entity_mut(pos)
        } else {
            level.block_entity_quiet(pos)
        };
        match be {
            Some(be) if be.kind == kind => {
                be.data = data;
                true
            }
            _ => false,
        }
    })
}

/// Block state at a position of the active world, air when its chunk is not loaded.
fn block_at(game: &Game, pos: Pos) -> u32 {
    if !crate::dimension::in_build_height(game.dims.active, pos[1]) {
        return 0;
    }
    let Some(cell) = game.chunks.get(&chunk_of(pos)) else {
        return 0;
    };
    // Safe because this runs in the commit phase while no stage holds chunks.
    unsafe { cell.get() }.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize)
}

/// Sends the client data of a block entity again, like sendBlockUpdated.
fn resend(game: &mut Game, pos: Pos) {
    game.with_level(|level| {
        use magnetite_block::Level;
        level.block_entity_mut(pos);
    });
}

/// Sets the state of a block like setBlock with flag two when it still is that block.
fn set_state(game: &mut Game, pos: Pos, block: &str, prop: &str, value: &str) {
    game.with_level(|level| {
        use magnetite_block::Level;
        let s = level.block(pos);
        if magnetite_block::state::name(s) == block {
            let new = magnetite_block::state::with(s, prop, value);
            magnetite_block::set_block(level, pos, new, magnetite_block::flags::CLIENTS);
        }
    });
}

/// True for the blocks only a creative operator uses, like vanilla GameMasterBlock.
pub(crate) fn is_game_master_block(state: u32) -> bool {
    matches!(
        magnetite_block::state::name(state),
        "minecraft:command_block"
            | "minecraft:chain_command_block"
            | "minecraft:repeating_command_block"
            | "minecraft:structure_block"
            | "minecraft:jigsaw"
            | "minecraft:test_block"
            | "minecraft:test_instance_block"
    )
}

/// True when a player in a stage may not use or break a game master block.
pub(crate) fn denied(
    shared: &crate::game::Shared<'_>,
    player: &crate::game::GameEntity,
    state: u32,
) -> bool {
    is_game_master_block(state)
        && !player
            .player()
            .is_some_and(|p| p.creative && shared.lists.lock().level(p.link.uuid()) >= GAMEMASTER)
}
