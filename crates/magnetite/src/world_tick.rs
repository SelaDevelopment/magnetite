// The world stage.

use crate::blocks::{BlockOut, ChunkAccess, GameLevel};
use crate::entities::TileOut;
use crate::game::{GameEntity, Shared};
use magnetite_block::ticking::Landing;
use magnetite_block::{Level, Pos, behaviour};
use magnetite_data::files::data_json;
use magnetite_entity::{Effect, FallStep, Gone};
use magnetite_lattice::{ChunkMap, TileLease};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::{ChunkPos, ScheduledTick};
use magnetite_worldgen::biome::{BiomeInfo, BiomeTable};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// Most scheduled ticks one tile runs in a game tick.
const MAX_TICKS: usize = 65536;

/// Block entity kinds the container module ticks.
pub(crate) const TICKING_BLOCK_ENTITIES: [&str; 21] = [
    "minecraft:mob_spawner",
    "minecraft:trial_spawner",
    "minecraft:vault",
    "minecraft:jukebox",
    "minecraft:piston",
    "minecraft:daylight_detector",
    "minecraft:crafter",
    "minecraft:furnace",
    "minecraft:blast_furnace",
    "minecraft:smoker",
    "minecraft:brewing_stand",
    "minecraft:hopper",
    "minecraft:campfire",
    "minecraft:beacon",
    "minecraft:conduit",
    "minecraft:sculk_sensor",
    "minecraft:calibrated_sculk_sensor",
    "minecraft:sculk_shrieker",
    "minecraft:sculk_catalyst",
    "minecraft:creaking_heart",
    crate::geyser::KIND,
];

type Due = (i64, i8, i64, Pos, u32);

// True for every state that random ticks.
fn random_ticking() -> &'static [bool] {
    static T: OnceLock<Vec<bool>> = OnceLock::new();
    T.get_or_init(|| {
        (0..magnetite_data::blocks::STATE_COUNT)
            .map(|s| behaviour(s).is_randomly_ticking(s))
            .collect()
    })
}

// Vanilla block random position.
struct PosRng(u32);

impl PosRng {
    fn next(&mut self, x: i32, y: i32, z: i32, mask: i32) -> Pos {
        self.0 = self.0.wrapping_mul(3).wrapping_add(1_013_904_223);
        let v = (self.0 as i32) >> 2;
        [x + (v & 15), y + ((v >> 16) & mask), z + ((v >> 8) & 15)]
    }
}

fn chunk_of(pos: Pos) -> ChunkPos {
    ChunkPos::new(pos[0] >> 4, pos[2] >> 4)
}

// Entries of a data tag with the tags inside it. A tag counts once.
fn tagged(kind: &str, tag: &str, out: &mut Vec<String>, seen: &mut HashSet<String>) {
    let path = short_id(tag);
    if !seen.insert(path.to_owned()) {
        return;
    }
    let Some(file) = data_json(&format!("tags/{kind}/{path}.json")) else {
        return;
    };
    for v in file["values"].as_array().into_iter().flatten() {
        let Some(name) = v.as_str().or_else(|| v["id"].as_str()) else {
            continue;
        };
        match name.strip_prefix('#') {
            Some(inner) => tagged(kind, inner, out, seen),
            None => out.push(name.to_owned()),
        }
    }
}

