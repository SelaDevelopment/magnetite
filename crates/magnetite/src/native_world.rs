// Worlds and block lookup for native plugins.

use crate::host::GameHost;
use crate::native_plugins::served;
use crate::world_access::{self, Read};
use magnetite_api::batch::{BatchOp, BatchReceipt, BlockBatch};
use magnetite_api::entity::{EntityHandle, PlayerHandle};
use magnetite_api::key::Key;
use magnetite_api::server::Server;
use magnetite_api::snapshot::RegionSnapshot;
use magnetite_api::tick::{ExecutionContext, WriteOutcome};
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
        let info = served(|| self.host.world_info(i32::from(self.dim)));
        info.ok().flatten().map_or(0, |i| i[f])
    }

    // Reads a box by x and z and y with the writes that wait. Nothing for blocks that are not loaded.
    fn read(&self, lo: [i32; 3], hi: [i32; 3]) -> Result<Vec<Option<BlockState>>> {
        let mut flat = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                flat.extend((lo[0]..=hi[0]).map(|x| [x, y, z]));
            }
        }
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
            _ if world_access::in_main_window() => {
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
        if !overlay.is_empty() {
            for (i, p) in flat.iter().enumerate() {
                if let Some(&s) = overlay.get(p) {
                    out[i] = Some(BlockState::from_id(s));
                }
            }
        }
        drop(overlay);
        let side = |i: usize| (hi[i] - lo[i] + 1) as usize;
        self.host.batches.waiting(self.dim, [lo, hi], |p, state| {
            let [x, y, z] = std::array::from_fn(|i| (p[i] - lo[i]) as usize);
            // Batches skip chunks that are not loaded.
            let cell = &mut out[(y * side(2) + z) * side(0) + x];
            *cell = cell.map(|_| BlockState::from_id(state));
        });
        Ok(out)
    }

    fn loaded(&self) -> bool {
        self.host.worlds_loaded.contains(self.dim)
    }

    // Refuses a block that no world can hold.
    fn check(&self, pos: BlockPos, state: BlockState) -> Result<()> {
        if !crate::dimension::in_build_height(self.dim, pos.y) {
            return Err(Error::InvalidArgument(
                "the block is outside the build height".into(),
            ));
        }
        known(state)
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
        let at = [pos.x, pos.y, pos.z];
        match served(|| self.read(at, at))??.first().copied().flatten() {
            Some(s) => Ok(s),
            None => Err(Error::ChunkNotLoaded(pos.chunk())),
        }
    }

    fn set_block(&self, pos: BlockPos, state: BlockState) -> Result<WriteOutcome> {
        self.check(pos, state)?;
        let at = [pos.x, pos.y, pos.z];
        if self.host.batches.follow(self.dim, at, state.id()) {
            return Ok(WriteOutcome::Deferred);
        }
        if crate::native_plugins::task_covers(self.dim, at) {
            crate::native_plugins::set_block_in_task(self.dim, at, state.id())?;
            return Ok(WriteOutcome::Immediate);
        }
        const UPDATES: i32 = 1;
        let record = [pos.x, pos.y, pos.z, state.id() as i32];
        if self.host.set_blocks(i32::from(self.dim), &record, UPDATES) != 0 {
            return Err(Error::WorldNotLoaded(self.id()));
        }
        Ok(WriteOutcome::Deferred)
    }

    fn set_block_in_lease(&self, pos: BlockPos, state: BlockState) -> Result<()> {
        self.check(pos, state)?;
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
        self.mirror.wake();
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
        // The position is checked like a teleport.
        let at = Location {
            world: self.id(),
            ..at
        };
        crate::native_entity::target_dim(&at)?;
        let server = self
            .server
            .upgrade()
            .ok_or(Error::Unsupported("the server is stopping"))?;
        // The entity is added in the main window.
        served(|| server.queue_spawn(self.dim, &name, at))?
    }

    fn snapshot_region(&self, min: BlockPos, max: BlockPos) -> Result<RegionSnapshot> {
        let (lo, hi) = (
            BlockPos::new(min.x.min(max.x), min.y.min(max.y), min.z.min(max.z)),
            BlockPos::new(min.x.max(max.x), min.y.max(max.y), min.z.max(max.z)),
        );
        let span = |a: i32, b: i32| (i64::from(b) - i64::from(a) + 1) as usize;
        let volume = span(lo.x, hi.x)
            .saturating_mul(span(lo.y, hi.y))
            .saturating_mul(span(lo.z, hi.z));
        if volume > MAX_SNAPSHOT {
            return Err(Error::InvalidArgument("the region is too large".into()));
        }
        let states = served(|| self.read([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]))??
            .into_iter()
            .map(|s| s.unwrap_or(BlockState::AIR))
            .collect();
        RegionSnapshot::new(lo, hi, self.host.current_tick() as u64, states)
    }

    fn apply_batch(&self, batch: BlockBatch) -> Result<BatchReceipt> {
        if batch.world() != self.id() {
            return Err(Error::InvalidArgument(
                "the batch is for another world".into(),
            ));
        }
        if !self.loaded() {
            return Err(Error::WorldNotLoaded(self.id()));
        }
        for op in batch.ops() {
            let (BatchOp::Set { state, .. } | BatchOp::Fill { state, .. }) = op;
            known(*state)?;
        }
        let blocks = batch.block_count();
        let id = self.host.batches.submit(self.dim, batch);
        Ok(BatchReceipt {
            batch_id: id as u64,
            blocks,
        })
    }
}

fn known(state: BlockState) -> Result<()> {
    if blocks::block_of_state(state.id()).is_some() {
        return Ok(());
    }
    let what = format!("unknown block state {}", state.id());
    Err(Error::InvalidArgument(what))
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
        let values: Option<Vec<(&str, &str)>> = props
            .split(',')
            .filter(|p| !p.is_empty())
            .map(|p| p.split_once('='))
            .collect();
        values
            .and_then(|v| info.state_with(&v))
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
