// Where and when each mob type may spawn, like SpawnPlacements and the spawn rules of each type.

use super::{Count, biome_tagged, block_tagged};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities::EntityTypeInfo;
use magnetite_entity::{Aabb, Rng, Vec3, mth};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Why a mob spawns, the reasons the spawn rules tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The natural spawner near players.
    Natural,
    /// The first mobs of a new chunk.
    ChunkGen,
    /// A mob spawner block or minecart.
    Spawner,
}

/// World facts the spawn rules read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Facts {
    /// Dimension index.
    pub dim: u8,
    /// Sea level.
    pub sea: i32,
    /// World seed.
    pub seed: i64,
    /// Difficulty, zero for peaceful.
    pub difficulty: u8,
    /// A thunderstorm runs.
    pub thundering: bool,
    /// Time of the overworld clock.
    pub day_time: i64,
    /// World border center and side length, a length of zero or less for none.
    pub border: ([f64; 2], f64),
}

/// What the spawn rules read of a level, the natural spawner and the chunk spawn step.
pub(crate) trait SpawnLevel {
    /// Block state at a block.
    fn state(&self, p: [i32; 3]) -> u32;
    /// Raw sky light at a block.
    fn sky(&self, p: [i32; 3]) -> i32;
    /// Block light at a block.
    fn block_light(&self, p: [i32; 3]) -> i32;
    /// Sky light the time of day takes away.
    fn darken(&self) -> i32;
    /// Full resolution biome at a block, like getBiome.
    fn biome(&self, p: [i32; 3]) -> Option<u32>;
    /// Height above the highest non air block of a column, like the world surface heightmap.
    fn surface(&self, x: i32, z: i32) -> i32;
    /// World facts.
    fn facts(&self) -> &Facts;
    /// A survival or adventure player is closer than a range.
    fn survival_player_near(&self, at: Vec3, range: f64) -> bool;
    /// An entity that blocks building overlaps a box, like isUnobstructed.
    fn occupied(&self, b: &Aabb) -> bool;
    /// A block collision box overlaps a box, like noCollision.
    fn collides(&self, b: &Aabb) -> bool;
    /// A piece of a structure the filter accepts holds a block.
    fn in_structure(&self, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool;
    /// Ticks players spent in the chunk of a block.
    fn inhabited(&self, p: [i32; 3]) -> i64;
}

/// Where a type may stand when it spawns, like SpawnPlacementTypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    Ground,
    Water,
    Lava,
    Anywhere,
}

/// The spawn predicate of a type, like the functions SpawnPlacements registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    Mob,
    Monster,
    AnyLightMonster,
    SurfaceMonster,
    Animal,
    OnTag(&'static str),
    SurfaceWater(i32, i32),
    Axolotl,
    Bat,
    Drowned,
    Guardian,
    TropicalFish,
    GlowSquid,
    Ghast,
    Endermite,
    MagmaCube,
    Always,
    Ocelot,
    NoWart,
    ZombifiedPiglin,
    Patrolling,
    PolarBear,
    Slime,
    Stray,
    Strider,
    Turtle,
}

/// Name of a type without the namespace.
pub(crate) fn short(kind: &EntityTypeInfo) -> &'static str {
    kind.name.strip_prefix("minecraft:").unwrap_or(kind.name)
}

