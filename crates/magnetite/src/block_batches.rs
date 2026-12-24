// Block batches of plugins that land as whole sections.

use crate::game::Game;
use crate::host::GameHost;
use crate::sections::{Changed, Light, SectionWrite};
use magnetite_api::batch::{BatchCallback, BatchFlags, BatchOp, BatchReport, BlockBatch};
use magnetite_data::blocks::STATE_COUNT;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_world::{Chunk, ChunkPos, Kind, PalettedContainer};
use parking_lot::Mutex;
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Host call of the block batch service.
pub(crate) const BLOCK_BATCH: i32 = 171;

/// Sub operations of the block batch call.
mod sub {
    pub const SUBMIT: i32 = 0;
    pub const DONE: i32 = 1;
}

/// Time batches may take in one tick.
pub(crate) const BUDGET: Duration = Duration::from_millis(10);

/// Chunks that land together.
const STEP: usize = 4;

/// Blocks whose neighbours are told together.
const UPDATES: usize = 256;

/// Boxes over more chunks look for the loaded ones when they land.
const WIDE: i64 = 4096;

/// Finished batches one call tells.
const TOLD: usize = 64;

/// The part of a box in one chunk.
#[derive(Clone, Copy)]
struct Part {
    order: u32,
    state: u32,
    x: [u8; 2],
    z: [u8; 2],
    y: [i16; 2],
}

/// Blocks between two corners.
struct Area {
    order: u32,
    state: u32,
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Area {
    fn chunks(&self) -> [ChunkPos; 2] {
        [self.lo, self.hi].map(|p| ChunkPos::new(p[0] >> 4, p[2] >> 4))
    }

    // Blocks in the area.
    fn volume(&self) -> i64 {
        (0..3)
            .map(|i| i64::from(self.hi[i]) - i64::from(self.lo[i]) + 1)
            .fold(1, i64::saturating_mul)
    }

    // The part in a chunk.
    fn part(&self, at: ChunkPos) -> Option<Part> {
        let clip = |axis: usize, chunk: i32| {
            let first = i64::from(chunk) * 16;
            let lo = (i64::from(self.lo[axis]) - first).max(0);
            let hi = (i64::from(self.hi[axis]) - first).min(15);
            (lo <= hi).then_some([lo as u8, hi as u8])
        };
        Some(Part {
            order: self.order,
            state: self.state,
            x: clip(0, at.x)?,
            z: clip(2, at.z)?,
            y: [self.lo[1] as i16, self.hi[1] as i16],
        })
    }
}

impl Part {
    fn volume(&self) -> i64 {
        let side = |[lo, hi]: [u8; 2]| i64::from(hi - lo) + 1;
        side(self.x) * side(self.z) * (i64::from(self.y[1]) - i64::from(self.y[0]) + 1)
    }

    // Tells every block of the part inside a box.
    fn cells(&self, at: ChunkPos, [lo, hi]: [[i32; 3]; 2], put: &mut dyn FnMut([i32; 3], u32)) {
        let span = |axis: usize, first: i32, last: i32| first.max(lo[axis])..=last.min(hi[axis]);
        let (x, z) = (at.x * 16, at.z * 16);
        for y in span(1, i32::from(self.y[0]), i32::from(self.y[1])) {
            for z in span(2, z + i32::from(self.z[0]), z + i32::from(self.z[1])) {
                for x in span(0, x + i32::from(self.x[0]), x + i32::from(self.x[1])) {
                    put([x, y, z], self.state);
                }
            }
        }
    }
}

/// What a batch did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Outcome {
    id: i64,
    first_tick: i64,
    ticks: i32,
    requested: i64,
    changed: i64,
    // Writes in loaded chunks.
    landed: i64,
    // Loaded chunks with writes.
    chunks: u32,
    nanos: i64,
}

/// Who hears when a batch is done.
enum Owner {
    /// The batch service of the Java API.
    Java,
    /// A Rust plugin that may wait for it.
    Rust(Option<BatchCallback>),
    /// Nobody. Single blocks that came after a waiting batch.
    Loose,
}

/// Blocks a plugin wants to change together.
struct Batch {
    dim: u8,
    owner: Owner,
    physics: bool,
    light: Light,
    // Replaced containers drop what they hold.
    drops: bool,
    // Chunks that wait with their writes in order.
    chunks: BTreeMap<ChunkPos, Vec<Part>>,
    wide: Vec<Area>,
    // Changed blocks whose neighbours do not know yet.
    updates: VecDeque<Changed>,
    outcome: Outcome,
}

