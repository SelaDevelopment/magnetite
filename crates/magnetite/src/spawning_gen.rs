// The first animals of a new chunk, like spawnOriginalMobs and spawnMobsForChunkGeneration.

use super::groups::{self, Ctx, Group, NewMob};
use super::rules::{self, Facts, Placement, Reason, SpawnLevel};
use super::{CREATURE, SpawnEntry, biome_spawns};
use crate::game::Game;
use crate::worlds::Gen;
use magnetite_data::blocks;
use magnetite_data::entities::EntityTypeInfo;
use magnetite_entity::{Aabb, Effect, Rng, Vec3};
use magnetite_world::{Chunk, ChunkPos};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Chance of a creature group per try when the biome sets none, like the vanilla default.
const DEFAULT_PROBABILITY: f32 = 0.1;

// True unless noise settings turn mob generation off, read once per named settings.
fn noise_spawns(settings: &serde_json::Value) -> bool {
    let read = |v: &serde_json::Value| !v["disable_mob_generation"].as_bool().unwrap_or(false);
    let serde_json::Value::String(name) = settings else {
        return read(settings);
    };
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *cache.entry(name.clone()).or_insert_with(|| {
        let path = name.strip_prefix("minecraft:").unwrap_or(name);
        magnetite_data::files::data_json(&format!("worldgen/noise_settings/{path}.json"))
            .is_none_or(|v| read(&v))
    })
}

/// True when the generator of a world spawns the first mobs of its chunks.
pub(crate) fn generator_spawns(g: &Gen) -> bool {
    match g {
        Gen::Noise { settings, .. } => noise_spawns(settings),
        Gen::Plugin { base, .. } => generator_spawns(base),
        Gen::Flat { .. } | Gen::Debug => false,
    }
}

fn is_leaves(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name.ends_with("_leaves"))
}

// A block that stops motion or holds fluid, like the motion blocking heightmaps.
fn blocks_motion(state: u32, leaves: bool) -> bool {
    let name = blocks::block_of_state(state).map_or("", |b| b.name);
    let solid =
        blocks::is_solid(state) && !matches!(name, "minecraft:cobweb" | "minecraft:bamboo_sapling");
    (solid || blocks::fluid(state) != blocks::Fluid::None) && (leaves || !is_leaves(state))
}

/// Tells whether a piece of an accepted structure holds a block.
pub(crate) type StructureTest<'a> = &'a dyn Fn([i32; 3], &dyn Fn(&str) -> bool) -> bool;

/// The chunk being populated, the region of the spawn step, with its biomes and structures.
pub(crate) struct GenLevel<'a> {
    /// The new chunk.
    pub chunk: &'a Chunk,
    /// World facts.
    pub facts: Facts,
    /// True when the dimension has a ceiling.
    pub ceiling: bool,
    /// Full resolution biome at a block.
    pub biome: &'a dyn Fn([i32; 3]) -> Option<u32>,
    /// Structure pieces around a block.
    pub structures: StructureTest<'a>,
}

impl GenLevel<'_> {
    fn inside(&self, p: [i32; 3]) -> bool {
        p[0] >> 4 == self.chunk.pos.x && p[2] >> 4 == self.chunk.pos.z && self.chunk.in_height(p[1])
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if !self.inside([x, y, z]) {
            return 0;
        }
        self.chunk.block((x & 15) as usize, y, (z & 15) as usize)
    }

    // First free y above the highest motion blocking block, like the heightmaps.
    fn height(&self, x: i32, z: i32, leaves: bool) -> i32 {
        let c = self.chunk;
        let top = c
            .sections
            .iter()
            .rposition(|s| !s.is_empty())
            .map_or(c.min_y(), |i| c.section_y(i) + 15);
        (c.min_y()..=top)
            .rev()
            .find(|&y| blocks_motion(self.block(x, y, z), leaves))
            .map_or(c.min_y(), |y| y + 1)
    }

    // Like getTopNonCollidingPos with the adjustment of the placement type.
    fn top_spawn(&self, kind: &EntityTypeInfo, x: i32, z: i32) -> i32 {
        let min_y = self.chunk.min_y();
        let mut y = self.height(x, z, rules::leaves_heightmap(kind));
        if self.ceiling {
            loop {
                y -= 1;
                if blocks::is_air_state(self.block(x, y, z)) || y <= min_y {
                    break;
                }
            }
            loop {
                y -= 1;
                if !(blocks::is_air_state(self.block(x, y, z)) && y > min_y) {
                    break;
                }
            }
        }
        // A floor walkers stand inside moves the spot down into it, like adjustSpawnPosition.
        if rules::placement(kind) == Placement::Ground
            && rules::pathfindable_land(self.block(x, y - 1, z))
        {
            y -= 1;
        }
        y
    }
}