// The placement and predicate of a registered type, none for the others.
fn data(kind: &EntityTypeInfo) -> Option<(Placement, Rule)> {
    use Placement::{Anywhere, Ground, Lava, Water};
    use Rule::*;
    Some(match short(kind) {
        "axolotl" => (Water, Axolotl),
        "cod" | "pufferfish" | "salmon" | "dolphin" | "squid" => (Water, SurfaceWater(13, 0)),
        "nautilus" => (Water, SurfaceWater(25, 5)),
        "drowned" => (Water, Drowned),
        "guardian" | "elder_guardian" => (Water, Guardian),
        "tropical_fish" => (Water, TropicalFish),
        "glow_squid" => (Water, GlowSquid),
        "armadillo" => (Ground, OnTag("minecraft:armadillo_spawnable_on")),
        "camel" => (Ground, OnTag("minecraft:camels_spawnable_on")),
        "frog" => (Ground, OnTag("minecraft:frogs_spawnable_on")),
        "goat" => (Ground, OnTag("minecraft:goats_spawnable_on")),
        "mooshroom" => (Ground, OnTag("minecraft:mooshrooms_spawnable_on")),
        "parrot" => (Ground, OnTag("minecraft:parrots_spawnable_on")),
        "rabbit" => (Ground, OnTag("minecraft:rabbits_spawnable_on")),
        "wolf" => (Ground, OnTag("minecraft:wolves_spawnable_on")),
        "fox" => (Anywhere, OnTag("minecraft:foxes_spawnable_on")),
        "bat" => (Ground, Bat),
        "blaze" | "breeze" | "zoglin" => (Ground, AnyLightMonster),
        "bogged" | "cave_spider" | "creeper" | "enderman" | "giant" | "skeleton" | "spider"
        | "witch" | "wither" | "wither_skeleton" | "creaking" | "zombie" | "zombie_horse"
        | "zombie_villager" | "ravager" => (Ground, Monster),
        "evoker" | "illusioner" | "vex" | "vindicator" | "warden" => (Anywhere, Monster),
        "camel_husk" | "husk" | "parched" => (Ground, SurfaceMonster),
        "chicken" | "cow" | "donkey" | "happy_ghast" | "horse" | "llama" | "mule" | "pig"
        | "sheep" | "cat" | "skeleton_horse" => (Ground, Animal),
        "panda" | "trader_llama" => (Anywhere, Animal),
        "ender_dragon" | "iron_golem" | "snow_golem" | "villager" | "wandering_trader" => {
            (Ground, Mob)
        }
        "phantom" | "shulker" => (Anywhere, Mob),
        "endermite" | "silverfish" => (Ground, Endermite),
        "ghast" => (Ground, Ghast),
        "magma_cube" => (Ground, MagmaCube),
        "sulfur_cube" => (Ground, Always),
        "ocelot" => (Ground, Ocelot),
        "hoglin" | "piglin" => (Ground, NoWart),
        "zombified_piglin" => (Ground, ZombifiedPiglin),
        "pillager" => (Ground, Patrolling),
        "polar_bear" => (Ground, PolarBear),
        "slime" => (Ground, Slime),
        "stray" | "frostbite" => (Ground, Stray),
        "strider" => (Lava, Strider),
        "turtle" => (Ground, Turtle),
        _ => return None,
    })
}

/// Where a type spawns, no restrictions for unregistered types, like getPlacementType.
pub(crate) fn placement(kind: &EntityTypeInfo) -> Placement {
    data(kind).map_or(Placement::Anywhere, |d| d.0)
}

/// True when the type finds its spawn height on leaves too, the motion blocking heightmap.
pub(crate) fn leaves_heightmap(kind: &EntityTypeInfo) -> bool {
    matches!(short(kind), "ocelot" | "parrot")
}

// Types the builder keeps out of peaceful, like notInPeaceful.
fn allowed_in_peaceful(kind: &EntityTypeInfo) -> bool {
    magnetite_entity::mob::allowed_in_peaceful(short(kind))
}

/// True when the type may spawn beyond the despawn distance of every player.
pub(crate) fn spawns_far(kind: &EntityTypeInfo) -> bool {
    matches!(kind.category, "creature" | "misc") || matches!(short(kind), "pillager" | "shulker")
}

/// Distance beyond which mobs of a category may vanish, like getDespawnDistance.
pub(crate) fn despawn_distance(category: &str) -> f64 {
    if category == "water_ambient" {
        64.0
    } else {
        128.0
    }
}

/// True when a mob of the type may vanish far from players, like removeWhenFarAway at spawn.
pub(crate) fn removed_far(kind: &EntityTypeInfo) -> bool {
    match short(kind) {
        "camel_husk" | "zombie_horse" | "hoglin" | "nautilus" | "zombie_nautilus" | "axolotl" => {
            true
        }
        "allay" | "villager" | "wandering_trader" | "iron_golem" | "snow_golem" | "shulker"
        | "copper_golem" | "warden" => false,
        _ if animal_class(kind) => false,
        _ => true,
    }
}

// Block id without the namespace.
fn block_name(state: u32) -> &'static str {
    blocks::block_of_state(state)
        .map_or("", |b| b.name.strip_prefix("minecraft:").unwrap_or(b.name))
}

/// A state whose collision fills the whole block, like isCollisionShapeFullBlock.
pub(crate) fn full_block(state: u32) -> bool {
    blocks::collision_boxes(state) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
}

/// A floor a type may spawn on, like isValidSpawn with the vanilla block exceptions.
pub(crate) fn valid_spawn(state: u32, kind: &EntityTypeInfo) -> bool {
    let n = block_name(state);
    if n.ends_with("_leaves") {
        return matches!(short(kind), "ocelot" | "parrot");
    }
    if n.ends_with("_trapdoor") || n.ends_with("_stained_glass") || n.ends_with("copper_grate") {
        return false;
    }
    match n {
        "bedrock" | "glass" | "tinted_glass" | "moving_piston" | "barrier" | "chorus_flower"
        | "scaffolding" | "iron_trapdoor" => false,
        "ice" | "frosted_ice" | "brittle_ice" => short(kind) == "polar_bear",
        "magma_block" => kind.fire_immune,
        "soul_sand" | "carved_pumpkin" | "jack_o_lantern" | "redstone_lamp" | "mud" => true,
        _ => {
            magnetite_block::ticking::face_sturdy(state, magnetite_block::Dir::Up)
                && blocks::light_emission(state) < 14
        }
    }
}

