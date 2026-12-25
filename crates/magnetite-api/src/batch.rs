use std::collections::BTreeSet;
use std::fmt;

use bitflags::bitflags;

use crate::error::Ran;
use crate::guard::{Held, guard};
use crate::world::{BlockPos, BlockState, ChunkPos, WorldId};

bitflags! {
    /// Options for applying a batch. Empty means that each block acts like one set alone.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct BatchFlags: u32 {
        /// Neighbours are not told and placed blocks do nothing.
        const NO_NEIGHBOR_UPDATES = 1;
        /// The light of a large edit spreads between the next ticks.
        const DEFER_LIGHTING = 1 << 1;
        /// Replaced containers do not drop their contents.
        const NO_DROPS = 1 << 2;
    }
}

/// One edit in a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOp {
    /// Sets one block.
    Set {
        /// Block to replace.
        pos: BlockPos,
        /// New state.
        state: BlockState,
    },
    /// Fills a box with one state.
    Fill {
        /// Lowest corner.
        min: BlockPos,
        /// Highest corner.
        max: BlockPos,
        /// New state.
        state: BlockState,
    },
}

impl BatchOp {
    /// Number of blocks this edit writes.
    pub fn block_count(&self) -> u64 {
        match self {
            BatchOp::Set { .. } => 1,
            BatchOp::Fill { min, max, .. } => {
                let span = |a: i32, b: i32| (b as i64 - a as i64 + 1) as u64;
                span(min.x, max.x)
                    .saturating_mul(span(min.y, max.y))
                    .saturating_mul(span(min.z, max.z))
            }
        }
    }
}

/// Callback run once a batch is applied.
pub type BatchCallback = Box<dyn FnOnce(BatchReport) -> Ran + Send>;

/// A bulk block edit for one world.
pub struct BlockBatch {
    world: WorldId,
    ops: Vec<BatchOp>,
    flags: BatchFlags,
    on_complete: Option<BatchCallback>,
}

impl BlockBatch {
    /// Empty batch for a world.
    pub fn new(world: WorldId) -> Self {
        Self {
            world,
            ops: Vec::new(),
            flags: BatchFlags::empty(),
            on_complete: None,
        }
    }

    /// Target world.
    pub fn world(&self) -> WorldId {
        self.world
    }

    /// Adds a single block.
    pub fn set(&mut self, pos: BlockPos, state: BlockState) -> &mut Self {
        self.ops.push(BatchOp::Set { pos, state });
        self
    }

    /// Fills the box between two corners.
    pub fn fill(&mut self, a: BlockPos, b: BlockPos, state: BlockState) -> &mut Self {
        let min = BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z));
        let max = BlockPos::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z));
        self.ops.push(BatchOp::Fill { min, max, state });
        self
    }

    /// Sets the apply flags.
    pub fn with_flags(mut self, flags: BatchFlags) -> Self {
        self.flags = flags;
        self
    }

    /// Apply flags.
    pub fn flags(&self) -> BatchFlags {
        self.flags
    }

    /// Runs a callback in the first main window after the whole batch was applied.
    pub fn on_complete(mut self, callback: impl FnOnce(BatchReport) + Send + 'static) -> Self {
        let mut slot = Held::new(callback);
        self.on_complete = Some(Box::new(move |report| {
            guard(|| {
                if let Some(callback) = slot.take() {
                    callback(report);
                }
            })
        }));
        self
    }

    /// Takes the completion callback. Used by the server.
    pub fn take_on_complete(&mut self) -> Option<BatchCallback> {
        self.on_complete.take()
    }

    /// Edits in order.
    pub fn ops(&self) -> &[BatchOp] {
        &self.ops
    }

    /// True if the batch has no edits.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Total blocks written.
    pub fn block_count(&self) -> u64 {
        let counts = self.ops.iter().map(BatchOp::block_count);
        counts.fold(0, u64::saturating_add)
    }

    /// Chunks the batch touches.
    pub fn chunks(&self) -> BTreeSet<ChunkPos> {
        let mut out = BTreeSet::new();
        for op in &self.ops {
            match *op {
                BatchOp::Set { pos, .. } => {
                    out.insert(pos.chunk());
                }
                BatchOp::Fill { min, max, .. } => {
                    let (lo, hi) = (min.chunk(), max.chunk());
                    for x in lo.x..=hi.x {
                        for z in lo.z..=hi.z {
                            out.insert(ChunkPos::new(x, z));
                        }
                    }
                }
            }
        }
        out
    }
}

impl fmt::Debug for BlockBatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockBatch")
            .field("world", &self.world)
            .field("ops", &self.ops.len())
            .field("blocks", &self.block_count())
            .field("flags", &self.flags)
            .field("on_complete", &self.on_complete.is_some())
            .finish()
    }
}

/// Receipt for a submitted batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchReceipt {
    /// Batch id.
    pub batch_id: u64,
    /// Blocks the batch will write.
    pub blocks: u64,
}

/// Outcome of an applied batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchReport {
    /// Batch id from the receipt.
    pub batch_id: u64,
    /// Blocks whose state actually changed.
    pub blocks_changed: u64,
    /// Blocks outside the world or in chunks that are not loaded.
    pub blocks_skipped: u64,
    /// Loaded chunks with writes.
    pub chunks_touched: u32,
    /// Tick the last block was applied in.
    pub tick: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_blocks_and_chunks() {
        let stone = BlockState::from_id(1);
        let mut batch = BlockBatch::new(WorldId::from_raw(0));
        batch.set(BlockPos::new(0, 64, 0), stone).fill(
            BlockPos::new(31, 60, 15),
            BlockPos::new(16, 61, 0),
            stone,
        );
        assert_eq!(batch.block_count(), 1 + 16 * 2 * 16);
        let chunks: Vec<_> = batch.chunks().into_iter().collect();
        assert_eq!(chunks, vec![ChunkPos::new(0, 0), ChunkPos::new(1, 0)]);
        assert!(
            matches!(batch.ops()[1], BatchOp::Fill { min, .. } if min == BlockPos::new(16, 60, 0))
        );
    }

    #[test]
    fn huge_boxes_count_without_overflow() {
        let corner = |v| BlockPos::new(v, v, v);
        let mut batch = BlockBatch::new(WorldId::from_raw(0));
        batch
            .fill(corner(i32::MIN), corner(i32::MAX), BlockState::AIR)
            .fill(corner(0), corner(1), BlockState::AIR);
        assert_eq!(batch.block_count(), u64::MAX);
    }

    #[test]
    fn callback_is_taken_once_and_hands_over_its_panic() {
        let world = WorldId::from_raw(0);
        let mut batch = BlockBatch::new(world).on_complete(|r| panic!("batch {}", r.batch_id));
        let report = BatchReport {
            batch_id: 6,
            blocks_changed: 0,
            blocks_skipped: 0,
            chunks_touched: 0,
            tick: 0,
        };
        let done = batch.take_on_complete().map(|call| call(report));
        assert_eq!(done, Some(Err(crate::Panicked("batch 6".into()))));
        assert!(batch.take_on_complete().is_none());
        assert!(batch.is_empty());
    }
}
