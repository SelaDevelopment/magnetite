// Natural mob spawning.

use crate::blocks::WorldInfo;
use crate::entities::LeaseView;
use crate::plugin_events::{PreSpawn, natural_spawns, pre_spawn};
use caps::{Around, Caps};
use groups::{Ctx, Group};
use magnetite_data::blocks;
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_entity::IdBuild;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::{
    Aabb, BlockView, Effect, Level, Rng, Shaper, Vec3, collect_boxes, mth, new_mob,
};
use magnetite_lattice::TileLease;
use magnetite_world::{Chunk, ChunkPos};
use parking_lot::{Mutex, RwLock};
use rules::{Facts, Reason, SpawnLevel};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};

#[path = "spawn_caps.rs"]
mod caps;
#[path = "spawn_groups.rs"]
pub(crate) mod groups;
#[path = "mob_spawner.rs"]
pub(crate) mod mob_spawner;
#[cfg(test)]
#[path = "spawning_natural_tests.rs"]
mod natural_tests;
#[path = "spawning_gen.rs"]
pub(crate) mod original;
#[path = "spawn_rules.rs"]
pub(crate) mod rules;

/// Mob categories with a spawn cap.
const CATEGORIES: [(&str, i32); 7] = [
    ("monster", 70),
    ("creature", 10),
    ("ambient", 15),
    ("axolotls", 5),
    ("underground_water_creature", 5),
    ("water_creature", 5),
    ("water_ambient", 20),
];
const MONSTER: usize = 0;
const CREATURE: usize = 1;
const WATER_AMBIENT: usize = 6;
/// Chunks around a player that mobs spawn in at most.
const SPAWN_RANGE: i32 = 8;
/// Spawnable chunks for which a chunk waits one more tick between its tries.
const CROWD: i32 = 4096;
/// Most ticks between the tries of a chunk.
const LONGEST_WAIT: i32 = 4;
/// Counted mobs for which the next count waits one more tick.
const MANY_MOBS: usize = 4096;
/// Spawnable chunks checked for spawn cost biomes per tick at most.
const COSTED_BUDGET: usize = 1024;
/// Players whose every step moves the spawnable chunks at once.
const FOLLOWED: usize = 64;
/// Side of the player grid cells in blocks as a shift.
const PLAYER_CELL: i32 = 5;
/// Cells around a spot that hold every player who counts for it.
const PLAYER_CELLS: i32 = 4;
/// Players that need no grid.
const FEW: usize = 24;
/// Squared distance to a player that mobs keep.
const TOO_CLOSE: f64 = 576.0;

fn category_of(kind: &EntityTypeInfo) -> Option<usize> {
    CATEGORIES.iter().position(|(n, _)| *n == kind.category)
}

/// Players a spawn rule measures against.
#[derive(Default)]
struct Players {
    all: Vec<Vec3>,
    // Empty for few players.
    cells: HashMap<u64, Vec<Vec3>, IdBuild>,
    // World spawn block of this world.
    respawn: Option<[i32; 3]>,
}

impl Players {
    fn of(list: &[[f64; 3]], respawn: Option<[i32; 3]>) -> Self {
        let all: Vec<Vec3> = list.iter().map(|p| Vec3::from_array(*p)).collect();
        let mut cells: HashMap<u64, Vec<Vec3>, IdBuild> = HashMap::default();
        if all.len() > FEW {
            for p in &all {
                let (x, z) = Self::cell(*p);
                cells.entry(chunk_key(x, z)).or_default().push(*p);
            }
        }
        Self {
            all,
            cells,
            respawn,
        }
    }

    fn cell(at: Vec3) -> (i32, i32) {
        (
            mth::floor(at.x) >> PLAYER_CELL,
            mth::floor(at.z) >> PLAYER_CELL,
        )
    }

    // Squared distance to the nearest player.
    fn nearest(&self, at: Vec3) -> Option<f64> {
        self.nearest_until(at, 0.0)
    }

    // Ends the search at any player this close.
    fn nearest_until(&self, at: Vec3, enough: f64) -> Option<f64> {
        if self.all.is_empty() {
            return None;
        }
        let closest = |list: &[Vec3], best: f64| {
            let far = list.iter().map(|p| at.distance_sqr(*p));
            far.fold(best, f64::min)
        };
        if self.cells.is_empty() {
            return Some(closest(&self.all, f64::INFINITY));
        }
        let (cx, cz) = Self::cell(at);
        let mut best = f64::INFINITY;
        for ring in 0..=PLAYER_CELLS {
            for dx in -ring..=ring {
                // Only the edge of the square is new.
                let step = if dx.abs() == ring { 1 } else { 2 * ring };
                for dz in (-ring..=ring).step_by(step.max(1) as usize) {
                    if let Some(list) = self.cells.get(&chunk_key(cx + dx, cz + dz)) {
                        best = closest(list, best);
                        if best <= enough {
                            return Some(best);
                        }
                    }
                }
            }
            // Every other cell is farther away.
            let seen = f64::from(ring << PLAYER_CELL);
            if best <= seen * seen {
                break;
            }
        }
        Some(best)
    }

    // Whether a player is nearer than a distance.
    fn within(&self, at: Vec3, distance: f64) -> bool {
        let near = distance * distance;
        if distance <= f64::from(PLAYER_CELLS << PLAYER_CELL) {
            return self.nearest(at).is_some_and(|d| d < near);
        }
        self.all.iter().any(|p| at.distance_sqr(*p) < near)
    }

    // Far enough from players and the world spawn.
    fn right_distance(&self, d2: f64, at: Vec3) -> bool {
        if d2 <= TOO_CLOSE {
            return false;
        }
        self.respawn.is_none_or(|s| {
            let c = Vec3::new(
                f64::from(s[0]) + 0.5,
                f64::from(s[1]) + 0.5,
                f64::from(s[2]) + 0.5,
            );
            c.distance_sqr(at) >= TOO_CLOSE
        })
    }
}

/// Spawnable chunks whose biomes carry spawn costs.
#[derive(Default)]
struct Costed {
    active: HashSet<u64, IdBuild>,
    queue: VecDeque<ChunkPos>,
}