// Blocks that burn whatever stands in them, like NodeEvaluator isBurningBlock.
fn burning(state: u32) -> bool {
    let n = block_name(state);
    matches!(
        n,
        "fire" | "soul_fire" | "lava" | "magma_block" | "lava_cauldron"
    ) || (n.ends_with("campfire") && blocks::light_emission(state) > 0)
}

// Blocks that hurt a type standing in them, like EntityType isBlockDangerous.
fn dangerous(state: u32, kind: &EntityTypeInfo) -> bool {
    let immune = match short(kind) {
        "fox" => Some("minecraft:fox_immune_to"),
        "polar_bear" => Some("minecraft:polar_bear_immune_to"),
        "snow_golem" => Some("minecraft:snow_golem_immune_to"),
        "stray" => Some("minecraft:stray_immune_to"),
        "wither" => Some("minecraft:wither_immune_to"),
        "wither_skeleton" => Some("minecraft:wither_skeleton_immune_to"),
        _ => None,
    };
    if immune.is_some_and(|t| block_tagged(state, t)) {
        return false;
    }
    if !kind.fire_immune && burning(state) {
        return true;
    }
    matches!(
        block_name(state),
        "wither_rose" | "sweet_berry_bush" | "cactus" | "powder_snow"
    )
}

/// A block a mob may stand in, like isValidEmptySpawnBlock.
pub(crate) fn empty_spawn_block(state: u32, kind: &EntityTypeInfo) -> bool {
    !full_block(state)
        && !magnetite_block::behaviour(state).is_signal_source(state)
        && blocks::fluid(state) == Fluid::None
        && !block_tagged(state, "minecraft:prevent_mob_spawning_inside")
        && !dangerous(state, kind)
}

/// A floor walkers may stand inside, like isPathfindable for land.
pub(crate) fn pathfindable_land(state: u32) -> bool {
    use magnetite_data::block_data::is_a;
    const NEVER: &[&str] = &[
        "AbstractBedBlock",
        "AbstractCauldronBlock",
        "AbstractSkullBlock",
        "AnvilBlock",
        "AzaleaBlock",
        "BambooStalkBlock",
        "BellBlock",
        "BrewingStandBlock",
        "CactusBlock",
        "CakeBlock",
        "CampfireBlock",
        "CandleCakeBlock",
        "ChainBlock",
        "ChestBlock",
        "ChorusPlantBlock",
        "CocoaBlock",
        "ComposterBlock",
        "ConduitBlock",
        "CopperGolemStatueBlock",
        "CrossCollisionBlock",
        "DecoratedPotBlock",
        "DragonEggBlock",
        "DriedGhastBlock",
        "EnchantingTableBlock",
        "EnderChestBlock",
        "EndPortalFrameBlock",
        "FarmlandBlock",
        "FenceBlock",
        "FlowerPotBlock",
        "GrindstoneBlock",
        "HeavyCoreBlock",
        "HopperBlock",
        "LanternBlock",
        "LecternBlock",
        "MudBlock",
        "PathBlock",
        "MovingPistonBlock",
        "PistonBaseBlock",
        "PistonHeadBlock",
        "RespawnAnchorBlock",
        "RodBlock",
        "SculkSensorBlock",
        "SeaPickleBlock",
        "ShelfBlock",
        "ShelfMushroomBlock",
        "SlabBlock",
        "SnifferEggBlock",
        "SoulSandBlock",
        "SpeleothemBlock",
        "StairBlock",
        "StonecutterBlock",
        "WallBlock",
        "WallHangingSignBlock",
    ];
    if is_a(state, "DoorBlock") || is_a(state, "FenceGateBlock") || is_a(state, "TrapDoorBlock") {
        return magnetite_block::state::flag(state, "open");
    }
    if is_a(state, "LiquidBlock") {
        return blocks::fluid(state) != Fluid::Lava;
    }
    if is_a(state, "PowderSnowBlock") {
        return true;
    }
    if is_a(state, "SnowLayerBlock") {
        return magnetite_block::state::int(state, "layers") < 5;
    }
    if NEVER.iter().any(|c| is_a(state, c)) {
        return false;
    }
    !full_block(state)
}

