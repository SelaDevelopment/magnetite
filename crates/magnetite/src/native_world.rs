// Worlds and block lookup for native plugins, on top of the same host calls the Java bridge uses.

use crate::host::GameHost;
use crate::world_access::{self, Read};
use magnetite_api::batch::{BatchOp, BatchReceipt, BatchReport, BlockBatch};
use magnetite_api::entity::{EntityHandle, PlayerHandle};
use magnetite_api::key::Key;
use magnetite_api::server::Server;
use magnetite_api::snapshot::RegionSnapshot;
use magnetite_api::tick::{ExecutionContext, Phase, WriteOutcome};
use magnetite_api::world::{
    BlockPos, BlockRegistry, BlockState, ChunkPos, Location, Vec3, World, WorldId,
};
use magnetite_api::{Error, Result};
use magnetite_data::blocks;
use magnetite_jvm::Host;
use std::sync::Arc;

/// Most blocks a region snapshot may hold.
const MAX_SNAPSHOT: usize = 1 << 22;

/// One dimension as plugins see it.
pub(crate) struct NativeWorld {
    dim: u8,
    host: Arc<GameHost>,
    server: std::sync::Weak<crate::native_plugins::NativeServer>,
    mirror: Arc<crate::native_entity::Mirror>,
    key: Key,
}

impl NativeWorld {
    pub(crate) fn new(
        dim: u8,
        host: Arc<GameHost>,
        server: std::sync::Weak<crate::native_plugins::NativeServer>,
        mirror: Arc<crate::native_entity::Mirror>,
    ) -> Self {
        let name = crate::dimension::name(dim);
        let key =
            Key::parse(name).unwrap_or_else(|_| Key::new("minecraft", "overworld").expect("key"));
        Self {
            dim,
            host,
            server,
            mirror,
            key,
        }
    }

    fn info(&self, f: usize) -> i64 {
        self.host
            .world_info(i32::from(self.dim))
            .map_or(0, |i| i[f])
    }

    fn read(&self, positions: &[BlockPos]) -> Result<Vec<Option<BlockState>>> {
        let flat: Vec<[i32; 3]> = positions.iter().map(|p| [p.x, p.y, p.z]).collect();
        let mut out = vec![None; flat.len()];
        let mut put = |i: usize, r: Read| {
            out[i] = match r {
                Read::State(s) => Some(BlockState::from_id(s)),
                Read::Unloaded => None,
            }
        };
        let exec = crate::native_plugins::current_exec();
        let ok = match exec {
            // A tile worker sees the lease of its own world only.
            ExecutionContext::Tile { tile, .. } => {
                tile.world == self.id() && world_access::read_blocks(&flat, &mut put)
            }
            // The main window may read every loaded world.
            _ if world_access::game(|_| ()).is_some() => {
                if !self.loaded() {
                    return Err(Error::WorldNotLoaded(self.id()));
                }
                world_access::read_blocks_dim(self.dim, &flat, &mut put)
            }
            // Elsewhere on the Server thread the open view is the world being ticked.
            _ => {
                self.server
                    .upgrade()
                    .is_some_and(|s| s.active_dim() == self.dim)
                    && world_access::read_blocks(&flat, &mut put)
            }
        };
        if !ok {
            return Err(Error::WrongContext {
                required: "the Server thread or a lease of this world",
                actual: exec,
            });
        }
        // Plugins read their own pending writes in every world.
        let overlay = self.host.block_overlay[self.dim].lock();
        for (i, p) in flat.iter().enumerate() {
            if let Some(&s) = overlay.get(p) {
                out[i] = Some(BlockState::from_id(s));
            }
        }
        Ok(out)
    }

    fn loaded(&self) -> bool {
        self.host.worlds_loaded.contains(self.dim)
    }

    // Applies writes now when every block lies in the lease the running task holds.
    fn write_in_lease(&self, writes: &[([i32; 3], u32)]) -> bool {
        let covered = writes
            .iter()
            .all(|(p, _)| crate::native_plugins::task_covers(self.dim, *p));
        if !covered || writes.is_empty() {
            return false;
        }
        for (p, s) in writes {
            let _ = crate::native_plugins::set_block_in_task(self.dim, *p, *s);
        }
        true
    }

    fn write(&self, records: &[i32]) -> Result<()> {
        if self.host.set_blocks(i32::from(self.dim), records, 0) == 0 {
            Ok(())
        } else {
            Err(Error::WorldNotLoaded(WorldId::from_raw(u32::from(
                self.dim,
            ))))
        }
    }
}