/// Caps and counts shared by every tile.
#[derive(Default)]
pub(crate) struct SpawnState {
    counts: [AtomicI32; 7],
    // Ids of the mobs with a category.
    mobs: Mutex<HashSet<i32, IdBuild>>,
    caps: RwLock<Caps>,
    spawnable: AtomicI32,
    // Bit zero allows all mobs and bit one allows monsters.
    rules: AtomicI32,
    chunks: RwLock<HashSet<u64, IdBuild>>,
    // Player chunks behind the set.
    cover: Mutex<crate::area::Coverage>,
    players: RwLock<Players>,
    sea: AtomicI32,
    // World seed and its biome zoom seed.
    zoom: Mutex<Option<(i64, i64)>>,
    // Charges of mobs at the tick start and spawned since.
    charges: RwLock<Vec<([i32; 3], f64)>>,
    fresh: Mutex<Vec<([i32; 3], f64)>>,
    costed: Mutex<Costed>,
    /// Spawn limits, spawn ticks and spawn flags plugins set for the world.
    pub plugin: crate::host_level::PluginSpawn,
}

/// Ticks between spawn tries of a category.
pub(crate) fn vanilla_ticks(cat: usize) -> u64 {
    if cat == CREATURE { 400 } else { 1 }
}

/// The vanilla spawn cap of a category per player sized area.
pub(crate) fn vanilla_limit(cat: usize) -> i32 {
    CATEGORIES[cat].1
}

fn chunk_key(x: i32, z: i32) -> u64 {
    (x as u32 as u64) << 32 | z as u32 as u64
}

fn key_chunk(k: u64) -> ChunkPos {
    ChunkPos::new((k >> 32) as u32 as i32, k as u32 as i32)
}

impl SpawnState {
    /// Starts a tick with the spawning players. Returns the changed chunks.
    pub fn begin(
        &self,
        players: &[ChunkPos],
        counted: &[[f64; 3]],
        respawn: Option<[i32; 3]>,
        refresh: bool,
    ) -> Vec<(ChunkPos, bool)> {
        self.fresh.lock().clear();
        *self.players.write() = Players::of(counted, respawn);
        let mut changes = Vec::new();
        if !refresh {
            return changes;
        }
        let mut set = self.chunks.write();
        let centers = players.iter().map(|&c| (c, SPAWN_RANGE));
        self.cover.lock().update(centers, |c, on| {
            if on {
                set.insert(chunk_key(c.x, c.z));
            } else {
                set.remove(&chunk_key(c.x, c.z));
            }
            changes.push((c, on));
        });
        self.spawnable.store(set.len() as i32, Ordering::Relaxed);
        changes
    }

    /// Whether a player that counts is nearer to a block than a distance.
    pub fn player_within(&self, pos: [i32; 3], distance: i32) -> bool {
        let at = Vec3::from_array(pos.map(f64::from));
        self.players.read().within(at, f64::from(distance))
    }

    /// Squared distance to the nearest player that counts. None without one.
    pub fn player_distance(&self, at: Vec3) -> Option<f64> {
        self.players.read().nearest(at)
    }

    /// Notes a new entity.
    pub fn added(&self, id: i32, kind: &EntityTypeInfo) {
        if category_of(kind).is_some() {
            self.mobs.lock().insert(id);
        }
    }

    /// Forgets a removed entity.
    pub fn removed(&self, id: i32, kind: &EntityTypeInfo) {
        if category_of(kind).is_some() {
            self.mobs.lock().remove(&id);
        }
    }

    /// Chunks close enough to a player for natural spawning.
    pub fn spawnable(&self) -> i32 {
        self.spawnable.load(Ordering::Relaxed)
    }

    /// Mobs of a category at the last count.
    pub fn count(&self, cat: usize) -> i32 {
        self.counts[cat].load(Ordering::Relaxed)
    }

    /// Most mobs of a category around one player.
    pub fn limit(&self, cat: usize) -> i32 {
        self.plugin.limit(cat).unwrap_or(CATEGORIES[cat].1)
    }

    /// Sets whether the game rules allow mobs.
    pub fn set_rules(&self, mobs: bool) {
        self.rules.store(i32::from(mobs), Ordering::Relaxed);
    }

    // The rules let a category spawn.
    fn allows(&self, cat: usize) -> bool {
        self.rules.load(Ordering::Relaxed) != 0 && self.plugin.allows(cat == MONSTER)
    }

    // Ticks between the tries of a chunk. Only crowded worlds wait.
    fn wait(&self) -> u64 {
        (1 + self.spawnable() / CROWD).min(LONGEST_WAIT) as u64
    }

    // Starts the counts around the players of a tick.
    fn renew_caps(&self, around: &[Around], mobs: Option<&[(ChunkPos, usize)]>) {
        self.caps.write().renew(around, mobs);
        let Some(mobs) = mobs else {
            return;
        };
        let mut counts = [0; CATEGORIES.len()];
        for &(_, cat) in mobs {
            counts[cat] += 1;
        }
        for (all, n) in self.counts.iter().zip(counts) {
            all.store(n, Ordering::Relaxed);
        }
    }

    /// True when a player is close enough to the chunk for natural spawning.
    pub fn chunk_active(&self, c: ChunkPos) -> bool {
        self.chunks.read().contains(&chunk_key(c.x, c.z))
    }

    // The biome zoom seed of a world seed.
    fn zoom_seed(&self, seed: i64) -> i64 {
        let mut z = self.zoom.lock();
        match *z {
            Some((s, obf)) if s == seed => obf,
            _ => {
                let obf = magnetite_worldgen::biome::obfuscate_seed(seed);
                *z = Some((seed, obf));
                obf
            }
        }
    }
}

/// How many of a type one pick spawns.
#[derive(Debug, Clone, PartialEq)]
enum Count {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
    Clamped(Box<Count>, i32, i32),
    ClampedNormal(f32, f32, i32, i32),
    Trapezoid(i32, i32, i32),
    Weighted(Vec<(Count, i32)>),
}