/// Light at a block with the sky darkened, like getMaxLocalRawBrightness.
pub(crate) fn brightness(l: &impl SpawnLevel, p: [i32; 3], darken: i32) -> i32 {
    if !(-30_000_000..30_000_000).contains(&p[0]) || !(-30_000_000..30_000_000).contains(&p[2]) {
        return 15;
    }
    (l.sky(p) - darken).max(l.block_light(p))
}

// Brighter than eight without the time of day, like isBrightEnoughToSpawn.
fn bright(l: &impl SpawnLevel, p: [i32; 3]) -> bool {
    (l.sky(p)).max(l.block_light(p)) > 8
}

fn sees_sky(l: &impl SpawnLevel, p: [i32; 3]) -> bool {
    l.sky(p) >= 15
}

fn below(p: [i32; 3]) -> [i32; 3] {
    [p[0], p[1] - 1, p[2]]
}

fn above(p: [i32; 3]) -> [i32; 3] {
    [p[0], p[1] + 1, p[2]]
}

fn water_at(l: &impl SpawnLevel, p: [i32; 3]) -> bool {
    blocks::fluid(l.state(p)) == Fluid::Water
}

fn water_block(state: u32) -> bool {
    block_name(state) == "water"
}

/// True when a block lies inside the world border, like isWithinBounds.
pub(crate) fn in_border(f: &Facts, p: [i32; 3]) -> bool {
    let (c, size) = f.border;
    if size <= 0.0 {
        return true;
    }
    let half = size / 2.0;
    let (x, z) = (f64::from(p[0]), f64::from(p[2]));
    x >= c[0] - half && x < c[0] + half && z >= c[1] - half && z < c[1] + half
}

/// True when a type may stand at a block, like isSpawnPositionOk.
pub(crate) fn position_ok(l: &impl SpawnLevel, kind: &EntityTypeInfo, p: [i32; 3]) -> bool {
    let place = placement(kind);
    if place == Placement::Anywhere {
        return true;
    }
    if !in_border(l.facts(), p) {
        return false;
    }
    match place {
        Placement::Water => {
            water_at(l, p) && !magnetite_data::block_data::is_redstone_conductor(l.state(above(p)))
        }
        Placement::Lava => blocks::fluid(l.state(p)) == Fluid::Lava,
        _ => {
            valid_spawn(l.state(below(p)), kind)
                && empty_spawn_block(l.state(p), kind)
                && empty_spawn_block(l.state(above(p)), kind)
        }
    }
}

/// Monster light rules of a dimension type, the block light limit and the light test.
fn monster_light(dim: u8) -> (i32, Count) {
    let ty = &magnetite_data::dims::type_of(dim).json;
    let limit = ty["monster_spawn_block_light_limit"].as_i64().unwrap_or(0) as i32;
    let test = Count::parse(&ty["monster_spawn_light_level"]).unwrap_or(Count::Uniform(0, 7));
    (limit, test)
}

/// Dark enough for a monster, like isDarkEnoughToSpawn.
pub(crate) fn dark_enough(l: &impl SpawnLevel, p: [i32; 3], rng: &mut Rng) -> bool {
    if l.sky(p) > rng.next_int(32) {
        return false;
    }
    let (limit, test) = monster_light(l.facts().dim);
    if limit < 15 && l.block_light(p) > limit {
        return false;
    }
    let darken = if l.facts().thundering { 10 } else { l.darken() };
    brightness(l, p, darken) <= test.sample(rng)
}

fn mob_rule(l: &impl SpawnLevel, kind: &EntityTypeInfo, p: [i32; 3]) -> bool {
    valid_spawn(l.state(below(p)), kind)
}

fn animal_rule(l: &impl SpawnLevel, p: [i32; 3]) -> bool {
    block_tagged(l.state(below(p)), "minecraft:animals_spawnable_on") && bright(l, p)
}

// Sea and the sky above the water, like canSeeSkyFromBelowWater.
fn sky_from_below_water(l: &impl SpawnLevel, p: [i32; 3]) -> bool {
    let sea = l.facts().sea;
    if p[1] >= sea {
        return sees_sky(l, p);
    }
    if !sees_sky(l, [p[0], sea, p[2]]) {
        return false;
    }
    let mut y = sea - 1;
    while y > p[1] {
        let s = l.state([p[0], y, p[2]]);
        let liquid = matches!(block_name(s), "water" | "lava" | "bubble_column");
        if magnetite_data::light::dampening(s) > 0 && !liquid {
            return false;
        }
        y -= 1;
    }
    true
}

fn surface_water(l: &impl SpawnLevel, p: [i32; 3], deep: i32, shallow: i32) -> bool {
    let sea = l.facts().sea;
    (sea - deep..=sea - shallow).contains(&p[1])
        && water_at(l, below(p))
        && water_block(l.state(above(p)))
}

