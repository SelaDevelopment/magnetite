// The general World.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::{NOT_NOW, Pending};
use crate::world_access;
use crate::world_tick::TICKING_BLOCK_ENTITIES;
use magnetite_block::{Dir, Level, Pos};
use magnetite_command::WeatherData;
use magnetite_command::clock::{CLOCKS, Clock, Clocks};
use magnetite_entity::mob::horse_trap;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

/// Operation numbers of this module.
pub(crate) mod op {
    /// Static facts of every block.
    pub const BLOCK_FACTS: i32 = 85;
    /// Live facts of a block position or of a state.
    pub const BLOCK_QUERY: i32 = 86;
    /// Bone meal and ticks run on a block.
    pub const BLOCK_ACT: i32 = 87;
    /// Lightning, explosions, level events and game events.
    pub const WORLD_ACT: i32 = 88;
    /// Forced chunks, plugin tickets, loading, unloading and chunk data.
    pub const CHUNK: i32 = 89;
    /// Nearest structures and biomes.
    pub const LOCATE: i32 = 90;
    /// Spawn limits, saving and hardcore.
    pub const WORLD_SETTINGS: i32 = 91;
}

/// The first and the last operation of this module.
pub(crate) const OPS: std::ops::RangeInclusive<i32> = op::BLOCK_FACTS..=op::WORLD_SETTINGS;

/// Bits of the block facts table.
mod fact {
    pub const FLAMMABLE: i32 = 1;
    pub const BURNABLE: i32 = 2;
    pub const GRAVITY: i32 = 4;
    pub const INTERACTABLE: i32 = 8;
    pub const COLLISION: i32 = 16;
    pub const OCCLUDING: i32 = 32;
    pub const REQUIRES_TOOL: i32 = 64;
}

/// Kinds of the block query.
mod query {
    pub const POWER: i32 = 0;
    pub const BREAK_SPEED: i32 = 1;
    pub const CAN_PLACE: i32 = 2;
    pub const TOOL: i32 = 3;
    pub const SUFFOCATING: i32 = 4;
    pub const CLIMATE: i32 = 5;
    pub const FLUID: i32 = 6;
    pub const SCHEDULED: i32 = 7;
}

/// Kinds of the block action.
mod act {
    pub const BONE_MEAL: i32 = 0;
    pub const TICK: i32 = 1;
    pub const RANDOM_TICK: i32 = 2;
    pub const FLUID_TICK: i32 = 3;
    pub const TREE: i32 = 4;
}

/// Kinds of the world action.
pub(crate) mod world {
    pub const LIGHTNING: i32 = 0;
    pub const EXPLODE: i32 = 1;
    pub const LEVEL_EVENT: i32 = 2;
    pub const GAME_EVENT: i32 = 3;
    pub const LIGHTNING_ROD: i32 = 4;
    pub const LIGHTNING_TARGET: i32 = 5;
    pub const NEIGHBOR: i32 = 6;
    pub const SHAPE: i32 = 7;
    pub const SCHEDULE: i32 = 8;
    pub const BLOCK_EVENT: i32 = 9;
}

/// Kinds of the chunk operation.
pub(crate) mod chunk {
    pub const FORCED: i32 = 0;
    pub const SET_FORCED: i32 = 1;
    pub const FORCED_LIST: i32 = 2;
    pub const TICKET_ADD: i32 = 3;
    pub const TICKET_REMOVE: i32 = 4;
    pub const TICKETS_CLEAR: i32 = 5;
    pub const TICKET_LIST: i32 = 6;
    pub const UNLOAD: i32 = 7;
    pub const LOAD: i32 = 8;
    pub const INHABITED: i32 = 9;
    pub const SET_INHABITED: i32 = 10;
    pub const LOAD_LEVEL: i32 = 11;
    pub const VALUES: i32 = 12;
    pub const SET_VALUES: i32 = 13;
    pub const GENERATED: i32 = 14;
    pub const RESEND: i32 = 15;
    pub const LET_GO: i32 = 16;
}

/// Flags of a chunk load.
mod load {
    /// Makes the chunk when no save has it.
    pub const GENERATE: i32 = 1;
    /// Keeps it loaded for a while.
    pub const KEEP: i32 = 2;
}

/// Kinds of the locate operation.
mod locate {
    pub const STRUCTURES: i32 = 0;
    pub const STRUCTURE_TYPE: i32 = 1;
    pub const BIOME: i32 = 2;
    pub const POI: i32 = 3;
}

/// Kinds of the world settings operation.
pub(crate) mod settings {
    pub const SPAWN: i32 = 0;
    pub const SET_SPAWN: i32 = 1;
    pub const SAVE: i32 = 2;
    pub const HARDCORE: i32 = 3;
    pub const CLOCK: i32 = 4;
    pub const SET_CLOCK: i32 = 5;
    pub const WEATHER: i32 = 6;
    pub const SET_WEATHER_TIME: i32 = 7;
    pub const TILES: i32 = 8;
    pub const AUTOSAVE: i32 = 9;
    pub const SET_AUTOSAVE: i32 = 10;
}

/// Mob categories with spawn settings.
const CATEGORIES: usize = 7;

/// Spawn limits, ticks between spawn tries and spawn flags of one world.
pub(crate) struct PluginSpawn {
    limits: [AtomicI32; CATEGORIES],
    ticks: [AtomicU64; CATEGORIES],
    // Bit zero allows monsters and bit one allows the friendly categories. Negative before the first tick.
    flags: AtomicI32,
}

impl Default for PluginSpawn {
    fn default() -> Self {
        Self {
            limits: std::array::from_fn(|_| AtomicI32::new(-1)),
            ticks: std::array::from_fn(|c| AtomicU64::new(crate::spawning::vanilla_ticks(c))),
            flags: AtomicI32::new(-1),
        }
    }
}

impl PluginSpawn {
    /// The limit a plugin set for a category.
    pub fn limit(&self, cat: usize) -> Option<i32> {
        let v = self.limits[cat].load(Ordering::Relaxed);
        (v >= 0).then_some(v)
    }

    /// Ticks between spawn tries of a category.
    pub fn ticks(&self, cat: usize) -> u64 {
        self.ticks[cat].load(Ordering::Relaxed)
    }

    /// True when the spawn flags allow monsters or the friendly categories.
    pub fn allows(&self, monster: bool) -> bool {
        let bit = if monster { 1 } else { 2 };
        self.flags.load(Ordering::Relaxed) & bit != 0
    }

    /// True until the world knows whether it makes monsters.
    pub fn undecided(&self) -> bool {
        self.flags.load(Ordering::Relaxed) < 0
    }

    fn take(&self, s: &SpawnSettings) {
        for c in 0..CATEGORIES {
            self.limits[c].store(s.limits[c], Ordering::Relaxed);
            self.ticks[c].store(s.ticks[c], Ordering::Relaxed);
        }
        self.flags.store(s.flags.unwrap_or(-1), Ordering::Relaxed);
    }
}

/// The spawn settings of a world as plugins see them.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SpawnSettings {
    limits: [i32; CATEGORIES],
    ticks: [u64; CATEGORIES],
    flags: Option<i32>,
}

impl Default for SpawnSettings {
    fn default() -> Self {
        Self {
            limits: [-1; CATEGORIES],
            ticks: std::array::from_fn(crate::spawning::vanilla_ticks),
            flags: None,
        }
    }
}

/// A change that waits for the main window.
enum Work {
    Tile(u8, crate::host_tiles::TileCall),
    Block {
        dim: u8,
        pos: Pos,
        kind: i32,
        face: Dir,
    },
    Explode {
        dim: u8,
        ex: magnetite_entity::Explosion,
        spare: bool,
    },
    GameEvent {
        dim: u8,
        event: magnetite_entity::gameevent::GameEvent,
        pos: [f64; 3],
        source: Option<i32>,
    },
    Forced {
        dim: u8,
        at: [i32; 2],
        on: bool,
    },
    Tickets(u8),
    Unload {
        dim: u8,
        at: ChunkPos,
        save: bool,
    },
    Inhabited {
        dim: u8,
        at: ChunkPos,
        time: i64,
    },
    Values {
        dim: u8,
        at: ChunkPos,
        data: Compound,
    },
    Save(bool),
    Hardcore(u8, bool),
    WeatherTime(u8, i32, i32),
    Clock(u8, usize, i32, i64),
}

