// Block behaviour on the game world.

use crate::environment::Moment;
use crate::game::{Game, GameEntity};
use crate::spawning::mob_spawner;
use magnetite_block::items::egg::UNFINISHED;
use magnetite_block::{BeesOut, Dir, Level, Pos, TrialMob};
use magnetite_data::blocks::default_state;
use magnetite_entity::Gone;
use magnetite_entity::Trust;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::{Aabb, Edges, RECORDS, Rng, Vec3, Way, mth, new_item, sound_packet};
use magnetite_lattice::{ChunkMap, TileLease};
use magnetite_light::BlockChange;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    BlockEntityData, BlockEvent, BlockUpdate, LevelEvent, SectionBlockChange, SectionBlocksUpdate,
};
use magnetite_protocol::types::{BlockPos, ItemStack};
use magnetite_world::{BlockEntity, Chunk, ChunkPos, ScheduledTick};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// The level event of an end portal that opens.
const PORTAL_OPENS: i32 = 1038;

/// Game rule values block code reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockRules {
    pub water_source_conversion: bool,
    pub lava_source_conversion: bool,
    /// Fire spread radius around players.
    pub fire_spread_radius: i32,
    /// Most snow layers rain piles up.
    pub max_snow_height: i32,
    /// Vines spread.
    pub spread_vines: bool,
    /// Mobs and entities may change blocks.
    pub mob_griefing: bool,
    /// Entities drop items.
    pub entity_drops: bool,
    /// Mobs drop loot and experience.
    pub mob_drops: bool,
    /// Players may not move too fast.
    pub movement_check: bool,
    /// Gliding players may not move too fast either.
    pub elytra_check: bool,
    /// How many entities may touch before they get hurt.
    pub max_cramming: i32,
    /// Nether portals take players at once.
    pub quick_portals: bool,
    /// Angry neutral mobs go for every player.
    pub universal_anger: bool,
    /// Blocks drop items.
    pub block_drops: bool,
    /// Tnt may be primed and explode.
    pub tnt_explodes: bool,
    /// Mobs spawn.
    pub spawn_mobs: bool,
    /// Monsters spawn.
    pub spawn_monsters: bool,
    pub spawner_blocks_work: bool,
    /// Commands tell their source.
    pub send_command_feedback: bool,
    /// Difficulty id.
    pub difficulty: i32,
}

impl BlockRules {
    fn get(&self, name: &str) -> Option<i32> {
        Some(match name {
            "water_source_conversion" => self.water_source_conversion as i32,
            "lava_source_conversion" => self.lava_source_conversion as i32,
            "fire_spread_radius_around_player" => self.fire_spread_radius,
            "max_snow_accumulation_height" => self.max_snow_height,
            "spread_vines" => self.spread_vines as i32,
            "mob_griefing" => self.mob_griefing as i32,
            "entity_drops" => self.entity_drops as i32,
            "mob_drops" => self.mob_drops as i32,
            "universal_anger" => self.universal_anger as i32,
            "block_drops" => self.block_drops as i32,
            "tnt_explodes" => self.tnt_explodes as i32,
            "spawn_mobs" => self.spawn_mobs as i32,
            "spawn_monsters" => self.spawn_monsters as i32,
            "spawner_blocks_work" => self.spawner_blocks_work as i32,
            "send_command_feedback" => self.send_command_feedback as i32,
            "difficulty" => self.difficulty,
            _ => return None,
        })
    }
}

/// World facts block code reads during a tick.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WorldInfo {
    /// Game rules.
    pub rules: Option<BlockRules>,
    /// Game time in ticks.
    pub game_time: i64,
    /// Rain falls.
    pub raining: bool,
    /// Thunder.
    pub thundering: bool,
    /// Rain and thunder levels from zero to one.
    pub storm: [f32; 2],
    /// Sky light lost to night and weather.
    pub sky_darken: i32,
    /// Random ticks per section per tick.
    pub random_tick_speed: i32,
    /// Sun angle in radians.
    pub sun_angle: f32,
    /// Spawn protection radius in blocks.
    pub spawn_protection: i32,
    /// World spawn block x and z.
    pub spawn_xz: [i32; 2],
    /// World border center x and z.
    pub border_center: [f64; 2],
    /// World border side length.
    pub border_size: f64,
    /// Dimension index.
    pub dim: u8,
    /// Day time of the overworld clock.
    pub day_time: i64,
    /// Running raids by center.
    pub raids: [Option<([i32; 3], magnetite_entity::RaidFacts)>; 8],
    /// Seed of the world.
    pub seed: i64,
    /// Sea level of the world.
    pub sea: i32,
    /// Survival players may fly.
    pub allow_flight: bool,
    /// Neighbor updates one chain may run.
    pub neighbor_update_limit: Option<i32>,
    /// An operator subscribed to neighbor update debug events.
    pub debug_neighbors: bool,
}

impl WorldInfo {
    /// What environment attributes see of the sky.
    pub(crate) fn moment(&self) -> Moment {
        let [rain, thunder] = self.storm;
        let sky = crate::dimension::has_weather(self.dim);
        Moment {
            ticks: self.day_time,
            weather: sky.then_some((rain, thunder * rain)),
        }
    }

    /// True when a block is outside the world border.
    pub fn outside_border(&self, pos: [i32; 3]) -> bool {
        self.edges().is_some_and(|e| !e.holds_block(pos[0], pos[2]))
    }

    /// True when a point lies in a block outside the world border.
    pub fn beyond_border(&self, at: Vec3) -> bool {
        self.outside_border(at.to_array().map(mth::floor))
    }

    /// The sides of the world border.
    pub fn edges(&self) -> Option<Edges> {
        Edges::around(self.border_center, self.border_size)
    }
}

/// Block side effects one tile produced.
#[derive(Default)]
pub(crate) struct BlockOut {
    /// Written blocks for light and client updates.
    pub changes: Vec<BlockChange>,
    /// Block entities whose client data may have changed.
    pub block_entities: Vec<Pos>,
    /// Level events like break particles.
    pub level_events: Vec<(i32, Pos, i32)>,
    /// Block events like chest lids.
    pub block_events: Vec<(Pos, u32, u8, u8)>,
    /// Sounds by name.
    pub sounds: Vec<([f64; 3], String, f32, f32)>,
    /// Sounds for everyone but the player id.
    pub sounds_except: Vec<([f64; 3], String, f32, f32, i32)>,
    /// Level events for everyone but the player id.
    pub events_except: Vec<(i32, Pos, i32, i32)>,
    /// Item drops.
    pub items: Vec<([f64; 3], ItemStack)>,
    /// Other entities by type with saved data and the id reserved for them.
    pub entities: Vec<(String, [f64; 3], Compound, i32)>,
    /// Entities plugins let spawn.
    pub fresh: Vec<Fresh>,
    /// Experience that becomes orbs.
    pub awards: Vec<magnetite_entity::Award>,
    /// Custom statistics of players.
    pub stats: Vec<(i32, &'static str)>,
    /// Features to place with the whole world.
    pub features: Vec<(String, Pos, magnetite_block::plugin::Grower)>,
    /// Bone meal uses that placed features.
    pub fertilized: Vec<(
        Pos,
        magnetite_block::plugin::Grower,
        magnetite_block::Fertilize,
    )>,
    /// Item entity stack changes.
    pub item_edits: Vec<(i32, Option<ItemStack>)>,
    /// Item lists to write into container entities.
    pub container_edits: Vec<(i32, Vec<ItemStack>)>,
    /// Container entities whose loot a hopper asked for.
    pub container_unpacks: Vec<i32>,
    /// Piston steps that move entities.
    pub pushes: Vec<magnetite_block::PistonPush>,
    /// Dispenser uses on entities by id with the item.
    pub entity_uses: Vec<crate::dispense_entity::EntityAct>,
    /// Block explosions by center, power, fire, damage type, water shielded cell and lost block.
    pub explosions: Vec<BlockExplosion>,
    /// Hives whose bees leave.
    pub bee_releases: Vec<(Pos, BeesOut)>,
    /// Advancement triggers for a player or the players in an area.
    pub triggers: Vec<BlockTrigger>,
    /// Wither skulls that were placed.
    pub skulls: Vec<Pos>,
    /// Players whose bad omen a trial spawner turned into trial omen.
    pub omens: Vec<i32>,
    /// Entities block code discarded.
    pub discards: Vec<(i32, Gone)>,
    /// What comes along with mobs this stage spawned.
    pub along: Vec<magnetite_entity::Effect>,
    /// Sounds for the music slider.
    pub records: Vec<([f64; 3], String, f32, f32)>,
    /// Mobs that drop the gear they keep on death before a discard.
    pub preserved_drops: Vec<i32>,
    /// Creakings of broken hearts with the player to blame and whether a blast did it.
    pub twitches: Vec<(i32, Option<i32>, bool)>,
    /// Game events, particles and sculk work.
    pub vibes: crate::gameevents::BlockVibes,
    /// Command block work for the main thread.
    pub command_blocks: Vec<crate::command_blocks::Work>,
    /// Commands of clicked signs with the player and the sign.
    pub sign_commands: Vec<(i32, Pos, String)>,
    /// Block entities whose texts need filling in with who changed them.
    pub texts: Vec<(Pos, Option<i32>)>,
    /// Structure, jigsaw and test block work and their packets.
    pub master: Vec<crate::gm_blocks::Work>,
    /// Positions neighbor updates touched while an operator watches them.
    pub neighbor_updates: Vec<Pos>,
}

/// A block explosion by center, power, fire, damage type and a water shielded cell.
pub(crate) type BlockExplosion = ([f64; 3], f32, bool, &'static str, Option<Pos>, (Pos, u32));

/// One advancement trigger a block asked for.
pub(crate) type BlockTrigger = (
    magnetite_block::Audience,
    &'static str,
    Vec<(&'static str, magnetite_entity::TArg)>,
);

impl BlockOut {
    /// True when nothing was produced.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
            && self.block_entities.is_empty()
            && self.level_events.is_empty()
            && self.block_events.is_empty()
            && self.sounds.is_empty()
            && self.sounds_except.is_empty()
            && self.events_except.is_empty()
            && self.items.is_empty()
            && self.entities.is_empty()
            && self.features.is_empty()
            && self.fertilized.is_empty()
            && self.item_edits.is_empty()
            && self.container_edits.is_empty()
            && self.container_unpacks.is_empty()
            && self.pushes.is_empty()
            && self.entity_uses.is_empty()
            && self.explosions.is_empty()
            && self.bee_releases.is_empty()
            && self.awards.is_empty()
            && self.stats.is_empty()
            && self.triggers.is_empty()
            && self.skulls.is_empty()
            && self.omens.is_empty()
            && self.neighbor_updates.is_empty()
            && self.discards.is_empty()
            && self.along.is_empty()
            && self.records.is_empty()
            && self.preserved_drops.is_empty()
            && self.twitches.is_empty()
            && self.vibes.is_empty()
            && self.command_blocks.is_empty()
            && self.sign_commands.is_empty()
            && self.texts.is_empty()
            && self.master.is_empty()
    }
}

/// Chunks block code may touch.
pub(crate) trait ChunkAccess {
    /// Shared chunk.
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk>;
    /// Exclusive chunk.
    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk>;
}

impl ChunkAccess for TileLease<'_> {
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        TileLease::chunk(self, pos).ok().flatten()
    }

    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        TileLease::chunk_mut(self, pos).ok().flatten()
    }
}