impl Count {
    // A plain number or a typed provider.
    fn parse(v: &serde_json::Value) -> Option<Count> {
        if let Some(n) = v.as_i64() {
            return Some(Count::Constant(n as i32));
        }
        let int = |k: &str| {
            v.get(k)
                .and_then(serde_json::Value::as_i64)
                .map(|n| n as i32)
        };
        let float = |k: &str| {
            v.get(k)
                .and_then(serde_json::Value::as_f64)
                .map(|n| n as f32)
        };
        // A bare range reads as uniform.
        let ty = v
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("minecraft:uniform");
        Some(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "constant" => Count::Constant(int("value")?),
            "uniform" => Count::Uniform(int("min_inclusive")?, int("max_inclusive")?),
            "biased_to_bottom" => {
                Count::BiasedToBottom(int("min_inclusive")?, int("max_inclusive")?)
            }
            "very_biased_to_bottom" => {
                Count::VeryBiasedToBottom(int("min_inclusive")?, int("max_inclusive")?)
            }
            "clamped" => Count::Clamped(
                Box::new(Count::parse(v.get("source")?)?),
                int("min_inclusive")?,
                int("max_inclusive")?,
            ),
            "clamped_normal" => Count::ClampedNormal(
                float("mean")?,
                float("deviation")?,
                int("min_inclusive")?,
                int("max_inclusive")?,
            ),
            "trapezoid" => Count::Trapezoid(int("min")?, int("max")?, int("plateau")?),
            "weighted_list" => Count::Weighted(
                v.get("distribution")?
                    .as_array()?
                    .iter()
                    .filter_map(|e| {
                        let w = e.get("weight").and_then(serde_json::Value::as_i64)?;
                        Some((Count::parse(e.get("data")?)?, w as i32))
                    })
                    .collect(),
            ),
            _ => return None,
        })
    }

    fn sample(&self, rng: &mut Rng) -> i32 {
        let between = |rng: &mut Rng, lo: i32, hi: i32| rng.next_int(hi - lo + 1) + lo;
        match self {
            Count::Constant(n) => *n,
            Count::Uniform(lo, hi) => between(rng, *lo, *hi),
            Count::BiasedToBottom(lo, hi) => {
                let inner = rng.next_int(hi - lo + 1) + 1;
                lo + rng.next_int(inner)
            }
            Count::VeryBiasedToBottom(lo, hi) => {
                let a = rng.next_int(hi - lo + 1) + 1;
                let b = rng.next_int(a) + 1;
                lo + rng.next_int(b)
            }
            Count::Clamped(source, lo, hi) => source.sample(rng).max(*lo).min(*hi),
            Count::ClampedNormal(mean, dev, lo, hi) => {
                let n = mean + rng.next_gaussian() as f32 * dev;
                n.max(*lo as f32).min(*hi as f32) as i32
            }
            Count::Trapezoid(lo, hi, plateau) => {
                if *plateau == 0 && *hi == -lo {
                    return rng.next_int(hi + 1) - rng.next_int(hi + 1);
                }
                let range = hi - lo;
                if *plateau == range {
                    return between(rng, *lo, *hi);
                }
                let start = (range - plateau) / 2;
                let end = range - start;
                lo + between(rng, 0, end) + between(rng, 0, start)
            }
            Count::Weighted(list) => {
                let total: i32 = list.iter().map(|e| e.1).sum();
                if total <= 0 {
                    return 0;
                }
                let mut r = rng.next_int(total);
                for (c, w) in list {
                    r -= w;
                    if r < 0 {
                        return c.sample(rng);
                    }
                }
                0
            }
        }
    }
}

/// One spawn list entry of a biome.
#[derive(Debug, Clone)]
struct SpawnEntry {
    kind: &'static EntityTypeInfo,
    weight: i32,
    count: Count,
}

/// Charge a spawned mob adds and the most potential its spawn may meet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MobCost {
    charge: f64,
    budget: f64,
}

/// Spawn lists of a biome by category with the spawn costs by entity type id.
#[derive(Debug, Default)]
struct BiomeSpawns {
    lists: [Arc<[SpawnEntry]>; 7],
    costs: Vec<(u32, MobCost)>,
}

// A weighted spawn list.
fn spawn_list(v: &serde_json::Value) -> Vec<SpawnEntry> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let kind = e["type"].as_str().and_then(entities::by_name)?;
            let kind = if kind.category == "misc" {
                entities::by_name("minecraft:pig")?
            } else {
                kind
            };
            // Only types with mob support can spawn.
            magnetite_entity::Species::of(kind)?;
            Some(SpawnEntry {
                kind,
                weight: e["weight"].as_i64().unwrap_or(1) as i32,
                count: Count::parse(&e["count"])?,
            })
        })
        .collect()
}

// Spawn lists of a biome by network id.
fn biome_spawns(biome: u32) -> Arc<BiomeSpawns> {
    static CACHE: OnceLock<RwLock<HashMap<u32, Arc<BiomeSpawns>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache.read().get(&biome) {
        return s.clone();
    }
    let mut out = BiomeSpawns::default();
    // Data pack biomes may give the spawns as a plain value instead of a modifier.
    if let Some(json) = magnetite_data::biomes::json(biome) {
        let attr = &json["attributes"]["minecraft:gameplay/natural_mob_spawns"];
        let settings = attr.get("argument").unwrap_or(attr);
        for (i, (cat, _)) in CATEGORIES.iter().enumerate() {
            out.lists[i] = spawn_list(&settings["spawns_by_category"][cat]).into();
        }
        for (name, c) in settings["spawn_costs"].as_object().into_iter().flatten() {
            let (Some(kind), Some(charge), Some(budget)) = (
                entities::by_name(name),
                c["charge"].as_f64(),
                c["energy_budget"].as_f64(),
            ) else {
                continue;
            };
            out.costs.push((kind.id, MobCost { charge, budget }));
        }
    }
    let arc = Arc::new(out);
    cache.write().insert(biome, arc.clone());
    arc
}

fn pick<'a>(list: &'a [SpawnEntry], rng: &mut Rng) -> Option<&'a SpawnEntry> {
    let total: i32 = list.iter().map(|e| e.weight).sum();
    if total <= 0 {
        return None;
    }
    let mut r = rng.next_int(total);
    list.iter().find(|e| {
        r -= e.weight;
        r < 0
    })
}

// A biome in a biome tag.
pub(crate) fn biome_tagged(biome: u32, tag: &str) -> bool {
    let biome = i32::try_from(biome).unwrap_or(-1);
    magnetite_data::network::tags()
        .get("minecraft:worldgen/biome")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&biome))
}

// A block in a block tag.
fn block_tagged(state: u32, tag: &str) -> bool {
    let Some(b) = blocks::block_of_state(state) else {
        return false;
    };
    let id = magnetite_data::registries::BLOCK
        .id(b.name)
        .map_or(-1, |i| i as i32);
    magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get(tag))
        .is_some_and(|v| v.contains(&id))
}

// Highest non air block of a column.
fn surface(view: &LeaseView<'_, '_>, x: i32, z: i32) -> Option<i32> {
    let c = view.lease.chunk(ChunkPos::new(x >> 4, z >> 4)).ok()??;
    let top = c.sections.iter().rposition(|s| !s.is_empty())?;
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let base = c.section_y(top);
    (base..base + 16)
        .rev()
        .find(|&y| !blocks::is_air_state(c.block(lx, y, lz)))
}

// Entities that keep mobs from spawning into them.
fn blocks_building(kind: &EntityTypeInfo) -> bool {
    let n = kind.name.strip_prefix("minecraft:").unwrap_or(kind.name);
    kind.category != "misc"
        || n.ends_with("boat")
        || n.ends_with("raft")
        || n.ends_with("minecart")
        || matches!(
            n,
            "player" | "falling_block" | "tnt" | "end_crystal" | "armor_stand" | "mannequin"
        )
}