/// Batches that wait and those that are done.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Batch>,
    done: VecDeque<Outcome>,
    // Callbacks of Rust plugins that wait for the main window.
    calls: Vec<(BatchCallback, BatchReport)>,
    // The last id of a Rust batch.
    last: i64,
}

#[derive(Default)]
pub(crate) struct Batches {
    queue: Mutex<Queue>,
    // How many batches wait.
    waiting: AtomicUsize,
}

impl Batches {
    // Puts a batch behind the others.
    fn push(&self, queue: &mut Queue, batch: Batch) {
        queue.waiting.push_back(batch);
        self.count(queue);
    }

    fn pop(&self) -> Option<Batch> {
        let mut queue = self.queue.lock();
        let batch = queue.waiting.pop_front();
        self.count(&queue);
        batch
    }

    fn count(&self, queue: &Queue) {
        self.waiting.store(queue.waiting.len(), Ordering::Relaxed);
    }

    fn is_empty(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) == 0
    }

    /// Queues a batch of a Rust plugin and gives its id.
    pub(crate) fn submit(&self, dim: u8, mut from: BlockBatch) -> i64 {
        let (flags, done) = (from.flags(), from.take_on_complete());
        let light = if flags.contains(BatchFlags::DEFER_LIGHTING) {
            Light::Soon
        } else {
            Light::Now
        };
        let mut batch = Batch::new(dim, Owner::Rust(done), light);
        batch.physics = !flags.contains(BatchFlags::NO_NEIGHBOR_UPDATES);
        batch.drops = !flags.contains(BatchFlags::NO_DROPS);
        for (order, op) in (0..).zip(from.ops()) {
            let (min, max, state) = match *op {
                BatchOp::Set { pos, state } => (pos, pos, state),
                BatchOp::Fill { min, max, state } => (min, max, state),
            };
            batch.add_in_world(Area {
                order,
                state: state.id(),
                lo: [min.x, min.y, min.z],
                hi: [max.x, max.y, max.z],
            });
        }
        batch.outcome.requested = i64::try_from(from.block_count()).unwrap_or(i64::MAX);
        let mut queue = self.queue.lock();
        queue.last += 1;
        batch.outcome.id = queue.last;
        self.push(&mut queue, batch);
        queue.last
    }

    /// Keeps a single block behind the waiting batches that write it too. False when none does.
    pub(crate) fn follow(&self, dim: u8, pos: [i32; 3], state: u32) -> bool {
        if self.is_empty() {
            return false;
        }
        let mut queue = self.queue.lock();
        let at = crate::dimension::chunk_of(pos);
        let covers = |b: &Batch| b.dim == dim && b.covers(at, pos);
        if !queue.waiting.iter().any(covers) {
            return false;
        }
        let mut area = Area {
            order: 0,
            state,
            lo: pos,
            hi: pos,
        };
        match queue.waiting.back_mut() {
            Some(b) if b.dim == dim && matches!(b.owner, Owner::Loose) => {
                area.order = u32::try_from(b.outcome.requested).unwrap_or(u32::MAX);
                b.add_in_world(area);
            }
            _ => {
                let mut b = Batch::new(dim, Owner::Loose, Light::Now);
                b.add_in_world(area);
                self.push(&mut queue, b);
            }
        }
        true
    }

    /// Tells the blocks that wait in a box in the order they land.
    pub(crate) fn waiting(&self, dim: u8, area: [[i32; 3]; 2], mut put: impl FnMut([i32; 3], u32)) {
        if self.is_empty() {
            return;
        }
        let queue = self.queue.lock();
        let [from, to] = area.map(crate::dimension::chunk_of);
        for b in queue.waiting.iter().filter(|b| b.dim == dim) {
            for x in from.x..=to.x {
                for z in from.z..=to.z {
                    let at = ChunkPos::new(x, z);
                    let own = b.chunks.get(&at).cloned().unwrap_or_default();
                    for p in b.parts(at, own) {
                        p.cells(at, area, &mut put);
                    }
                }
            }
        }
    }

    // Takes the callbacks of the batches that landed.
    fn take_calls(&self) -> Vec<(BatchCallback, BatchReport)> {
        std::mem::take(&mut self.queue.lock().calls)
    }
}