impl World for NativeWorld {
    fn id(&self) -> WorldId {
        WorldId::from_raw(u32::from(self.dim))
    }

    fn key(&self) -> &Key {
        &self.key
    }

    fn min_y(&self) -> i32 {
        magnetite_data::dims::y_range(self.dim).0
    }

    fn height(&self) -> u32 {
        let (min, max) = magnetite_data::dims::y_range(self.dim);
        (max - min + 1) as u32
    }

    fn day_time(&self) -> u64 {
        self.info(1).max(0) as u64
    }

    fn game_time(&self) -> u64 {
        self.info(0).max(0) as u64
    }

    fn spawn_location(&self) -> Location {
        let yaw = f32::from_bits(self.info(13) as u32);
        Location {
            world: self.id(),
            position: Vec3::new(
                self.info(5) as f64 + 0.5,
                self.info(6) as f64,
                self.info(7) as f64 + 0.5,
            ),
            yaw,
            pitch: 0.0,
        }
    }

    fn is_chunk_loaded(&self, chunk: ChunkPos) -> bool {
        let key = i64::from(chunk.x) & 0xffff_ffff | i64::from(chunk.z) << 32;
        self.mirror.chunk_loaded(self.dim, key)
    }

    fn block(&self, pos: BlockPos) -> Result<BlockState> {
        match self.read(&[pos])?.first().copied().flatten() {
            Some(s) => Ok(s),
            None => Err(Error::ChunkNotLoaded(pos.chunk())),
        }
    }

    fn set_block(&self, pos: BlockPos, state: BlockState) -> Result<WriteOutcome> {
        if blocks::block_of_state(state.id()).is_none() {
            return Err(Error::InvalidArgument(format!(
                "unknown block state {}",
                state.id()
            )));
        }
        if self.write_in_lease(&[([pos.x, pos.y, pos.z], state.id())]) {
            return Ok(WriteOutcome::Immediate);
        }
        self.write(&[pos.x, pos.y, pos.z, state.id() as i32])?;
        Ok(WriteOutcome::Deferred)
    }

    fn set_block_in_lease(&self, pos: BlockPos, state: BlockState) -> Result<()> {
        crate::native_plugins::set_block_in_task(self.dim, [pos.x, pos.y, pos.z], state.id())
    }

    fn players(&self) -> Vec<PlayerHandle> {
        let Some(server) = self.server.upgrade() else {
            return Vec::new();
        };
        server
            .online_players()
            .into_iter()
            .filter(|p| p.location().is_ok_and(|l| l.world == self.id()))
            .collect()
    }

    fn entities_near(&self, center: Vec3, radius: f64) -> Vec<EntityHandle> {
        let Some(server) = self.server.upgrade() else {
            return Vec::new();
        };
        let r2 = radius * radius;
        let near = |p: [f64; 3]| {
            let (dx, dy, dz) = (p[0] - center.x, p[1] - center.y, p[2] - center.z);
            dx * dx + dy * dy + dz * dz <= r2
        };
        let mut out: Vec<EntityHandle> = self
            .players()
            .into_iter()
            .filter(|p| {
                p.location()
                    .is_ok_and(|l| near([l.position.x, l.position.y, l.position.z]))
            })
            .map(|p| p.entity())
            .collect();
        self.mirror
            .queried
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let recs: Vec<_> = self
            .mirror
            .recs
            .read()
            .values()
            .filter(|r| r.alive && r.dim == self.dim && near(r.pos))
            .cloned()
            .collect();
        out.extend(recs.into_iter().map(|r| server.mob_handle(r)));
        out
    }

    fn spawn_entity(&self, entity_type: &Key, at: Location) -> Result<EntityHandle> {
        let name = entity_type.to_string();
        if magnetite_data::entities::by_name(&name).is_none() {
            return Err(Error::InvalidArgument(format!(
                "unknown entity type {name}"
            )));
        }
        // The position is checked like a teleport, the world is this one.
        let at = Location {
            world: self.id(),
            ..at
        };
        crate::native_entity::target_dim(&at)?;
        let server = self
            .server
            .upgrade()
            .ok_or(Error::Unsupported("the server is stopping"))?;
        // The entity is added in the main window, so the handle is an embryo until then.
        server.queue_spawn(self.dim, &name, at)
    }