/// Changes queued for the main window and what plugins read without the game.
#[derive(Default)]
pub(crate) struct LevelOps {
    work: Vec<Work>,
    /// Plugin chunk tickets per world as plugins see them.
    tickets: HashMap<u8, BTreeMap<ChunkPos, BTreeSet<String>>>,
    /// Forced chunks per world as of the last commit.
    forced: HashMap<u8, BTreeSet<[i32; 2]>>,
    /// Spawn settings per world as plugins see them.
    spawn: HashMap<u8, SpawnSettings>,
    /// Clear.
    skies: HashMap<u8, (Clocks, WeatherData)>,
    /// Worlds plugins took out of the automatic save.
    pub(crate) unsaved: BTreeSet<u8>,
}

impl LevelOps {
    /// True when work waits for the main window.
    pub(crate) fn waits(&self) -> bool {
        !self.work.is_empty()
    }
}

/// Chunks plugin tickets keep loaded.
pub(crate) fn ticket_area(tickets: impl Iterator<Item = ChunkPos>) -> HashSet<ChunkPos> {
    let mut out = HashSet::new();
    for c in tickets {
        for dx in -2..=2 {
            for dz in -2..=2 {
                out.insert(ChunkPos::new(c.x + dx, c.z + dz));
            }
        }
    }
    out
}

fn pos3(r: &mut WireReader<'_>) -> Result<Pos, i32> {
    Ok([r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?])
}

fn state_arg(r: &mut WireReader<'_>) -> Result<u32, i32> {
    let s = u32::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    if s >= magnetite_data::blocks::STATE_COUNT {
        return Err(-1);
    }
    Ok(s)
}

// A face of the Bukkit order down.
fn face(i: i32) -> Option<Dir> {
    usize::try_from(i)
        .ok()
        .and_then(|i| Dir::ALL.get(i).copied())
}

// Sets the ticks, the pause or the rate of a clock.
fn write_clock(c: &mut Clock, field: i32, value: i64) -> Result<(), i32> {
    match field {
        0 => c.set(value.max(0)),
        1 => c.paused = value != 0,
        2 => {
            let rate = f32::from_bits(value as u32);
            if !rate.is_finite() || rate <= 0.0 {
                return Err(-1);
            }
            c.rate = rate;
        }
        _ => return Err(-1),
    }
    Ok(())
}

// Tells blocks of a change next to them or schedules a tick.
fn block_update(dim: u8, kind: i32, r: &mut WireReader<'_>) -> Result<(), i32> {
    use magnetite_block::state::block_id;
    let pos = pos3(r)?;
    let state = state_arg(r)?;
    let mut ints = || r.int().ok_or(-1);
    let args = [ints()?, ints()?, ints()?, ints()?, ints()?, ints()?];
    now(|g| {
        g.with_dim(dim, |g| {
            g.ensure_chunk(crate::dimension::chunk_of(pos));
            g.with_level(|l| match kind {
                world::NEIGHBOR if args[0] == 2 => {
                    magnetite_block::neighbor_changed_unasked(l, pos, block_id(state));
                }
                world::NEIGHBOR if args[0] != 0 => {
                    magnetite_block::neighbor_changed(l, pos, block_id(state));
                }
                world::NEIGHBOR => match face(args[1]) {
                    Some(skip) => {
                        magnetite_block::update_neighbors_except(l, pos, block_id(state), skip);
                    }
                    None => magnetite_block::update_neighbors_at(l, pos, block_id(state)),
                },
                world::SHAPE => {
                    let [x, y, z, side, flags, limit] = args;
                    if let Some(side) = face(side) {
                        let from = [x, y, z];
                        let flags = flags as u32;
                        magnetite_block::neighbour_shape_changed(
                            l, side, pos, from, state, flags, limit,
                        );
                    }
                }
                world::BLOCK_EVENT => {
                    l.block_event(pos, block_id(state), args[0] as u8, args[1] as u8);
                }
                _ => match magnetite_block::ticking::fluid_of(state) {
                    Some(f) if args[0] != 0 => l.schedule_fluid_tick(pos, f.type_id(), args[1]),
                    _ => l.schedule_tick(pos, block_id(state), args[1], args[2] as i8),
                },
            });
        })
    })
    .flatten()
    .ok_or(NOT_NOW)
}

// Runs a change in the main window now.
fn now<R>(f: impl FnOnce(&mut Game) -> R) -> Option<R> {
    world_access::game_mut(f)
}

impl GameHost {
    /// Handles one host call of this module.
    pub(crate) fn level_call(
        &self,
        op: i32,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        if op == op::BLOCK_FACTS {
            block_facts(w);
            return Ok(());
        }
        let dim = self.world_dim(world).ok_or(-1)?;
        match op {
            op::BLOCK_QUERY => block_query(dim, r, w),
            op::BLOCK_ACT => self.block_act(dim, r, w),
            op::WORLD_ACT => self.world_act(dim, r, w),
            op::CHUNK => self.chunk_op(dim, r, w),
            op::LOCATE => locate_op(dim, r, w),
            op::WORLD_SETTINGS => self.settings_op(dim, r, w),
            _ => Err(-1),
        }
    }

    /// Queues an action of a block entity for the main window.
    pub(crate) fn queue_tile(&self, dim: u8, call: crate::host_tiles::TileCall) {
        self.queue(Work::Tile(dim, call));
    }

    fn queue(&self, work: Work) {
        self.ops.lock().level.work.push(work);
    }

    fn block_act(&self, dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let kind = r.int().ok_or(-1)?;
        let pos = pos3(r)?;
        let face = face(r.int().unwrap_or(1)).unwrap_or(Dir::Up);
        if kind == act::TREE {
            return tree(dim, pos, r, w);
        }
        if !(act::BONE_MEAL..=act::FLUID_TICK).contains(&kind) {
            return Err(-1);
        }
        let done = now(|g| g.with_dim(dim, |g| g.block_act(pos, kind, face)).flatten());
        match done {
            Some(Some(v)) => {
                w.int(i32::from(v));
            }
            Some(None) => return Err(-1),
            // The block changes in the next main window.
            None => {
                self.queue(Work::Block {
                    dim,
                    pos,
                    kind,
                    face,
                });
                w.int(1);
            }
        }
        Ok(())
    }

    fn world_act(&self, dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let kind = r.int().ok_or(-1)?;
        match kind {
            world::LIGHTNING => {
                let at = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                let visual = r.int().ok_or(-1)? != 0;
                self.lightning(dim, at, visual, w)
            }
            world::EXPLODE => {
                let at = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                let power = r.double().ok_or(-1)? as f32;
                let fire = r.int().ok_or(-1)? != 0;
                let breaks = r.int().ok_or(-1)? != 0;
                let source = Some(r.int().ok_or(-1)?).filter(|&id| id >= 0);
                let spare = r.int().ok_or(-1)? != 0;
                let ex = plugin_explosion(at, power, fire, breaks, source);
                match now(|g| g.with_dim(dim, |g| g.explode_checked(ex, None, spare))) {
                    Some(Some(done)) => {
                        w.int(i32::from(done));
                    }
                    Some(None) => return Err(-1),
                    None => {
                        self.queue(Work::Explode { dim, ex, spare });
                        w.int(1);
                    }
                }
                Ok(())
            }
            world::LEVEL_EVENT => self.level_event(dim, r),
            world::LIGHTNING_ROD | world::LIGHTNING_TARGET => {
                let at = pos3(r)?;
                let found = now(|g| {
                    g.with_dim(dim, |g| {
                        if kind == world::LIGHTNING_ROD {
                            g.lightning_rod(at)
                        } else {
                            g.lightning_target(at)
                        }
                    })
                })
                .ok_or(NOT_NOW)?
                .flatten();
                match found {
                    Some(p) => {
                        w.int(1).int(p[0]).int(p[1]).int(p[2]);
                    }
                    None => {
                        w.int(0);
                    }
                }
                Ok(())
            }
            world::NEIGHBOR | world::SHAPE | world::SCHEDULE | world::BLOCK_EVENT => {
                block_update(dim, kind, r)
            }
            world::GAME_EVENT => {
                let name = r.str().ok_or(-1)?;
                let event = magnetite_entity::gameevent::GameEvent::from_name(name).ok_or(-1)?;
                let pos = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                let source = Some(r.int().ok_or(-1)?).filter(|&id| id >= 0);
                let sent = now(|g| g.with_dim(dim, |g| g.plugin_game_event(event, pos, source)));
                if sent.flatten().is_none() {
                    self.queue(Work::GameEvent {
                        dim,
                        event,
                        pos,
                        source,
                    });
                }
                Ok(())
            }
            _ => Err(-1),
        }
    }

