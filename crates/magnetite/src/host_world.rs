// Biomes.

use crate::game::Game;
use crate::host::GameHost;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_light::BlockChange;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    BlockEntityData, BlockUpdate, ChunkBiomeData, ChunksBiomes, SectionBlockChange,
    SectionBlocksUpdate,
};
use magnetite_protocol::types::{BlockPos, ByteArray};
use magnetite_world::{Chunk, ChunkLight, ChunkPos, Section};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Biome writes queued for the main window.
#[derive(Default)]
pub(crate) struct WorldOps {
    /// World, block position and biome network id per block.
    pub biomes: Vec<(u8, [i32; 3], u32)>,
    /// Written blocks whose light is still to come.
    pub light: VecDeque<(u8, Vec<BlockChange>)>,
}

/// Bulk edits with more changed blocks than this light over the next drains.
const LIGHT_NOW: usize = 4096;

/// Time the light backlog may take in one drain.
const LIGHT_BUDGET: Duration = Duration::from_millis(2);

/// Tables the table operation lists.
mod table {
    pub const BIOMES: i32 = 0;
    pub const BLOCK_ENTITIES: i32 = 1;
}

/// What the light operation reads after the chunk position.
mod light {
    pub const SECTIONS: i32 = 0;
    pub const HEIGHTMAPS: i32 = 1;
    pub const BLOCKS: i32 = 2;
}

fn pos3(r: &mut WireReader<'_>) -> Option<[i32; 3]> {
    Some([r.int()?, r.int()?, r.int()?])
}

// Count prefix of a list.
fn count(r: &mut WireReader<'_>, record: usize) -> Result<usize, i32> {
    let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    if n.saturating_mul(record) > r.clone().rest().len() {
        return Err(-1);
    }
    Ok(n)
}

fn biome_index(p: [i32; 3]) -> usize {
    magnetite_world::biome_index(
        (p[0] & 15) as usize,
        (p[1] & 15) as usize,
        (p[2] & 15) as usize,
    )
}

fn network_nbt(tag: Compound) -> Vec<u8> {
    let mut bytes = Vec::new();
    magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(tag)));
    bytes
}

// Reads a chunk.
pub(crate) fn read_chunk<R>(dim: u8, chunk: [i32; 2], f: impl Fn(&Chunk) -> R) -> Result<R, i32> {
    match world_access::with_chunk(dim, chunk, &f) {
        Err(-3) if crate::plugin_gen::generates(dim) => Err(-2),
        Err(-3) if world_access::load_chunks(dim, &[ChunkPos::new(chunk[0], chunk[1])]) => {
            world_access::with_chunk(dim, chunk, f)
        }
        other => other,
    }
}

fn block_pos(p: [i32; 3]) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

/// The block entities of a chunk with their types and saved data as network NBT.
pub(crate) fn block_entity_list(
    dim: u8,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    let chunk = [r.int().ok_or(-1)?, r.int().ok_or(-1)?];
    let list = read_chunk(dim, chunk, |c| {
        c.block_entities
            .iter()
            .map(|(&key, be)| {
                (
                    c.key_pos(key),
                    be.kind.clone(),
                    network_nbt(be.data.clone()),
                )
            })
            .collect::<Vec<_>>()
    })?;
    w.int(list.len() as i32);
    for (p, kind, data) in &list {
        w.int(p[0]).int(p[1]).int(p[2]).str(kind).bytes(data);
    }
    Ok(())
}