/// The world the natural spawner reads.
struct NaturalLevel<'v, 'a, 'l> {
    view: &'v LeaseView<'a, 'l>,
    facts: Facts,
}

impl NaturalLevel<'_, '_, '_> {
    fn chunk(&self, p: [i32; 3]) -> Option<&Chunk> {
        self.view
            .lease
            .chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))
            .ok()
            .flatten()
    }
}

impl SpawnLevel for NaturalLevel<'_, '_, '_> {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.view.block(p[0], p[1], p[2])
    }

    fn sky(&self, p: [i32; 3]) -> i32 {
        self.view.sky_light(p[0], p[1], p[2])
    }

    fn block_light(&self, p: [i32; 3]) -> i32 {
        self.view.block_light(p[0], p[1], p[2])
    }

    fn darken(&self) -> i32 {
        self.view.world.sky_darken
    }

    fn biome(&self, p: [i32; 3]) -> Option<u32> {
        original::chunk_biome(self.chunk(p)?, p)
    }

    fn surface(&self, x: i32, z: i32) -> i32 {
        match surface(self.view, x, z) {
            Some(top) => top + 1,
            None => self.chunk([x, 0, z]).map_or(i32::MIN, Chunk::min_y),
        }
    }

    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn survival_player_near(&self, at: Vec3, range: f64) -> bool {
        self.view.nearest_attackable(at, range).is_some()
    }

    fn occupied(&self, b: &Aabb) -> bool {
        let mut ids = Vec::new();
        self.view.ids_near(b, &mut ids);
        ids.into_iter().any(|id| {
            let Some(s) = self.view.entities.published(id).map(|p| p.read()) else {
                return false;
            };
            let Some(kind) = entities::by_id(s.kind) else {
                return false;
            };
            s.alive && blocks_building(kind) && s.bbox().intersects(b) && !self.view.spectator(id)
        })
    }

    fn free_chicken(&self, b: &Aabb) -> Option<i32> {
        let mut ids = Vec::new();
        self.view.ids_near(b, &mut ids);
        rules::chicken_in(self.view.entities, ids, self.view.world.dim, b)
    }

    fn collides(&self, b: &Aabb) -> bool {
        let mut solid = Vec::new();
        self.view.solids(b, &Shaper::NONE, &mut solid);
        !solid.is_empty() || !collect_boxes(self.view, b).is_empty()
    }

    fn in_structure(&self, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool {
        let get = |c: ChunkPos| self.view.lease.chunk(c).ok().flatten();
        structure_hit(&get, p, accept, false)
    }

    fn inhabited(&self, p: [i32; 3]) -> i64 {
        self.chunk(p).map_or(0, |c| c.meta.inhabited_time)
    }
}

// Most mobs of one kind a spawn attempt places at once.
fn max_cluster(kind: &EntityTypeInfo) -> i32 {
    match kind.name.strip_prefix("minecraft:").unwrap_or(kind.name) {
        "ghast" | "happy_ghast" | "pillager" => 1,
        "salmon" => 5,
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" | "llama"
        | "trader_llama" | "camel" | "camel_husk" => 6,
        "cod" | "pufferfish" | "tropical_fish" | "wolf" => 8,
        _ => 4,
    }
}

// Spawn cost of a type in the biome at a block.
fn cost_at(level: &impl SpawnLevel, kind: u32, p: [i32; 3]) -> Option<MobCost> {
    let b = level.biome(p)?;
    cost_in(b, kind)
}

fn cost_in(biome: u32, kind: u32) -> Option<MobCost> {
    biome_spawns(biome)
        .costs
        .iter()
        .find(|c| c.0 == kind)
        .map(|c| c.1)
}

// Potential times charge must stay in the budget.
fn within_budget(level: &impl SpawnLevel, state: &SpawnState, kind: u32, p: [i32; 3]) -> bool {
    let Some(cost) = cost_at(level, kind, p) else {
        return true;
    };
    let start = state.charges.read();
    let fresh = state.fresh.lock();
    potential_change(start.iter().chain(fresh.iter()), p, cost.charge) <= cost.budget
}

// Energy a charge at a block adds to the field of the other charges.
fn potential_change<'a>(
    charges: impl Iterator<Item = &'a ([i32; 3], f64)>,
    p: [i32; 3],
    charge: f64,
) -> f64 {
    if charge == 0.0 {
        return 0.0;
    }
    let mut potential = 0.0;
    for (q, c) in charges {
        let d2: i64 = (0..3).map(|i| i64::from(q[i] - p[i]).pow(2)).sum();
        potential += if d2 == 0 {
            f64::INFINITY
        } else {
            c / (d2 as f64).sqrt()
        };
    }
    potential * charge
}

/// Tries to spawn mobs in the chunks a tile owns.
pub(crate) fn spawn_tile(
    view: &LeaseView<'_, '_>,
    lease: &TileLease<'_>,
    state: &SpawnState,
    tick: u64,
    fx: &mut Vec<Effect>,
) {
    let tile = lease.tile();
    let mut rng = Rng::new(
        tick.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (tile.x as u64).wrapping_mul(31)
            ^ (tile.z as u64).wrapping_mul(0x85eb_ca6b),
    );
    let w = &view.world;
    let level = NaturalLevel {
        view,
        facts: Facts {
            dim: w.dim,
            sea: state.sea.load(Ordering::Relaxed),
            seed: w.seed,
            difficulty: w
                .rules
                .as_ref()
                .map_or_else(crate::survival::rules::difficulty, |r| r.difficulty as u8),
            monsters: state.plugin.allows(true),
            thundering: w.thundering,
            day_time: w.day_time,
            border: (w.border_center, w.border_size),
        },
    };
    let players = state.players.read();
    let caps = state.caps.read();
    let wait = state.wait();
    // Animals spawn on a slow cycle.
    let mut cats = [(0, 0); CATEGORIES.len()];
    let mut n = 0;
    for cat in 0..CATEGORIES.len() {
        let every = state.plugin.ticks(cat);
        let due = every != 0 && (every <= wait || tick % every < wait);
        if due && state.limit(cat) > 0 && state.allows(cat) {
            cats[n] = (cat, state.limit(cat));
            n += 1;
        }
    }
    let cats = &cats[..n];
    if cats.is_empty() {
        return;
    }
    for cpos in lease.ready_chunks() {
        let turn = tick.wrapping_add((cpos.x.wrapping_mul(7) ^ cpos.z) as u64);
        if !turn.is_multiple_of(wait)
            || !state.chunk_active(cpos)
            || !in_border(w, cpos)
            || !caps.reaches(cpos)
        {
            continue;
        }
        let Some(fullest) = caps.fullest(cpos) else {
            continue;
        };
        for &(cat, limit) in cats {
            let room = limit - fullest[cat];
            if room > 0 {
                let mut turn = Turn {
                    state,
                    caps: &caps,
                    players: &players,
                    room,
                };
                turn.spawn(&level, cpos, cat, &mut rng, fx);
            }
        }
    }
}