impl ChunkAccess for ChunkMap {
    fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        // Safe because the whole map is borrowed.
        self.get(&pos).map(|c| unsafe { c.get() })
    }

    fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.get_mut(&pos).map(|c| c.inner_mut())
    }
}

fn barrier() -> u32 {
    static S: OnceLock<u32> = OnceLock::new();
    *S.get_or_init(|| default_state("barrier").expect("barrier block"))
}

/// True when rain falls on a block.
pub(crate) fn rain_falls<A: ChunkAccess>(chunks: &A, raining: bool, pos: Pos, sea: i32) -> bool {
    // Open sky.
    let Some(c) = chunks.chunk(chunk_of(pos)) else {
        return false;
    };
    let (x, z) = ((pos[0] & 15) as usize, (pos[2] & 15) as usize);
    if !raining || c.light.sky_at(x, pos[1], z) != 15 {
        return false;
    }
    let mut y = pos[1].max(c.min_y());
    while let Some(si) = c.section_index(y) {
        if c.sections[si].is_empty() {
            y = c.section_y(si) + 16;
            continue;
        }
        let s = c.block(x, y, z);
        if magnetite_data::blocks::is_solid(s)
            || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
        {
            return false;
        }
        y += 1;
    }
    crate::world_tick::biome_at(chunks, pos)
        .is_none_or(|b| b.has_precipitation && b.warm_enough_to_rain(pos[0], pos[1], pos[2], sea))
}

fn chunk_of(pos: Pos) -> ChunkPos {
    ChunkPos::new(pos[0] >> 4, pos[2] >> 4)
}

fn in_height(dim: u8, y: i32) -> bool {
    crate::dimension::in_build_height(dim, y)
}

// An entity as a block that tracks it sees it.
fn tracked(e: &crate::game::GameEntity) -> magnetite_block::TrackedEntity {
    magnetite_block::TrackedEntity {
        id: e.id,
        kind: e.kind.name.to_owned(),
        pos: [e.pos.x, e.pos.y, e.pos.z],
        alive: e.is_alive(),
        persistent: e.mob().is_some_and(|m| m.x.persistent),
    }
}

/// The game world as block behaviour sees it.
pub(crate) struct GameLevel<'a, A: ChunkAccess> {
    chunks: &'a mut A,
    info: WorldInfo,
    rng: Rng,
    sub: i64,
    entities: Option<&'a magnetite_entity::Store<crate::game::GameEntity>>,
    spawn: Option<&'a crate::spawning::SpawnState>,
    maps: Option<&'a crate::maps::Maps>,
    // The player whose action runs on this level.
    acting: Option<magnetite_entity::loot::KillerGear>,
    due: std::collections::HashSet<(Pos, u32)>,
    // True while block ticks and block events run.
    ticking: bool,
    // An open shulker box and its closed end.
    lid: Option<(Pos, Dir)>,
    /// Side effects for the commit phase.
    pub out: &'a mut BlockOut,
}

impl<'a, A: ChunkAccess> GameLevel<'a, A> {
    /// Ticks players spent in the chunk of a block.
    pub(crate) fn inhabited(&self, pos: Pos) -> i64 {
        self.chunks
            .chunk(chunk_of(pos))
            .map_or(0, |c| c.meta.inhabited_time)
    }

    /// Level over some chunks with a random seed.
    pub fn new(chunks: &'a mut A, info: WorldInfo, seed: u64, out: &'a mut BlockOut) -> Self {
        Self {
            chunks,
            info,
            rng: Rng::new(seed ^ (info.game_time as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)),
            sub: info.game_time << 20,
            entities: None,
            spawn: None,
            maps: None,
            acting: None,
            due: Default::default(),
            ticking: false,
            lid: None,
            out,
        }
    }

    /// Shows a shulker box as open with its closed end at a side.
    pub fn open_lid(&mut self, pos: Pos, end: Dir) {
        self.lid = Some((pos, end));
    }

    /// Lets block code see entities.
    pub fn with_entities(
        mut self,
        store: &'a magnetite_entity::Store<crate::game::GameEntity>,
    ) -> Self {
        self.entities = Some(store);
        self
    }

    /// Lets loot read the entity whose action runs on this level.
    pub(crate) fn acting_for(self, e: &crate::game::GameEntity) -> Self {
        self.with_acting(crate::cmd_host::killer_gear(e))
    }

    /// Same as acting_for with an entity already copied out.
    pub(crate) fn with_acting(mut self, who: magnetite_entity::loot::KillerGear) -> Self {
        self.acting = Some(who);
        self
    }

    /// Lets block code finish crafted maps.
    pub fn with_maps(mut self, maps: &'a crate::maps::Maps) -> Self {
        self.maps = Some(maps);
        self
    }

    /// Lets block code ask whether players are near enough for spawning.
    pub fn with_spawn(mut self, spawn: &'a crate::spawning::SpawnState) -> Self {
        self.spawn = Some(spawn);
        self
    }

    /// Says whether block ticks and block events run on this level.
    pub fn set_ticking(&mut self, ticking: bool) {
        self.ticking = ticking;
    }

    /// Ticks due this tick that have not run yet.
    pub fn set_due(&mut self, due: impl Iterator<Item = (Pos, u32)>) {
        self.due = due.collect();
    }

    /// Marks a due tick as run.
    pub fn ran(&mut self, pos: Pos, kind: u32) {
        self.due.remove(&(pos, kind));
    }

    // Entity ids listed in the chunks around a box.
    // The first entity in a cell a dispenser may use an item on.
    fn pick_entity(
        &self,
        pos: Pos,
        item: &ItemStack,
        how: magnetite_block::EntityUse,
        taken: &[i32],
    ) -> Option<i32> {
        let store = self.entities?;
        let min = pos.map(f64::from);
        let max = min.map(|v| v + 1.0);
        let ids = self.entity_ids(min, max);
        let near = if how == magnetite_block::EntityUse::Shear {
            self.entity_ids(min.map(|v| v - 16.0), max.map(|v| v + 16.0))
        } else {
            Vec::new()
        };
        crate::dispense_entity::pick(store, &ids, &near, pos, item, how, taken)
    }