// Reads the writes of a batch and sorts them by chunk.
fn read_batch(dim: u8, r: &mut WireReader<'_>) -> Option<Batch> {
    let id = r.long()?;
    let physics = r.int()? != 0;
    let light = match r.int()? {
        0 => Light::Now,
        1 => Light::Soon,
        2 => Light::Never,
        _ => return None,
    };
    let mut batch = Batch::new(dim, Owner::Java, light);
    batch.physics = physics;
    batch.outcome.id = id;
    let mut order = 0;
    while !r.is_empty() {
        // A box has the state with every bit turned.
        let head = r.int()?;
        let state = u32::try_from(if head < 0 { !head } else { head }).ok()?;
        let first = [r.int()?, r.int()?, r.int()?];
        let last = if head < 0 {
            [r.int()?, r.int()?, r.int()?]
        } else {
            first
        };
        let area = Area {
            order,
            state,
            lo: std::array::from_fn(|i| first[i].min(last[i])),
            hi: std::array::from_fn(|i| first[i].max(last[i])),
        };
        if state >= STATE_COUNT
            || [area.lo[1], area.hi[1]]
                .iter()
                .any(|&y| i16::try_from(y).is_err())
        {
            return None;
        }
        order += 1;
        batch.add(area);
    }
    Some(batch)
}

impl Batch {
    fn new(dim: u8, owner: Owner, light: Light) -> Self {
        Self {
            dim,
            owner,
            physics: true,
            light,
            drops: true,
            chunks: BTreeMap::new(),
            wide: Vec::new(),
            updates: VecDeque::new(),
            outcome: Outcome::default(),
        }
    }

    // Adds the part of an area the world has room for.
    fn add_in_world(&mut self, mut area: Area) {
        let (bottom, top) = magnetite_data::dims::y_range(self.dim);
        area.lo[1] = area.lo[1].max(bottom);
        area.hi[1] = area.hi[1].min(top);
        if area.lo[1] <= area.hi[1] {
            self.add(area);
        }
    }

    fn covers(&self, at: ChunkPos, pos: [i32; 3]) -> bool {
        let hits = |p: &Part| {
            let mut hit = false;
            p.cells(at, [pos, pos], &mut |_, _| hit = true);
            hit
        };
        self.chunks.get(&at).is_some_and(|l| l.iter().any(hits))
            || self
                .wide
                .iter()
                .filter_map(|a| a.part(at))
                .any(|p| hits(&p))
    }

    fn add(&mut self, area: Area) {
        self.outcome.requested = self.outcome.requested.saturating_add(area.volume());
        let [from, to] = area.chunks();
        let side = |lo: i32, hi: i32| i64::from(hi) - i64::from(lo) + 1;
        if side(from.x, to.x) * side(from.z, to.z) > WIDE {
            self.wide.push(area);
            return;
        }
        for x in from.x..=to.x {
            for z in from.z..=to.z {
                let at = ChunkPos::new(x, z);
                self.chunks.entry(at).or_default().extend(area.part(at));
            }
        }
    }

    // Every write in a chunk in order.
    fn parts(&self, at: ChunkPos, mut parts: Vec<Part>) -> Vec<Part> {
        if !self.wide.is_empty() {
            parts.extend(self.wide.iter().filter_map(|a| a.part(at)));
            parts.sort_unstable_by_key(|p| p.order);
        }
        parts
    }
}

// The new blocks of every section the parts touch.
fn paint(at: ChunkPos, chunk: &Chunk, parts: &[Part]) -> Vec<SectionWrite> {
    let mut made: Vec<Option<Vec<u32>>> = vec![None; chunk.sections.len()];
    for p in parts {
        for y in i32::from(p.y[0])..=i32::from(p.y[1]) {
            let Some(index) = chunk.section_index(y) else {
                continue;
            };
            let cells = made[index].get_or_insert_with(|| chunk.sections[index].blocks.values());
            for z in p.z[0]..=p.z[1] {
                let row = ((y & 15) as usize) << 8 | usize::from(z) << 4;
                cells[row + usize::from(p.x[0])..=row + usize::from(p.x[1])].fill(p.state);
            }
        }
    }
    let bottom = chunk.min_section();
    let sections = chunk.sections.iter().zip(made).zip(bottom..);
    sections
        .filter_map(|((section, cells), y)| {
            let made = PalettedContainer::from_values(Kind::Blocks, &cells?);
            Some(SectionWrite::new(at, y, section.blocks.clone(), made))
        })
        .collect()
}