// A chunk lies whole inside the world border.
fn in_border(w: &WorldInfo, c: ChunkPos) -> bool {
    let (x, z) = (c.x * 16, c.z * 16);
    w.edges()
        .is_none_or(|e| e.holds_block(x, z) && e.holds_block(x + 15, z + 15))
}

// The spawn list at a spot.
fn mobs_at(level: &NaturalLevel<'_, '_, '_>, p: [i32; 3], cat: usize) -> Arc<[SpawnEntry]> {
    let get = |c: ChunkPos| level.view.lease.chunk(c).ok().flatten();
    if cat == MONSTER {
        let below = level.state([p[0], p[1] - 1, p[2]]);
        let bricks =
            blocks::block_of_state(below).is_some_and(|b| b.name == "minecraft:nether_bricks");
        if bricks
            && structure_hit(&get, p, &|id| id == "minecraft:fortress", true)
            && let Some(o) = &structure_lists("minecraft:fortress").lists[MONSTER]
        {
            return o.1.clone();
        }
    }
    if let Some(list) = structure_spawns(&get, p, cat) {
        return list;
    }
    level.biome(p).map_or_else(
        || Arc::from(Vec::new()),
        |b| biome_spawns(b).lists[cat].clone(),
    )
}

// A random entry of the list at a spot.
fn pick_at(
    level: &NaturalLevel<'_, '_, '_>,
    p: [i32; 3],
    cat: usize,
    rng: &mut Rng,
) -> Option<SpawnEntry> {
    // Most water ambient spawns fail in reduced biomes.
    if cat == WATER_AMBIENT
        && level
            .biome(p)
            .is_some_and(|b| biome_tagged(b, "minecraft:reduced_water_ambient_spawns"))
        && rng.next_float() < 0.98
    {
        return None;
    }
    pick(&mobs_at(level, p, cat), rng).cloned()
}

fn same_entry(a: &SpawnEntry, b: &SpawnEntry) -> bool {
    a.kind.id == b.kind.id && a.weight == b.weight && a.count == b.count
}

// The list, placement, rules and box of a type at a spot.
fn valid_for_type(
    level: &NaturalLevel<'_, '_, '_>,
    cat: usize,
    e: &SpawnEntry,
    p: [i32; 3],
    d2: f64,
    rng: &mut Rng,
) -> bool {
    let kind = e.kind;
    if kind.category == "misc" {
        return false;
    }
    let far = rules::despawn_distance(kind.category);
    if !rules::spawns_far(kind) && d2 > far * far {
        return false;
    }
    if !kind.summonable || !mobs_at(level, p, cat).iter().any(|x| same_entry(x, e)) {
        return false;
    }
    if !rules::position_ok(level, kind, p) || !rules::rules_ok(level, kind, p, rng) {
        return false;
    }
    let at = Vec3::new(
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    );
    !level.collides(&rules::spawn_box(kind, at))
}

// The rules of the created mob at its spot.
fn valid_for_mob(level: &impl SpawnLevel, kind: &EntityTypeInfo, at: Vec3, d2: f64) -> bool {
    let far = rules::despawn_distance(kind.category);
    if d2 > far * far && rules::removed_far(kind) {
        return false;
    }
    let p = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    rules::mob_ok(level, kind, p) && rules::obstruction_ok(level, kind, at)
}

/// What one category of one chunk may do this tick.
struct Turn<'a> {
    state: &'a SpawnState,
    caps: &'a Caps,
    players: &'a Players,
    // Most mobs it may add.
    room: i32,
}

impl Turn<'_> {
    // Up to three groups near a random spot of a chunk.
    fn spawn(
        &mut self,
        level: &NaturalLevel<'_, '_, '_>,
        cpos: ChunkPos,
        cat: usize,
        rng: &mut Rng,
        fx: &mut Vec<Effect>,
    ) {
        let (state, players) = (self.state, self.players);
        let view = level.view;
        let x = cpos.x * 16 + rng.next_int(16);
        let z = cpos.z * 16 + rng.next_int(16);
        let Ok(Some(c)) = view.lease.chunk(cpos) else {
            return;
        };
        let min_y = c.min_y();
        let top = surface(view, x, z).unwrap_or(min_y - 1);
        let y = rng.int_between(min_y, top + 1);
        if y < min_y + 1 {
            return;
        }
        if magnetite_data::block_data::is_redstone_conductor(view.block(x, y, z)) {
            return;
        }
        // A category the biome never spawns.
        let structures = matches!(
            c.meta.structures.get("References"),
            Some(magnetite_nbt::Tag::Compound(r)) if !r.is_empty()
        );
        if !structures
            && level
                .biome([x, y, z])
                .is_some_and(|b| biome_spawns(b).lists[cat].is_empty())
        {
            return;
        }
        let mut cluster = 0;
        for _ in 0..3 {
            let (mut px, mut pz) = (x, z);
            let mut entry: Option<SpawnEntry> = None;
            let mut group = Group::None;
            // The pick sets how many tries the group gets.
            let mut max = (rng.next_float() * 4.0).ceil() as i32;
            let mut tries = 0;
            while tries < max {
                tries += 1;
                px += rng.next_int(6) - rng.next_int(6);
                pz += rng.next_int(6) - rng.next_int(6);
                let p = [px, y, pz];
                let at = Vec3::new(f64::from(px) + 0.5, f64::from(y), f64::from(pz) + 0.5);
                let Some(d2) = players.nearest_until(at, TOO_CLOSE) else {
                    continue;
                };
                if !players.right_distance(d2, at) {
                    continue;
                }
                if entry.is_none() {
                    let Some(e) = pick_at(level, p, cat, rng) else {
                        break;
                    };
                    max = e.count.sample(rng);
                    entry = Some(e);
                }
                let Some(e) = &entry else {
                    continue;
                };
                let kind = e.kind;
                match pre_spawn(kind.name, p, SpawnReason::Natural, None) {
                    PreSpawn::Try => {}
                    refused => {
                        self.caps.refuse(ChunkPos::new(px >> 4, pz >> 4), cat);
                        if refused == PreSpawn::Abort {
                            return;
                        }
                        continue;
                    }
                }
                if !valid_for_type(level, cat, e, p, d2, rng)
                    || !within_budget(level, state, kind.id, p)
                {
                    continue;
                }
                let Some(mut mob) = new_mob(0, kind, at, magnetite_entity::entity_rng()) else {
                    return;
                };
                mob.yaw = rng.next_float() * 360.0;
                mob.head_yaw = mob.yaw;
                mob.body_yaw = mob.yaw;
                if !valid_for_mob(level, kind, at, d2) {
                    continue;
                }
                let reserve = || view.entities.reserve_id();
                let mut cx = Ctx {
                    level,
                    reason: Reason::Natural,
                    rng: &mut *rng,
                    reserve: &reserve,
                    out: Vec::new(),
                };
                groups::finalize(&mut mob, &mut group, &mut cx);
                let extra = cx.out;
                let reason = if kind.name == "minecraft:ocelot" && mob.is_young() {
                    SpawnReason::OcelotBaby
                } else {
                    SpawnReason::Natural
                };
                let Some(mob) = crate::plugin_events::spawn(mob, reason, None) else {
                    continue;
                };
                if let Some(c) = cost_at(level, kind.id, p) {
                    state.fresh.lock().push((p, c.charge));
                }
                fx.push(Effect::Spawn(Box::new(mob)));
                fx.extend(extra);
                self.caps.count(ChunkPos::new(px >> 4, pz >> 4), cat);
                cluster += 1;
                if cluster >= max_cluster(kind).min(self.room) {
                    return;
                }
                if groups::lone_fish(kind, &group) {
                    break;
                }
            }
        }
    }
}

