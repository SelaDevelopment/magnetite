// Chunk sections plugins read and replace as a whole.

use crate::dimension::chunk_of;
use crate::game::Game;
use crate::host::{BlockWrite, GameHost};
use crate::world_access;
use magnetite_data::block_data::block_entity;
use magnetite_data::blocks;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_light::BlockChange;
use magnetite_world::{Chunk, ChunkPos, Kind, PalettedContainer};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Host call that reads and replaces chunk sections.
pub(crate) const SECTIONS: i32 = 168;

/// Kinds of the sections operation.
mod kind {
    pub const READ: i32 = 0;
    pub const WRITE: i32 = 1;
    pub const ASK: i32 = 2;
}

/// Answer for a world plugins may not read now.
const NOT_NOW: i32 = -2;
/// Answer for a chunk that is not loaded.
const UNLOADED: i32 = -3;

/// More changed blocks than this send the whole chunk again.
const RESEND: usize = 4096;

/// Chunks whose light one step of the idle time spreads together.
const LIGHT_STEP: usize = 16;

/// Idle time that stays free before the next tick.
const SPARE: Duration = Duration::from_millis(8);

/// Time one step of the idle time takes to add chunks.
const IDLE_LOADS: Duration = Duration::from_millis(2);

/// Time loads may take in one tick of a paused server.
const PAUSED_LOADS: Duration = Duration::from_millis(20);

/// The new blocks of one section.
pub(crate) struct SectionWrite {
    chunk: ChunkPos,
    // Section y.
    y: i32,
    // The blocks the plugin saw before.
    seen: PalettedContainer,
    made: PalettedContainer,
}

impl SectionWrite {
    /// New blocks for a section that held others before.
    pub(crate) fn new(
        chunk: ChunkPos,
        y: i32,
        seen: PalettedContainer,
        made: PalettedContainer,
    ) -> Self {
        Self {
            chunk,
            y,
            seen,
            made,
        }
    }
}

/// A block a section write changed.
pub(crate) struct Changed {
    pub(crate) pos: [i32; 3],
    pub(crate) old: u32,
    pub(crate) now: u32,
}

/// When the light of changed blocks spreads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Light {
    /// Before the section write ends.
    Now,
    /// At once for a small edit and chunk by chunk later for a large one.
    Soon,
    /// Not at all.
    Never,
}

/// What else has to follow a change from one state to another.
#[derive(Clone, Copy)]
struct Follow {
    light: bool,
    world: bool,
    tile: bool,
}

impl Follow {
    fn of(old: u32, now: u32) -> Self {
        use magnetite_data::poi::of_state;
        let portal = |s| crate::dimension::is_nether_portal(s);
        Self {
            light: magnetite_light::differs(old, now),
            world: blocks::collision_boxes(old) != blocks::collision_boxes(now)
                || portal(old) != portal(now)
                || of_state(old).is_some()
                || of_state(now).is_some()
                || crate::vehicles::golems::is_head(now),
            tile: block_entity(old).is_some() || block_entity(now).is_some(),
        }
    }
}

impl GameHost {
    /// Handles one host call of this module.
    pub(crate) fn section_call(
        &self,
        dim: u8,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let mut int = || r.int().ok_or(-1);
        match int()? {
            kind::READ => {
                let at = [int()?, int()?];
                self.settle_blocks();
                self.read_sections(dim, at, w)
            }
            kind::WRITE => {
                let n = int()?;
                let mut writes = Vec::new();
                for _ in 0..n {
                    let mut int = || r.int().ok_or(-1);
                    let (chunk, y) = (ChunkPos::new(int()?, int()?), int()?);
                    let mut blocks = || {
                        let mut bytes = r.bytes()?;
                        PalettedContainer::read(Kind::Blocks, &mut bytes)
                    };
                    writes.push(SectionWrite {
                        chunk,
                        y,
                        seen: blocks().ok_or(-1)?,
                        made: blocks().ok_or(-1)?,
                    });
                }
                if !world_access::free() {
                    self.queue_sections(dim, &writes);
                    return Ok(());
                }
                self.settle_blocks();
                world_access::game_mut(|g| g.with_dim(dim, |g| g.land_sections(writes)))
                    .flatten()
                    .ok_or(NOT_NOW)
            }
            kind::ASK => {
                let n = int()?;
                let mut list = Vec::new();
                for _ in 0..n {
                    list.push((ChunkPos::new(int()?, int()?), int()? != 0));
                }
                let loaded = world_access::game_mut(|g| g.with_dim(dim, |g| g.ask_chunks(&list)))
                    .flatten()
                    .ok_or(NOT_NOW)?;
                for here in loaded {
                    w.int(i32::from(here));
                }
                Ok(())
            }
            _ => Err(-1),
        }
    }