/// The slime chunk test of a world seed, like seedSlimeChunk.
pub(crate) fn slime_chunk(seed: i64, cx: i32, cz: i32) -> bool {
    let a = i64::from(cx.wrapping_mul(cx).wrapping_mul(4_987_142));
    let b = i64::from(cx.wrapping_mul(5_947_611));
    let c = i64::from(cz.wrapping_mul(cz)).wrapping_mul(4_392_871);
    let d = i64::from(cz.wrapping_mul(389_711));
    let mixed = seed
        .wrapping_add(a)
        .wrapping_add(b)
        .wrapping_add(c)
        .wrapping_add(d)
        ^ 987_234_911;
    Rng::new(mixed as u64).next_int(10) == 0
}

/// Moon brightness of each phase, like MOON_BRIGHTNESS_PER_PHASE.
pub(crate) const MOON_BRIGHTNESS: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

// Timelines of a dimension type with their tags resolved.
pub(crate) fn timelines(v: &serde_json::Value, out: &mut Vec<String>, depth: u32) {
    match v {
        serde_json::Value::Array(a) => a.iter().for_each(|e| timelines(e, out, depth)),
        serde_json::Value::String(s) => {
            if let Some(tag) = s.strip_prefix('#') {
                let path = tag.strip_prefix("minecraft:").unwrap_or(tag);
                let file = magnetite_data::files::data_json(&format!("tags/timeline/{path}.json"));
                if let Some(t) = file.filter(|_| depth < 8) {
                    timelines(&t["values"], out, depth + 1);
                }
            } else {
                out.push(s.clone());
            }
        }
        _ => {}
    }
}

// Keyframes of one track of a timeline with its period, constant eased.
fn track(timeline: &str, name: &str) -> Option<(i64, Vec<(i64, serde_json::Value)>)> {
    let path = timeline.strip_prefix("minecraft:").unwrap_or(timeline);
    let t = magnetite_data::files::data_json(&format!("timeline/{path}.json"))?;
    let period = t["period_ticks"].as_i64().filter(|p| *p > 0)?;
    let keys = t["tracks"][name]["keyframes"]
        .as_array()?
        .iter()
        .filter_map(|k| Some((k["ticks"].as_i64()?, k["value"].clone())))
        .collect();
    Some((period, keys))
}

// Value of a constant track at a time, the last keyframe at or before it.
fn sample(track: &(i64, Vec<(i64, serde_json::Value)>), time: i64) -> Option<&serde_json::Value> {
    let t = time.rem_euclid(track.0);
    track
        .1
        .iter()
        .filter(|k| k.0 <= t)
        .max_by_key(|k| k.0)
        .or_else(|| track.1.iter().max_by_key(|k| k.0))
        .map(|k| &k.1)
}

struct MoonTracks {
    phase: Option<(i64, Vec<(i64, serde_json::Value)>)>,
    slime: Option<(i64, Vec<(i64, serde_json::Value)>)>,
}

fn moon_tracks() -> &'static MoonTracks {
    static M: OnceLock<MoonTracks> = OnceLock::new();
    M.get_or_init(|| MoonTracks {
        phase: track("minecraft:moon", "minecraft:visual/moon_phase"),
        slime: track(
            "minecraft:moon",
            "minecraft:gameplay/surface_slime_spawn_chance",
        ),
    })
}

// The moon timeline runs in the dimension, cached by dimension type.
fn has_moon(dim: u8) -> bool {
    static CACHE: OnceLock<parking_lot::RwLock<HashMap<&'static str, bool>>> = OnceLock::new();
    let ty = magnetite_data::dims::type_of(dim);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.read().get(ty.key) {
        return *v;
    }
    let mut all = Vec::new();
    timelines(&ty.json["timelines"], &mut all, 0);
    let moon = all.iter().any(|t| t == "minecraft:moon");
    cache.write().insert(ty.key, moon);
    moon
}

/// Moon phase index of a dimension, full moon where no moon timeline runs, like MOON_PHASE.
pub(crate) fn moon_phase(dim: u8, day_time: i64) -> usize {
    const NAMES: [&str; 8] = [
        "full_moon",
        "waning_gibbous",
        "third_quarter",
        "waning_crescent",
        "new_moon",
        "waxing_crescent",
        "first_quarter",
        "waxing_gibbous",
    ];
    if !has_moon(dim) {
        return 0;
    }
    moon_tracks()
        .phase
        .as_ref()
        .and_then(|t| sample(t, day_time))
        .and_then(serde_json::Value::as_str)
        .and_then(|n| NAMES.iter().position(|x| *x == n))
        .unwrap_or(0)
}