// A chunk holds a biome with spawn costs in one of its sections.
fn chunk_costed(chunk: &Chunk) -> bool {
    chunk
        .sections
        .iter()
        .any(|s| s.biomes.maybe_has(|b| !biome_spawns(b).costs.is_empty()))
}

// Mobs that never count for spawning.
fn kept(e: &crate::game::GameEntity) -> bool {
    let Some(m) = e.mob() else {
        return false;
    };
    let carrying = m.x.name == "enderman"
        && matches!(
            e.meta.get(magnetite_data::entity_data::enderman::DATA_CARRY_STATE.index),
            Some(magnetite_protocol::types::MetaValue::OptionalBlockState(s)) if *s != 0
        );
    m.x.persistent || e.vehicle.is_some() || e.leash.is_some() || carrying
}

impl crate::game::Game {
    /// Refreshes the spawn caps at the start of the entity stage.
    pub(crate) fn begin_spawning(&self) {
        use magnetite_command::rules::id as rule;
        if self.tick % 600 == 1 {
            crate::mob_world::note_day();
        }
        let state = &self.mob_spawn;
        let r = &self.world.cmd.rules;
        let dim = self.dims.active;
        let mobs = r.bool(rule::SPAWN_MOBS);
        state.set_rules(mobs);
        if state.plugin.undecided() {
            self.renew_monsters();
        }
        // The event and the limits only matter while something may spawn.
        let spawning = mobs && (state.allows(MONSTER) || state.allows(CREATURE));
        let mut all = Vec::new();
        let mut around = Vec::new();
        let mut counted = Vec::new();
        let view = crate::host_world_queries::send_of(dim, self.config.view_distance);
        for (id, v) in self.world_views() {
            let Some(s) = self.entities.published(*id).map(|p| p.read()) else {
                continue;
            };
            // Safe because this runs on the tick thread between stages.
            let e = unsafe { self.entities.get_shared(*id) };
            if !e.is_none_or(crate::plugin_player::affects_spawning) {
                continue;
            }
            let spectator = e
                .and_then(|e| e.player())
                .is_some_and(|p| p.game_mode == magnetite_command::GameMode::Spectator);
            let chunk = ChunkPos::of_block(s.x, s.z);
            all.push(chunk);
            let mut near = Around::new(*id, chunk, self.player_sim_distance(*id));
            let radius = view.min(v.view_distance()).min(SPAWN_RANGE);
            let radius = spawning.then(|| natural_spawns(*id, radius)).flatten();
            if let Some(radius) = radius.filter(|_| !spectator) {
                let blocks = f64::from(radius * 16);
                near.spawns = Some(([s.x, s.z], blocks * blocks));
            }
            around.push(near);
            if s.alive && !spectator {
                counted.push([s.x, s.y, s.z]);
            }
        }
        state.sea.store(self.sea_level(), Ordering::Relaxed);
        let respawn = (dim == 0).then(|| self.spawn_block());
        // Large crowds move too often to follow every step.
        let refresh = all.len() <= FOLLOWED || self.tick % 10 == 1;
        let changes = state.begin(&all, &counted, respawn, refresh);
        let recount = spawning && !around.is_empty();
        let mobs_now = recount.then(|| self.counted_mobs()).flatten();
        state.renew_caps(&around, mobs_now.as_deref());
        self.track_costed(changes);
        self.collect_charges(mobs);
    }

    // Chunk and category of every mob that counts for the limits. None to keep the last count.
    fn counted_mobs(&self) -> Option<Vec<(ChunkPos, usize)>> {
        let mobs = self.mob_spawn.mobs.lock();
        let every = 1 + (mobs.len() / MANY_MOBS) as u64;
        if !self.tick.is_multiple_of(every) {
            return None;
        }
        let of = |&id: &i32| {
            // Safe because this runs on the tick thread between the stages.
            let e = unsafe { self.entities.get_shared(id) }?;
            let natural = matches!(e.birth.reason, SpawnReason::Natural | SpawnReason::ChunkGen);
            if !natural || e.removed || kept(e) {
                return None;
            }
            Some((ChunkPos::of_block(e.pos.x, e.pos.z), category_of(e.kind)?))
        };
        Some(mobs.iter().filter_map(of).collect())
    }