impl GameHost {
    /// Answers the block batch call.
    pub(crate) fn batch_call(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::SUBMIT => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let batch = read_batch(dim, r).ok_or(-1)?;
                let mut queue = self.batches.queue.lock();
                self.batches.push(&mut queue, batch);
            }
            sub::DONE => {
                let mut queue = self.batches.queue.lock();
                let n = queue.done.len().min(TOLD);
                w.int(n as i32);
                for o in queue.done.drain(..n) {
                    w.long(o.id)
                        .long(o.first_tick)
                        .int(o.ticks)
                        .long(o.requested)
                        .long(o.changed)
                        .long(o.requested - o.landed)
                        .long(o.nanos);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    /// Tells Rust plugins about the batches that landed.
    pub(crate) fn finish_batches(&mut self) {
        for (call, report) in self.host.batches.take_calls() {
            let run = std::panic::AssertUnwindSafe(|| call(report));
            if std::panic::catch_unwind(run).is_err() {
                tracing::error!("a plugin panicked after a block batch");
            }
        }
    }

    /// Lands block batches until the time of a tick for them is spent.
    pub(crate) fn land_batches(&mut self, limit: Duration) {
        let start = Instant::now();
        loop {
            let Some(mut batch) = self.host.batches.pop() else {
                return;
            };
            let began = Instant::now();
            if batch.outcome.ticks == 0 {
                batch.outcome.first_tick = self.plugin_tick() as i64;
            }
            batch.outcome.ticks += 1;
            // Nothing lands in a world that closed.
            let done = self
                .with_dim(batch.dim, |g| g.land_batch(&mut batch, start, limit))
                .unwrap_or(true);
            batch.outcome.nanos += began.elapsed().as_nanos() as i64;
            let tick = self.plugin_tick();
            let mut queue = self.host.batches.queue.lock();
            if !done {
                queue.waiting.push_front(batch);
                self.host.batches.count(&queue);
            } else if let Owner::Java = batch.owner {
                queue.done.push_back(batch.outcome);
            } else if let Owner::Rust(Some(call)) = batch.owner {
                let o = &batch.outcome;
                let report = BatchReport {
                    batch_id: o.id as u64,
                    blocks_changed: o.changed as u64,
                    blocks_skipped: (o.requested - o.landed).max(0) as u64,
                    chunks_touched: o.chunks,
                    tick,
                };
                queue.calls.push((call, report));
            }
            if start.elapsed() >= limit {
                return;
            }
        }
    }

    // Lands chunks of a batch in the active world. True when nothing is left.
    fn land_batch(&mut self, batch: &mut Batch, start: Instant, limit: Duration) -> bool {
        if batch.outcome.ticks == 1 && !batch.wide.is_empty() {
            for &at in self.chunks.keys() {
                if batch.wide.iter().any(|a| a.part(at).is_some()) {
                    batch.chunks.entry(at).or_default();
                }
            }
        }
        loop {
            while !batch.updates.is_empty() {
                let n = batch.updates.len().min(UPDATES);
                self.with_level(|level| {
                    for c in batch.updates.drain(..n) {
                        magnetite_block::block_written(level, c.pos, c.old, c.now);
                    }
                });
                if start.elapsed() >= limit {
                    return batch.updates.is_empty() && batch.chunks.is_empty();
                }
            }
            if batch.chunks.is_empty() {
                return true;
            }
            self.land_step(batch);
            if start.elapsed() >= limit {
                return batch.updates.is_empty() && batch.chunks.is_empty();
            }
        }
    }

    // Lands the next loaded chunks of a batch.
    fn land_step(&mut self, batch: &mut Batch) {
        let mut writes = Vec::new();
        let mut taken = 0;
        while taken < STEP
            && let Some((at, parts)) = batch.chunks.pop_first()
        {
            // Safe because this runs on the tick thread outside the stages.
            let Some(chunk) = self.chunks.get(&at).map(|c| unsafe { c.get() }) else {
                continue;
            };
            let parts = batch.parts(at, parts);
            batch.outcome.landed += parts.iter().map(Part::volume).sum::<i64>();
            writes.extend(paint(at, chunk, &parts));
            taken += 1;
        }
        batch.outcome.chunks += taken as u32;
        let changed = self.land_lit_sections(writes, batch.light, batch.drops);
        batch.outcome.changed += changed.len() as i64;
        if batch.physics {
            batch.updates.extend(changed);
        }
    }
}

#[cfg(test)]
#[path = "block_batches_tests.rs"]
mod tests;