/// The biome network id at each position.
pub(crate) fn biome_get(dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    // A count of minus one reads the block biomes of a whole chunk as runs.
    if r.clone().int() == Some(-1) {
        r.int();
        let chunk = [r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        let (min_y, height, runs) = read_chunk(dim, chunk, |c| {
            let runs = crate::plugin_gen::biome_runs(c.sections.iter().map(|s| &s.biomes));
            (c.min_y(), c.sections.len() as i32 * 16, runs)
        })?;
        w.int(min_y).int(height).int(runs.len() as i32);
        for (n, b) in runs {
            w.int(n).int(b as i32);
        }
        return Ok(());
    }
    let n = count(r, 12)?;
    let positions = (0..n)
        .map(|_| pos3(r))
        .collect::<Option<Vec<_>>>()
        .ok_or(-1)?;
    let read = |p: [i32; 3]| {
        world_access::with_chunk(dim, [p[0] >> 4, p[2] >> 4], |c| {
            c.section_index(p[1])
                .map_or(-1, |s| c.sections[s].biomes.get(biome_index(p)) as i32)
        })
    };
    let mut out = Vec::with_capacity(n);
    let mut missing = BTreeSet::new();
    for &p in &positions {
        out.push(match read(p) {
            Ok(id) => id,
            Err(-3) => {
                missing.insert(ChunkPos::new(p[0] >> 4, p[2] >> 4));
                -1
            }
            Err(e) => return Err(e),
        });
    }
    if !missing.is_empty() {
        if crate::plugin_gen::generates(dim) {
            return Err(-2);
        }
        if world_access::load_chunks(dim, &missing.into_iter().collect::<Vec<_>>()) {
            for (id, &p) in out.iter_mut().zip(&positions) {
                if *id < 0 {
                    *id = read(p).unwrap_or(-1);
                }
            }
        }
    }
    w.int(n as i32);
    for id in out {
        w.int(id);
    }
    Ok(())
}

/// A fixed table.
pub(crate) fn table(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    match r.int().ok_or(-1)? {
        table::BIOMES => {
            let names = magnetite_data::biomes::names();
            w.int(names.len() as i32);
            for n in names {
                w.str(n);
            }
        }
        table::BLOCK_ENTITIES => {
            let list: Vec<(&str, &str)> = magnetite_data::blocks::BLOCKS
                .iter()
                .filter_map(|b| {
                    Some((
                        b.name,
                        magnetite_data::block_data::block_entity(b.default_state)?,
                    ))
                })
                .collect();
            w.int(list.len() as i32);
            for (block, kind) in list {
                w.str(&crate::cmd_host::norm_id(block))
                    .str(&crate::cmd_host::norm_id(kind));
            }
        }
        _ => return Err(-1),
    }
    Ok(())
}

/// The saved data of a non player entity.
pub(crate) fn mob_data(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let id = r.int().ok_or(-1)?;
    let any = r.int() == Some(1);
    let (kind, tag) = world_access::game_mut(|g| {
        let Some(e) = g.ent(id) else {
            return crate::host_entity_state::waiting_data(g, id, any);
        };
        if any {
            return Some((e.kind.name.to_owned(), g.entity_any_nbt(id)?));
        }
        g.entity_data(id)
    })
    .ok_or(-2)?
    .ok_or(-1)?;
    w.str(&kind).bytes(&network_nbt(tag));
    Ok(())
}

// Vanilla heightmaps of a chunk.
pub(crate) fn heightmaps(sections: &[Section]) -> [[i32; 256]; 4] {
    let flags = magnetite_world::heightmap_flags();
    let mut out = [[0i32; 256]; 4];
    for (i, col) in (0..256).map(|i| (i, [i & 15, i >> 4])) {
        let mut left = 0b1111u8;
        'down: for (si, s) in sections.iter().enumerate().rev() {
            if s.is_empty() {
                continue;
            }
            for y in (0..16).rev() {
                let f = flags[s.get(col[0], y, col[1]) as usize] & left;
                for (k, m) in out.iter_mut().enumerate() {
                    if f & (1 << k) != 0 {
                        m[i] = (si * 16 + y + 1) as i32;
                    }
                }
                left &= !f;
                if left == 0 {
                    break 'down;
                }
            }
        }
    }
    out
}