    // What a dispenser shears off an entity. None when plugins refuse.
    fn dispenser_shears(
        &mut self,
        from: Pos,
        id: i32,
        tool: &ItemStack,
        how: magnetite_block::EntityUse,
    ) -> Option<Vec<ItemStack>> {
        if how != magnetite_block::EntityUse::Shear {
            return Some(Vec::new());
        }
        // Safe because entities do not change while block code runs.
        let e = unsafe { self.entities?.get_shared(id) }?;
        let near = {
            let (min, max) = (e.pos.to_array(), e.pos.to_array());
            self.entity_ids(min.map(|v| v - 16.0), max.map(|v| v + 16.0))
        };
        let store = self.entities?;
        if crate::dispense_entity::leash_links(store, &near, e)
            || !crate::dispense_entity::ready_for_shearing(e)
        {
            return Some(Vec::new());
        }
        let mut rng = magnetite_entity::Rng::new(self.rng.next_long() as u64);
        let drops = crate::dispense_entity::shear_drops(e, tool, &mut rng);
        magnetite_block::asks::dispenser_shear(from, id, tool, drops)
    }

    fn entity_ids(&self, min: [f64; 3], max: [f64; 3]) -> Vec<i32> {
        let mut out = Vec::new();
        let (x0, x1) = (
            ((min[0] - 2.0).floor() as i32) >> 4,
            ((max[0] + 2.0).floor() as i32) >> 4,
        );
        let (z0, z1) = (
            ((min[2] - 2.0).floor() as i32) >> 4,
            ((max[2] + 2.0).floor() as i32) >> 4,
        );
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                if let Some(c) = self.chunks.chunk(ChunkPos::new(cx, cz)) {
                    out.extend_from_slice(&c.entities);
                }
            }
        }
        out
    }

    /// The chunks behind this level.
    pub fn chunks(&mut self) -> &mut A {
        self.chunks
    }

    /// A loaded chunk for reading.
    pub fn chunk_ref(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.chunk(pos)
    }

    /// The entities block code may read.
    pub fn store(&self) -> Option<&'a magnetite_entity::Store<crate::game::GameEntity>> {
        self.entities
    }

    /// The world of the level.
    pub fn dim(&self) -> u8 {
        self.info.dim
    }

    fn schedule(&mut self, pos: Pos, kind: u32, delay: i32, priority: i8, fluid: bool) {
        let due = self.info.game_time + delay.max(0) as i64;
        let sub = self.sub;
        self.sub += 1;
        let Some(c) = self.chunks.chunk_mut(chunk_of(pos)) else {
            return;
        };
        let list = if fluid {
            &mut c.fluid_ticks
        } else {
            &mut c.block_ticks
        };
        if list.iter().any(|t| t.pos == pos && t.kind == kind) {
            return;
        }
        list.push(ScheduledTick {
            pos,
            kind,
            due,
            priority,
            sub,
        });
        c.unsaved = true;
    }
}