    // Queues what plugins changed in sections block by block.
    fn queue_sections(&self, dim: u8, writes: &[SectionWrite]) {
        use magnetite_block::flags::{CLIENTS, KNOWN_SHAPE, SKIP_ON_PLACE};
        let mut queue = self.block_writes.lock();
        let mut overlay = self.block_overlay[dim].lock();
        for w in writes {
            let cells = w.seen.values().into_iter().zip(w.made.values());
            for (cell, (_, state)) in cells.enumerate().filter(|(_, (was, now))| was != now) {
                let pos = pos_of(w.chunk, w.y, cell);
                queue.push(BlockWrite {
                    dim,
                    pos,
                    state,
                    flags: Some(CLIENTS | KNOWN_SHAPE | SKIP_ON_PLACE),
                    breaking: None,
                });
                overlay.insert(pos, state);
            }
        }
    }

    // Writes the blocks of each section of a chunk with the changes that still wait.
    fn read_sections(&self, dim: u8, at: [i32; 2], w: &mut WireWriter) -> Result<(), i32> {
        let mut waiting: BTreeMap<i32, Vec<([i32; 3], u32)>> = BTreeMap::new();
        for (&p, &state) in self.block_overlay[dim].lock().iter() {
            if [p[0] >> 4, p[2] >> 4] == at {
                waiting.entry(p[1] >> 4).or_default().push((p, state));
            }
        }
        let list = world_access::with_chunk(dim, at, |c| {
            let bottom = c.min_section();
            let mut list = Vec::with_capacity(c.sections.len());
            for (y, s) in (bottom..).zip(&c.sections) {
                let mut bytes = Vec::new();
                match waiting.get(&y) {
                    Some(writes) => {
                        let mut blocks = s.blocks.clone();
                        for &(p, state) in writes {
                            blocks.set(cell_of(p), state);
                        }
                        blocks.write(&mut bytes);
                    }
                    None => s.blocks.write(&mut bytes),
                }
                list.push(bytes);
            }
            list
        })
        .map_err(|e| if e == UNLOADED { UNLOADED } else { NOT_NOW })?;
        w.int(list.len() as i32);
        for bytes in &list {
            w.raw(bytes);
        }
        Ok(())
    }
}

// Index of a block in its section.
fn cell_of(p: [i32; 3]) -> usize {
    ((p[1] & 15) << 8 | (p[2] & 15) << 4 | (p[0] & 15)) as usize
}

// Position of a cell of a section.
fn pos_of(chunk: ChunkPos, y: i32, cell: usize) -> [i32; 3] {
    let cell = cell as i32;
    [
        chunk.x * 16 + (cell & 15),
        y * 16 + (cell >> 8),
        chunk.z * 16 + (cell >> 4 & 15),
    ]
}

// Puts the cells a plugin changed into a section and lists them.
fn merge(chunk: &mut Chunk, index: usize, write: SectionWrite, out: &mut Vec<Changed>) {
    let SectionWrite {
        chunk: at,
        y,
        seen,
        made,
    } = write;
    if seen == made {
        return;
    }
    let (seen, wanted) = (seen.values(), made.values());
    let old = chunk.sections[index].blocks.values();
    let before = out.len();
    for cell in 0..old.len() {
        let (was, now) = (old[cell], wanted[cell]);
        if now != seen[cell] && now != was {
            out.push(Changed {
                pos: pos_of(at, y, cell),
                old: was,
                now,
            });
        }
    }
    let changed = &out[before..];
    if changed.is_empty() {
        return;
    }
    let blocks = if old == seen {
        made
    } else {
        // The world changed since the plugin looked.
        let mut blocks = chunk.sections[index].blocks.clone();
        for c in changed {
            blocks.set(cell_of(c.pos), c.now);
        }
        blocks
    };
    chunk.swap_blocks(index, blocks);
}

impl Game {
    /// Lands sections plugins replaced. Tells no other block.
    pub(crate) fn land_sections(&mut self, writes: Vec<SectionWrite>) {
        self.land_lit_sections(writes, Light::Soon, true);
    }