/// Chance of a surface slime, like the surface slime spawn chance attribute.
pub(crate) fn surface_slime_chance(dim: u8, day_time: i64) -> f32 {
    let ty = &magnetite_data::dims::type_of(dim).json;
    let base = ty["attributes"]["minecraft:gameplay/surface_slime_spawn_chance"]
        .as_f64()
        .unwrap_or(0.0) as f32;
    if !has_moon(dim) {
        return base;
    }
    let moon = moon_tracks()
        .slime
        .as_ref()
        .and_then(|t| sample(t, day_time))
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0) as f32;
    base.max(moon)
}

/// Regional difficulty multiplier, like DifficultyInstance getSpecialMultiplier.
pub(crate) fn special_multiplier(l: &impl SpawnLevel, p: [i32; 3]) -> f32 {
    let f = l.facts();
    let moon = MOON_BRIGHTNESS[moon_phase(f.dim, f.day_time)];
    let d = effective_difficulty(f.difficulty, f.day_time, l.inhabited(p), moon);
    if d < 2.0 {
        0.0
    } else if d > 4.0 {
        1.0
    } else {
        (d - 2.0) / 2.0
    }
}

/// Effective difficulty of a spot, like DifficultyInstance calculateDifficulty.
pub(crate) fn effective_difficulty(base: u8, total: i64, local: i64, moon: f32) -> f32 {
    if base == 0 {
        return 0.0;
    }
    let hard = base >= 3;
    let global = ((total as f32 - 72000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
    let mut scale = 0.75 + global;
    let mut local_scale =
        (local as f32 / 3_600_000.0).clamp(0.0, 1.0) * if hard { 1.0 } else { 0.75 };
    local_scale += (moon * 0.25).clamp(0.0, global);
    if base == 1 {
        local_scale *= 0.5;
    }
    scale += local_scale;
    f32::from(base) * scale
}

/// The spawn predicate of a type, like SpawnPlacements checkSpawnRules.
pub(crate) fn rules_ok(
    l: &impl SpawnLevel,
    kind: &EntityTypeInfo,
    p: [i32; 3],
    rng: &mut Rng,
) -> bool {
    rules_ok_as(l, kind, p, rng, false)
}

/// The spawn predicate with the spawner reason or not, a mob spawner skips floor and sky checks.
pub(crate) fn rules_ok_as(
    l: &impl SpawnLevel,
    kind: &EntityTypeInfo,
    p: [i32; 3],
    rng: &mut Rng,
    spawner: bool,
) -> bool {
    let peaceful = l.facts().difficulty == 0;
    if peaceful && !allowed_in_peaceful(kind) {
        return false;
    }
    let Some((_, rule)) = data(kind) else {
        return true;
    };
    let under = l.state(below(p));
    let mob_rule = |l: &_, kind, p| spawner || mob_rule(l, kind, p);
    match rule {
        Rule::Mob | Rule::AnyLightMonster => mob_rule(l, kind, p),
        Rule::Monster => dark_enough(l, p, rng) && mob_rule(l, kind, p),
        Rule::SurfaceMonster => {
            dark_enough(l, p, rng) && mob_rule(l, kind, p) && (spawner || sees_sky(l, p))
        }
        Rule::Animal if spawner && short(kind) == "skeleton_horse" => bright(l, p),
        Rule::Animal => animal_rule(l, p),
        Rule::OnTag(tag) => block_tagged(under, tag) && bright(l, p),
        Rule::SurfaceWater(deep, shallow) => surface_water(l, p, deep, shallow),
        Rule::Axolotl => block_tagged(under, "minecraft:axolotls_spawnable_on"),
        Rule::Bat => {
            p[1] < l.surface(p[0], p[2])
                && !rng.next_bool()
                && brightness(l, p, l.darken()) <= rng.next_int(4)
                && block_tagged(under, "minecraft:bats_spawnable_on")
                && mob_rule(l, kind, p)
        }
        Rule::Drowned => {
            if !water_at(l, below(p)) && !spawner {
                return false;
            }
            let can = !peaceful && dark_enough(l, p, rng) && (spawner || water_at(l, p));
            if can && spawner {
                return true;
            }
            let frequent = l
                .biome(p)
                .is_some_and(|b| biome_tagged(b, "minecraft:more_frequent_drowned_spawns"));
            if frequent {
                rng.next_int(15) == 0 && can
            } else {
                rng.next_int(40) == 0 && p[1] < l.facts().sea - 5 && can
            }
        }
        Rule::Guardian => {
            (rng.next_int(20) == 0 || !sky_from_below_water(l, p))
                && !peaceful
                && (spawner || water_at(l, p))
                && water_at(l, below(p))
        }
        Rule::TropicalFish => {
            let any_height = l.biome(p).is_some_and(|b| {
                biome_tagged(b, "minecraft:allows_tropical_fish_spawns_at_any_height")
            });
            water_at(l, below(p))
                && water_block(l.state(above(p)))
                && (any_height || surface_water(l, p, 13, 0))
        }
        Rule::GlowSquid => {
            p[1] <= l.facts().sea - 33 && bright_raw(l, p) == 0 && water_block(l.state(p))
        }
        Rule::Ghast => !peaceful && rng.next_int(20) == 0 && mob_rule(l, kind, p),
        Rule::Endermite => {
            let at = Vec3::new(
                f64::from(p[0]) + 0.5,
                f64::from(p[1]) + 0.5,
                f64::from(p[2]) + 0.5,
            );
            mob_rule(l, kind, p) && (spawner || !l.survival_player_near(at, 5.0))
        }
        Rule::MagmaCube => !peaceful,
        Rule::Always => true,
        Rule::Ocelot => rng.next_int(3) != 0,
        Rule::NoWart => block_name(under) != "nether_wart_block",
        Rule::ZombifiedPiglin => !peaceful && block_name(under) != "nether_wart_block",
        Rule::Patrolling => l.block_light(p) <= 8 && mob_rule(l, kind, p),
        Rule::PolarBear => {
            let alternate = l.biome(p).is_some_and(|b| {
                biome_tagged(b, "minecraft:polar_bears_spawn_on_alternate_blocks")
            });
            if alternate {
                bright(l, p) && block_tagged(under, "minecraft:polar_bears_spawnable_on_alternate")
            } else {
                animal_rule(l, p)
            }
        }
        Rule::Slime if spawner => !peaceful,
        Rule::Slime => slime_rule(l, kind, p, rng),
        Rule::Stray => {
            // Like checkColdVariantSpawnRules, cold underground biomes skip the sky check.
            let underground = l
                .biome(p)
                .is_some_and(|b| biome_tagged(b, "minecraft:spawns_cold_variants_underground"));
            if underground {
                return dark_enough(l, p, rng) && mob_rule(l, kind, p);
            }
            let mut sky = above(p);
            while block_name(l.state(sky)) == "powder_snow" {
                sky = above(sky);
            }
            dark_enough(l, p, rng) && mob_rule(l, kind, p) && (spawner || sees_sky(l, below(sky)))
        }
        Rule::Strider => {
            let mut q = above(p);
            while blocks::fluid(l.state(q)) == Fluid::Lava {
                q = above(q);
            }
            blocks::is_air_state(l.state(q))
        }
        Rule::Turtle => {
            p[1] < l.facts().sea + 4 && block_tagged(under, "minecraft:sand") && bright(l, p)
        }
    }
}

fn bright_raw(l: &impl SpawnLevel, p: [i32; 3]) -> i32 {
    l.sky(p).max(l.block_light(p))
}

// Surface slimes in swamps by the moon and slimes deep in slime chunks, like checkSlimeSpawnRules.
fn slime_rule(l: &impl SpawnLevel, kind: &EntityTypeInfo, p: [i32; 3], rng: &mut Rng) -> bool {
    let f = *l.facts();
    if f.difficulty == 0 {
        return false;
    }
    let swamp = l
        .biome(p)
        .is_some_and(|b| biome_tagged(b, "minecraft:allows_surface_slime_spawns"));
    if swamp && p[1] > 50 && p[1] < 70 {
        let chance = surface_slime_chance(f.dim, f.day_time);
        if rng.next_float() < chance && brightness(l, p, l.darken()) <= rng.next_int(8) {
            return mob_rule(l, kind, p);
        }
    }
    let chunk = slime_chunk(f.seed, p[0] >> 4, p[2] >> 4);
    if rng.next_int(10) == 0 && chunk && p[1] < 40 {
        return mob_rule(l, kind, p);
    }
    false
}

/// Types the Animal class covers, their walk target prefers grass.
pub(crate) fn animal_class(kind: &EntityTypeInfo) -> bool {
    kind.category == "creature"
        || matches!(
            short(kind),
            "hoglin"
                | "strider"
                | "zombie_horse"
                | "skeleton_horse"
                | "camel_husk"
                | "axolotl"
                | "nautilus"
                | "zombie_nautilus"
        )
}

// Types the Monster class covers, their walk target prefers the dark.
fn monster_class(kind: &EntityTypeInfo) -> bool {
    kind.category == "monster"
        && !matches!(
            short(kind),
            "ghast"
                | "slime"
                | "magma_cube"
                | "sulfur_cube"
                | "phantom"
                | "shulker"
                | "hoglin"
                | "ender_dragon"
                | "zombie_horse"
                | "camel_husk"
                | "zombie_nautilus"
        )
}

// Light rule of walkers, like getLightLevelDependentMagicValue.
fn light_value(l: &impl SpawnLevel, p: [i32; 3]) -> f32 {
    let ambient = magnetite_data::dims::type_of(l.facts().dim).json["ambient_light"]
        .as_f64()
        .unwrap_or(0.0) as f32;
    let v = brightness(l, p, l.darken()) as f32 / 15.0;
    let curved = v / (4.0 - 3.0 * v);
    curved + ambient * (1.0 - curved)
}

// Walk target value at a block, like getWalkTargetValue, none for mobs that never path.
fn walk_target(l: &impl SpawnLevel, kind: &EntityTypeInfo, p: [i32; 3]) -> Option<f32> {
    let under = block_name(l.state(below(p)));
    let cost = || light_value(l, p) - 0.5;
    Some(match short(kind) {
        "bat" | "ghast" | "slime" | "magma_cube" | "sulfur_cube" | "phantom" | "ender_dragon" => {
            return None;
        }
        "enderman" | "creaking" | "warden" | "pillager" | "axolotl" | "nautilus"
        | "zombie_nautilus" => 0.0,
        "giant" => cost(),
        "guardian" | "elder_guardian" if water_at(l, p) => 10.0 + cost(),
        "silverfish" if under.starts_with("infested_") => 10.0,
        "hoglin" if under == "crimson_nylium" => 10.0,
        "strider" if blocks::fluid(l.state(p)) == Fluid::Lava => 10.0,
        "mooshroom" if under == "mycelium" => 10.0,
        "turtle" if water_at(l, p) || block_tagged(l.state(below(p)), "minecraft:sand") => 10.0,
        "bee" if blocks::is_air_state(l.state(p)) => 10.0,
        "hoglin" | "strider" | "bee" => 0.0,
        "mooshroom" | "turtle" => cost(),
        "happy_ghast" => {
            let empty = |q| blocks::is_air_state(l.state(q));
            if !empty(p) {
                0.0
            } else if empty(below(p)) && !empty(below(below(p))) {
                10.0
            } else {
                5.0
            }
        }
        _ if monster_class(kind) => -cost(),
        _ if animal_class(kind) => {
            if under == "grass_block" {
                10.0
            } else {
                cost()
            }
        }
        _ => 0.0,
    })
}

/// The rules a created mob checks at its block, like Mob checkSpawnRules.
pub(crate) fn mob_ok(l: &impl SpawnLevel, kind: &EntityTypeInfo, p: [i32; 3]) -> bool {
    walk_target(l, kind, p).is_none_or(|v| v >= 0.0)
}

// Any fluid in the blocks a box touches, like containsAnyLiquid.
fn any_liquid(l: &impl SpawnLevel, b: &Aabb) -> bool {
    let (x0, x1) = (mth::floor(b.min.x), mth::floor(b.max.x));
    let (y0, y1) = (mth::floor(b.min.y), mth::floor(b.max.y));
    let (z0, z1) = (mth::floor(b.min.z), mth::floor(b.max.z));
    (x0..=x1).any(|x| {
        (y0..=y1).any(|y| (z0..=z1).any(|z| blocks::fluid(l.state([x, y, z])) != Fluid::None))
    })
}

/// Nothing blocks a created mob at its spot, like checkSpawnObstruction.
pub(crate) fn obstruction_ok(l: &impl SpawnLevel, kind: &EntityTypeInfo, at: Vec3) -> bool {
    let b = Aabb::of_entity(at, kind.width, kind.height);
    let free = || !l.occupied(&b);
    match short(kind) {
        "dolphin" | "squid" | "glow_squid" | "cod" | "salmon" | "pufferfish" | "tropical_fish"
        | "tadpole" | "axolotl" | "nautilus" | "zombie_nautilus" | "guardian"
        | "elder_guardian" | "drowned" | "strider" => free(),
        "ravager" => !any_liquid(l, &b),
        "ocelot" => {
            let p = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
            let under = l.state(below(p));
            free()
                && !any_liquid(l, &b)
                && p[1] >= l.facts().sea
                && (block_name(under) == "grass_block" || block_tagged(under, "minecraft:leaves"))
        }
        "warden" => free() && !any_liquid(l, &b) && !l.collides(&b),
        _ => free() && !any_liquid(l, &b),
    }
}

/// Spawn box of a type, scaled for cube mobs, like getSpawnAABB.
pub(crate) fn spawn_box(kind: &EntityTypeInfo, at: Vec3) -> Aabb {
    let scale = match short(kind) {
        "slime" | "magma_cube" => 4.0,
        "sulfur_cube" => 2.0,
        _ => 1.0,
    };
    Aabb::of_entity(at, kind.width * scale, kind.height * scale)
}

#[cfg(test)]
#[path = "spawn_rules_tests.rs"]
mod tests;