    // A lightning bolt that joins the world in the next main window.
    fn lightning(
        &self,
        dim: u8,
        at: [f64; 3],
        visual: bool,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = self.entity_ids.fetch_add(1, Ordering::Relaxed);
        let mut bolt = magnetite_entity::new_static(
            id,
            "minecraft:lightning_bolt",
            magnetite_entity::Vec3::from_array(at),
            magnetite_entity::entity_rng(),
        )
        .ok_or(-1)?;
        if visual {
            let keys = bolt.nbt_rest.get_or_insert_with(Default::default);
            for key in [horse_trap::VISUAL_ONLY_KEY, horse_trap::EFFECT_ONLY_KEY] {
                keys.insert(key.into(), Tag::from(true));
            }
        }
        let mut e: crate::game::GameEntity = magnetite_entity::spawned(bolt);
        e.dim = dim;
        let rec = crate::host_mobs::MobRec::of(&e);
        self.show_record(&rec, w);
        let mut ops = self.ops.lock();
        ops.mobs.insert(id, rec);
        ops.pending.push(Pending::Spawn(dim, Box::new(e)));
        Ok(())
    }

    // A vanilla level event for one player or a world radius.
    fn level_event(&self, dim: u8, r: &mut WireReader<'_>) -> Result<(), i32> {
        use magnetite_protocol::packets::play::LevelEvent;
        let kind = r.int().ok_or(-1)?;
        let pos = pos3(r)?;
        let mut data = r.int().ok_or(-1)?;
        let global = r.int().ok_or(-1)? != 0;
        let radius = r.double().ok_or(-1)?;
        let target = r.int().ok_or(-1)?;
        let song = r.str().unwrap_or("");
        if !song.is_empty() {
            data = magnetite_data::network::registries()
                .iter()
                .find(|g| g.registry == "minecraft:jukebox_song")
                .and_then(|g| g.id_of(song))
                .ok_or(-1)? as i32;
        }
        let packet = LevelEvent {
            kind,
            pos: magnetite_protocol::types::BlockPos {
                x: pos[0],
                y: pos[1],
                z: pos[2],
            },
            data,
            global,
        };
        if target >= 0 {
            self.player(target).ok_or(-1)?.link.send(&packet);
            return Ok(());
        }
        let at = pos.map(f64::from);
        let links: Vec<_> = {
            let dims = self.player_dims.read();
            let positions = self.positions.read();
            self.players
                .read()
                .iter()
                .filter(|(id, _)| dims.get(id).copied() == Some(dim))
                .filter(|(id, _)| {
                    radius < 0.0
                        || positions.get(id).is_some_and(|p| {
                            let d = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
                            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= radius * radius
                        })
                })
                .map(|(_, p)| p.link.clone())
                .collect()
        };
        for link in links {
            link.send(&packet);
        }
        Ok(())
    }

    fn chunk_op(&self, dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let kind = r.int().ok_or(-1)?;
        let at = [r.int().ok_or(-1)?, r.int().ok_or(-1)?];
        let cpos = ChunkPos::new(at[0], at[1]);
        match kind {
            chunk::FORCED => {
                let on = now(|g| g.dims.extra(dim).map(|x| x.forced.contains(&at)))
                    .flatten()
                    .unwrap_or_else(|| {
                        self.ops
                            .lock()
                            .level
                            .forced
                            .get(&dim)
                            .is_some_and(|f| f.contains(&at))
                    });
                w.int(i32::from(on));
            }
            chunk::SET_FORCED => {
                let on = r.int().ok_or(-1)? != 0;
                {
                    let mut ops = self.ops.lock();
                    let set = ops.level.forced.entry(dim).or_default();
                    if on {
                        set.insert(at);
                    } else {
                        set.remove(&at);
                    }
                }
                if now(|g| g.set_forced(dim, at, on)).is_none() {
                    self.queue(Work::Forced { dim, at, on });
                }
            }
            chunk::FORCED_LIST => {
                let list: Vec<[i32; 2]> = now(|g| {
                    g.dims
                        .extra(dim)
                        .map(|x| x.forced.iter().copied().collect())
                })
                .flatten()
                .unwrap_or_else(|| {
                    self.ops
                        .lock()
                        .level
                        .forced
                        .get(&dim)
                        .map(|f| f.iter().copied().collect())
                        .unwrap_or_default()
                });
                w.int(list.len() as i32);
                for c in list {
                    w.int(c[0]).int(c[1]);
                }
            }
            chunk::TICKET_ADD | chunk::TICKET_REMOVE => {
                let plugin = r.str().ok_or(-1)?.to_owned();
                let changed = {
                    let mut ops = self.ops.lock();
                    let all = ops.level.tickets.entry(dim).or_default();
                    if kind == chunk::TICKET_ADD {
                        all.entry(cpos).or_default().insert(plugin)
                    } else {
                        let gone = all.get_mut(&cpos).is_some_and(|s| s.remove(&plugin));
                        if all.get(&cpos).is_some_and(BTreeSet::is_empty) {
                            all.remove(&cpos);
                        }
                        gone
                    }
                };
                if changed {
                    self.sync_tickets(dim);
                }
                w.int(i32::from(changed));
            }
            chunk::TICKETS_CLEAR => {
                let plugin = r.str().ok_or(-1)?.to_owned();
                let changed = {
                    let mut ops = self.ops.lock();
                    let all = ops.level.tickets.entry(dim).or_default();
                    let before = all.len();
                    for set in all.values_mut() {
                        set.remove(&plugin);
                    }
                    all.retain(|_, s| !s.is_empty());
                    before != all.len()
                };
                if changed {
                    self.sync_tickets(dim);
                }
            }
            chunk::TICKET_LIST => {
                let list: Vec<(ChunkPos, String)> = self
                    .ops
                    .lock()
                    .level
                    .tickets
                    .get(&dim)
                    .map(|all| {
                        all.iter()
                            .flat_map(|(c, s)| s.iter().map(|p| (*c, p.clone())))
                            .collect()
                    })
                    .unwrap_or_default();
                w.int(list.len() as i32);
                for (c, p) in list {
                    w.int(c.x).int(c.z).str(&p);
                }
            }
            chunk::UNLOAD => {
                let save = r.int().ok_or(-1)? != 0;
                // Game code that waits may still work in the chunk.
                let waits = world_access::nested();
                let gone = (!waits).then(|| now(|g| g.plugin_unload(dim, cpos, save)));
                match gone.flatten() {
                    Some(gone) => {
                        w.int(i32::from(gone));
                    }
                    None => {
                        self.queue(Work::Unload {
                            dim,
                            at: cpos,
                            save,
                        });
                        w.int(0);
                    }
                }
            }
            chunk::LOAD => {
                let flags = r.int().ok_or(-1)?;
                let loaded = now(|g| g.plugin_load(dim, cpos, flags)).ok_or(NOT_NOW)?;
                w.int(i32::from(loaded));
            }
            chunk::LET_GO => {
                now(|g| g.with_dim(dim, |g| g.dims.cur.left.let_go(cpos)));
            }
            chunk::GENERATED => {
                let loaded = world_access::with_chunk(dim, at, |_| ()).is_ok();
                let known = loaded
                    || now(|g| g.with_dim(dim, |g| g.store.chunks.exists(cpos)))
                        .ok_or(NOT_NOW)?
                        .unwrap_or(false);
                w.int(i32::from(known));
            }
            chunk::RESEND => {
                let sent = now(|g| g.resend_to_viewers(dim, cpos)).ok_or(NOT_NOW)?;
                w.int(i32::from(sent));
            }
            chunk::INHABITED => {
                let time = read_chunk(dim, at, |c| c.meta.inhabited_time)?;
                w.long(time);
            }
            chunk::SET_INHABITED => {
                let time = r.long().ok_or(-1)?.max(0);
                if now(|g| g.with_chunk_meta(dim, cpos, |m| m.inhabited_time = time)).is_none() {
                    self.queue(Work::Inhabited {
                        dim,
                        at: cpos,
                        time,
                    });
                }
            }
            chunk::VALUES => {
                let data = read_chunk(dim, at, |c| c.meta.plugin_values.clone())?;
                let mut bytes = Vec::new();
                magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(data)));
                w.bytes(&bytes);
            }
            chunk::SET_VALUES => {
                let mut bytes = r.bytes().ok_or(-1)?;
                let data = match magnetite_nbt::read_network(&mut bytes) {
                    Ok(Some(Tag::Compound(c))) => c,
                    Ok(None) => Compound::new(),
                    _ => return Err(-1),
                };
                let copy = data.clone();
                if now(|g| g.with_chunk_meta(dim, cpos, |m| m.plugin_values = copy)).is_none() {
                    self.queue(Work::Values {
                        dim,
                        at: cpos,
                        data,
                    });
                }
            }
            chunk::LOAD_LEVEL => {
                let level = now(|g| g.load_level(dim, cpos)).unwrap_or_else(|| {
                    // Without the game a readable chunk is at least a border chunk.
                    if world_access::with_chunk(dim, at, |_| ()).is_ok() {
                        1
                    } else {
                        0
                    }
                });
                w.int(level);
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // Hands the tickets plugins hold in a world to the main window.
    fn sync_tickets(&self, dim: u8) {
        let all = self
            .ops
            .lock()
            .level
            .tickets
            .get(&dim)
            .cloned()
            .unwrap_or_default();
        let applied = now(|g| {
            if let Some(x) = g.dims.extra_mut(dim) {
                x.plugin_tickets = all;
            }
        });
        if applied.is_none() {
            self.queue(Work::Tickets(dim));
        }
    }

    // Clocks and weather of a world as they are now or as last published.
    fn sky_of(&self, dim: u8) -> (Clocks, WeatherData) {
        now(|g| g.world.sky_of(crate::dimension::name(dim))).unwrap_or_else(|| {
            let ops = self.ops.lock();
            ops.level.skies.get(&dim).copied().unwrap_or_default()
        })
    }

    fn settings_op(&self, dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            settings::SPAWN => {
                let s = self
                    .ops
                    .lock()
                    .level
                    .spawn
                    .get(&dim)
                    .copied()
                    .unwrap_or_default();
                for c in 0..CATEGORIES {
                    w.int(s.limits[c])
                        .int(crate::spawning::vanilla_limit(c))
                        .long(s.ticks[c].min(i64::MAX as u64) as i64);
                }
                w.int(s.flags.unwrap_or(3));
            }
            settings::SET_SPAWN => {
                let field = r.int().ok_or(-1)?;
                let cat = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                let value = r.long().ok_or(-1)?;
                {
                    let mut ops = self.ops.lock();
                    let s = ops.level.spawn.entry(dim).or_default();
                    match field {
                        0 if cat < CATEGORIES => s.limits[cat] = value.clamp(-1, 1 << 20) as i32,
                        1 if cat < CATEGORIES => s.ticks[cat] = value.max(0) as u64,
                        2 => s.flags = Some((value & 3) as i32),
                        _ => return Err(-1),
                    }
                }
                // The spawn state reads the settings at its next tick.
                let _ = now(|g| g.apply_spawn_settings());
            }
            settings::SAVE => {
                let flush = r.int().ok_or(-1)? != 0;
                if now(|g| g.save_everything(flush)).is_none() {
                    self.queue(Work::Save(flush));
                }
            }
            settings::HARDCORE => {
                let on = r.int().ok_or(-1)? != 0;
                if now(|g| g.set_hardcore(dim, on)).is_none() {
                    self.queue(Work::Hardcore(dim, on));
                }
            }
            settings::CLOCK => {
                let at = r.int().and_then(|i| usize::try_from(i).ok());
                let clocks = self.sky_of(dim).0;
                let c = at.and_then(|i| clocks.get(i)).ok_or(-1)?;
                w.long(c.ticks).int(i32::from(c.paused));
                w.int(c.rate.to_bits() as i32);
            }
            settings::SET_CLOCK => {
                let at = r.int().and_then(|i| usize::try_from(i).ok());
                let at = at.filter(|i| *i < CLOCKS.len()).ok_or(-1)?;
                let (field, value) = (r.int().ok_or(-1)?, r.long().ok_or(-1)?);
                let mut sky = self.sky_of(dim);
                write_clock(&mut sky.0[at], field, value)?;
                self.ops.lock().level.skies.insert(dim, sky);
                if now(|g| g.plugin_clock(dim, at, field, value)).is_none() {
                    self.queue(Work::Clock(dim, at, field, value));
                }
            }
            // The clear, rain and thunder timers.
            settings::WEATHER => {
                let s = self.sky_of(dim).1;
                w.int(s.clear_time).int(s.rain_time).int(s.thunder_time);
            }
            settings::SET_WEATHER_TIME => {
                let field = r.int().ok_or(-1)?;
                let ticks = r.int().ok_or(-1)?.max(0);
                if !(0..3).contains(&field) {
                    return Err(-1);
                }
                let mut sky = self.sky_of(dim);
                sky.1.set_timer(field, ticks);
                self.ops.lock().level.skies.insert(dim, sky);
                if now(|g| g.set_weather_time(dim, field, ticks)).is_none() {
                    self.queue(Work::WeatherTime(dim, field, ticks));
                }
            }
            // The block entities of the loaded chunks and how many of them tick.
            settings::TILES => {
                let [all, ticking] = now(|g| g.count_tiles(dim)).ok_or(NOT_NOW)?;
                w.int(all).int(ticking);
            }
            settings::AUTOSAVE => {
                w.int(i32::from(self.autosaves(dim)));
            }
            settings::SET_AUTOSAVE => self.set_autosave(dim, r.int().ok_or(-1)? != 0)?,
            _ => return Err(-1),
        }
        Ok(())
    }
}