    /// Lands sections with a choice for light and drops and returns the changed blocks.
    pub(crate) fn land_lit_sections(
        &mut self,
        writes: Vec<SectionWrite>,
        when: Light,
        drops: bool,
    ) -> Vec<Changed> {
        let mut all = Vec::new();
        let mut light: BTreeMap<ChunkPos, Vec<BlockChange>> = BTreeMap::new();
        let mut sent: BTreeMap<ChunkPos, Vec<[i32; 3]>> = BTreeMap::new();
        let mut notes = Vec::new();
        let mut tiles = Vec::new();
        for write in writes {
            let (at, y) = (write.chunk, write.y);
            self.ensure_chunk(at);
            let Some(chunk) = self.chunks.get_mut(&at).map(|c| c.inner_mut()) else {
                continue;
            };
            let Some(index) = chunk.section_index(y * 16) else {
                continue;
            };
            let section_was_empty = chunk.sections[index].is_empty();
            let mut changed = Vec::new();
            merge(chunk, index, write, &mut changed);
            if changed.is_empty() {
                continue;
            }
            // A section that gained or lost all blocks needs new light.
            let mut lights = section_was_empty != chunk.sections[index].is_empty();
            let mut last = None;
            for c in &changed {
                let follow = match last {
                    Some((old, now, f)) if (old, now) == (c.old, c.now) => f,
                    _ => Follow::of(c.old, c.now),
                };
                last = Some((c.old, c.now, follow));
                let change = BlockChange {
                    pos: c.pos,
                    old: c.old,
                    section_was_empty,
                };
                if follow.light || lights {
                    lights = false;
                    light.entry(at).or_default().push(change);
                }
                if follow.world {
                    notes.push(change);
                }
                if follow.tile {
                    tiles.push((c.pos, c.old, c.now));
                }
            }
            let list = sent.entry(at).or_default();
            list.extend(changed.iter().map(|c| c.pos));
            all.append(&mut changed);
        }
        match when {
            Light::Now => {
                let changes: Vec<BlockChange> = light.into_values().flatten().collect();
                self.light_now(&changes);
            }
            Light::Soon => self.light_or_queue(light),
            Light::Never => {
                let changes: Vec<BlockChange> = light.into_values().flatten().collect();
                let shown = magnetite_light::blocks_changed_dark(&mut self.chunks, &changes);
                self.send_light(&shown);
            }
        }
        self.drop_tiles(&tiles, drops);
        let made = self.make_tiles(&tiles);
        self.show_sections(sent);
        self.show_tiles(made);
        self.note_portal_writes(&notes);
        crate::vehicles::golems::scan(self, &notes);
        all
    }

    // Shows changed blocks to the players near them.
    fn show_sections(&mut self, sent: BTreeMap<ChunkPos, Vec<[i32; 3]>>) {
        let dim = self.dims.active;
        for (at, list) in sent {
            if self.chunk_viewers(at).next().is_none() {
                continue;
            }
            if list.len() > RESEND {
                for v in self.views.values_mut().filter(|v| v.dim == dim) {
                    v.resend_chunk(at);
                }
                continue;
            }
            let mut sections: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for p in list {
                let section = (p[0] >> 4, p[1] >> 4, p[2] >> 4);
                sections.entry(section).or_default().push(p);
            }
            self.send_sections(sections);
        }
    }

    // Keeps chunks plugins use loaded and asks for the missing ones that are wanted.
    fn ask_chunks(&mut self, list: &[(ChunkPos, bool)]) -> Vec<bool> {
        let start = Instant::now();
        let paused = self.is_paused();
        let mut out = Vec::with_capacity(list.len());
        for &(at, wanted) in list {
            self.dims.cur.left.ask(at, self.tick);
            let missing = !self.chunks.contains_key(&at);
            if missing && wanted {
                if paused && start.elapsed() < PAUSED_LOADS {
                    self.ensure_chunk(at);
                } else {
                    self.load_requests.lock().insert(at);
                    if !self.plugin_loads.contains(&self.dims.active) {
                        self.plugin_loads.push(self.dims.active);
                    }
                }
            }
            out.push(self.chunks.contains_key(&at));
        }
        out
    }

    /// Adds chunks plugins wait for while the time until the next tick allows. True when some came.
    pub(crate) fn load_while_idle(&mut self, until: Instant) -> bool {
        let mut came = 0;
        for dim in self.plugin_loads.clone() {
            if until.saturating_duration_since(Instant::now()) < SPARE {
                break;
            }
            world_access::bind(self);
            came += self
                .with_dim(dim, |g| g.take_chunks(IDLE_LOADS))
                .unwrap_or(0);
            world_access::unbind();
        }
        came > 0
    }

    /// Lights queued chunks of large edits while the time until the next tick allows. True when it did.
    pub(crate) fn light_while_idle(&mut self, until: Instant) -> bool {
        if until.saturating_duration_since(Instant::now()) < SPARE {
            return false;
        }
        let (dim, changes) = {
            let mut ops = self.host.ops.lock();
            let queue = &mut ops.world.light;
            let Some(&(dim, _)) = queue.front() else {
                return false;
            };
            let same = queue.iter().take(LIGHT_STEP).take_while(|(d, _)| *d == dim);
            let n = same.count();
            let changes: Vec<BlockChange> = queue.drain(..n).flat_map(|(_, c)| c).collect();
            (dim, changes)
        };
        self.with_dim(dim, |g| g.light_now(&changes));
        true
    }

    /// Lights what is queued for a chunk and those beside it.
    pub(crate) fn flush_light_near(&mut self, at: ChunkPos) {
        let dim = self.dims.active;
        let near = |c: &[BlockChange]| c.first().is_some_and(|c| chunk_of(c.pos).distance(at) <= 1);
        let mut mine = Vec::new();
        self.host.ops.lock().world.light.retain_mut(|(d, list)| {
            let take = *d == dim && near(list);
            if take {
                mine.append(list);
            }
            !take
        });
        if !mine.is_empty() {
            self.light_now(&mine);
        }
    }
}

#[cfg(test)]
#[path = "sections_tests.rs"]
mod tests;