impl SpawnLevel for GenLevel<'_> {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.block(p[0], p[1], p[2])
    }

    fn sky(&self, p: [i32; 3]) -> i32 {
        if !self.inside(p) {
            return if p[1] >= self.chunk.max_y() { 15 } else { 0 };
        }
        i32::from(
            self.chunk
                .light
                .sky_at((p[0] & 15) as usize, p[1], (p[2] & 15) as usize),
        )
    }

    fn block_light(&self, p: [i32; 3]) -> i32 {
        if !self.inside(p) {
            return 0;
        }
        i32::from(
            self.chunk
                .light
                .block_at((p[0] & 15) as usize, p[1], (p[2] & 15) as usize),
        )
    }

    fn darken(&self) -> i32 {
        0
    }

    fn biome(&self, p: [i32; 3]) -> Option<u32> {
        (self.biome)(p)
    }

    fn surface(&self, x: i32, z: i32) -> i32 {
        let c = self.chunk;
        let top = c
            .sections
            .iter()
            .rposition(|s| !s.is_empty())
            .map_or(c.min_y(), |i| c.section_y(i) + 15);
        (c.min_y()..=top)
            .rev()
            .find(|&y| !blocks::is_air_state(self.block(x, y, z)))
            .map_or(c.min_y(), |y| y + 1)
    }

    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn survival_player_near(&self, _at: Vec3, _range: f64) -> bool {
        false
    }

    fn occupied(&self, _b: &Aabb) -> bool {
        false
    }

    fn collides(&self, b: &Aabb) -> bool {
        let lo = [b.min.x, b.min.y, b.min.z];
        let hi = [b.max.x, b.max.y, b.max.z];
        for x in lo[0].floor() as i32..=hi[0].floor() as i32 {
            for y in lo[1].floor() as i32 - 1..=hi[1].floor() as i32 {
                for z in lo[2].floor() as i32..=hi[2].floor() as i32 {
                    let cell = [f64::from(x), f64::from(y), f64::from(z)];
                    let hit = blocks::collision_boxes(self.block(x, y, z))
                        .iter()
                        .any(|s| {
                            (0..3).all(|i| cell[i] + s[i] < hi[i] && cell[i] + s[i + 3] > lo[i])
                        });
                    if hit {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn in_structure(&self, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool {
        (self.structures)(p, accept)
    }

    fn inhabited(&self, _p: [i32; 3]) -> i64 {
        0
    }
}

// The legacy random a chunk spawns its first mobs with, like setDecorationSeed.
fn decoration_random(seed: i64, x: i32, z: i32) -> Rng {
    let mut r = Rng::new(seed as u64);
    let xs = r.next_long() | 1;
    let zs = r.next_long() | 1;
    let mixed = (i64::from(x).wrapping_mul(xs)).wrapping_add(i64::from(z).wrapping_mul(zs)) ^ seed;
    Rng::new(mixed as u64)
}

/// The random of the region the spawn step runs in, like the worldgen region random.
pub(crate) fn region_random(
    factory: magnetite_worldgen::random::PositionalRandomFactory,
    pos: ChunkPos,
) -> Rng {
    use magnetite_worldgen::random::{PositionalRandomFactory as F, mth_get_seed};
    let p = mth_get_seed(pos.x * 16, 0, pos.z * 16);
    match factory {
        F::Xoroshiro { lo, hi } => Rng::from_state((p ^ lo) as u64, hi as u64),
        F::Legacy { seed } => Rng::new((p ^ seed) as u64),
    }
}

// Chance of a creature group per try, like the creature world gen spawn probability attribute.
fn probability(biome: u32) -> f32 {
    let Some(json) = magnetite_data::biomes::json(biome) else {
        return DEFAULT_PROBABILITY;
    };
    let v = &json["attributes"]["minecraft:gameplay/creature_world_gen_spawn_probability"];
    v.as_f64()
        .or_else(|| v["argument"].as_f64())
        .map_or(DEFAULT_PROBABILITY, |p| p as f32)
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

/// One finalized mob of the spawn step with the spawns and mounts that follow it.
pub(crate) struct Placed {
    pub mob: NewMob,
    pub extra: Vec<Effect>,
}

/// The creatures a new chunk starts with, like spawnMobsForChunkGeneration.
pub(crate) fn plan(
    level: &GenLevel<'_>,
    seed: i64,
    spawn_biome: u32,
    chance_biome: u32,
    region: &mut Rng,
    reserve: &dyn Fn() -> i32,
) -> Vec<Placed> {
    let lists = biome_spawns(spawn_biome);
    let mobs = &lists.lists[CREATURE];
    let mut out = Vec::new();
    if mobs.is_empty() {
        return out;
    }
    let chance = probability(chance_biome);
    let chunk = level.chunk;
    let (xo, zo) = (chunk.pos.x * 16, chunk.pos.z * 16);
    let mut rng = decoration_random(seed, xo, zo);
    while rng.next_float() < chance {
        let Some(entry) = pick(mobs, &mut rng) else {
            continue;
        };
        let kind = entry.kind;
        let count = entry.count.sample(&mut rng);
        let mut group = Group::None;
        let (mut x, mut z) = (xo + rng.next_int(16), zo + rng.next_int(16));
        let (start_x, start_z) = (x, z);
        for _ in 0..count {
            let mut success = false;
            let mut attempts = 0;
            while !success && attempts < 4 {
                attempts += 1;
                let y = level.top_spawn(kind, x, z);
                if kind.summonable && rules::position_ok(level, kind, [x, y, z]) {
                    let w = f64::from(kind.width);
                    let fx = f64::from(x).clamp(f64::from(xo) + w, f64::from(xo) + 16.0 - w);
                    let fz = f64::from(z).clamp(f64::from(zo) + w, f64::from(zo) + 16.0 - w);
                    let at = Vec3::new(fx, f64::from(y), fz);
                    let p = [fx.floor() as i32, y, fz.floor() as i32];
                    // A failed box or rule tries the same spot again, like the vanilla continue.
                    if level.collides(&rules::spawn_box(kind, at))
                        || !rules::rules_ok(level, kind, p, region)
                    {
                        continue;
                    }
                    let Some(mut mob) =
                        magnetite_entity::new_mob(0, kind, at, magnetite_entity::entity_rng())
                    else {
                        continue;
                    };
                    let yaw = rng.next_float() * 360.0;
                    mob.yaw = yaw;
                    mob.head_yaw = yaw;
                    mob.body_yaw = yaw;
                    if rules::mob_ok(level, kind, p) && rules::obstruction_ok(level, kind, at) {
                        let mut cx = Ctx {
                            level,
                            reason: Reason::ChunkGen,
                            rng: region,
                            reserve,
                            out: Vec::new(),
                        };
                        groups::finalize(&mut mob, &mut group, &mut cx);
                        let extra = cx.out;
                        out.push(Placed { mob, extra });
                        success = true;
                    }
                }
                x += rng.next_int(5) - rng.next_int(5);
                z += rng.next_int(5) - rng.next_int(5);
                while x < xo || x >= xo + 16 || z < zo || z >= zo + 16 {
                    x = start_x + rng.next_int(5) - rng.next_int(5);
                    z = start_z + rng.next_int(5) - rng.next_int(5);
                }
            }
        }
    }
    out
}

/// Stored biome of a chunk at a block, the top or bottom section for heights outside it.
pub(crate) fn chunk_biome(chunk: &Chunk, p: [i32; 3]) -> Option<u32> {
    let y = p[1].clamp(chunk.min_y(), chunk.max_y());
    let s = &chunk.sections[chunk.section_index(y)?];
    let (lx, ly, lz) = ((p[0] & 15) >> 2, (y & 15) >> 2, (p[2] & 15) >> 2);
    Some(s.biomes.get(((ly << 4) | (lz << 2) | lx) as usize))
}

impl Game {
    /// Spawns the first animals of a chunk the generator just made, like the spawn step.
    pub(crate) fn spawn_original_mobs(&mut self, pos: ChunkPos) {
        use magnetite_command::rules::id as rule;
        if !self.world.cmd.rules.bool(rule::SPAWN_MOBS) {
            return;
        }
        let dim = self.dims.active;
        let Some(def) = self.worlds.get(dim) else {
            return;
        };
        if !generator_spawns(&def.generator) {
            return;
        }
        // A plugin generator decides per chunk, like shouldGenerateMobs.
        if let Gen::Plugin { flags, .. } = &def.generator
            && flags & crate::plugin_gen::GENERATOR != 0
            && !crate::plugin_gen::generates_mobs(dim, pos)
        {
            return;
        }
        let (seed, sea) = (def.seed, crate::worlds::sea_level(&def.generator));
        let info = self.world_info();
        let facts = Facts {
            dim,
            sea,
            seed,
            difficulty: crate::survival::rules::difficulty(),
            thundering: info.thundering,
            day_time: info.day_time,
            border: (info.border_center, info.border_size),
        };
        let mut region = match self.chunkgen.as_ref() {
            Some(cg) => region_random(
                cg.generator()
                    .random_state()
                    .positional_for("minecraft:worldgen_region_random"),
                pos,
            ),
            None => Rng::new(seed as u64 ^ (pos.x as u64) << 32 ^ pos.z as u32 as u64),
        };
        let zoom = magnetite_worldgen::biome::obfuscate_seed(seed);
        let placed = {
            let Some(cell) = self.chunks.get(&pos) else {
                return;
            };
            // Safe because this runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            let corner = [pos.x * 16, chunk.max_y(), pos.z * 16];
            let Some(chance_biome) = chunk_biome(chunk, corner) else {
                return;
            };
            let spawn_biome = self.zoomed_biome(zoom, corner).unwrap_or(chance_biome);
            let biome = |p: [i32; 3]| self.zoomed_biome(zoom, p);
            let structures =
                |p: [i32; 3], accept: &dyn Fn(&str) -> bool| self.structure_piece_at(p, accept);
            let level = GenLevel {
                chunk,
                facts,
                ceiling: magnetite_data::dims::type_of(dim).has_ceiling,
                biome: &biome,
                structures: &structures,
            };
            let entities = &self.entities;
            let reserve = || entities.reserve_id();
            plan(
                &level,
                seed,
                spawn_biome,
                chance_biome,
                &mut region,
                &reserve,
            )
        };
        for p in placed {
            let mob = p.mob;
            let reason = crate::plugin_events::reason::CHUNK_GEN;
            if crate::plugin_events::spawn(mob.kind.name, mob.pos.to_array(), reason, Some(dim)) {
                continue;
            }
            self.add_entity(magnetite_entity::spawned(mob));
            self.apply_effects(p.extra);
        }
    }

    // Full resolution biome at a block like BiomeManager getBiome, also for unloaded neighbours.
    pub(super) fn zoomed_biome(&self, zoom: i64, p: [i32; 3]) -> Option<u32> {
        let (qx, qy, qz) = magnetite_worldgen::biome::zoom_quart(zoom, p[0], p[1], p[2]);
        let cpos = ChunkPos::new(qx >> 2, qz >> 2);
        if let Some(cell) = self.chunks.get(&cpos) {
            // Safe because this runs on the tick thread outside the stages.
            return chunk_biome(unsafe { cell.get() }, [qx << 2, qy << 2, qz << 2]);
        }
        let g = self.chunkgen.as_ref()?.generator();
        let (min_y, max_y) = magnetite_data::dims::y_range(self.dims.active);
        Some(g.biome_at(qx, qy.clamp(min_y >> 2, max_y >> 2), qz).id)
    }

    // A piece of an accepted structure holds a block, read from the loaded chunks.
    fn structure_piece_at(&self, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool {
        let get = |c: ChunkPos| {
            // Safe because this runs on the tick thread outside the stages.
            self.chunks.get(&c).map(|cell| unsafe { cell.get() })
        };
        super::structure_hit(&get, p, accept, false)
    }
}

#[cfg(test)]
#[path = "spawning_gen_tests.rs"]
mod tests;