    fn snapshot_region(&self, min: BlockPos, max: BlockPos) -> Result<RegionSnapshot> {
        let (lo, hi) = (
            BlockPos::new(min.x.min(max.x), min.y.min(max.y), min.z.min(max.z)),
            BlockPos::new(min.x.max(max.x), min.y.max(max.y), min.z.max(max.z)),
        );
        let span = |a: i32, b: i32| (i64::from(b) - i64::from(a) + 1) as usize;
        let volume = span(lo.x, hi.x) * span(lo.y, hi.y) * span(lo.z, hi.z);
        if volume > MAX_SNAPSHOT {
            return Err(Error::InvalidArgument("the region is too large".into()));
        }
        let mut positions = Vec::with_capacity(volume);
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    positions.push(BlockPos::new(x, y, z));
                }
            }
        }
        let states = self
            .read(&positions)?
            .into_iter()
            .map(|s| s.unwrap_or(BlockState::AIR))
            .collect();
        RegionSnapshot::new(lo, hi, self.host.current_tick() as u64, states)
    }

    fn apply_batch(&self, mut batch: BlockBatch) -> Result<BatchReceipt> {
        let blocks = batch.block_count();
        if blocks > MAX_SNAPSHOT as u64 * 4 {
            return Err(Error::InvalidArgument("the batch is too large".into()));
        }
        let mut records = Vec::new();
        for op in batch.ops() {
            match *op {
                BatchOp::Set { pos, state } => {
                    records.extend_from_slice(&[pos.x, pos.y, pos.z, state.id() as i32]);
                }
                BatchOp::Fill { min, max, state } => {
                    for y in min.y..=max.y {
                        for z in min.z..=max.z {
                            for x in min.x..=max.x {
                                records.extend_from_slice(&[x, y, z, state.id() as i32]);
                            }
                        }
                    }
                }
            }
        }
        let tick = self.host.current_tick() as u64;
        let chunks = batch.chunks().len() as u32;
        let now: Vec<([i32; 3], u32)> = records
            .chunks_exact(4)
            .map(|r| ([r[0], r[1], r[2]], r[3] as u32))
            .collect();
        if self.write_in_lease(&now) {
            if let Some(done) = batch.take_on_complete() {
                done(BatchReport {
                    batch_id: tick,
                    blocks_changed: blocks,
                    chunks_touched: chunks,
                    tick,
                });
            }
            return Ok(BatchReceipt {
                batch_id: tick,
                blocks,
                applied_in: crate::native_plugins::current_exec()
                    .phase()
                    .unwrap_or(Phase::World),
            });
        }
        self.write(&records)?;
        if let Some(done) = batch.take_on_complete() {
            // The writes apply in the commit phase of this tick, so the callback reports them now.
            done(BatchReport {
                batch_id: tick,
                blocks_changed: blocks,
                chunks_touched: chunks,
                tick,
            });
        }
        Ok(BatchReceipt {
            batch_id: tick,
            blocks,
            applied_in: Phase::Commit,
        })
    }
}

/// Block and state lookup from the generated block table.
pub(crate) struct NativeBlocks;

fn split_spec(spec: &str) -> (&str, &str) {
    match spec.split_once('[') {
        Some((name, rest)) => (name, rest.trim_end_matches(']')),
        None => (spec, ""),
    }
}

impl BlockRegistry for NativeBlocks {
    fn parse(&self, spec: &str) -> Result<BlockState> {
        let (name, props) = split_spec(spec.trim());
        let info = blocks::by_name(name)
            .ok_or_else(|| Error::InvalidArgument(format!("unknown block {name}")))?;
        let values: Vec<(&str, &str)> = props
            .split(',')
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.split_once('='))
            .collect();
        info.state_with(&values)
            .map(BlockState::from_id)
            .ok_or_else(|| Error::InvalidArgument(format!("bad properties for {name}")))
    }

    fn describe(&self, state: BlockState) -> Option<String> {
        let info = blocks::block_of_state(state.id())?;
        if info.properties.is_empty() {
            return Some(info.name.to_owned());
        }
        let mut idx = state.id() - info.first_state;
        let mut parts = Vec::new();
        for (pname, vals) in info.properties.iter().rev() {
            let n = vals.len() as u32;
            parts.push(format!("{pname}={}", vals[(idx % n) as usize]));
            idx /= n;
        }
        parts.reverse();
        Some(format!("{}[{}]", info.name, parts.join(",")))
    }

    fn default_state(&self, block: &Key) -> Option<BlockState> {
        blocks::default_state(&block.to_string()).map(BlockState::from_id)
    }

    fn block_of(&self, state: BlockState) -> Option<Key> {
        Key::parse(blocks::block_of_state(state.id())?.name).ok()
    }

    fn state_count(&self) -> u32 {
        blocks::BLOCKS
            .last()
            .map_or(0, |b| b.first_state + b.state_count)
    }
}
