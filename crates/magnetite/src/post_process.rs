// Post processing of generated chunks once they start ticking, like vanilla LevelChunk.postProcessGeneration.

use crate::game::Game;
use magnetite_block::ticking::fluid::{fluid_of, is_liquid_block, tick as fluid_tick};
use magnetite_block::{Dir, Level, Pos, behaviour, flags, offset, set_block};
use magnetite_world::ChunkPos;

// The flags vanilla writes a shape updated block with, invisible, known shape and no block entity side effects.
const WRITE_FLAGS: u32 =
    flags::INVISIBLE | flags::KNOWN_SHAPE | flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS;

impl Game {
    /// Post processes chunks around new ones that now have all eight neighbours, like vanilla when a chunk starts ticking.
    pub(crate) fn post_process_ready(&mut self, added: &[ChunkPos]) {
        let mut ready: Vec<ChunkPos> = Vec::new();
        for p in added {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let c = ChunkPos::new(p.x + dx, p.z + dz);
                    if !ready.contains(&c) && self.waits_for_post_processing(c) {
                        ready.push(c);
                    }
                }
            }
        }
        for c in ready {
            self.post_process(c);
        }
    }

    // True for a loaded chunk with marks whose neighbours are all loaded.
    fn waits_for_post_processing(&mut self, c: ChunkPos) -> bool {
        let marked = self
            .chunks
            .get_mut(&c)
            .is_some_and(|cell| !cell.inner_mut().meta.post_processing.is_empty());
        marked
            && (-1..=1).all(|dz| {
                (-1..=1).all(|dx| self.chunks.contains_key(&ChunkPos::new(c.x + dx, c.z + dz)))
            })
    }

    // Runs and clears the marks of one chunk, section by section like vanilla.
    fn post_process(&mut self, c: ChunkPos) {
        let Some(cell) = self.chunks.get_mut(&c) else {
            return;
        };
        let chunk = cell.inner_mut();
        let mut marks = std::mem::take(&mut chunk.meta.post_processing);
        chunk.unsaved = true;
        marks.sort_by_key(|m| m[1] >> 4);
        self.with_level(|level| {
            for pos in marks {
                post_process_at(level, pos);
            }
        });
    }
}

/// One marked block, its fluid ticks, then a liquid block ticks and any other block takes the shape its neighbours give it.
pub(crate) fn post_process_at(level: &mut dyn Level, pos: Pos) {
    let state = level.block(pos);
    if let Some(f) = fluid_of(state) {
        fluid_tick(level, pos, f.type_id());
    }
    if is_liquid_block(state) {
        behaviour(state).tick(level, state, pos);
        return;
    }
    let mut shaped = state;
    for dir in Dir::SHAPE_ORDER {
        let n = offset(pos, dir);
        let neighbour = level.block(n);
        shaped = behaviour(shaped).update_shape(level, shaped, pos, dir, n, neighbour);
    }
    if shaped != state {
        set_block(level, pos, shaped, WRITE_FLAGS);
    }
}

#[cfg(test)]
mod tests {
    use super::post_process_at;
    use crate::blocks::GameLevel;
    use magnetite_block::Level;
    use magnetite_data::blocks::default_state;
    use magnetite_lattice::ChunkMap;
    use magnetite_world::{Chunk, ChunkCell, ChunkPos};

    fn chunks() -> ChunkMap {
        let mut map = ChunkMap::default();
        for x in -1..=1 {
            for z in -1..=1 {
                let pos = ChunkPos::new(x, z);
                map.insert(pos, Box::new(ChunkCell::new(Chunk::new(pos, 0))));
            }
        }
        map
    }

    #[test]
    fn marked_fences_join_their_neighbours_and_water_over_magma_bubbles() {
        let mut map = chunks();
        let mut out = crate::blocks::BlockOut::default();
        let info = crate::blocks::WorldInfo::default();
        let mut level = GameLevel::new(&mut map, info, 1, &mut out);
        let fence = default_state("minecraft:oak_fence").unwrap();
        let stone = default_state("minecraft:stone").unwrap();
        let magma = default_state("minecraft:magma_block").unwrap();
        let water = default_state("minecraft:water").unwrap();
        level.write([4, 70, 4], fence);
        level.write([5, 70, 4], stone);
        post_process_at(&mut level, [4, 70, 4]);
        let joined = level.block([4, 70, 4]);
        assert_ne!(
            joined, fence,
            "the fence takes the shape of the stone east of it"
        );
        assert_eq!(magnetite_block::state::prop(joined, "east"), Some("true"));
        level.write([8, 60, 8], magma);
        level.write([8, 61, 8], water);
        level.write([8, 62, 8], water);
        post_process_at(&mut level, [8, 61, 8]);
        assert!(
            magnetite_block::state::is(level.block([8, 61, 8]), "bubble_column"),
            "water over magma turns into a bubble column"
        );
    }
}