    // Keeps the spawnable chunks with spawn cost biomes.
    fn track_costed(&self, changes: Vec<(ChunkPos, bool)>) {
        let state = &self.mob_spawn;
        let mut costed = state.costed.lock();
        for (c, on) in changes {
            if on {
                costed.queue.push_back(c);
            } else {
                costed.active.remove(&chunk_key(c.x, c.z));
            }
        }
        let n = costed.queue.len().min(COSTED_BUDGET);
        for _ in 0..n {
            let Some(c) = costed.queue.pop_front() else {
                break;
            };
            if !state.chunk_active(c) {
                continue;
            }
            let Some(cell) = self.chunks.get(&c) else {
                costed.queue.push_back(c);
                continue;
            };
            // Safe because this runs on the tick thread between the stages.
            if !chunk_costed(unsafe { cell.get() }) {
                continue;
            }
            // Zoomed biomes reach a little into the neighbours.
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let n = ChunkPos::new(c.x + dx, c.z + dz);
                    if state.chunk_active(n) {
                        costed.active.insert(chunk_key(n.x, n.z));
                    }
                }
            }
        }
    }

    // The charges of every mob in spawn cost chunks that counts for spawning.
    fn collect_charges(&self, spawning: bool) {
        let state = &self.mob_spawn;
        let costed = state.costed.lock();
        let mut charges = Vec::new();
        // Nothing spawns.
        if spawning && !costed.active.is_empty() {
            let zoom = state.zoom_seed(self.world_seed(self.dims.active));
            for &key in &costed.active {
                let Some(cell) = self.chunks.get(&key_chunk(key)) else {
                    continue;
                };
                // Safe because this runs on the tick thread between the stages.
                let chunk = unsafe { cell.get() };
                for &id in &chunk.entities {
                    // Safe because this runs on the tick thread between the stages.
                    let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                        continue;
                    };
                    if e.removed || e.kind.category == "misc" || kept(e) {
                        continue;
                    }
                    let q = [
                        mth::floor(e.pos.x),
                        mth::floor(e.pos.y),
                        mth::floor(e.pos.z),
                    ];
                    let cost = self
                        .level_biome(zoom, q)
                        .and_then(|b| cost_in(b, e.kind.id));
                    if let Some(c) = cost.filter(|c| c.charge != 0.0) {
                        charges.push((q, c.charge));
                    }
                }
            }
        }
        *state.charges.write() = charges;
    }
}

/// One override of a structure.
type Override = Option<(bool, Arc<[SpawnEntry]>)>;

/// Spawn overrides of a structure by category.
#[derive(Default)]
struct StructureSpawns {
    lists: [Override; 7],
}

// Spawn lists structures override.
fn structure_lists(id: &str) -> Arc<StructureSpawns> {
    static CACHE: OnceLock<RwLock<HashMap<String, Arc<StructureSpawns>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache.read().get(id) {
        return s.clone();
    }
    let mut out = StructureSpawns::default();
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    if let Some(json) = magnetite_data::files::data_json(&format!("worldgen/structure/{path}.json"))
    {
        for (i, (cat, _)) in CATEGORIES.iter().enumerate() {
            let o = &json["spawn_overrides"][cat];
            if o.is_object() {
                let full = o["bounding_box"].as_str() == Some("full");
                out.lists[i] = Some((full, spawn_list(&o["spawns"]).into()));
            }
        }
    }
    let arc = Arc::new(out);
    cache.write().insert(id.to_owned(), arc.clone());
    arc
}

fn inside(bb: &[i32], x: i32, y: i32, z: i32) -> bool {
    bb.len() == 6
        && (bb[0]..=bb[3]).contains(&x)
        && (bb[1]..=bb[4]).contains(&y)
        && (bb[2]..=bb[5]).contains(&z)
}

// The first structure holding a block by its pieces or whole box.
fn structure_at<'c>(
    get: &dyn Fn(ChunkPos) -> Option<&'c Chunk>,
    p: [i32; 3],
    full_of: &dyn Fn(&str) -> Option<bool>,
) -> Option<String> {
    use magnetite_nbt::Tag;
    let here = get(ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
    let Some(Tag::Compound(refs)) = here.meta.structures.get("References") else {
        return None;
    };
    for (id, list) in refs {
        let Tag::LongArray(chunks) = list else {
            continue;
        };
        let Some(full) = full_of(id.as_str()) else {
            continue;
        };
        for packed in chunks {
            let (cx, cz) = (*packed as i32, (*packed >> 32) as i32);
            let Some(c) = get(ChunkPos::new(cx, cz)) else {
                continue;
            };
            let Some(Tag::Compound(starts)) = c.meta.structures.get("starts") else {
                continue;
            };
            let Some(Tag::Compound(start)) = starts.get(id) else {
                continue;
            };
            let Some(Tag::List(children)) = start.get("Children") else {
                continue;
            };
            let mut all: Option<[i32; 6]> = None;
            let mut hit = false;
            for ch in children {
                let Tag::Compound(ch) = ch else {
                    continue;
                };
                let Some(Tag::IntArray(bb)) = ch.get("BB") else {
                    continue;
                };
                if bb.len() != 6 {
                    continue;
                }
                hit |= inside(bb, p[0], p[1], p[2]);
                let a = all.get_or_insert([bb[0], bb[1], bb[2], bb[3], bb[4], bb[5]]);
                for i in 0..3 {
                    a[i] = a[i].min(bb[i]);
                    a[i + 3] = a[i + 3].max(bb[i + 3]);
                }
            }
            if full {
                hit = all.is_some_and(|a| inside(&a, p[0], p[1], p[2]));
            }
            if hit {
                return Some(id.clone());
            }
        }
    }
    None
}

// A structure the filter accepts holds a block.
fn structure_hit<'c>(
    get: &dyn Fn(ChunkPos) -> Option<&'c Chunk>,
    p: [i32; 3],
    accept: &dyn Fn(&str) -> bool,
    full: bool,
) -> bool {
    structure_at(get, p, &|id| accept(id).then_some(full)).is_some()
}

