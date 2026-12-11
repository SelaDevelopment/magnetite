// Game side of the light engine, block changes with light and light for new chunks.

use crate::game::Game;
use magnetite_light::{Changed, Uniform, chunks_added, chunks_added_uniform, set_blocks};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{BlockUpdate, LightUpdate};
use magnetite_protocol::types::BlockPos;
use magnetite_world::{ChunkPos, FlatGenerator};
use std::sync::{Arc, Mutex};

// Light of a fresh flat chunk, made once per flat layout.
fn flat_light(g: &FlatGenerator) -> Arc<Uniform> {
    static MADE: Mutex<Vec<(FlatGenerator, Arc<Uniform>)>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, u)) = made.iter().find(|(k, _)| k == g) {
        return u.clone();
    }
    let u = Arc::new(Uniform::new(
        g.generate(ChunkPos::new(0, 0)).sections,
        g.min_y(),
    ));
    made.push((g.clone(), u.clone()));
    u
}

impl Game {
    /// Lights chunks that just entered the map and updates neighbours that viewers already have.
    pub(crate) fn light_added(&mut self, added: &[ChunkPos]) {
        if added.is_empty() {
            return;
        }
        let dim = self.dims.active;
        for p in added {
            if let Some(c) = self.chunks.get_mut(p) {
                c.inner_mut().dim = dim;
            }
        }
        self.index_chunks(added);
        let flat = self.chunkgen.is_none().then_some(&self.generator);
        let uniform = flat.filter(|g| !g.is_debug()).map(flat_light);
        let chunks = &mut self.chunks;
        let changed = self.lattice.pool().install(|| match &uniform {
            Some(u) => chunks_added_uniform(chunks, added, u),
            None => chunks_added(chunks, added, |p| flat.map(|g| g.generate(p))),
        });
        self.send_light(&changed);
    }

    /// Sets one block with light updates and tells viewers. False when the chunk is not loaded.
    pub(crate) fn set_block_with_light(&mut self, pos: [i32; 3], state: u32) -> bool {
        self.set_blocks_with_light(&[(pos, state)])[0]
    }

    /// Sets blocks in one batch with light updates and tells viewers, true per applied write.
    pub(crate) fn set_blocks_with_light(&mut self, writes: &[([i32; 3], u32)]) -> Vec<bool> {
        let chunks = &mut self.chunks;
        let (olds, changed) = self.lattice.pool().install(|| set_blocks(chunks, writes));
        let notes: Vec<_> = writes
            .iter()
            .zip(&olds)
            .filter_map(|(&(pos, _), old)| {
                old.map(|old| magnetite_light::BlockChange {
                    pos,
                    old,
                    section_was_empty: false,
                })
            })
            .collect();
        self.note_portal_writes(&notes);
        crate::vehicles::golems::scan(self, &notes);
        for (&(pos, state), old) in writes.iter().zip(&olds) {
            if old.is_none() {
                continue;
            }
            let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
            let packet = Arc::new(
                BlockUpdate {
                    pos: BlockPos {
                        x: pos[0],
                        y: pos[1],
                        z: pos[2],
                    },
                    state: state as i32,
                }
                .to_bytes(),
            );
            self.send_near_chunk(cpos, &packet);
        }
        self.send_light(&changed);
        olds.iter().map(Option::is_some).collect()
    }

    // Sends the changed light sections to viewers of each chunk.
    pub(crate) fn send_light(&self, changed: &[Changed]) {
        for c in changed {
            if self.chunk_viewers(c.pos).next().is_none() {
                continue;
            }
            let Some(cell) = self.chunks.get(&c.pos) else {
                continue;
            };
            // Safe because light runs on the tick thread while no stage holds chunks.
            let chunk = unsafe { cell.get() };
            let packet = Arc::new(
                LightUpdate {
                    x: c.pos.x,
                    z: c.pos.z,
                    light: chunk.light_data(c.sky, c.block),
                }
                .to_bytes(),
            );
            self.send_near_chunk(c.pos, &packet);
        }
    }
}