// Light of one block section.
pub(crate) fn section_light(light: &ChunkLight, s: usize) -> (Vec<u8>, Vec<u8>) {
    // Light sections start one below the lowest block section.
    let li = s + 1;
    let block = light.block[li]
        .as_ref()
        .map_or_else(|| vec![0; 2048], |n| n.to_bytes());
    let sky = match &light.sky[li] {
        Some(n) => n.to_bytes(),
        None => {
            let y0 = (light.min_section() + li as i32) * 16;
            let mut out = vec![0u8; 2048];
            for i in 0..4096usize {
                let v = light.sky_at(i & 15, y0 + (i >> 8) as i32, (i >> 4) & 15);
                out[i >> 1] |= v << ((i & 1) * 4);
            }
            out
        }
    };
    (sky, block)
}

impl GameHost {
    /// Light of a chunk.
    pub(crate) fn light_get(
        &self,
        dim: u8,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let chunk = [r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        match r.int().unwrap_or(light::SECTIONS) {
            light::HEIGHTMAPS => {
                // Plugin writes still in the overlay are not in the chunk yet.
                let pending = self.block_overlay[dim]
                    .lock()
                    .keys()
                    .any(|p| p[0] >> 4 == chunk[0] && p[2] >> 4 == chunk[1]);
                if pending {
                    return Err(-1);
                }
                let maps = read_chunk(dim, chunk, |c| heightmaps(&c.sections))?;
                w.int(maps.len() as i32);
                for m in &maps {
                    for &h in m {
                        w.int(h);
                    }
                }
            }
            light::BLOCKS => {
                let n = count(r, 12)?;
                let positions = (0..n)
                    .map(|_| pos3(r))
                    .collect::<Option<Vec<_>>>()
                    .ok_or(-1)?;
                // Sky darkening follows the clock and the weather the main window holds.
                let darken = world_access::game(|g| g.world_info().sky_darken).ok_or(-2)?;
                let sky = magnetite_data::dims::type_of(dim).has_skylight;
                let lights = read_chunk(dim, chunk, |c| {
                    positions
                        .iter()
                        .map(|p| {
                            let (x, z) = ((p[0] & 15) as usize, (p[2] & 15) as usize);
                            // Worlds without sky light read zero there.
                            let s = if sky { c.light.sky_at(x, p[1], z) } else { 0 };
                            (s, c.light.block_at(x, p[1], z))
                        })
                        .collect::<Vec<_>>()
                })?;
                w.int(darken).int(n as i32);
                for (s, b) in lights {
                    w.int(i32::from(s)).int(i32::from(b));
                }
            }
            light::SECTIONS => {
                let layers = read_chunk(dim, chunk, |c| {
                    (0..c.sections.len())
                        .map(|s| section_light(&c.light, s))
                        .collect::<Vec<_>>()
                })?;
                w.int(layers.len() as i32);
                for (sky, block) in &layers {
                    w.bytes(sky).bytes(block);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// Queues biome writes.
    pub(crate) fn biome_set(&self, dim: u8, r: &mut WireReader<'_>) -> Result<(), i32> {
        let n = count(r, 16)?;
        let known = magnetite_world::biome_count() as u32;
        let mut cells = Vec::with_capacity(n);
        for _ in 0..n {
            let p = pos3(r).ok_or(-1)?;
            let id = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
            if id >= known {
                return Err(-1);
            }
            cells.push((dim, p, id));
        }
        self.ops.lock().world.biomes.extend(cells);
        Ok(())
    }
}

impl Game {
    /// Type and saved data of a non player entity with passengers inside.
    pub(crate) fn entity_data(&self, id: i32) -> Option<(String, Compound)> {
        // Safe because the callers run in the main window with no stage running.
        let e = unsafe { self.entities.get_shared(id) }?;
        if e.is_player() {
            return None;
        }
        Some((e.kind.name.to_owned(), self.entity_tree_nbt(id)?))
    }

    /// Applies the biome writes plugins queued.
    pub(crate) fn apply_world_ops(&mut self) {
        let cells = std::mem::take(&mut self.host.ops.lock().world.biomes);
        let mut biomes: BTreeMap<u8, Vec<([i32; 3], u32)>> = BTreeMap::new();
        for (d, p, id) in cells {
            biomes.entry(d).or_default().push((p, id));
        }
        for (d, cells) in biomes {
            self.with_dim(d, |g| g.set_biomes(&cells));
        }
        self.light_backlog();
    }

    // Lights queued chunks of large edits until this drain budget is spent.
    fn light_backlog(&mut self) {
        let start = Instant::now();
        while start.elapsed() < LIGHT_BUDGET {
            let Some((d, changes)) = self.host.ops.lock().world.light.pop_front() else {
                break;
            };
            self.with_dim(d, |g| g.light_now(&changes));
        }
    }

    /// Lights everything still queued for the active world.
    pub(crate) fn flush_light(&mut self) {
        let d = self.dims.active;
        let mine: Vec<Vec<BlockChange>> = {
            let mut ops = self.host.ops.lock();
            if ops.world.light.is_empty() {
                return;
            }
            let (mine, rest) = std::mem::take(&mut ops.world.light)
                .into_iter()
                .partition::<Vec<_>, _>(|(w, _)| *w == d);
            ops.world.light = rest.into();
            mine.into_iter().map(|(_, c)| c).collect()
        };
        for changes in mine {
            self.light_now(&changes);
        }
    }

    /// Sets block biomes.
    pub(crate) fn set_biomes(&mut self, cells: &[([i32; 3], u32)]) {
        let mut touched = BTreeSet::new();
        for &(p, id) in cells {
            let cpos = ChunkPos::new(p[0] >> 4, p[2] >> 4);
            self.ensure_chunk(cpos);
            let Some(cell) = self.chunks.get_mut(&cpos) else {
                continue;
            };
            let chunk = cell.inner_mut();
            let Some(si) = chunk.section_index(p[1]) else {
                continue;
            };
            let idx = biome_index(p);
            if chunk.sections[si].biomes.get(idx) != id {
                chunk.sections[si].biomes.set(idx, id);
                chunk.unsaved = true;
                chunk.clear_packet();
                touched.insert(cpos);
            }
        }
        if touched.is_empty() {
            return;
        }
        self.biomes_changed(&touched);
        let data: Vec<(ChunkPos, Vec<u8>)> = touched
            .iter()
            .filter_map(|p| {
                // Safe because this runs on the tick thread outside the stages.
                let chunk = unsafe { self.chunks.get(p)?.get() };
                Some((*p, client_biomes(chunk)))
            })
            .collect();
        for (_, v) in self.world_views() {
            let chunks: Vec<ChunkBiomeData> = data
                .iter()
                .filter(|(p, _)| v.has_chunk(*p))
                .map(|(p, buf)| ChunkBiomeData {
                    x: p.x,
                    z: p.z,
                    buffer: ByteArray(buf.clone()),
                })
                .collect();
            if !chunks.is_empty() {
                v.link.send(&ChunksBiomes { chunks });
            }
        }
    }

    /// Applies plugin block writes in one batch the way Paper sets blocks without physics.
    pub(crate) fn apply_bulk_blocks(&mut self, writes: &[([i32; 3], u32)]) {
        let (olds, changes) = self.write_bulk(writes);
        let mut by_chunk: BTreeMap<ChunkPos, Vec<BlockChange>> = BTreeMap::new();
        for c in changes {
            let at = ChunkPos::new(c.pos[0] >> 4, c.pos[2] >> 4);
            by_chunk.entry(at).or_default().push(c);
        }
        self.light_or_queue(by_chunk);
        let changed: Vec<([i32; 3], u32, u32)> = writes
            .iter()
            .zip(&olds)
            .filter_map(|(&(pos, state), old)| Some((pos, (*old)?, state)))
            .filter(|&(_, old, state)| old != state)
            .collect();
        self.drop_tiles(&changed, true);
        let mut notes = Vec::new();
        let mut sections: BTreeMap<(i32, i32, i32), Vec<[i32; 3]>> = BTreeMap::new();
        for &(pos, old, _) in &changed {
            notes.push(BlockChange {
                pos,
                old,
                section_was_empty: false,
            });
            sections
                .entry((pos[0] >> 4, pos[1] >> 4, pos[2] >> 4))
                .or_default()
                .push(pos);
        }
        let made = self.make_tiles(&changed);
        self.send_sections(sections);
        self.show_tiles(made);
        self.note_portal_writes(&notes);
        crate::vehicles::golems::scan(self, &notes);
    }

    /// Lights changed blocks now.
    pub(crate) fn light_now(&mut self, changes: &[BlockChange]) {
        let chunks = &mut self.chunks;
        let light = || magnetite_light::blocks_changed(chunks, changes);
        let changed = self.lattice.pool().install(light);
        self.send_light(&changed);
    }

    /// Lights a small edit now and a large one chunk by chunk later to keep the tick short.
    pub(crate) fn light_or_queue(&mut self, by_chunk: BTreeMap<ChunkPos, Vec<BlockChange>>) {
        if by_chunk.values().map(Vec::len).sum::<usize>() <= LIGHT_NOW {
            let changes: Vec<BlockChange> = by_chunk.into_values().flatten().collect();
            self.light_now(&changes);
            return;
        }
        let d = self.dims.active;
        let mut ops = self.host.ops.lock();
        ops.world
            .light
            .extend(by_chunk.into_values().map(|c| (d, c)));
    }

    /// Closes replaced containers and may drop what they hold.
    pub(crate) fn drop_tiles(&mut self, changed: &[([i32; 3], u32, u32)], drops: bool) {
        use magnetite_block::state::block_id;
        let gone: Vec<([i32; 3], u32)> = changed
            .iter()
            .filter(|&&(_, old, state)| {
                block_id(old) != block_id(state)
                    && magnetite_data::block_data::block_entity(old).is_some()
            })
            .map(|&(pos, old, _)| (pos, old))
            .collect();
        if gone.is_empty() {
            return;
        }
        self.with_level(|level| {
            for (pos, old) in gone {
                if magnetite_block::Level::block_entity(level, pos).is_some() {
                    if drops {
                        magnetite_block::behaviour(old).pre_remove(level, old, pos);
                    }
                    magnetite_block::blocks::block_entity_gone(level, pos);
                }
            }
        });
    }

    /// Gives changed blocks the block entities they need and returns where.
    pub(crate) fn make_tiles(&mut self, changed: &[([i32; 3], u32, u32)]) -> Vec<[i32; 3]> {
        use magnetite_block::state::block_id;
        let mut made = Vec::new();
        for &(pos, old, state) in changed {
            let at = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
            let Some(cell) = self.chunks.get_mut(&at) else {
                continue;
            };
            let chunk = cell.inner_mut();
            let (x, y, z) = (pos[0] & 15, pos[1], pos[2] & 15);
            if block_id(old) != block_id(state) {
                chunk.remove_block_entity(x, y, z);
                crate::containers::drop_lid(crate::dimension::name(self.dims.active), pos);
            }
            if chunk.block_entity(x, y, z).is_none()
                && let Some(be) = magnetite_block::behaviour(state).new_block_entity(state)
            {
                chunk.set_block_entity(x, y, z, be);
                made.push(pos);
            }
        }
        made
    }

    /// Shows new block entities to the players near them.
    pub(crate) fn show_tiles(&self, made: Vec<[i32; 3]>) {
        for p in made {
            let cpos = ChunkPos::new(p[0] >> 4, p[2] >> 4);
            // Safe because this runs on the tick thread outside the stages.
            let Some(chunk) = self.chunks.get(&cpos).map(|c| unsafe { c.get() }) else {
                continue;
            };
            let state = chunk.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize);
            let Some((kind, tag)) = chunk
                .block_entity(p[0] & 15, p[1], p[2] & 15)
                .and_then(|be| Chunk::block_entity_update(be, state))
            else {
                continue;
            };
            let packet = BlockEntityData {
                pos: block_pos(p),
                kind,
                tag: Tag::Compound(tag),
            };
            self.send_near_chunk(cpos, &Arc::new(packet.to_bytes()));
        }
    }

    // Writes blocks without light.
    fn write_bulk(&mut self, writes: &[([i32; 3], u32)]) -> (Vec<Option<u32>>, Vec<BlockChange>) {
        let mut olds = Vec::with_capacity(writes.len());
        let mut changes = Vec::with_capacity(writes.len());
        for &(pos, state) in writes {
            let cell = self
                .chunks
                .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4));
            let Some(chunk) = cell.map(|c| c.inner_mut()) else {
                olds.push(None);
                continue;
            };
            let Some(si) = chunk.section_index(pos[1]) else {
                olds.push(None);
                continue;
            };
            let section_was_empty = chunk.sections[si].is_empty();
            let old = chunk.set_block(
                (pos[0] & 15) as usize,
                pos[1],
                (pos[2] & 15) as usize,
                state,
            );
            olds.push(Some(old));
            if old != state {
                changes.push(BlockChange {
                    pos,
                    old,
                    section_was_empty,
                });
            }
        }
        (olds, changes)
    }

    /// Sends changed blocks per section. One block update for a single change.
    pub(crate) fn send_sections(&self, sections: BTreeMap<(i32, i32, i32), Vec<[i32; 3]>>) {
        for ((sx, sy, sz), mut list) in sections {
            let cpos = ChunkPos::new(sx, sz);
            if self.chunk_viewers(cpos).next().is_none() {
                continue;
            }
            list.sort_unstable();
            list.dedup();
            // Safe because this runs on the tick thread outside the stages.
            let Some(chunk) = self.chunks.get(&cpos).map(|c| unsafe { c.get() }) else {
                continue;
            };
            let state_at =
                |p: [i32; 3]| chunk.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize);
            let packet = if let [p] = list[..] {
                BlockUpdate {
                    pos: block_pos(p),
                    state: state_at(p) as i32,
                }
                .to_bytes()
            } else {
                SectionBlocksUpdate {
                    section: ((sx as i64 & 0x3F_FFFF) << 42)
                        | (sy as i64 & 0xF_FFFF)
                        | ((sz as i64 & 0x3F_FFFF) << 20),
                    changes: list
                        .iter()
                        .map(|&p| SectionBlockChange {
                            local: (((p[0] & 15) << 8) | ((p[2] & 15) << 4) | (p[1] & 15)) as u16,
                            state: state_at(p) as i32,
                        })
                        .collect(),
                }
                .to_bytes()
            };
            self.send_near_chunk(cpos, &Arc::new(packet));
        }
    }
}

// Biome palettes of every section of a chunk.
fn client_biomes(chunk: &Chunk) -> Vec<u8> {
    let mut buf = Vec::new();
    for s in &chunk.sections {
        s.biomes.write(&mut buf);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_world::MIN_Y;

    #[test]
    fn heightmaps_follow_the_vanilla_predicates() {
        let state = |n: &str| magnetite_data::blocks::default_state(n).unwrap();
        let mut c = Chunk::new(ChunkPos::new(0, 0), 0);
        // One column holds leaves over water over stone.
        c.set_block(1, -50, 2, state("oak_leaves"));
        c.set_block(1, -55, 2, state("water"));
        c.set_block(1, -60, 2, state("stone"));
        let [surface, floor, motion, no_leaves] = heightmaps(&c.sections);
        let i = 2 * 16 + 1;
        // Heights are the first free block above the match.
        assert_eq!(surface[i], -50 + 1 - MIN_Y);
        assert_eq!(floor[i], -50 + 1 - MIN_Y);
        assert_eq!(motion[i], -50 + 1 - MIN_Y);
        assert_eq!(no_leaves[i], -55 + 1 - MIN_Y);
        // An empty column stays at zero.
        assert_eq!(surface[0], 0);
        c.set_block(1, -50, 2, 0);
        let [surface, floor, motion, no_leaves] = heightmaps(&c.sections);
        assert_eq!(surface[i], -55 + 1 - MIN_Y);
        assert_eq!(floor[i], -60 + 1 - MIN_Y);
        assert_eq!(motion[i], -55 + 1 - MIN_Y);
        assert_eq!(no_leaves[i], -55 + 1 - MIN_Y);
    }
}