fn short_id(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

// Adds the named features of a placed feature and of the ones inside it.
fn placed_features(placed: &Value, out: &mut Vec<String>, depth: u8) {
    // A feature of a pack may hold itself.
    if depth > 8 || out.len() > 4096 {
        return;
    }
    let file = placed
        .as_str()
        .and_then(|n| data_json(&format!("worldgen/placed_feature/{}.json", short_id(n))));
    let feature = &file.as_ref().unwrap_or(placed)["feature"];
    if let Some(name) = feature.as_str() {
        out.push(name.to_owned());
    }
    let file = feature
        .as_str()
        .and_then(|n| data_json(&format!("worldgen/feature/{}.json", short_id(n))));
    let body = file.as_ref().unwrap_or(feature);
    for f in body["features"].as_array().into_iter().flatten() {
        // A weighted entry wraps its placed feature.
        let inner = if f.get("chance").is_some() {
            &f["feature"]
        } else {
            f
        };
        placed_features(inner, out, depth + 1);
    }
    for key in ["default", "feature_true", "feature_false"] {
        if let Some(f) = body.get(key) {
            placed_features(f, out, depth + 1);
        }
    }
}

// The flower features of each biome that was asked for.
static FLOWERS: Mutex<BTreeMap<String, Vec<String>>> = Mutex::new(BTreeMap::new());

/// Forgets the flower features after the data packs changed.
pub(crate) fn forget_flowers() {
    if let Ok(mut known) = FLOWERS.lock() {
        known.clear();
    }
}

/// Flower features bone meal may place in a biome.
pub(crate) fn biome_flowers(biome: &str) -> Vec<String> {
    if let Some(v) = FLOWERS.lock().ok().and_then(|c| c.get(biome).cloned()) {
        return v;
    }
    let mut found = Vec::new();
    if let Some(data) = magnetite_data::biomes::json_named(biome) {
        for step in data["features"].as_array().into_iter().flatten() {
            match step.as_array() {
                Some(list) => list.iter().for_each(|p| placed_features(p, &mut found, 0)),
                None => placed_features(step, &mut found, 0),
            }
        }
    }
    let meal = "minecraft:can_spawn_from_bone_meal";
    let mut flowers = Vec::new();
    tagged("worldgen/feature", meal, &mut flowers, &mut HashSet::new());
    let out: Vec<String> = found.into_iter().filter(|f| flowers.contains(f)).collect();
    if let Ok(mut known) = FLOWERS.lock() {
        known.insert(biome.to_owned(), out.clone());
    }
    out
}

/// Biome info at a block position.
pub(crate) fn biome_at<A: ChunkAccess>(chunks: &A, pos: Pos) -> Option<&'static BiomeInfo> {
    let c = chunks.chunk(chunk_of(pos))?;
    c.section_index(pos[1])?;
    let biome = c.biome((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
    Some(BiomeTable::get().info(biome))
}

fn collect_due(
    c: &mut magnetite_world::Chunk,
    time: i64,
    block: &mut Vec<Due>,
    fluid: &mut Vec<Due>,
) {
    let take = |list: &mut Vec<ScheduledTick>, out: &mut Vec<Due>| {
        if !list.iter().any(|t| t.due <= time) {
            return;
        }
        list.retain(|t| {
            if t.due <= time {
                out.push((t.due, t.priority, t.sub, t.pos, t.kind));
                false
            } else {
                true
            }
        });
    };
    take(&mut c.block_ticks, block);
    take(&mut c.fluid_ticks, fluid);
}

// Puts ticks beyond the per tick limit back into their chunks.
fn requeue(lease: &mut TileLease<'_>, rest: Vec<Due>, fluid: bool) {
    for (due, priority, sub, pos, kind) in rest {
        if let Ok(Some(c)) = lease.chunk_mut(chunk_of(pos)) {
            let list = if fluid {
                &mut c.fluid_ticks
            } else {
                &mut c.block_ticks
            };
            list.push(ScheduledTick {
                pos,
                kind,
                due,
                priority,
                sub,
            });
        }
    }
}

// Chunks of the tile with all eight neighbours loaded and the sections worth random ticking.
fn plan_random_ticks(lease: &TileLease<'_>, own: &[ChunkPos]) -> Vec<(ChunkPos, Vec<i32>)> {
    let table = random_ticking();
    let mut plan = Vec::new();
    for &cp in own {
        let ready = (-1..=1).all(|dz| {
            (-1..=1).all(|dx| {
                matches!(
                    lease.chunk(ChunkPos::new(cp.x + dx, cp.z + dz)),
                    Ok(Some(_))
                )
            })
        });
        if !ready {
            continue;
        }
        let Ok(Some(c)) = lease.chunk(cp) else {
            continue;
        };
        let sections: Vec<i32> = (0..c.sections.len())
            .filter(|&i| {
                let s = &c.sections[i];
                !s.is_empty()
                    && s.blocks
                        .maybe_has(|st| table.get(st as usize).copied().unwrap_or(false))
            })
            .map(|i| c.section_y(i))
            .collect();
        plan.push((cp, sections));
    }
    plan
}

/// P3 work for one tile.
pub(crate) fn world_stage(lease: &mut TileLease<'_>, shared: &Shared<'_>) {
    let _tile = crate::loot_world::enter(shared, lease);
    let own: Vec<ChunkPos> = lease
        .ready_chunks()
        .into_iter()
        .filter(|c| shared.sim.contains(c))
        .collect();
    if own.is_empty() {
        return;
    }
    let time = shared.world.game_time;
    let (mut block_due, mut fluid_due): (Vec<Due>, Vec<Due>) = (Vec::new(), Vec::new());
    for &cp in &own {
        if let Ok(Some(c)) = lease.chunk_mut(cp) {
            collect_due(c, time, &mut block_due, &mut fluid_due);
        }
    }
    block_due.sort_by_key(|t| (t.0, t.1, t.2));
    fluid_due.sort_by_key(|t| (t.0, t.1, t.2));
    if block_due.len() > MAX_TICKS {
        let rest = block_due.split_off(MAX_TICKS);
        requeue(lease, rest, false);
    }
    if fluid_due.len() > MAX_TICKS {
        let rest = fluid_due.split_off(MAX_TICKS);
        requeue(lease, rest, true);
    }
    let plan = plan_random_ticks(lease, &own);
    let mut tickers: Vec<(Pos, String)> = Vec::new();
    for &cp in &own {
        if let Ok(Some(c)) = lease.chunk(cp) {
            for (key, be) in &c.block_entities {
                if TICKING_BLOCK_ENTITIES.contains(&be.kind.as_str()) {
                    tickers.push((c.key_pos(*key), be.kind.clone()));
                }
            }
        }
    }
    let tile = lease.tile();
    let seed = ((tile.x as u64) << 32 ^ (tile.z as u32 as u64)).wrapping_mul(0x2545_f491_4f6c_dd1d);
    let mut out = BlockOut::default();
    let mut fx = Vec::new();
    {
        let mut level = GameLevel::new(&mut *lease, shared.world, seed, &mut out)
            .with_entities(shared.entities)
            .with_spawn(shared.spawn)
            .with_maps(shared.maps);
        level.set_ticking(true);
        level.set_due(block_due.iter().map(|t| (t.3, t.4)));
        for (_, _, _, pos, kind) in block_due {
            level.ran(pos, kind);
            let s = level.block(pos);
            if magnetite_block::state::block_id(s) == kind {
                behaviour(s).tick(&mut level, s, pos);
            }
        }
        for (_, _, _, pos, kind) in fluid_due {
            magnetite_block::ticking::fluid_tick(&mut level, pos, kind);
        }
        let speed = shared.world.random_tick_speed;
        let mut rng = PosRng((seed ^ shared.tick.wrapping_mul(0x9e37_79b9)) as u32);
        for (cp, sections) in plan {
            tick_chunk(&mut level, &mut rng, cp, &sections, speed, shared);
        }
        level.set_ticking(false);
        for (pos, kind) in tickers {
            // Block entities outside the world border rest.
            if shared.world.outside_border(pos) {
                continue;
            }
            if kind == crate::spawning::mob_spawner::KIND {
                let info = &shared.world;
                crate::spawning::mob_spawner::tick_block(
                    &mut level,
                    pos,
                    info,
                    shared.spawn,
                    &mut fx,
                );
            } else if kind == "minecraft:trial_spawner" {
                magnetite_block::blocks::tick_trial_spawner(&mut level, pos);
            } else if kind == "minecraft:vault" {
                magnetite_block::blocks::tick_vault(&mut level, pos);
            } else if kind == "minecraft:jukebox" {
                magnetite_block::blocks::tick_jukebox(&mut level, pos);
            } else if kind == "minecraft:creaking_heart" {
                magnetite_block::blocks::tick_creaking_heart(&mut level, pos);
            } else if kind == crate::geyser::KIND {
                crate::geyser::tick(&mut level, pos, &mut fx);
            } else if kind == crate::conduit::KIND {
                crate::conduit::tick(&mut level, shared.world.dim, pos, &mut fx);
            } else if !magnetite_block::redstone::tick_block_entity(&mut level, pos, &kind) {
                crate::containers::tick_block_entity(&mut level, pos, &kind);
            }
        }
    }
    if !out.is_empty() || !fx.is_empty() {
        let mut work = TileOut::new(3, tile);
        work.blocks = out;
        work.effects = fx;
        shared.out.lock().push(work);
    }
}

// Precipitation, thunder and random ticks of one chunk.
fn tick_chunk<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    rng: &mut PosRng,
    cp: ChunkPos,
    sections: &[i32],
    speed: i32,
    shared: &Shared<'_>,
) {
    let (min_x, min_z) = (cp.x * 16, cp.z * 16);
    if shared.world.raining && shared.world.thundering && level.next_int(100_000) == 0 {
        let p = rng.next(min_x, 0, min_z, 15);
        // The game looks for the rod or living thing it strikes.
        let column = [f64::from(p[0]), 0.0, f64::from(p[2])];
        level.spawn_entity("minecraft:lightning_bolt", column, Compound::new());
    }
    for _ in 0..speed {
        if level.next_int(48) == 0 {
            let p = rng.next(min_x, 0, min_z, 15);
            magnetite_block::ticking::tick_precipitation(level, p[0], p[2]);
        }
    }
    if speed <= 0 {
        return;
    }
    let table = random_ticking();
    for &min_y in sections {
        for _ in 0..speed {
            let pos = rng.next(min_x, min_y, min_z, 15);
            let s = level.block(pos);
            if table.get(s as usize).copied().unwrap_or(false) {
                behaviour(s).random_tick(level, s, pos);
                magnetite_block::ticking::fluid_random_tick(level, pos, s);
            }
        }
    }
}

/// Lands or expires a falling block after its physics step.
pub(crate) fn finish_falling(
    lease: &mut TileLease<'_>,
    shared: &Shared<'_>,
    e: &mut GameEntity,
    step: FallStep,
    out: &mut TileOut,
) {
    let Some(f) = e.falling() else {
        return;
    };
    let (mut state, mut cancel, drop_item) = (f.state, f.cancel_drop, f.drop_item);
    let hurt = f
        .hurt_entities
        .then_some((f.damage_per_distance, f.damage_max));
    let block_data = f.block_data.clone();
    let at = [e.pos.x, e.pos.y, e.pos.z];
    match step {
        FallStep::Falling => {}
        FallStep::Expired { drop } => {
            if drop {
                drop_block(e, state, &mut out.effects);
            }
            e.remove(Gone::Drop, &mut out.effects);
        }
        FallStep::Landed {
            pos,
            stuck_in_water,
            fall_distance,
        } => {
            let seed = shared.tick ^ ((e.id as u64) << 20);
            let drops = drop_item && magnetite_entity::drop_rules::entity_drops();
            let landing = {
                let mut level = GameLevel::new(lease, shared.world, seed, &mut out.blocks)
                    .with_entities(shared.entities);
                if let Some((per, max)) = hurt {
                    let fall_int = (fall_distance - 1.0).ceil() as i32;
                    if fall_int >= 0 {
                        let damage = ((fall_int as f32 * per).floor()).min(max as f32);
                        let anvil = magnetite_block::ticking::in_tag(state, "minecraft:anvil");
                        let src = if anvil {
                            "falling_anvil"
                        } else if magnetite_block::ticking::in_tag(state, "minecraft:speleothems") {
                            "falling_stalactite"
                        } else {
                            "falling_block"
                        };
                        let mut source = magnetite_entity::DamageSource::named(src).dealt_by(e.id);
                        source.source_pos = Some(e.pos);
                        let b = e.bbox();
                        let min = [b.min.x, b.min.y, b.min.z];
                        let max_p = [b.max.x, b.max.y, b.max.z];
                        for victim in level.entities_in_box(min, max_p) {
                            if victim.living && !victim.spectator && damage > 0.0 {
                                out.effects.push(magnetite_entity::Effect::Hurt {
                                    target: victim.id,
                                    src: source,
                                    amount: damage,
                                });
                            }
                        }
                        if anvil
                            && damage > 0.0
                            && level.next_float() < 0.05 + fall_int as f32 * 0.05
                        {
                            match magnetite_block::ticking::damaged_anvil(state) {
                                Some(n) => state = n,
                                None => cancel = true,
                            }
                        }
                    }
                }
                let who = magnetite_block::plugin::Who {
                    id: e.id,
                    kind: e.kind.name,
                    pos: at,
                };
                let r = magnetite_block::ticking::land(
                    &mut level,
                    pos,
                    who,
                    state,
                    stuck_in_water,
                    cancel,
                    drops,
                );
                if r == Landing::Placed
                    && let Some(data) = &block_data
                    && let Some(be) = level.block_entity_mut(pos)
                {
                    for (k, v) in data {
                        be.data.insert(k.clone(), v.clone());
                    }
                }
                r
            };
            let why = match landing {
                Landing::Wait => return,
                Landing::Placed | Landing::Gone => Gone::Despawn,
                Landing::Broke => {
                    if drops {
                        drop_block(e, state, &mut out.effects);
                    }
                    Gone::Drop
                }
            };
            e.remove(why, &mut out.effects);
        }
    }
}

// A falling block drops its item.
fn drop_block(e: &GameEntity, state: u32, fx: &mut Vec<Effect>) {
    let name = magnetite_block::state::name(state);
    if let Some(id) = magnetite_data::registries::ITEM.id(name) {
        let stack = ItemStack::new(id as i32, 1);
        let rng = magnetite_entity::entity_rng();
        e.drop_by(
            magnetite_entity::new_item(0, e.pos, stack, None, 10, rng),
            fx,
        );
    }
}

/// What a feature makes around a position.
pub(crate) struct GrownFeature {
    /// Changed blocks.
    pub changes: Vec<(Pos, u32)>,
    /// Ticks the new blocks asked for.
    ticks: Vec<magnetite_worldgen::shape::GenTick>,
    // Data of new block entities.
    block_entities: Vec<magnetite_worldgen::structure::level::BlockEntity>,
    /// New entities in their saved form.
    pub entities: Vec<magnetite_nbt::Compound>,
}

impl GrownFeature {
    /// Gives the written blocks their block entities and schedules their ticks.
    pub fn settle(&self, level: &mut dyn magnetite_block::Level) {
        for &(pos, state) in &self.changes {
            if level.block(pos) == state
                && level.block_entity(pos).is_none()
                && let Some(be) = magnetite_block::behaviour(state).new_block_entity(state)
            {
                level.set_block_entity(pos, be);
            }
        }
        for b in &self.block_entities {
            let pos = [b.pos.0, b.pos.1, b.pos.2];
            if let Some(be) = level.block_entity_mut(pos)
                && be.kind == b.id
            {
                be.data = b.data();
            }
        }
        for t in &self.ticks {
            if t.fluid {
                level.schedule_fluid_tick(t.pos, t.kind, t.delay);
            } else {
                level.schedule_tick(t.pos, t.kind, t.delay, t.priority);
            }
        }
    }
}

/// Blocks, block entities and ticks a feature makes around a position.
pub(crate) fn feature_changes(
    chunks: &ChunkMap,
    feature: &str,
    pos: Pos,
    seed: i64,
    dim: u8,
) -> Option<GrownFeature> {
    use magnetite_worldgen::feature::{Region, block_states, configured};
    use magnetite_worldgen::generator::{NoiseBlocks, TerrainBlocks};
    use magnetite_worldgen::random::Random;
    let center = chunk_of(pos);
    let mut tiles = Vec::with_capacity(9);
    let mut originals: Vec<Vec<u32>> = Vec::with_capacity(9);
    let mut floor = 0;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let cp = ChunkPos::new(center.x + dx, center.z + dz);
            // Safe because this runs on the tick thread outside the stages.
            let c = chunks.get(&cp).map(|cell| unsafe { cell.get() })?;
            let (min_y, height) = (c.min_y(), c.height());
            floor = min_y;
            let mut states = vec![0u32; (height * 256) as usize];
            let mut top = vec![min_y; 256];
            for (si, s) in c.sections.iter().enumerate() {
                for y in 0..16usize {
                    for z in 0..16usize {
                        for x in 0..16usize {
                            let st = s.get(x, y, z);
                            states[((si * 16 + y) * 16 + z) * 16 + x] = st;
                            if !block_states::is_air(st) {
                                top[z * 16 + x] = min_y + (si * 16 + y) as i32 + 1;
                            }
                        }
                    }
                }
            }
            originals.push(states.clone());
            tiles.push((
                TerrainBlocks {
                    blocks: NoiseBlocks {
                        min_y,
                        height,
                        states,
                    },
                    world_surface_wg: top.clone(),
                    ocean_floor_wg: top,
                },
                std::sync::Arc::new(c.column_biomes()),
            ));
        }
    }
    let (kind, sea) = match dim {
        1 => (magnetite_worldgen::generator::Dimension::Nether, 32),
        2 => (magnetite_worldgen::generator::Dimension::End, 0),
        _ => (magnetite_worldgen::generator::Dimension::Overworld, 63),
    };
    let mut region = Region::new(center.x, center.z, sea, tiles);
    region.configure(
        seed,
        kind,
        Random::new(false, seed ^ (pos[0] as i64 * 31) ^ pos[2] as i64),
    );
    let origin = magnetite_worldgen::feature::Pos {
        x: pos[0],
        y: pos[1],
        z: pos[2],
    };
    // Plants that grow into the feature leave their block first.
    let here = chunks.get(&center).map(|c| {
        unsafe { c.get() }.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize)
    })?;
    if magnetite_block::ticking::in_tag(here, "minecraft:saplings")
        || matches!(
            magnetite_block::state::name(here),
            "minecraft:brown_mushroom" | "minecraft:red_mushroom"
        )
    {
        region.set(origin, 0);
    }
    let mut rng = magnetite_worldgen::random::WorldgenRandom::new(Random::new(
        false,
        seed ^ ((pos[1] as i64) << 20) ^ (pos[0] as i64 * 7919) ^ (pos[2] as i64 * 104_729),
    ));
    if !configured(feature).place(&mut region, &mut rng, origin) {
        return None;
    }
    let ticks = region.take_ticks().into_iter().flatten().collect();
    let block_entities = std::mem::take(&mut region.block_entities);
    let entities = region.entities.iter().map(|e| e.to_nbt()).collect();
    let after = region.into_states();
    let mut changes = Vec::new();
    for (i, (new, old)) in after.iter().zip(&originals).enumerate() {
        let cp = ChunkPos::new(center.x + (i % 3) as i32 - 1, center.z + (i / 3) as i32 - 1);
        for (idx, (n, o)) in new.iter().zip(old).enumerate() {
            if n != o {
                let x = (idx % 16) as i32;
                let z = ((idx / 16) % 16) as i32;
                let y = (idx / 256) as i32 + floor;
                changes.push(([cp.x * 16 + x, y, cp.z * 16 + z], *n));
            }
        }
    }
    Some(GrownFeature {
        changes,
        ticks,
        block_entities,
        entities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_flower_features_exist() {
        let reg = magnetite_data::network::registry("minecraft:worldgen/biome").unwrap();
        let mut total = 0;
        for e in &reg.entries {
            for f in biome_flowers(&e.id) {
                let short = f.strip_prefix("minecraft:").unwrap_or(&f);
                assert!(
                    magnetite_data::files::data_json(&format!("worldgen/feature/{short}.json"))
                        .is_some(),
                    "{} lists {f}",
                    e.id
                );
                // Parsing must not panic.
                let _ = magnetite_worldgen::feature::configured(&f);
                total += 1;
            }
        }
        assert!(total > 10, "flower features found: {total}");
    }
}

#[cfg(test)]
#[path = "vault_tests.rs"]
mod vault_tests;