impl<A: ChunkAccess> Level for GameLevel<'_, A> {
    fn block(&self, pos: Pos) -> u32 {
        if !in_height(self.info.dim, pos[1]) {
            return 0;
        }
        match self.chunks.chunk(chunk_of(pos)) {
            Some(c) => c.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize),
            None => barrier(),
        }
    }

    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        if !in_height(self.info.dim, pos[1]) {
            return None;
        }
        let c = self.chunks.chunk_mut(chunk_of(pos))?;
        let si = c.section_index(pos[1])?;
        let section_was_empty = c.sections[si].is_empty();
        let old = c.set_block(
            (pos[0] & 15) as usize,
            pos[1],
            (pos[2] & 15) as usize,
            state,
        );
        if old != state {
            self.out.changes.push(BlockChange {
                pos,
                old,
                section_was_empty,
            });
        }
        Some(old)
    }

    fn is_loaded(&self, pos: Pos) -> bool {
        in_height(self.info.dim, pos[1]) && self.chunks.chunk(chunk_of(pos)).is_some()
    }

    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.chunks
            .chunk(chunk_of(pos))?
            .block_entity(pos[0] & 15, pos[1], pos[2] & 15)
    }

    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.out.block_entities.push(pos);
        self.chunks
            .chunk_mut(chunk_of(pos))?
            .block_entity_mut(pos[0] & 15, pos[1], pos[2] & 15)
    }

    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        if let Some(c) = self.chunks.chunk_mut(chunk_of(pos)) {
            c.set_block_entity(pos[0] & 15, pos[1], pos[2] & 15, be);
            self.out.block_entities.push(pos);
        }
    }

    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        crate::containers::drop_lid(self.dimension(), pos);
        self.chunks
            .chunk_mut(chunk_of(pos))?
            .remove_block_entity(pos[0] & 15, pos[1], pos[2] & 15)
    }

    fn game_time(&self) -> i64 {
        self.info.game_time
    }

    fn max_chained_neighbor_updates(&self) -> i32 {
        self.info.neighbor_update_limit.unwrap_or(1_000_000)
    }

    fn watches_neighbor_updates(&self) -> bool {
        self.info.debug_neighbors
    }

    fn neighbor_update_seen(&mut self, pos: Pos) {
        self.out.neighbor_updates.push(pos);
    }

    fn neighbor_chain_cut(&mut self, p: magnetite_block::Pos) {
        tracing::error!(
            "Too many chained neighbor updates. Skipping the rest. First skipped position: {}, {}, {}",
            p[0],
            p[1],
            p[2]
        );
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.rng.next_int(bound.max(1))
    }

    fn next_float(&mut self) -> f32 {
        self.rng.next_float()
    }

    fn next_double(&mut self) -> f64 {
        self.rng.next_double()
    }

    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.schedule(pos, block, delay, priority, false);
    }

    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.schedule(pos, fluid, delay, 0, true);
    }

    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.chunks.chunk(chunk_of(pos)).is_some_and(|c| {
            c.block_ticks
                .iter()
                .any(|t| t.pos == pos && t.kind == block)
        })
    }

    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.out.level_events.push((event, pos, data));
    }

    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.out.block_events.push((pos, block, b0, b1));
    }

    fn sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.out.sounds.push((pos, sound.to_owned(), volume, pitch));
    }

    fn sound_by(&mut self, by: Option<i32>, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        match by {
            Some(id) => {
                let heard = (pos, sound.to_owned(), volume, pitch, id);
                self.out.sounds_except.push(heard);
            }
            None => self.sound(pos, sound, volume, pitch),
        }
    }

    fn record_sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.out
            .records
            .push((pos, sound.to_owned(), volume, pitch));
    }

    fn finish_map(&mut self, item: &mut ItemStack) {
        if let Some(maps) = self.maps {
            crate::maps::post_process(maps, item);
        }
    }

    fn cart_success(&self, id: i32) -> i32 {
        // Safe because entities do not change while block code runs.
        let cart = self.entities.and_then(|s| unsafe { s.get_shared(id) });
        cart.map_or(0, crate::command_blocks::cart_success)
    }

    fn level_event_by(&mut self, by: Option<i32>, event: i32, pos: Pos, data: i32) {
        match by {
            Some(id) => self.out.events_except.push((event, pos, data, id)),
            None => self.level_event(event, pos, data),
        }
    }

    fn game_event(&mut self, e: magnetite_entity::gameevent::Emission) {
        self.out.vibes.events.push(e);
    }

    fn particles(
        &mut self,
        particle: magnetite_protocol::types::Particle,
        pos: [f64; 3],
        count: i32,
        spread: [f32; 3],
        speed: f32,
    ) {
        self.out
            .vibes
            .particles
            .push((particle, pos, count, spread, speed));
    }

    fn block_entity_quiet(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.chunks
            .chunk_mut(chunk_of(pos))?
            .block_entity_mut(pos[0] & 15, pos[1], pos[2] & 15)
    }

    fn sculk(&mut self, call: magnetite_block::sculk::SculkCall) {
        self.out.vibes.sculk.push(call);
    }

    fn master(&mut self, call: magnetite_block::blocks::MasterCall) {
        self.out.master.push(crate::gm_blocks::Work::Block(call));
    }

    fn push_entities_up(&mut self, pos: Pos, old: u32, new: u32) {
        self.out.vibes.lifts.push((pos, old, new));
    }

    fn run_command_block(&mut self, pos: Pos) {
        self.out
            .command_blocks
            .push(crate::command_blocks::Work::Tick(pos));
    }

    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.out.items.push((pos, item));
    }

    fn in_border(&self, pos: Pos) -> bool {
        !self.info.outside_border(pos)
    }

    fn plugin_event(&mut self, kind: u16, pos: Pos, other: Pos) -> bool {
        crate::plugin_events::block_event(self.info.dim, kind, pos, other)
    }

    fn plugin_move_item(
        &mut self,
        from: magnetite_block::asks::Holder,
        to: magnetite_block::asks::Holder,
        by_source: bool,
        item: &ItemStack,
    ) -> Option<ItemStack> {
        crate::plugin_events::move_item(self.info.dim, from, to, by_source, item)
    }

    fn plugin_piston(&mut self, piston: Pos, dir: Dir, extending: bool, moved: &[Pos]) -> bool {
        crate::plugin_events::piston(self.info.dim, piston, dir, extending, moved)
    }

    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.out.entities.push((kind.to_owned(), pos, data, 0));
    }

    fn texts_changed(&mut self, pos: Pos, by: Option<i32>) {
        self.out.texts.push((pos, by));
    }

    fn award_xp(&mut self, award: magnetite_entity::Award) {
        if award.amount > 0 {
            self.out.awards.push(award);
        }
    }

    fn trial_spot(&mut self, kind: &str, block: Pos) -> bool {
        let Some(spawn) = self.spawn else {
            return true;
        };
        let known = mob_spawner::facts(&self.info, spawn);
        mob_spawner::trial_spot(self, known, kind, block)
    }

    fn spawn_trial_mob(&mut self, mob: TrialMob<'_>) -> Option<i32> {
        let known = mob_spawner::facts(&self.info, self.spawn?);
        let (e, along) = mob_spawner::trial_mob(self, known, mob)?;
        // The spawn event fires now.
        let e = crate::spawn_hooks::ask(e, self.info.dim)?;
        let id = e.id;
        self.out.fresh.push(e);
        self.out.along.extend(along);
        Some(id)
    }

    fn spawn_mob(&mut self, kind: &str, at: [f64; 3], reason: SpawnReason, egg: &ItemStack) {
        let Some(spawn) = self.spawn else {
            let data = magnetite_block::items::egg::egg_data(kind, reason, egg);
            return self.spawn_entity(kind, at, data);
        };
        let known = mob_spawner::facts(&self.info, spawn);
        let hatch = mob_spawner::Hatch {
            kind,
            at,
            reason,
            egg,
            trust: Trust::NOBODY,
        };
        let Some((e, along)) = mob_spawner::hatch(self, known, hatch) else {
            return;
        };
        if let Some(e) = crate::spawn_hooks::ask(e, self.info.dim) {
            self.out.fresh.push(e);
            self.out.along.extend(along);
        }
    }

    fn spawn_creaking(&mut self, at: [f64; 3], heart: Pos) -> Option<(i32, u128)> {
        let known = mob_spawner::facts(&self.info, self.spawn?);
        let (e, along) = mob_spawner::heart_creaking(self, known, at, heart)?;
        let born = (e.id, e.uuid.as_u128());
        // The heart waits a while for one that plugins refused.
        if let Some(e) = crate::spawn_hooks::ask(e, self.info.dim) {
            self.out.fresh.push(e);
            self.out.along.extend(along);
        }
        Some(born)
    }

    fn drop_preserved_equipment(&mut self, id: i32) {
        if !self.out.preserved_drops.contains(&id) {
            self.out.preserved_drops.push(id);
        }
    }

    fn world_seed(&self) -> i64 {
        self.info.seed
    }

    fn tracked_entity(&self, id: i32, uuid: u128) -> Option<magnetite_block::TrackedEntity> {
        // Safe because entities do not change while block code runs.
        let e = unsafe { self.entities?.get_shared(id) }?;
        (!e.removed && e.uuid.as_u128() == uuid && e.dim == self.info.dim).then(|| tracked(e))
    }

    fn find_uuids(&self, uuids: &[u128]) -> Vec<Option<magnetite_block::TrackedEntity>> {
        let mut out = vec![None; uuids.len()];
        let Some(store) = self.entities else {
            return out;
        };
        // Only a spawner that was away from the world asks.
        for id in store.ids() {
            // Safe because entities do not change while block code runs.
            let Some(e) = (unsafe { store.get_shared(id) }) else {
                continue;
            };
            if e.removed || e.dim != self.info.dim {
                continue;
            }
            if let Some(i) = uuids.iter().position(|u| *u == e.uuid.as_u128()) {
                out[i] = Some(tracked(e));
            }
        }
        out
    }

    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        let by = magnetite_block::plugin::grower();
        self.out.features.push((feature.to_owned(), pos, by));
        true
    }

    fn place_fertilized(
        &mut self,
        pos: Pos,
        by: magnetite_block::plugin::Grower,
        grown: magnetite_block::Fertilize,
    ) -> Result<(), magnetite_block::Fertilize> {
        self.out.fertilized.push((pos, by, grown));
        Ok(())
    }

    fn raw_brightness(&self, pos: Pos) -> i32 {
        let Some(c) = self.chunks.chunk(chunk_of(pos)) else {
            return 0;
        };
        let (x, z) = ((pos[0] & 15) as usize, (pos[2] & 15) as usize);
        let sky = c.light.sky_at(x, pos[1], z) as i32 - self.info.sky_darken;
        sky.max(c.light.block_at(x, pos[1], z) as i32)
    }

    fn rule(&self, name: &str) -> i32 {
        match name {
            "random_tick_speed" => self.info.random_tick_speed,
            _ => self
                .info
                .rules
                .and_then(|r| r.get(name.strip_prefix("minecraft:").unwrap_or(name)))
                .unwrap_or_else(|| magnetite_block::default_rule(name)),
        }
    }

    fn block_light(&self, pos: Pos) -> i32 {
        self.chunks.chunk(chunk_of(pos)).map_or(0, |c| {
            c.light
                .block_at((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize) as i32
        })
    }

    fn is_raining(&self) -> bool {
        self.info.raining
    }

    fn flower_feature(&mut self, pos: Pos) -> Option<String> {
        let name = crate::world_tick::biome_at(&*self.chunks, pos)?
            .name
            .clone();
        let list = crate::world_tick::biome_flowers(&name);
        if list.is_empty() {
            return None;
        }
        let i = self.next_int(list.len() as i32) as usize;
        Some(list[i].clone())
    }

    fn biome(&self, pos: Pos) -> Option<String> {
        crate::world_tick::biome_at(&*self.chunks, pos).map(|b| b.name.clone())
    }

    fn attribute_check(&self, check: &serde_json::Value, at: [f64; 3]) -> Option<bool> {
        // A level without its rules only reads blocks and knows no time.
        self.info.rules.as_ref()?;
        let biome = |p: [i32; 3]| {
            let c = self.chunks.chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
            crate::spawning::original::chunk_biome(c, p)
        };
        let world = (self.info.dim, crate::loot_world::moment(&self.info));
        Some(crate::environment::check_holds(
            check,
            Some(at),
            Some(world),
            &biome,
        ))
    }

    fn increased_fire_burnout(&self, pos: Pos) -> bool {
        // The dimension type layer.
        const NAME: &str = "minecraft:gameplay/increased_fire_burnout";
        let dim = magnetite_data::dims::type_of(self.info.dim).attribute(NAME);
        let below = magnetite_data::biomes::apply_flag(dim, false);
        crate::world_tick::biome_at(&*self.chunks, pos).map_or(below, |b| b.flag(NAME, below))
    }

    fn has_precipitation(&self, pos: Pos) -> bool {
        crate::world_tick::biome_at(&*self.chunks, pos).is_none_or(|b| b.has_precipitation)
    }

    fn warm_enough_to_rain(&self, pos: Pos) -> bool {
        crate::world_tick::biome_at(&*self.chunks, pos)
            .is_none_or(|b| b.warm_enough_to_rain(pos[0], pos[1], pos[2], self.sea_level()))
    }

    fn is_raining_at(&self, pos: Pos) -> bool {
        rain_falls(&*self.chunks, self.info.raining, pos, self.sea_level())
    }

    fn player_facts(&self, id: i32) -> Option<magnetite_block::PlayerFacts> {
        // Safe because entities do not change while block code runs.
        let e = unsafe { self.entities?.get_shared(id) }?;
        crate::survival::effects::player_facts(e)
    }

    fn loot_party(&self, id: i32) -> Option<magnetite_entity::loot::KillerGear> {
        if let Some(g) = self.acting.as_ref().filter(|g| g.entity.id == id) {
            return Some(g.clone());
        }
        // Safe because entities do not change while block code runs.
        unsafe { self.entities?.get_shared(id) }.map(crate::cmd_host::killer_gear)
    }

    fn skull_placed(&mut self, pos: Pos) {
        self.out.skulls.push(pos);
    }

    fn trial_omen(&mut self, player: i32) {
        if !self.out.omens.contains(&player) {
            self.out.omens.push(player);
        }
    }

    fn award_stat(&mut self, player: i32, stat: &'static str) {
        self.out.stats.push((player, stat));
    }

    fn creaking_twitch(&mut self, id: i32, player: Option<i32>, explosion: bool) {
        self.out.twitches.push((id, player, explosion));
    }

    fn discard_entity(&mut self, id: i32, why: Gone) {
        if !self.out.discards.iter().any(|d| d.0 == id) {
            self.out.discards.push((id, why));
        }
    }

    fn entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<magnetite_block::EntityRef> {
        let Some(store) = self.entities else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for id in self.entity_ids(min, max) {
            let Some(p) = store.published(id) else {
                continue;
            };
            let s = p.read();
            let Some(kind) = magnetite_data::entities::by_id(s.kind) else {
                continue;
            };
            let hw = f64::from(s.size.width) / 2.0;
            let inside = s.alive
                && s.x + hw >= min[0]
                && s.x - hw <= max[0]
                && s.y + f64::from(s.size.height) >= min[1]
                && s.y <= max[1]
                && s.z + hw >= min[2]
                && s.z - hw <= max[2];
            if inside {
                // Safe because entities do not change while block code runs.
                let e = unsafe { store.get_shared(id) };
                out.push(magnetite_block::EntityRef {
                    id,
                    kind: kind.name.to_owned(),
                    pos: [s.x, s.y, s.z],
                    living: kind.is_living(),
                    spectator: e.is_some_and(crate::survival::is_spectator),
                    ignores_triggers: e.is_some_and(ignores_triggers),
                });
            }
        }
        out
    }

    fn outline(&self, state: u32, pos: Pos) -> Vec<[f64; 6]> {
        crate::legacy_blocks::boxes(state, 1, pos).1
    }

    fn lid_up(&self, pos: Pos, side: Dir) -> bool {
        self.lid.is_some_and(|(p, end)| p == pos && side != end)
    }

    fn cat_sits_in(&self, min: [f64; 3], max: [f64; 3]) -> bool {
        let cats = self.entities_in_box(min, max);
        cats.iter().any(|c| {
            let store = self.entities.filter(|_| c.kind == "minecraft:cat");
            // Safe because entities do not change while block code runs.
            store
                .and_then(|s| unsafe { s.get_shared(c.id) })
                .is_some_and(|e| e.is_sitting())
        })
    }

    fn container_entities_in_box(
        &self,
        min: [f64; 3],
        max: [f64; 3],
    ) -> Vec<(i32, Vec<ItemStack>)> {
        let mut out = Vec::new();
        let Some(store) = self.entities else {
            return out;
        };
        for id in self.entity_ids(min, max) {
            // Safe because entities do not change while block code runs.
            let Some(e) = (unsafe { store.get_shared(id) }) else {
                continue;
            };
            let b = e.bbox();
            let inside = b.max.x > min[0]
                && b.min.x < max[0]
                && b.max.y > min[1]
                && b.min.y < max[1]
                && b.max.z > min[2]
                && b.min.z < max[2];
            if inside
                && !e.removed
                && let Some(items) = e.chest_items()
            {
                out.push((id, items.clone()));
            }
        }
        out
    }

    fn player_within(&self, pos: Pos, distance: i32) -> bool {
        self.spawn.is_none_or(|s| s.player_within(pos, distance))
    }

    fn player_near_for_spawning(&self, pos: Pos) -> bool {
        self.spawn.is_none_or(|s| s.chunk_active(chunk_of(pos)))
    }

    fn unpack_container_entity(&mut self, id: i32) -> bool {
        // Safe because entities do not change while block code runs.
        let e = self.entities.and_then(|s| unsafe { s.get_shared(id) });
        let held = e.and_then(|e| e.nbt_rest.as_ref());
        let due = held.is_some_and(|r| magnetite_entity::loot_refill::sealed(r));
        if due {
            self.out.container_unpacks.push(id);
        }
        due
    }

    fn set_container_entity(&mut self, id: i32, items: Vec<ItemStack>) {
        self.out.container_edits.push((id, items));
    }

    fn item_frame_signal(&self, pos: Pos, dir: Dir) -> Option<i32> {
        let store = self.entities?;
        let min = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
        let max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
        let mut best = None;
        for id in self.entity_ids(min, max) {
            // Safe because entities do not change while block code runs.
            let Some(e) = (unsafe { store.get_shared(id) }) else {
                continue;
            };
            if let Some((block, d)) = e.frame_facing()
                && block == pos
                && d as usize == dir.id()
            {
                best = best.max(e.frame_signal());
            }
        }
        best
    }

    fn item_entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<(i32, ItemStack)> {
        let Some(store) = self.entities else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in self.entities_in_box(min, max) {
            if e.kind != "minecraft:item" {
                continue;
            }
            // Safe because entities do not change while the world stage runs.
            let stack = unsafe { store.get_shared(e.id) }
                .and_then(|g| g.item())
                .map(|i| i.stack.clone());
            if let Some(stack) = stack.filter(|s| s.count > 0) {
                out.push((e.id, stack));
            }
        }
        out
    }

    fn set_item_entity(&mut self, id: i32, stack: Option<ItemStack>) {
        self.out.item_edits.push((id, stack));
    }

    fn trigger(
        &mut self,
        who: magnetite_block::Audience,
        trigger: &'static str,
        args: Vec<(&'static str, magnetite_entity::TArg)>,
    ) {
        self.out.triggers.push((who, trigger, args));
    }

    fn release_bees(&mut self, pos: Pos, out: BeesOut) {
        self.out.bee_releases.push((pos, out));
    }

    fn piston_push(&mut self, push: magnetite_block::PistonPush) {
        self.out.pushes.push(push);
    }

    fn entity_to_use_on(
        &self,
        pos: Pos,
        item: &ItemStack,
        how: magnetite_block::EntityUse,
    ) -> Option<i32> {
        let taken: Vec<i32> = self.out.entity_uses.iter().map(|u| u.id).collect();
        self.pick_entity(pos, item, how, &taken)
    }

    fn use_on_entity(
        &mut self,
        from: Pos,
        pos: Pos,
        item: &ItemStack,
        how: magnetite_block::EntityUse,
    ) -> bool {
        let mut taken: Vec<i32> = self.out.entity_uses.iter().map(|u| u.id).collect();
        while let Some(id) = self.pick_entity(pos, item, how, &taken) {
            if let Some(drops) = self.dispenser_shears(from, id, item, how) {
                self.out
                    .entity_uses
                    .push(crate::dispense_entity::EntityAct {
                        id,
                        how,
                        item: item.clone(),
                        drops,
                    });
                return true;
            }
            taken.push(id);
        }
        false
    }

    fn explode(
        &mut self,
        at: [f64; 3],
        power: f32,
        fire: bool,
        damage: &'static str,
        shield: Option<Pos>,
        gone: (Pos, u32),
    ) {
        self.out
            .explosions
            .push((at, power, fire, damage, shield, gone));
    }

    fn will_tick_this_tick(&self, pos: Pos, block: u32) -> bool {
        self.due.contains(&(pos, block))
    }

    fn sky_light(&self, pos: Pos) -> i32 {
        self.chunks.chunk(chunk_of(pos)).map_or(0, |c| {
            c.light
                .sky_at((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize) as i32
        })
    }

    fn sky_darken(&self) -> i32 {
        self.info.sky_darken
    }

    fn handling_tick(&self) -> bool {
        self.ticking
    }

    fn sun_angle(&self) -> f32 {
        self.info.sun_angle
    }

    fn day_time(&self) -> i64 {
        self.info.day_time
    }

    fn dimension(&self) -> &str {
        crate::dimension::name(self.info.dim)
    }

    fn dim_type(&self) -> &'static magnetite_data::dims::DimType {
        magnetite_data::dims::type_of(self.info.dim)
    }
}

fn block_pos(p: Pos) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

// What one entity found under and in it for the block hooks.
// Entities no pressure plate or tripwire reacts to.
fn ignores_triggers(e: &crate::game::GameEntity) -> bool {
    matches!(
        e.kind.name,
        "minecraft:bat"
            | "minecraft:marker"
            | "minecraft:interaction"
            | "minecraft:ominous_item_spawner"
            | "minecraft:block_display"
            | "minecraft:item_display"
            | "minecraft:text_display"
    ) || e.is_marker()
}

/// The wanted blocks an entity touched on its way in this tick.
pub(crate) fn touched(
    e: &GameEntity,
    tick: u64,
    state: impl Fn(Pos) -> u32,
    wanted: impl Fn(u32) -> bool,
) -> Vec<(Pos, u32)> {
    let mut found: Vec<(Pos, u32)> = Vec::new();
    let way = if e.is_player() || e.last_tick == tick {
        e.way()
    } else {
        Way::straight(e.pos, e.pos, e.size())
    };
    way.cells(|pos, leg| {
        let s = state(pos);
        if s == 0 || !wanted(s) || found.iter().any(|f| f.0 == pos) {
            return;
        }
        let meets = magnetite_block::ticking::effects::content(s).is_none_or(|c| {
            let at = Vec3::from_array(pos.map(f64::from));
            let [low, high] = c.map(|v| at + Vec3::from_array(v));
            way.meets(leg, &Aabb::new(low, high))
        });
        if meets {
            found.push((pos, s));
        }
    });
    found
}

#[derive(Default)]
struct HookScan {
    ore: Option<(Pos, magnetite_block::EntityRef)>,
    sculk: Option<(
        Pos,
        magnetite_entity::gameevent::Source,
        magnetite_block::EntityRef,
    )>,
    hits: Vec<(Pos, magnetite_block::EntityRef)>,
}

impl Game {
    /// Sea level of the active world.
    pub(crate) fn sea_level(&self) -> i32 {
        match &self.chunkgen {
            Some(cg) => cg.sea_level(),
            None if self.generator.is_debug() => 63,
            None => -63,
        }
    }

    /// World facts for block code this tick.
    pub(crate) fn world_info(&self) -> WorldInfo {
        crate::loot_world::note(self.sky(self.dims.active), &self.maps);
        // Only worlds open to the sky have weather.
        let overworld = crate::dimension::has_weather(self.dims.active);
        let w = self.world.weather;
        let raining = overworld && w.is_raining();
        let thundering = overworld && w.is_thundering();
        let (rain_level, thunder_level) = if overworld {
            (w.rain_level, w.thunder_level)
        } else {
            (0.0, 0.0)
        };
        // Sky darkening and the sun follow the dimension timelines.
        let dim = self.dims.active;
        let sky_darken =
            crate::environment::sky_darken(dim, self.world.day_time(), rain_level, thunder_level);
        let sun_angle = crate::environment::sun_angle(dim, self.world.day_time());
        use magnetite_command::rules::id as rule;
        let r = &self.world.cmd.rules;
        // Every dimension has its own border.
        let border = &self.world.cmd.border;
        let spawn = self.spawn_block();
        WorldInfo {
            rules: Some(BlockRules {
                water_source_conversion: r.bool(rule::WATER_SOURCE_CONVERSION),
                lava_source_conversion: r.bool(rule::LAVA_SOURCE_CONVERSION),
                fire_spread_radius: r.int(rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER),
                max_snow_height: r.int(rule::MAX_SNOW_ACCUMULATION_HEIGHT),
                spread_vines: r.bool(rule::SPREAD_VINES),
                mob_griefing: r.bool(rule::MOB_GRIEFING),
                max_cramming: r.int(rule::MAX_ENTITY_CRAMMING),
                quick_portals: r.int(rule::PLAYERS_NETHER_PORTAL_DEFAULT_DELAY) == 0,
                movement_check: r.bool(rule::PLAYER_MOVEMENT_CHECK),
                elytra_check: r.bool(rule::ELYTRA_MOVEMENT_CHECK),
                entity_drops: r.bool(rule::ENTITY_DROPS),
                mob_drops: r.bool(rule::MOB_DROPS),
                universal_anger: r.bool(rule::UNIVERSAL_ANGER),
                block_drops: r.bool(rule::BLOCK_DROPS),
                tnt_explodes: r.bool(rule::TNT_EXPLODES),
                spawn_mobs: r.bool(rule::SPAWN_MOBS),
                spawn_monsters: r.bool(rule::SPAWN_MONSTERS),
                spawner_blocks_work: r.bool(rule::SPAWNER_BLOCKS_WORK),
                send_command_feedback: r.bool(rule::SEND_COMMAND_FEEDBACK),
                difficulty: self.world.difficulty as i32,
            }),
            game_time: self.world.game_time,
            raining,
            thundering,
            storm: [rain_level, thunder_level],
            sky_darken,
            random_tick_speed: r.int(rule::RANDOM_TICK_SPEED),
            sun_angle,
            spawn_protection: self.config.spawn_protection,
            spawn_xz: [spawn[0], spawn[2]],
            border_center: [border.center_x, border.center_z],
            border_size: border.size(),
            dim: self.dims.active,
            day_time: self.world.day_time(),
            raids: self.raids.facts(self.dims.active),
            seed: self.world_seed(self.dims.active),
            sea: self.sea_level(),
            allow_flight: self.config.allow_flight,
            neighbor_update_limit: Some(self.config.max_chained_neighbor_updates),
            debug_neighbors: self
                .admin
                .debug_wanted(crate::admin::debug_tracking::id::NEIGHBOR_UPDATES),
        }
    }

    /// Runs block code on the whole world from the tick thread.
    pub(crate) fn with_level<R>(&mut self, f: impl FnOnce(&mut GameLevel<'_, ChunkMap>) -> R) -> R {
        let info = self.world_info();
        let mut out = BlockOut::default();
        let r = {
            let mut level = GameLevel::new(&mut self.chunks, info, self.tick, &mut out)
                .with_entities(&self.entities)
                .with_spawn(&self.mob_spawn)
                .with_maps(&self.maps);
            f(&mut level)
        };
        self.apply_block_out(out);
        r
    }

    /// Lights changed blocks and sends them to the players near them.
    pub(crate) fn show_block_changes(&mut self, changes: &[BlockChange]) {
        if changes.is_empty() {
            return;
        }
        // Light of chunks far enough apart updates in parallel on the tile pool.
        let chunks = &mut self.chunks;
        let changed = self
            .lattice
            .pool()
            .install(|| magnetite_light::blocks_changed(chunks, changes));
        self.send_light(&changed);
        self.send_block_changes(changes);
    }

    /// Applies block effects from a stage.
    pub(crate) fn apply_block_out(&mut self, out: BlockOut) {
        if out.is_empty() {
            return;
        }
        self.note_portal_writes(&out.changes);
        for (pos, by) in &out.texts {
            self.fill_block_texts(*pos, *by);
        }
        if self.gathered.on {
            let unsent = self.gathered.worlds.entry(self.dims.active).or_default();
            unsent.changes.extend(&out.changes);
            unsent.tiles.extend(&out.block_entities);
            crate::vehicles::golems::scan(self, &out.changes);
        } else {
            self.show_block_changes(&out.changes);
            crate::vehicles::golems::scan(self, &out.changes);
            self.send_block_entities(&out.block_entities);
        }
        self.debug_neighbor_updates(&out.neighbor_updates);
        self.apply_entity_edits(&out);
        for t in out.triggers {
            self.block_trigger(t);
        }
        for pos in out.skulls {
            crate::vehicles::golems::skull_placed(self, pos);
        }
        for id in out.omens {
            crate::survival::effects::trial_omen(self, id);
        }
        for id in out.preserved_drops {
            self.drop_preserved(id);
        }
        for (id, why) in out.discards {
            self.remove_entity(id, why);
        }
        for (id, player, explosion) in out.twitches {
            self.creaking_twitch(id, player, explosion);
        }
        for (event, pos, data) in out.level_events {
            if event == PORTAL_OPENS {
                self.global_level_event(event, Vec3::from_array(pos.map(f64::from)));
                continue;
            }
            let packet = Arc::new(
                LevelEvent {
                    kind: event,
                    pos: block_pos(pos),
                    data,
                    global: false,
                }
                .to_bytes(),
            );
            self.send_near_chunk(chunk_of(pos), &packet);
        }
        let events = out.block_events;
        for (pos, name, volume, pitch) in out.sounds {
            let at = Vec3::new(pos[0], pos[1], pos[2]);
            if let Some(packet) = sound_packet(&name, 4, at, volume, pitch, self.tick as i64) {
                self.outbox.push(crate::view::Outgoing::Sound(at, packet));
            }
        }
        for (pos, name, volume, pitch) in out.records {
            let at = Vec3::from_array(pos);
            let seed = self.tick as i64;
            let sound = magnetite_entity::any_sound(&name);
            let packet = magnetite_entity::packet_of(sound, RECORDS, at, volume, pitch, seed);
            self.outbox.push(crate::view::Outgoing::Sound(at, packet));
        }
        for (pos, name, volume, pitch, skip) in out.sounds_except {
            let at = Vec3::new(pos[0], pos[1], pos[2]);
            if let Some(packet) = sound_packet(&name, 4, at, volume, pitch, self.tick as i64) {
                self.outbox
                    .push(crate::view::Outgoing::SoundExcept(at, packet, skip));
            }
        }
        for (kind, pos, data, skip) in out.events_except {
            let packet = Arc::new(
                LevelEvent {
                    kind,
                    pos: block_pos(pos),
                    data,
                    global: false,
                }
                .to_bytes(),
            );
            let at = Vec3::new(pos[0] as f64, pos[1] as f64, pos[2] as f64);
            self.outbox
                .push(crate::view::Outgoing::EventExcept(at, packet, skip));
        }
        for (pos, item) in out.items {
            let id = self.entities.reserve_id();
            let e = new_item(
                id,
                Vec3::new(pos[0], pos[1], pos[2]),
                item,
                None,
                10,
                magnetite_entity::entity_rng(),
            );
            self.add_entity(magnetite_entity::spawned(e));
        }
        for (kind, pos, data, id) in out.entities {
            self.spawn_from_blocks(&kind, pos, data, id);
        }
        for e in out.fresh {
            let id = self.add_entity(magnetite_entity::spawned(e));
            crate::combat::shot(self, id);
        }
        self.apply_effects(out.along);
        for award in out.awards {
            self.award(award);
        }
        for (player, stat) in out.stats {
            if let Some(p) = self.entities.get_mut(player).filter(|e| e.is_player()) {
                crate::stats::custom(p, stat, 1);
            }
        }
        for (feature, pos, by) in out.features {
            self.grow_feature(&feature, pos, by);
        }
        for (pos, by, grown) in out.fertilized {
            self.grow_fertilized(pos, by, grown);
        }
        self.apply_vibes(out.vibes);
        self.run_block_events(events);
        for w in out.command_blocks {
            crate::command_blocks::apply(self, w);
        }
        for (player, sign, line) in out.sign_commands {
            self.run_sign_command(player, sign, &line);
        }
        crate::gm_blocks::apply(self, out.master);
    }

    // Item stack edits and pushes block code asked for.
    fn apply_entity_edits(&mut self, out: &BlockOut) {
        for id in &out.container_unpacks {
            if let Some(e) = self.entities.get_mut(*id) {
                crate::plugin_entity_ext::unpack(e, None);
            }
        }
        for (id, items) in &out.container_edits {
            if let Some(list) = self.entities.get_mut(*id).and_then(|e| e.chest_items_mut()) {
                *list = items.clone();
            }
        }
        for (id, stack) in &out.item_edits {
            match stack {
                Some(s) => {
                    if let Some(e) = self.entities.get_mut(*id) {
                        e.set_item_stack(s.clone());
                    }
                }
                None => self.remove_entity(*id, Gone::Pickup),
            }
        }
        for push in &out.pushes {
            self.piston_push(push);
        }
        for (pos, bees) in &out.bee_releases {
            self.release_hive(*pos, bees);
        }
        for act in &out.entity_uses {
            self.dispense_on_entity(act);
        }
        for &(at, power, fire, damage, shield, gone) in &out.explosions {
            let ex = magnetite_entity::Explosion {
                pos: Vec3::new(at[0], at[1], at[2]),
                power,
                fire,
                breaks_blocks: true,
                source: None,
                direct: None,
                by_player: false,
                damage_kind: magnetite_entity::DamageSource::kind_of(damage),
                interaction: magnetite_entity::ExplosionInteraction::Block,
                block: Some(gone),
            };
            self.explode_shielded(ex, shield);
        }
    }

    /// Runs queued block events.
    pub(crate) fn run_block_events(&mut self, events: Vec<(Pos, u32, u8, u8)>) {
        let mut queue: std::collections::VecDeque<_> = events.into();
        let mut budget = 65_536;
        while let Some((pos, block, b0, b1)) = queue.pop_front() {
            budget -= 1;
            if budget == 0 {
                break;
            }
            let info = self.world_info();
            let mut out = BlockOut::default();
            let (handled, owned) = {
                let mut level = GameLevel::new(&mut self.chunks, info, self.tick, &mut out)
                    .with_entities(&self.entities);
                level.set_ticking(true);
                let s = level.block(pos);
                if magnetite_block::state::block_id(s) == block {
                    (
                        magnetite_block::behaviour(s).triggered_event(&mut level, s, pos, b0, b1),
                        magnetite_block::redstone::owns_events(s),
                    )
                } else {
                    (false, true)
                }
            };
            queue.extend(std::mem::take(&mut out.block_events));
            if handled || !owned {
                let packet = Arc::new(
                    BlockEvent {
                        pos: block_pos(pos),
                        b0,
                        b1,
                        block: block as i32,
                    }
                    .to_bytes(),
                );
                self.send_near_chunk(chunk_of(pos), &packet);
            }
            if b0 == 1 {
                self.lid_heard(pos, b1);
            }
            if handled && b0 == 1 && crate::villager_life::is_bell(block) {
                self.bell_rang(pos);
            }
            self.apply_block_out(out);
        }
    }

    /// A projectile hit a block.
    pub(crate) fn projectile_block_hit(
        &mut self,
        hit: Vec3,
        (dir, speed): (Vec3, f64),
        kind: &str,
        owner: Option<i32>,
        projectile: i32,
    ) {
        let h = [hit.x, hit.y, hit.z];
        let d = [dir.x, dir.y, dir.z];
        let p = [
            (h[0] + d[0] * 0.01).floor() as i32,
            (h[1] + d[1] * 0.01).floor() as i32,
            (h[2] + d[2] * 0.01).floor() as i32,
        ];
        let mut axis = 0;
        let mut best = f64::MAX;
        for i in 0..3 {
            let f = h[i] - p[i] as f64;
            let dist = f.min(1.0 - f);
            if dist < best {
                best = dist;
                axis = i;
            }
        }
        let face = match (axis, d[axis] > 0.0) {
            (0, true) => Dir::West,
            (0, false) => Dir::East,
            (1, true) => Dir::Down,
            (1, false) => Dir::Up,
            (_, true) => Dir::North,
            (_, false) => Dir::South,
        };
        let shot = magnetite_block::Shot {
            speed,
            at: h,
            ..self.block_shot(kind, owner, projectile, p)
        };
        let power = self.with_level(|level| {
            let s = level.block(p);
            magnetite_block::behaviour(s).projectile_hit(level, s, p, h, face, &shot);
            let after = level.block(p);
            (magnetite_block::state::name(after) == "minecraft:target")
                .then(|| magnetite_block::state::int(after, "power"))
        });
        crate::combat::struck_block(self, projectile, hit, p);
        if let (Some(power), Some(owner)) = (power, owner) {
            if let Some(p) = self.entities.get_mut(owner).filter(|p| p.is_player()) {
                crate::stats::custom(p, "minecraft:target_hit", 1);
            }
            self.adv_trigger(
                owner,
                "minecraft:target_hit",
                vec![
                    (
                        "signal_strength",
                        magnetite_entity::TArg::Num(f64::from(power)),
                    ),
                    ("projectile", magnetite_entity::TArg::Ent(projectile)),
                ],
            );
        }
    }

    /// Tells entity sensitive blocks like plates and tripwires about entities standing in them.
    pub(crate) fn entity_block_hooks(&mut self) {
        let active = self.dims.active;
        let now = self.tick;
        let world = crate::scan::World::new(&self.entities, &self.chunks);
        let ids = self.entities.ids();
        // Each entity reads only the world.
        let found = crate::scan::each(self.lattice.pool(), &ids, |id| {
            let e = world.entity(id)?;
            if e.dim != active {
                return None;
            }
            let s = world.entities().published(id)?.read();
            if !s.alive {
                return None;
            }
            let kind = magnetite_data::entities::by_id(s.kind)?;
            if !e.feels_blocks() || crate::survival::is_spectator(e) {
                return None;
            }
            let me = || magnetite_block::EntityRef {
                id,
                kind: kind.name.to_owned(),
                pos: [s.x, s.y, s.z],
                living: kind.is_living(),
                spectator: false,
                ignores_triggers: ignores_triggers(e),
            };
            let mut f = HookScan::default();
            let below = [
                s.x.floor() as i32,
                (s.y - 0.001).floor() as i32,
                s.z.floor() as i32,
            ];
            if world.chunk_loaded(chunk_of(below)) {
                let b = world.state(below);
                let careful = e.player().is_some_and(|p| {
                    p.host.flags.load(std::sync::atomic::Ordering::Relaxed)
                        & crate::host::flag::SNEAKING
                        != 0
                });
                if s.on_ground
                    && !careful
                    && magnetite_block::state::name(b).ends_with("redstone_ore")
                {
                    f.ore = Some((below, me()));
                }
                if s.on_ground && crate::gameevents::is_step_listener(b) {
                    f.sculk = Some((below, crate::gameevents::source_of(e), me()));
                }
            }
            let sensitive = |state: u32| {
                // A leaf only gives way under what stands on it.
                magnetite_block::behaviour(state).is_entity_sensitive(state)
                    && (s.on_ground || !magnetite_block::state::is(state, "minecraft:big_dripleaf"))
            };
            for (pos, _) in touched(e, now, |p| world.state(p), sensitive) {
                f.hits.push((pos, me()));
            }
            (f.ore.is_some() || f.sculk.is_some() || !f.hits.is_empty()).then_some(f)
        });
        let mut hits: Vec<(Pos, magnetite_block::EntityRef)> = Vec::new();
        let mut ores = Vec::new();
        let mut sculk = Vec::new();
        for f in found {
            ores.extend(f.ore);
            sculk.extend(f.sculk);
            hits.extend(f.hits);
        }
        if hits.is_empty() && ores.is_empty() && sculk.is_empty() {
            return;
        }
        self.with_level(|level| {
            for (p, e) in &ores {
                magnetite_block::redstone::step_on_ore(level, *p, e);
            }
            for (p, src, e) in &sculk {
                crate::gameevents::step_on(level, *p, src, e);
            }
            for (pos, e) in &hits {
                if magnetite_block::plugin::inside(e, *pos) {
                    continue;
                }
                let s = level.block(*pos);
                magnetite_block::behaviour(s).entity_inside(level, s, *pos, e);
            }
        });
    }

    // Drops the gear a mob keeps on death.
    fn drop_preserved(&mut self, id: i32) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let at = e.pos;
        let mut kept = Vec::new();
        for slot in 0..6 {
            let stack = e.equipment(slot);
            let preserved = e.mob().is_some_and(|m| m.x.equip.drop[slot] > 1.0);
            if preserved && !stack.is_empty() {
                e.set_equipment(slot, ItemStack::empty());
                kept.push(stack);
            }
        }
        for stack in kept {
            let item_id = self.entities.reserve_id();
            let item = new_item(item_id, at, stack, None, 10, magnetite_entity::entity_rng());
            self.add_entity(magnetite_entity::spawned(item));
        }
    }

    fn spawn_from_blocks(&mut self, kind: &str, pos: [f64; 3], data: Compound, reserved: i32) {
        let mut pos = pos;
        let mut data = data;
        let unfinished = data.shift_remove(UNFINISHED).is_some();
        // A strike that may leave a skeleton trap does so unless a rod takes it.
        let trap = kind == "minecraft:lightning_bolt"
            && data
                .shift_remove(magnetite_entity::mob::horse_trap::TRAP_ROLL_KEY)
                .is_some();
        let bolt = kind == "minecraft:lightning_bolt";
        let rod = if bolt {
            self.find_lightning_rod([pos[0].floor() as i32, pos[1] as i32, pos[2].floor() as i32])
        } else {
            None
        };
        if let Some(rod) = rod {
            pos = [
                rod[0] as f64 + 0.5,
                rod[1] as f64 + 1.0,
                rod[2] as f64 + 0.5,
            ];
        }
        if trap && rod.is_none() {
            crate::mob_world::spawn_trap_horse(self, pos);
            data.insert(
                magnetite_entity::mob::horse_trap::VISUAL_ONLY_KEY.into(),
                Tag::from(true),
            );
        }
        // A cancelled storm bolt never strikes.
        let bolt_id = bolt.then(|| {
            if reserved > 0 {
                reserved
            } else {
                self.entities.reserve_id()
            }
        });
        if let Some(id) = bolt_id
            && !self.strike_allowed(id, pos, crate::world_events::STORM)
        {
            return;
        }
        let at = Vec3::new(pos[0], pos[1], pos[2]);
        let id = if reserved > 0 {
            reserved
        } else {
            bolt_id.unwrap_or_else(|| self.entities.reserve_for(kind))
        };
        let id = match magnetite_entity::nbt::entity_from_nbt(kind, at, &data, id) {
            Some(mut e) => {
                e.birth.asked = bolt;
                let mut fx = Vec::new();
                if unfinished || e.birth.reason == SpawnReason::Bucket {
                    e.first_voice(&mut fx);
                }
                let id = if unfinished {
                    crate::mob_world::add_finished(self, e)
                } else {
                    let id = self.add_entity(magnetite_entity::spawned(e));
                    self.entities.get(id).map(|_| id)
                };
                let Some(id) = id else {
                    return;
                };
                self.apply_effects(fx);
                id
            }
            None => match self.spawn_plain(kind, pos, SpawnReason::Default) {
                Some(id) => id,
                None => return,
            },
        };
        if let Some(t) = data.get("PortalCooldown").and_then(Tag::as_i64)
            && t > 0
        {
            self.set_portal_cooldown(id, t as i32);
        }
    }

    /// Nearest lightning rod within 128 blocks that is the top block of its column.
    fn find_lightning_rod(&self, near: Pos) -> Option<Pos> {
        let is_rod = |st: u32| magnetite_block::state::name(st).ends_with("lightning_rod");
        let (cx, cz) = (near[0] >> 4, near[2] >> 4);
        let mut best: Option<(i64, Pos)> = None;
        for dx in -8..=8 {
            for dz in -8..=8 {
                let Some(cell) = self.chunks.get(&ChunkPos::new(cx + dx, cz + dz)) else {
                    continue;
                };
                // Safe because this runs on the tick thread outside the stages.
                let c = unsafe { cell.get() };
                for (si, sec) in c.sections.iter().enumerate() {
                    if sec.is_empty() || !sec.blocks.maybe_has(is_rod) {
                        continue;
                    }
                    let base = c.section_y(si);
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                if !is_rod(sec.get(x, y, z)) {
                                    continue;
                                }
                                let p = [
                                    (c.pos.x << 4) + x as i32,
                                    base + y as i32,
                                    (c.pos.z << 4) + z as i32,
                                ];
                                let (ddx, ddz) = ((p[0] - near[0]) as i64, (p[2] - near[2]) as i64);
                                let d = ddx * ddx + ddz * ddz;
                                if d > 128 * 128 || best.is_some_and(|(bd, _)| bd <= d) {
                                    continue;
                                }
                                let top = (p[1] + 1..=c.max_y()).all(|yy| c.block(x, yy, z) == 0);
                                if top {
                                    best = Some((d, p));
                                }
                            }
                        }
                    }
                }
            }
        }
        best.map(|(_, p)| p)
    }

    /// Places a configured feature.
    pub(crate) fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        let seed = self.world.seed ^ self.tick as i64;
        let Some(grown) =
            crate::world_tick::feature_changes(&self.chunks, feature, pos, seed, self.dims.active)
        else {
            return false;
        };
        self.with_level(|level| {
            for &(p, state) in &grown.changes {
                level.write(p, state);
            }
            grown.settle(level);
        });
        for e in &grown.entities {
            self.spawn_saved_entity(e, None, &mut Vec::new());
        }
        true
    }

    /// Places a feature block code grew.
    fn grow_feature(&mut self, feature: &str, pos: Pos, by: magnetite_block::plugin::Grower) {
        if !magnetite_block::plugin::grow_listening(feature, by) {
            self.place_feature(feature, pos);
            return;
        }
        let seed = self.world.seed ^ self.tick as i64;
        let dim = self.dims.active;
        let Some(grown) = crate::world_tick::feature_changes(&self.chunks, feature, pos, seed, dim)
        else {
            return;
        };
        let changes = grown.changes.clone();
        let Some(kept) = magnetite_block::plugin::grown(feature, pos, by, changes) else {
            return;
        };
        self.with_level(|level| {
            for (p, state) in kept {
                level.write(p, state);
            }
            grown.settle(level);
        });
    }

    // Blocks of one bone meal use.
    fn grow_fertilized(
        &mut self,
        pos: Pos,
        by: magnetite_block::plugin::Grower,
        grown: magnetite_block::Fertilize,
    ) {
        let seed = self.world.seed ^ self.tick as i64;
        let dim = self.dims.active;
        let direct: Vec<Pos> = grown.changes.iter().map(|c| c.0).collect();
        let mut all = grown.changes;
        let mut features = Vec::new();
        for (feature, at) in &grown.features {
            let Some(made) =
                crate::world_tick::feature_changes(&self.chunks, feature, *at, seed, dim)
            else {
                continue;
            };
            let changes = made.changes.clone();
            match magnetite_block::plugin::structure_grown(feature, *at, by, changes) {
                Some(kept) => all.extend(kept),
                None => return,
            }
            features.push(made);
        }
        let Some(kept) = magnetite_block::plugin::fertilized(pos, by.player, all) else {
            return;
        };
        self.with_level(|level| {
            for (p, state) in kept {
                if direct.contains(&p) {
                    magnetite_block::set_block(level, p, state, magnetite_block::flags::ALL);
                } else {
                    level.write(p, state);
                }
            }
            for made in &features {
                made.settle(level);
            }
        });
    }

    // Sends block changes per section.
    fn send_block_changes(&self, changes: &[BlockChange]) {
        let mut sections: BTreeMap<(i32, i32, i32), Vec<Pos>> = BTreeMap::new();
        for c in changes {
            let p = c.pos;
            let list = sections
                .entry((p[0] >> 4, p[1] >> 4, p[2] >> 4))
                .or_default();
            if !list.contains(&p) {
                list.push(p);
            }
        }
        for ((sx, sy, sz), list) in sections {
            let cpos = ChunkPos::new(sx, sz);
            let Some(cell) = self.chunks.get(&cpos) else {
                continue;
            };
            // Safe because this runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            let state_at = |p: Pos| chunk.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize);
            let packet = if list.len() == 1 {
                let p = list[0];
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

    // Sends client data of changed block entities.
    pub(crate) fn send_block_entities(&self, list: &[Pos]) {
        let mut seen: Vec<Pos> = Vec::new();
        for &p in list {
            if seen.contains(&p) {
                continue;
            }
            seen.push(p);
            let cpos = chunk_of(p);
            let Some(cell) = self.chunks.get(&cpos) else {
                continue;
            };
            // Safe because this runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            let Some(be) = chunk.block_entity(p[0] & 15, p[1], p[2] & 15) else {
                continue;
            };
            let state = chunk.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize);
            let Some((kind, tag)) = Chunk::block_entity_update(be, state) else {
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

    /// Sends a packet to every player who has the chunk.
    pub(crate) fn send_near_chunk(&self, cpos: ChunkPos, packet: &Arc<Vec<u8>>) {
        let mut n = 0;
        for v in self.chunk_viewers(cpos) {
            v.link.send_raw(packet.clone());
            n += 1;
        }
        crate::tick_detail::count(crate::tick_detail::Part::NearSends, n);
    }
}

#[cfg(test)]
#[path = "block_touch_tests.rs"]
mod touch_tests;