// Reads a chunk of a world.
fn read_chunk<R>(
    dim: u8,
    at: [i32; 2],
    f: impl Fn(&magnetite_world::Chunk) -> R,
) -> Result<R, i32> {
    match world_access::with_chunk(dim, at, &f) {
        Err(-3) if world_access::load_chunks(dim, &[ChunkPos::new(at[0], at[1])]) => {
            world_access::with_chunk(dim, at, f)
        }
        other => other,
    }
}

// Makes the chunks of a read loaded.
fn readable(dim: u8, chunks: &[ChunkPos]) -> Result<(), i32> {
    let mut missing = Vec::new();
    for c in chunks {
        match world_access::with_chunk(dim, [c.x, c.z], |_| ()) {
            Ok(()) => {}
            Err(-3) => missing.push(*c),
            Err(e) => return Err(e),
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    if !world_access::load_chunks(dim, &missing) {
        return Err(-3);
    }
    Ok(())
}

// The chunks around a block that neighbour reads may touch.
fn around(pos: Pos) -> Vec<ChunkPos> {
    let mut out = Vec::new();
    for dx in [-1, 0, 1] {
        for dz in [-1, 0, 1] {
            let c = ChunkPos::new((pos[0] + dx) >> 4, (pos[2] + dz) >> 4);
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

fn block_query(dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    match r.int().ok_or(-1)? {
        query::POWER => {
            let pos = pos3(r)?;
            let side = face(r.int().ok_or(-1)?);
            let mut reach = around(pos);
            for d in Dir::ALL {
                for c in around(magnetite_block::offset(pos, d)) {
                    if !reach.contains(&c) {
                        reach.push(c);
                    }
                }
            }
            readable(dim, &reach)?;
            let power = world_access::read_level(dim, |l| power(l, pos, side));
            for v in power {
                w.int(v);
            }
        }
        query::BREAK_SPEED => {
            let pos = pos3(r)?;
            let player = r.int().ok_or(-1)?;
            readable(dim, &around(pos))?;
            let speed = now(|g| {
                let state = world_access::read_level(dim, |l| l.block(pos));
                let e = g.entities.get(player)?;
                world_access::read_level(e.dim, |l| crate::interact::break_speed(l, e, state))
            })
            .ok_or(NOT_NOW)?
            .ok_or(-1)?;
            w.int(speed.to_bits() as i32);
        }
        query::CAN_PLACE => {
            let pos = pos3(r)?;
            let state = state_arg(r)?;
            readable(dim, &around(pos))?;
            let ok = world_access::read_level(dim, |l| {
                magnetite_block::behaviour(state).can_survive(l, state, pos)
            });
            w.int(i32::from(ok));
        }
        query::TOOL => {
            let state = state_arg(r)?;
            let held = crate::plugin_events::parse_item(r.bytes().ok_or(-1)?);
            let enchanted = r.int().ok_or(-1)? != 0;
            let speed = crate::interact::tool_speed(&held, state, enchanted);
            w.int(i32::from(crate::interact::correct_tool(&held, state)))
                .int(speed.to_bits() as i32);
        }
        query::SUFFOCATING => {
            let state = state_arg(r)?;
            w.int(i32::from(suffocating(state)));
        }
        query::CLIMATE => {
            let pos = pos3(r)?;
            // A biome and sea level after the block stand in for the stored biome.
            let given = match (r.int(), r.int()) {
                (Some(b), Some(sea)) => Some((u32::try_from(b).map_err(|_| -1)?, sea)),
                _ => None,
            };
            climate(dim, pos, given, w)?;
        }
        query::FLUID => {
            let pos = pos3(r)?;
            let mut reach = around(pos);
            reach.extend(around([pos[0], pos[1] + 1, pos[2]]));
            readable(dim, &reach)?;
            fluid(dim, pos, w);
        }
        query::SCHEDULED => {
            let pos = pos3(r)?;
            let state = state_arg(r)?;
            let of_fluid = r.int().ok_or(-1)? != 0;
            w.int(i32::from(scheduled(dim, pos, state, of_fluid)?));
        }
        _ => return Err(-1),
    }
    Ok(())
}

// Tells whether a tick of a block or of its fluid waits.
fn scheduled(dim: u8, pos: Pos, state: u32, of_fluid: bool) -> Result<bool, i32> {
    let kind = if of_fluid {
        match magnetite_block::ticking::fluid_of(state) {
            Some(f) => f.type_id(),
            None => return Ok(false),
        }
    } else {
        magnetite_block::state::block_id(state)
    };
    let waits = world_access::with_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |c| {
        let ticks = if of_fluid {
            &c.fluid_ticks
        } else {
            &c.block_ticks
        };
        ticks.has(pos, kind)
    });
    match waits {
        Err(-3) => Ok(false),
        other => other,
    }
}

// Power facts of a block.
fn power(l: &dyn Level, pos: Pos, side: Option<Dir>) -> [i32; 5] {
    use magnetite_block::redstone::{direct_signal_to, has_neighbor_signal, has_signal, signal};
    let wire = |s: u32| {
        if magnetite_block::state::is(s, "minecraft:redstone_wire") {
            magnetite_block::state::int(s, "power")
        } else {
            0
        }
    };
    let powered = direct_signal_to(l, pos) > 0;
    let indirect = has_neighbor_signal(l, pos);
    let (face_powered, face_indirect) = match side {
        Some(d) => {
            let power = signal(l, pos, d);
            let relative = l.block(magnetite_block::offset(pos, d));
            (has_signal(l, pos, d), power.max(wire(relative)) > 0)
        }
        None => (powered, indirect),
    };
    let mut best = 0;
    for d in Dir::ALL {
        if side.is_some_and(|s| s != d) {
            continue;
        }
        let n = magnetite_block::offset(pos, d);
        if has_signal(l, n, d) {
            best = best.max(wire(l.block(n)));
        }
    }
    let lit = match side {
        Some(_) => face_indirect,
        None => indirect,
    };
    let total = if best > 0 {
        best
    } else if lit {
        15
    } else {
        0
    };
    [
        i32::from(powered),
        i32::from(indirect),
        i32::from(face_powered),
        i32::from(face_indirect),
        total,
    ]
}

// Blocks whose suffocation ignores the tag and collision box.
const SUFFOCATION: &[(&str, bool)] = &[
    ("mangrove_roots", false),
    ("glass", false),
    ("tinted_glass", false),
    ("moving_piston", false),
    ("repeater", false),
    ("farmland", true),
    ("soul_sand", true),
    ("dirt_path", true),
    ("mud", true),
];

/// True when a state suffocates entities inside it.
pub(crate) fn suffocating(state: u32) -> bool {
    static ALL: OnceLock<Vec<Option<bool>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        (0..magnetite_data::blocks::STATE_COUNT)
            .map(always_suffocates)
            .collect()
    });
    all.get(state as usize).is_some_and(|known| {
        known.unwrap_or_else(|| {
            magnetite_block::ticking::in_tag(state, "minecraft:causes_suffocation")
        })
    })
}

// The answer for a state unless a tag decides.
fn always_suffocates(state: u32) -> Option<bool> {
    use magnetite_data::block_data;
    let name = magnetite_block::state::name(state);
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if let Some(&(_, v)) = SUFFOCATION.iter().find(|(n, _)| *n == short) {
        return Some(v);
    }
    let data = block_data::of_state(state);
    // Leaves and copper grates never suffocate.
    if data.is_a("LeavesBlock")
        || data.is_a("WeatheringCopperGrateBlock")
        || short.ends_with("_grate")
    {
        return Some(false);
    }
    if data.is_a("PistonBaseBlock") {
        return Some(!magnetite_block::state::flag(state, "extended"));
    }
    let full = magnetite_data::blocks::collision_boxes(state) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    if full { None } else { Some(false) }
}

// The fluid at a block.
fn fluid(dim: u8, pos: Pos, w: &mut WireWriter) {
    use magnetite_block::ticking::fluid;
    let (name, amount, source, falling, height, flow) =
        world_access::read_level(dim, |l| match fluid::fluid_at(l, pos) {
            Some(f) => (
                magnetite_data::registries::FLUID
                    .name(f.type_id())
                    .unwrap_or("minecraft:empty"),
                f.amount,
                f.source,
                f.falling,
                f.height(l, pos),
                fluid::flow_vector(l, pos),
            ),
            None => ("minecraft:empty", 0, false, false, 0.0, [0.0; 3]),
        });
    w.str(name)
        .int(amount)
        .int(i32::from(source))
        .int(i32::from(falling));
    w.double(f64::from(height));
    for c in flow {
        w.double(c);
    }
}

// Temperature and downfall of the block biome at a position.
fn climate(dim: u8, pos: Pos, given: Option<(u32, i32)>, w: &mut WireWriter) -> Result<(), i32> {
    let (id, sea) = match given {
        Some((id, sea)) if (id as usize) < magnetite_world::biome_count() => (id, sea),
        Some(_) => return Err(-1),
        None => {
            let id = read_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |c| {
                let y = pos[1].clamp(c.min_y(), c.max_y());
                c.section_index(y)
                    .map(|_| c.biome((pos[0] & 15) as usize, y, (pos[2] & 15) as usize))
            })?
            .ok_or(-1)?;
            let sea = now(|g| {
                g.worlds
                    .get(dim)
                    .map(|d| crate::worlds::sea_level(&d.generator))
            })
            .flatten()
            .unwrap_or(63);
            (id, sea)
        }
    };
    let info = magnetite_worldgen::biome::BiomeTable::get().info(id);
    let downfall = magnetite_data::biomes::json(id)
        .and_then(|j| j.get("downfall").and_then(serde_json::Value::as_f64))
        .unwrap_or(0.5);
    w.int(id as i32);
    w.double(f64::from(info.temperature_at(pos[0], pos[1], pos[2], sea)));
    w.double(downfall);
    Ok(())
}

// An explosion of the plugin API. Without a source every block drops.
fn plugin_explosion(
    at: [f64; 3],
    power: f32,
    fire: bool,
    breaks: bool,
    source: Option<i32>,
) -> magnetite_entity::Explosion {
    use magnetite_entity::ExplosionInteraction as I;
    let interaction = match (breaks, source) {
        (false, _) => I::None,
        (true, None) => I::Standard,
        (true, Some(_)) => I::Mob,
    };
    magnetite_entity::Explosion {
        pos: magnetite_entity::Vec3::from_array(at),
        power,
        fire,
        breaks_blocks: breaks,
        source,
        direct: None,
        by_player: false,
        damage_kind: magnetite_entity::DamageSource::kind_of("minecraft:explosion"),
        interaction,
        block: None,
    }
}

fn locate_op(dim: u8, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let kind = r.int().ok_or(-1)?;
    let origin = pos3(r)?;
    let radius = r.int().ok_or(-1)?.max(0);
    if kind == locate::POI {
        return poi_search(dim, origin, radius, r, w);
    }
    let found = match kind {
        locate::STRUCTURES | locate::STRUCTURE_TYPE => {
            let unexplored = r.int().ok_or(-1)? != 0;
            let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
            let mut names = Vec::new();
            for _ in 0..n.min(4096) {
                names.push(r.str().ok_or(-1)?.to_owned());
            }
            let names = if kind == locate::STRUCTURE_TYPE {
                structures_of_type(&names)
            } else {
                expand_structures(&names)
            };
            now(|g| {
                g.with_dim(dim, |g| {
                    let generator = g.chunkgen.as_ref()?.generator().clone();
                    // An unexplored search takes the start it finds.
                    nearest_structure(&generator, &names, origin, radius, |n, cx, cz| {
                        !unexplored
                            || crate::host_world_queries::take_reference(
                                g,
                                ChunkPos::new(cx, cz),
                                n,
                            )
                    })
                })
            })
            .ok_or(NOT_NOW)?
            .flatten()
        }
        locate::BIOME => {
            let step = [r.int().ok_or(-1)?.max(1), r.int().ok_or(-1)?.max(1)];
            let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
            let mut names = HashSet::new();
            for _ in 0..n.min(4096) {
                names.insert(r.str().ok_or(-1)?.to_owned());
            }
            let (min_y, max_y) = magnetite_data::dims::y_range(dim);
            now(|g| {
                g.with_dim(dim, |g| match g.chunkgen.as_ref() {
                    Some(cg) => {
                        let g = cg.generator();
                        closest_biome(origin, radius, step, (min_y, max_y), |q| {
                            let b = g.biome_at(q[0], q[1], q[2]);
                            names.contains(&b.name[..]).then(|| b.name.to_string())
                        })
                    }
                    // A flat world has one biome.
                    None => {
                        let name =
                            magnetite_data::biomes::names().get(g.generator.biome() as usize)?;
                        let y = out_from_origin(origin[1], min_y + 1, max_y + 1, step[1]);
                        names
                            .contains(*name)
                            .then(|| ([origin[0], y[0], origin[2]], (*name).to_owned()))
                    }
                })
            })
            .ok_or(NOT_NOW)?
            .flatten()
        }
        _ => return Err(-1),
    };
    match found {
        Some((p, name)) => {
            w.int(1).int(p[0]).int(p[1]).int(p[2]).str(&name);
        }
        None => {
            w.int(0);
        }
    }
    Ok(())
}

// Points of interest of some types around a block. Occupancy zero any.
fn poi_search(
    dim: u8,
    origin: Pos,
    radius: i32,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    let occupancy = r.int().ok_or(-1)?;
    let nearest = r.int().ok_or(-1)? != 0;
    let n = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
    let mut names = HashSet::new();
    for _ in 0..n.min(4096) {
        names.insert(r.str().ok_or(-1)?.to_owned());
    }
    let ok = |p: &crate::poi::PoiRecord| match occupancy {
        1 => p.free_tickets > 0,
        2 => p.free_tickets < p.kind.max_tickets,
        _ => true,
    };
    let list = now(|g| {
        g.dims.extra(dim).map(|x| {
            let mut all: Vec<crate::poi::PoiRecord> = x
                .pois
                .in_range(|t| names.contains(&t.name), origin, radius)
                .into_iter()
                .filter(|p| ok(p))
                .collect();
            if nearest {
                let d = |p: &crate::poi::PoiRecord| {
                    (0..3)
                        .map(|i| i64::from(p.pos[i] - origin[i]).pow(2))
                        .sum::<i64>()
                };
                all = all.into_iter().min_by_key(d).into_iter().collect();
            }
            all
        })
    })
    .ok_or(NOT_NOW)?
    .unwrap_or_default();
    w.int(list.len() as i32);
    for p in list {
        w.int(p.pos[0])
            .int(p.pos[1])
            .int(p.pos[2])
            .str(&p.kind.name)
            .int(p.kind.max_tickets - p.free_tickets);
    }
    Ok(())
}

// Grows a configured feature at a block.
fn tree(dim: u8, pos: Pos, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let feature = r.str().ok_or(-1)?.to_owned();
    let seed = r.long().ok_or(-1)?;
    let capture = r.int().ok_or(-1)? != 0;
    let changes = now(|g| {
        g.with_dim(dim, |g| {
            g.ensure_chunk(crate::dimension::chunk_of(pos));
            let grown = crate::world_tick::feature_changes(&g.chunks, &feature, pos, seed, dim)?;
            if !capture {
                g.with_level(|l| {
                    for &(p, s) in &grown.changes {
                        l.write(p, s);
                    }
                    grown.settle(l);
                });
            }
            Some(grown.changes)
        })
    })
    .ok_or(NOT_NOW)?
    .flatten();
    let Some(changes) = changes else {
        w.int(0);
        return Ok(());
    };
    w.int(1);
    if capture {
        w.int(changes.len() as i32);
        for (p, s) in changes {
            w.int(p[0]).int(p[1]).int(p[2]).int(s as i32);
        }
    } else {
        w.int(0);
    }
    Ok(())
}

// Every structure name of a list.
fn expand_structures(names: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for n in names {
        match n.strip_prefix('#') {
            Some(tag) => out.extend(
                all_structures()
                    .into_iter()
                    .filter(|s| magnetite_command::cond::in_tag("worldgen/structure", tag, s)),
            ),
            None => out.push(n.clone()),
        }
    }
    out.sort();
    out.dedup();
    out
}

fn all_structures() -> Vec<String> {
    magnetite_data::files::list("worldgen/structure/")
        .iter()
        .filter_map(|p| p.strip_prefix("worldgen/structure/")?.strip_suffix(".json"))
        .map(|n| format!("minecraft:{n}"))
        .collect()
}

// The structures whose structure type is one of the names.
fn structures_of_type(types: &[String]) -> Vec<String> {
    all_structures()
        .into_iter()
        .filter(|s| {
            let path = format!(
                "worldgen/structure/{}.json",
                s.strip_prefix("minecraft:").unwrap_or(s)
            );
            magnetite_data::files::data_json(&path)
                .and_then(|j| j.get("type").and_then(|t| t.as_str()).map(str::to_owned))
                .is_some_and(|t| types.contains(&t))
        })
        .collect()
}

// The closest structure start among names within a chunk radius.
fn nearest_structure(
    generator: &magnetite_worldgen::WorldGenerator,
    names: &[String],
    origin: Pos,
    radius: i32,
    accept: impl FnMut(&str, i32, i32) -> bool,
) -> Option<([i32; 3], String)> {
    use magnetite_worldgen::structure::StructureGenerator;
    let sg = StructureGenerator::new(generator);
    let (p, name) = sg.locate(names, origin, radius, accept)?;
    Some(([p[0], 0, p[2]], name))
}

/// Heights a biome search tries.
fn out_from_origin(origin: i32, lower: i32, upper: i32, step: i32) -> Vec<i32> {
    let o = origin.clamp(lower, upper);
    let mut out = Vec::new();
    let mut cursor = o;
    loop {
        let d = (o - cursor).abs();
        if !(o - d >= lower || o + d <= upper) {
            break;
        }
        out.push(cursor);
        let negative = cursor <= o;
        let d = (o - cursor).abs();
        let up = o + d + step <= upper;
        cursor = if !negative || !up {
            let down = o - d - if negative { step } else { 0 };
            if down >= lower { down } else { o + d + step }
        } else {
            o + d + step
        };
    }
    out
}

/// Columns of a square spiral around the origin.
fn spiral(radius: i32) -> impl Iterator<Item = [i32; 2]> {
    // East, south, west, north as x and z steps.
    const DIRS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    let legs = 4 * radius;
    let mut last = [0, 1];
    let (mut leg, mut size, mut index) = (-1i32, 0i32, 0i32);
    std::iter::from_fn(move || {
        let d = DIRS[((leg + 4) % 4) as usize];
        last = [last[0] + d[0], last[1] + d[1]];
        if index >= size {
            if leg >= legs {
                return None;
            }
            leg += 1;
            index = 0;
            size = leg / 2 + 1;
        }
        index += 1;
        Some(last)
    })
}

/// The first biome a search finds.
fn closest_biome(
    origin: Pos,
    radius: i32,
    step: [i32; 2],
    (min_y, max_y): (i32, i32),
    mut wanted: impl FnMut([i32; 3]) -> Option<String>,
) -> Option<([i32; 3], String)> {
    let ys = out_from_origin(origin[1], min_y + 1, max_y + 1, step[1]);
    // No world is wider than this.
    let radius = radius.clamp(0, 60_000_000);
    for c in spiral(radius / step[0]) {
        let x = origin[0].saturating_add(c[0] * step[0]);
        let z = origin[2].saturating_add(c[1] * step[0]);
        for &y in &ys {
            if let Some(name) = wanted([x >> 2, y >> 2, z >> 2]) {
                return Some(([x, y, z], name));
            }
        }
    }
    None
}

// True for blocks that nothing may move.
fn is_permanent(name: &str) -> bool {
    matches!(
        name.trim_start_matches("minecraft:"),
        "bedrock"
            | "barrier"
            | "jigsaw"
            | "command_block"
            | "chain_command_block"
            | "repeating_command_block"
            | "structure_block"
            | "end_gateway"
            | "end_portal"
            | "end_portal_frame"
    )
}

// Push reaction ids in the order of the vanilla PushReaction.
fn push_id(state: u32) -> i32 {
    use magnetite_block::redstone::Push;
    if is_permanent(magnetite_block::state::name(state)) {
        return 3;
    }
    match magnetite_block::redstone::push_reaction(state) {
        Push::PushPull => 0,
        Push::Push => 1,
        Push::Popped => 2,
        Push::Immovable => 3,
        Push::IgnoreEntity => 4,
    }
}

/// Op 85.
fn block_facts(w: &mut WireWriter) {
    use magnetite_data::{block_data, facts};
    {
        let blocks = magnetite_data::blocks::BLOCKS;
        w.int(blocks.len() as i32);
        for b in blocks {
            let s = b.default_state;
            let data = block_data::of_state(s);
            let m = magnetite_data::blocks::movement(s);
            let known = facts::entry("block", b.name);
            let is = |key: &str| known.is_some_and(|k| k[key] == true);
            let gravity = data.is_a("FallingBlock")
                || data.is_a("BrushableBlock")
                || data.is_a("SpeleothemBlock");
            let mut flags = 0;
            for (on, bit) in [
                (is("flammable"), fact::FLAMMABLE),
                (magnetite_block::ticking::ignite_odds(s) > 0, fact::BURNABLE),
                (gravity, fact::GRAVITY),
                (is("interactable"), fact::INTERACTABLE),
                (is("collision"), fact::COLLISION),
                (block_data::is_redstone_conductor(s), fact::OCCLUDING),
                (block_data::requires_tool(s), fact::REQUIRES_TOOL),
            ] {
                if on {
                    flags |= bit;
                }
            }
            w.str(b.name);
            for v in [
                data.destroy_time,
                data.explosion_resistance,
                m.friction,
                m.speed_factor,
                m.jump_factor,
            ] {
                w.int(v.to_bits() as i32);
            }
            w.int(flags)
                .int(push_id(s))
                .str(magnetite_block::redstone::instrument(s))
                .str(data.item().unwrap_or_default())
                .str(known.map_or("", |k| k["translation_key"].as_str().unwrap_or("")));
        }
    }
}

impl Game {
    // One block action now. None for an unknown action.
    fn block_act(&mut self, pos: Pos, kind: i32, face: Dir) -> Option<bool> {
        self.ensure_chunk(crate::dimension::chunk_of(pos));
        self.with_level(|l| {
            let state = l.block(pos);
            match kind {
                act::BONE_MEAL => Some(magnetite_block::items::apply_bone_meal(l, pos, face)),
                act::TICK => {
                    magnetite_block::behaviour(state).tick(l, state, pos);
                    Some(true)
                }
                act::RANDOM_TICK => {
                    magnetite_block::behaviour(state).random_tick(l, state, pos);
                    Some(true)
                }
                act::FLUID_TICK => {
                    if let Some(f) = magnetite_block::ticking::fluid_of(state) {
                        magnetite_block::ticking::fluid_tick(l, pos, f.type_id());
                    }
                    Some(true)
                }
                _ => None,
            }
        })
    }

    // Top non air block of a column plus one.
    fn surface_y(&mut self, x: i32, z: i32) -> i32 {
        self.with_level(|l| {
            let ty = l.dim_type();
            let mut y = ty.max_y();
            while y >= ty.min_y {
                if !magnetite_world::is_air(l.block([x, y, z])) {
                    return y + 1;
                }
                y -= 1;
            }
            ty.min_y
        })
    }

    // The block above the nearest lightning rod topping its column within 128 blocks.
    fn lightning_rod(&mut self, center: Pos) -> Option<Pos> {
        let rods =
            self.dims
                .cur
                .pois
                .in_range(|t| t.name == "minecraft:lightning_rod", center, 128);
        let mut best: Option<(i64, Pos)> = None;
        for p in rods {
            if p.pos[1] != self.surface_y(p.pos[0], p.pos[2]) - 1 {
                continue;
            }
            let d = (0..3)
                .map(|i| i64::from(p.pos[i] - center[i]).pow(2))
                .sum::<i64>();
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, p.pos));
            }
        }
        best.map(|(_, p)| [p[0], p[1] + 1, p[2]])
    }

    /// Where a storm strikes near a column and if a skeleton trap comes along.
    pub(crate) fn storm_strike(&mut self, column: [f64; 3]) -> Option<([f64; 3], bool)> {
        let near = column.map(|v| v.floor() as i32);
        let at = self.lightning_target(near).unwrap_or_else(|| {
            let top = self.with_level(|l| l.motion_blocking_y(near[0], near[2]));
            let empty = top == magnetite_data::dims::y_range(self.dims.active).0 - 1;
            [near[0], if empty { top + 2 } else { top }, near[2]]
        });
        let (wet, inhabited, below) = self.with_level(|l| {
            let below = l.block([at[0], at[1] - 1, at[2]]);
            (l.is_raining_at(at), l.inhabited(at), below)
        });
        if !wet {
            return None;
        }
        let w = self.world_info();
        let hard = crate::mob_world::effective_difficulty(w.dim, w.day_time, inhabited);
        let mobs = w.rules.is_none_or(|r| r.spawn_mobs);
        let roll = magnetite_entity::entity_rng().next_double();
        let trap = crate::mob_world::trap_roll(mobs, hard, roll, below);
        let [x, y, z] = at.map(f64::from);
        Some(([x + 0.5, y, z + 0.5], trap))
    }

    // The rod or the living thing under the sky that a storm strikes near a block.
    fn lightning_target(&mut self, pos: Pos) -> Option<Pos> {
        self.ensure_chunk(crate::dimension::chunk_of(pos));
        let top = self.with_level(|l| l.motion_blocking_y(pos[0], pos[2]));
        let center = [pos[0], top, pos[2]];
        if let Some(rod) = self.lightning_rod(center) {
            return Some(rod);
        }
        let max_y = magnetite_data::dims::y_range(self.dims.active).1;
        let lo = [
            center[0] as f64 - 3.0,
            center[1] as f64 - 3.0,
            center[2] as f64 - 3.0,
        ];
        let hi = [
            center[0] as f64 + 4.0,
            max_y as f64 + 5.0,
            center[2] as f64 + 4.0,
        ];
        let mut hits = Vec::new();
        for id in self.entities.ids() {
            let Some(e) = self.entities.get(id) else {
                continue;
            };
            let living = magnetite_entity::is_living_kind(e.kind.id);
            let here = e.dim == self.dims.active && e.is_alive();
            if !here || !living || crate::survival::is_spectator(e) {
                continue;
            }
            let b = e.bbox();
            let inside = b.max.x > lo[0]
                && b.min.x < hi[0]
                && b.max.y > lo[1]
                && b.min.y < hi[1]
                && b.max.z > lo[2]
                && b.min.z < hi[2];
            let at = [
                e.pos.x.floor() as i32,
                e.pos.y.floor() as i32,
                e.pos.z.floor() as i32,
            ];
            if inside {
                hits.push(at);
            }
        }
        hits.retain(|&at| self.with_level(|l| l.sky_light(at)) >= 15);
        if !hits.is_empty() {
            let i = magnetite_entity::entity_rng().next_int(hits.len() as i32) as usize;
            return Some(hits[i]);
        }
        None
    }

    // A game event of a plugin.
    fn plugin_game_event(
        &mut self,
        event: magnetite_entity::gameevent::GameEvent,
        pos: [f64; 3],
        source: Option<i32>,
    ) {
        use magnetite_entity::gameevent::{Emission, Source};
        self.queue_game_event(Emission::new(event, pos).by(source.map(Source::by_id)));
    }

    // Adds or removes a forced chunk like the forceload command.
    fn set_forced(&mut self, dim: u8, at: [i32; 2], on: bool) {
        let active = self.dims.active == dim;
        let Some(x) = self.dims.extra_mut(dim) else {
            return;
        };
        if on {
            x.forced.insert(at);
        } else {
            x.forced.remove(&at);
        }
        if active {
            self.world.cmd.forceloaded = self.dims.cur.forced.clone();
            self.world.cmd.dirty = true;
        }
    }

    // True when something but a plugin request keeps a chunk loaded.
    fn chunk_held(&self, at: ChunkPos) -> bool {
        let view = crate::host_world_queries::view_of(self.dims.active, self.config.view_distance);
        let vd = crate::view::chunk_reach(view) + 1;
        let x = &self.dims.cur;
        x.left.holds(at)
            || x.forced.contains(&[at.x, at.z])
            || x.pearl_tickets.keys().any(|c| c.distance(at) <= 2)
            || x.plugin_tickets.keys().any(|c| c.distance(at) <= 2)
            || self.world_views().any(|(id, _)| {
                self.entities.published(*id).is_some_and(|p| {
                    let s = p.read();
                    ChunkPos::new(s.chunk_x, s.chunk_z).distance(at) <= vd
                })
            })
    }

    // Unloads a chunk nothing else holds.
    fn plugin_unload(&mut self, dim: u8, at: ChunkPos, save: bool) -> bool {
        self.with_dim(dim, |g| {
            if !g.chunks.contains_key(&at) {
                return true;
            }
            g.dims.cur.left.let_go(at);
            if g.chunk_held(at) {
                return false;
            }
            g.drop_chunk(at, save);
            let gone = !g.chunks.contains_key(&at);
            g.mirror_loaded(dim, at, !gone);
            gone
        })
        .unwrap_or(false)
    }

    // Other threads read the loaded chunks from a mirror.
    fn mirror_loaded(&self, dim: u8, at: ChunkPos, loaded: bool) {
        let key = crate::plugins::chunk_key(at);
        let mut worlds = self.host.loaded.write();
        let mirror = worlds.entry(dim).or_default();
        if mirror.contains(&key) == loaded {
            return;
        }
        let mut keys = mirror.as_ref().clone();
        if loaded {
            keys.push(key);
        } else {
            keys.retain(|k| *k != key);
        }
        *mirror = std::sync::Arc::new(keys);
    }

    // Loads a chunk now.
    fn plugin_load(&mut self, dim: u8, at: ChunkPos, flags: i32) -> bool {
        self.with_dim(dim, |g| {
            let mut loaded = g.chunks.contains_key(&at);
            if !loaded && (flags & load::GENERATE != 0 || g.store.chunks.exists(at)) {
                g.ensure_chunk(at);
                loaded = g.chunks.contains_key(&at);
                g.mirror_loaded(dim, at, loaded);
            }
            if loaded && flags & load::KEEP != 0 {
                g.dims.cur.left.ask(at, g.tick);
            }
            loaded
        })
        .unwrap_or(false)
    }

    // Changes the saved fields of a chunk.
    fn with_chunk_meta(
        &mut self,
        dim: u8,
        at: ChunkPos,
        f: impl FnOnce(&mut magnetite_world::ChunkMeta),
    ) {
        self.with_dim(dim, |g| {
            g.ensure_chunk(at);
            if let Some(c) = g.chunks.get_mut(&at) {
                let chunk = c.inner_mut();
                f(&mut chunk.meta);
                chunk.unsaved = true;
            }
        });
    }

    // Sends a loaded chunk again to the players who see it.
    fn resend_to_viewers(&mut self, dim: u8, at: ChunkPos) -> bool {
        let loaded = self.with_dim(dim, |g| g.chunks.contains_key(&at));
        if loaded != Some(true) {
            return false;
        }
        for v in self.views.values_mut().filter(|v| v.dim == dim) {
            v.resend_chunk(at);
        }
        true
    }

    // Counts the block entities of a world and those that tick.
    fn count_tiles(&mut self, dim: u8) -> [i32; 2] {
        let count = |g: &mut Game| {
            let mut n = [0, 0];
            for at in g.chunks.keys().copied().collect::<Vec<_>>() {
                let Some(c) = g.chunks.get_mut(&at) else {
                    continue;
                };
                for tile in c.inner_mut().block_entities.values() {
                    n[0] += 1;
                    let ticks = TICKING_BLOCK_ENTITIES.contains(&tile.kind.as_str());
                    n[1] += i32::from(ticks);
                }
            }
            n
        };
        self.with_dim(dim, count).unwrap_or_default()
    }

    // Load level of a chunk.
    fn load_level(&mut self, dim: u8, at: ChunkPos) -> i32 {
        self.with_dim(dim, |g| {
            if !g.chunks.contains_key(&at) {
                0
            } else if g.sim_set.contains(&at) {
                3
            } else {
                1
            }
        })
        .unwrap_or(0)
    }

    /// Decides by the rules whether the active world makes monsters. Only some changes ask again.
    pub(crate) fn renew_monsters(&self) {
        use magnetite_command::rules::id as rule;
        let rules = &self.world.cmd.rules;
        let monsters = rules.bool(rule::SPAWN_MOBS) && rules.bool(rule::SPAWN_MONSTERS);
        let mut ops = self.host.ops.lock();
        let s = ops.level.spawn.entry(self.dims.active).or_default();
        s.flags = Some(s.flags.unwrap_or(3) & 2 | i32::from(monsters));
        self.mob_spawn.plugin.take(s);
    }

    // Hands the spawn settings plugins set to the natural spawning of each loaded world.
    fn apply_spawn_settings(&mut self) {
        let all: Vec<(u8, SpawnSettings)> = self
            .host
            .ops
            .lock()
            .level
            .spawn
            .iter()
            .map(|(d, s)| (*d, *s))
            .collect();
        for (dim, s) in all {
            if dim == self.dims.active {
                self.mob_spawn.plugin.take(&s);
            } else if let Some(state) = self.dims.waiting_spawn(dim) {
                state.plugin.take(&s);
            }
        }
    }

    // Lands one field of a clock a plugin wrote.
    fn plugin_clock(&mut self, dim: u8, clock: usize, field: i32, value: i64) {
        self.change_clock(dim, clock, |c| {
            let _ = write_clock(c, field, value);
        });
        self.publish_world();
        self.publish_skies();
    }

    // Sets hardcore. The vanilla worlds share the level data.
    fn set_hardcore(&mut self, dim: u8, on: bool) {
        let vanilla = dim <= 2;
        if vanilla {
            self.config.hardcore = on;
            self.store.set_saved_hardcore(on);
        }
        for d in 0..=u8::MAX {
            if ((vanilla && d <= 2) || d == dim)
                && let Some(def) = self.worlds.get_mut(d)
            {
                def.hardcore = on;
            }
        }
        self.worlds.generation += 1;
    }

    /// Runs the changes plugins queued outside the main window.
    pub(crate) fn apply_level_ops(&mut self) {
        let work = std::mem::take(&mut self.host.ops.lock().level.work);
        for job in work {
            match job {
                Work::Block {
                    dim,
                    pos,
                    kind,
                    face,
                } => {
                    self.with_dim(dim, |g| g.block_act(pos, kind, face));
                }
                Work::Tile(dim, call) => self.run_queued_tile(dim, &call),
                Work::Explode { dim, ex, spare } => {
                    self.with_dim(dim, |g| g.explode_checked(ex, None, spare));
                }
                Work::GameEvent {
                    dim,
                    event,
                    pos,
                    source,
                } => {
                    self.with_dim(dim, |g| g.plugin_game_event(event, pos, source));
                }
                Work::Forced { dim, at, on } => self.set_forced(dim, at, on),
                Work::Tickets(dim) => {
                    let all = self
                        .host
                        .ops
                        .lock()
                        .level
                        .tickets
                        .get(&dim)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(x) = self.dims.extra_mut(dim) {
                        x.plugin_tickets = all;
                    }
                }
                Work::Unload { dim, at, save } => {
                    self.plugin_unload(dim, at, save);
                }
                Work::Inhabited { dim, at, time } => {
                    self.with_chunk_meta(dim, at, |m| m.inhabited_time = time);
                }
                Work::Values { dim, at, data } => {
                    self.with_chunk_meta(dim, at, |m| m.plugin_values = data);
                }
                Work::Save(flush) => {
                    self.save_everything(flush);
                }
                Work::Hardcore(dim, on) => self.set_hardcore(dim, on),
                Work::WeatherTime(dim, field, ticks) => {
                    self.set_weather_time(dim, field, ticks);
                }
                Work::Clock(dim, clock, field, value) => {
                    self.plugin_clock(dim, clock, field, value);
                }
            }
        }
        if self.tick.is_multiple_of(100) {
            self.apply_spawn_settings();
        }
    }

    /// Publishes the forced chunks of the loaded worlds for reads without the game.
    pub(crate) fn publish_level(&self) {
        let of = |d: &u8| (*d, self.world.sky_of(crate::dimension::name(*d)));
        self.host.ops.lock().level.skies = self.worlds.defs.keys().map(of).collect();
        if !self.tick.is_multiple_of(20) && !self.world.cmd.dirty {
            return;
        }
        let mut forced = HashMap::new();
        for d in self.worlds.defs.keys().copied() {
            if let Some(x) = self.dims.extra(d)
                && !x.forced.is_empty()
            {
                forced.insert(d, x.forced.clone());
            }
        }
        let mut ops = self.host.ops.lock();
        ops.level.forced = forced;
        let known: HashSet<u8> = self.worlds.defs.keys().copied().collect();
        ops.level.tickets.retain(|d, _| known.contains(d));
        ops.level.spawn.retain(|d, _| known.contains(d));
    }
}

#[cfg(test)]
#[path = "host_level_tests.rs"]
mod tests;