// Spawn list of the structure around a block that overrides a category.
fn structure_spawns<'c>(
    get: &dyn Fn(ChunkPos) -> Option<&'c Chunk>,
    p: [i32; 3],
    cat: usize,
) -> Option<Arc<[SpawnEntry]>> {
    let full_of = |id: &str| structure_lists(id).lists[cat].as_ref().map(|o| o.0);
    let id = structure_at(get, p, &full_of)?;
    structure_lists(&id).lists[cat]
        .as_ref()
        .map(|o| o.1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kinds(list: &[SpawnEntry]) -> Vec<&str> {
        list.iter().map(|e| e.kind.name).collect()
    }

    fn biome(name: &str) -> Arc<BiomeSpawns> {
        biome_spawns(magnetite_world::biome_id(name))
    }

    #[test]
    fn the_nearest_player_is_the_same_with_a_grid() {
        let mut rng = Rng::new(7);
        let mut spot = |range: i32| {
            let mut side = || f64::from(rng.next_int(range * 2) - range) + 0.25;
            [side(), side() / 8.0, side()]
        };
        let list: Vec<[f64; 3]> = (0..200).map(|_| spot(300)).collect();
        let grid = Players::of(&list, None);
        assert!(!grid.cells.is_empty(), "too few players");
        for _ in 0..500 {
            let at = Vec3::from_array(spot(500));
            let real = list
                .iter()
                .map(|p| at.distance_sqr(Vec3::from_array(*p)))
                .fold(f64::INFINITY, f64::min);
            let found = grid.nearest(at).unwrap();
            // Farther than any rule asks.
            let far = 128.0 * 128.0;
            assert!(found == real || real > far && found > far, "{found} {real}");
            let soon = grid.nearest_until(at, TOO_CLOSE).unwrap();
            assert_eq!(soon <= TOO_CLOSE, real <= TOO_CLOSE);
        }
    }

    #[test]
    fn vanilla_biomes_bring_every_category_and_their_costs() {
        let lists = biome("minecraft:plains");
        assert!(kinds(&lists.lists[CREATURE]).contains(&"minecraft:cow"));
        assert!(kinds(&lists.lists[MONSTER]).contains(&"minecraft:zombie"));
        assert_eq!(kinds(&lists.lists[2]), ["minecraft:bat"]);
        assert_eq!(kinds(&lists.lists[4]), ["minecraft:glow_squid"]);
        let ocean = biome("minecraft:warm_ocean");
        assert!(!ocean.lists[WATER_AMBIENT].is_empty());
        assert!(!ocean.lists[5].is_empty(), "water creatures");
        assert_eq!(
            kinds(&biome("minecraft:lush_caves").lists[3]),
            ["minecraft:axolotl"]
        );
        let skeleton = entities::by_name("minecraft:skeleton").unwrap().id;
        let valley = biome("minecraft:soul_sand_valley");
        let cost = valley.costs.iter().find(|c| c.0 == skeleton).unwrap().1;
        assert_eq!((cost.charge, cost.budget), (0.7, 0.15));
        assert!(lists.costs.is_empty());
    }

    #[test]
    fn data_pack_biomes_bring_every_entry_form() {
        let clamped = json!({"type": "minecraft:clamped", "min_inclusive": 2, "max_inclusive": 4,
            "source": {"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": 9}});
        let id = magnetite_data::biomes::add(
            "spawning_test:meadow",
            json!({"attributes": {"minecraft:gameplay/natural_mob_spawns": {
                "spawns_by_category": {
                    "monster": [{"type": "minecraft:zombie", "count": 2, "weight": 5}],
                    "creature": [{"type": "minecraft:sheep", "weight": 4,
                        "count": {"min_inclusive": 1, "max_inclusive": 3}}],
                    "ambient": [{"type": "minecraft:bat", "weight": 1,
                        "count": {"type": "minecraft:biased_to_bottom", "min_inclusive": 1, "max_inclusive": 8}}],
                    "water_ambient": [{"type": "minecraft:cod", "weight": 2,
                        "count": {"type": "minecraft:weighted_list", "distribution": [
                            {"data": 3, "weight": 1}, {"data": clamped, "weight": 1}]}}],
                    "axolotls": [{"type": "minecraft:armor_stand", "count": 1, "weight": 1}]
                },
                "spawn_costs": {"minecraft:zombie": {"charge": 0.5, "energy_budget": 0.2}}
            }}}),
            Vec::new(),
        );
        let lists = biome_spawns(id);
        assert_eq!(kinds(&lists.lists[MONSTER]), ["minecraft:zombie"]);
        assert_eq!(lists.lists[MONSTER][0].count, Count::Constant(2));
        assert_eq!(lists.lists[CREATURE][0].count, Count::Uniform(1, 3));
        assert_eq!(kinds(&lists.lists[2]), ["minecraft:bat"]);
        assert_eq!(kinds(&lists.lists[WATER_AMBIENT]), ["minecraft:cod"]);
        // A misc type spawns a pig.
        assert_eq!(kinds(&lists.lists[3]), ["minecraft:pig"]);
        let zombie = entities::by_name("minecraft:zombie").unwrap().id;
        let cost = MobCost {
            charge: 0.5,
            budget: 0.2,
        };
        assert_eq!(lists.costs, [(zombie, cost)]);
        let mut rng = Rng::new(9);
        for _ in 0..200 {
            let n = lists.lists[WATER_AMBIENT][0].count.sample(&mut rng);
            assert!((2..=4).contains(&n), "{n}");
            let b = lists.lists[2][0].count.sample(&mut rng);
            assert!((1..=8).contains(&b), "{b}");
        }
    }

    #[test]
    fn counts_sample_like_the_vanilla_providers() {
        let mut a = Rng::new(4);
        let mut b = Rng::new(4);
        // A constant draws nothing from the random.
        assert_eq!(Count::Constant(7).sample(&mut a), 7);
        assert_eq!(a.next_int(1000), b.next_int(1000));
        let parse = |v| Count::parse(&v).expect("a count");
        let trap = parse(json!({"type": "minecraft:trapezoid", "min": -3, "max": 3, "plateau": 0}));
        let normal = parse(json!({"type": "minecraft:clamped_normal", "mean": 2.0,
            "deviation": 9.0, "min_inclusive": 0, "max_inclusive": 4}));
        let very = parse(json!({"type": "minecraft:very_biased_to_bottom",
            "min_inclusive": 5, "max_inclusive": 6}));
        for _ in 0..300 {
            assert!((-3..=3).contains(&trap.sample(&mut a)));
            assert!((0..=4).contains(&normal.sample(&mut a)));
            assert!((5..=6).contains(&very.sample(&mut a)));
        }
        assert!(Count::parse(&json!({"type": "minecraft:nonsense"})).is_none());
    }

    #[test]
    fn spawn_costs_keep_charged_mobs_apart() {
        // A skeleton of the soul sand valley charges 0.7 against a budget of 0.15.
        let near = [([0, 64, 0], 0.7)];
        assert!(potential_change(near.iter(), [3, 64, 0], 0.7) > 0.15);
        assert!(potential_change(near.iter(), [4, 64, 0], 0.7) <= 0.15);
        assert_eq!(
            potential_change(near.iter(), [0, 64, 0], 0.7),
            f64::INFINITY
        );
        assert_eq!(potential_change(near.iter(), [1, 64, 0], 0.0), 0.0);
        // Far charges add up.
        let ring: Vec<([i32; 3], f64)> = (0..8).map(|i| ([20 * i, 64, 30], 0.7)).collect();
        let one = potential_change(ring[..1].iter(), [0, 64, 0], 0.7);
        assert!(potential_change(ring.iter(), [0, 64, 0], 0.7) > one);
    }

    #[test]
    fn clusters_stop_at_the_type_size() {
        let kind = |n: &str| entities::by_name(n).unwrap();
        assert_eq!(max_cluster(kind("minecraft:salmon")), 5);
        assert_eq!(max_cluster(kind("minecraft:ghast")), 1);
        assert_eq!(max_cluster(kind("minecraft:zombie")), 4);
    }
}
