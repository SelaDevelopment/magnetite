// Jigsaw blocks, editing their connector and generating a pool from them.

use super::{be_data, block_at, can_use_game_master_blocks, put_be_data};
use crate::game::Game;
use magnetite_block::{Dir, Pos, offset};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{JigsawGenerate, SetJigsawBlock};
use magnetite_world::ChunkPos;
use magnetite_worldgen::WorldGenerator;
use magnetite_worldgen::structure::template::parse_id;

const KIND: &str = "minecraft:jigsaw";

/// Full name of an identifier like readIdentifier, none when it is not one.
pub(crate) fn identifier(s: &str) -> Option<String> {
    let (ns, path) = parse_id(s)?;
    Some(format!("{ns}:{path}"))
}

/// Writes the settings of a jigsaw packet into block entity data, false for bad identifiers.
pub(crate) fn apply_settings(data: &mut Compound, p: &SetJigsawBlock) -> bool {
    let (Some(name), Some(target), Some(pool)) = (
        identifier(&p.name),
        identifier(&p.target),
        identifier(&p.pool),
    ) else {
        return false;
    };
    // Unknown joint names read as aligned, like JointType CODEC byName.
    let joint = if p.joint == "rollable" {
        "rollable"
    } else {
        "aligned"
    };
    data.insert("name".into(), Tag::String(name));
    data.insert("target".into(), Tag::String(target));
    data.insert("pool".into(), Tag::String(pool));
    data.insert("final_state".into(), Tag::String(p.final_state.clone()));
    data.insert("joint".into(), Tag::String(joint.into()));
    data.insert("placement_priority".into(), Tag::Int(p.placement_priority));
    data.insert("selection_priority".into(), Tag::Int(p.selection_priority));
    true
}

/// Applies a jigsaw block packet like handleSetJigsawBlock.
pub(super) fn set(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = SetJigsawBlock::decode(&mut &body[..]) else {
        return;
    };
    if !can_use_game_master_blocks(game, player) {
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let Some(mut data) = be_data(game, pos, KIND) else {
        return;
    };
    if apply_settings(&mut data, &p) {
        put_be_data(game, pos, KIND, data, true);
    }
}

/// The block in front of a jigsaw block, where its pool starts, like JigsawBlockEntity generate.
pub(crate) fn start_of(state: u32, pos: Pos) -> Pos {
    let front = magnetite_block::state::prop(state, "orientation")
        .and_then(|o| o.split('_').next())
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North);
    offset(pos, front)
}

/// Generates the pool of a jigsaw block like handleJigsawGenerate.
pub(super) fn generate(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = JigsawGenerate::decode(&mut &body[..]) else {
        return;
    };
    if !can_use_game_master_blocks(game, player) {
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let Some(data) = be_data(game, pos, KIND) else {
        return;
    };
    let text = |k: &str| {
        data.get(k)
            .and_then(Tag::as_str)
            .unwrap_or("minecraft:empty")
            .to_owned()
    };
    let start = start_of(block_at(game, pos), pos);
    generate_at(
        game,
        &text("pool"),
        &text("target"),
        p.levels,
        start,
        p.keep_jigsaws,
    );
}

/// Terrain generator of the active world, or a plain one for worlds without noise terrain.
pub(crate) fn generator(game: &Game) -> Option<&'static WorldGenerator> {
    if let Some(cg) = &game.chunkgen {
        return Some(cg.generator());
    }
    let seed = game.world_seed(game.dims.active);
    let dim = match crate::dimension::name(game.dims.active) {
        "minecraft:the_nether" => magnetite_worldgen::Dimension::Nether,
        "minecraft:the_end" => magnetite_worldgen::Dimension::End,
        _ => magnetite_worldgen::Dimension::Overworld,
    };
    magnetite_chunkgen::cached_generator(&format!("magnetite:jigsaw/{dim:?}/{seed}"), || {
        WorldGenerator::new(dim, seed)
    })
    .ok()
}

/// Assembles a pool at a position like generateJigsaw and places it into loaded chunks.
pub(crate) fn generate_at(
    game: &mut Game,
    pool: &str,
    target: &str,
    levels: i32,
    at: Pos,
    keep_jigsaws: bool,
) -> bool {
    use magnetite_worldgen::random::{Random, WorldgenRandom};
    use magnetite_worldgen::structure::StructureGenerator;
    use magnetite_worldgen::structure::level::{Level, Placed};
    use magnetite_worldgen::structure::place::place_piece;
    if magnetite_worldgen::structure::jigsaw::load_pool(pool).is_none() {
        return false;
    }
    let Some(wg) = generator(game) else {
        return false;
    };
    let sg = StructureGenerator::new(wg);
    let seed = magnetite_entity::entity_rng().next_long();
    let Some(start) = sg.jigsaw_at(pool, target, levels, (at[0], at[1], at[2]), seed) else {
        return false;
    };
    let b = start.bbox;
    let mut touched = Vec::new();
    for z in (b.min_z >> 4)..=(b.max_z >> 4) {
        for x in (b.min_x >> 4)..=(b.max_x >> 4) {
            if game.chunks.contains_key(&ChunkPos::new(x, z)) {
                touched.push(ChunkPos::new(x, z));
            }
        }
    }
    let mut out = Placed::default();
    let mut random = WorldgenRandom::new(Random::new(false, seed));
    let reference = (at[0], at[1], at[2]);
    for c in &touched {
        let Some(cell) = game.chunks.get(c) else {
            continue;
        };
        // Safe because this runs in the commit phase while no stage holds chunks.
        let chunk = unsafe { cell.get_mut() };
        let chunk_box = sg.writable_box(*c);
        let mut level = Level::new(&sg, chunk, &sg, &mut out);
        level.keep_jigsaws = keep_jigsaws;
        for piece in &start.pieces {
            if piece.bbox.intersects(&chunk_box) {
                place_piece(&mut level, &mut random, piece, reference, &chunk_box);
            }
        }
        chunk.unsaved = true;
    }
    game.finish_placed(&touched, out);
    true
}
