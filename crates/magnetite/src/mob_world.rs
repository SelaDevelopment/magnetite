// Village sieges, cats and the skeleton horse trap.

use crate::blocks::ChunkAccess;
use crate::game::Game;
use crate::spawning::groups::{self, Ctx, Group, NewMob};
use crate::spawning::mob_spawner::solid_in;
use crate::spawning::rules::{Facts, Reason, SpawnLevel};
use magnetite_data::entities::EntityTypeInfo;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::reason;
use magnetite_entity::mob::equip::set_halloween;
use magnetite_entity::{ADD_VALUE, Aabb, BlockView, Effect, Modifier, Rng, Vec3, mth};
use magnetite_world::{Chunk, ChunkPos};

/// Ticks between cat spawn attempts.
const CAT_TICK_DELAY: i32 = 1200;
/// Zombies of one siege.
const SIEGE_ZOMBIES: i32 = 20;

/// Siege and cat spawner state of the overworld.
#[derive(Debug, Default)]
pub(crate) struct VillageSpawners {
    /// Ticks to the next cat attempt.
    pub cat_tick: i32,
    /// A siege comes tonight.
    pub siege_tonight: bool,
    /// The siege found its village and spot.
    pub siege_set_up: bool,
    /// Zombies left to come.
    pub zombies_left: i32,
    /// Ticks to the next zombie.
    pub next_spawn: i32,
    /// Spot the zombies gather around.
    pub spawn_at: [i32; 3],
    rng: Option<Rng>,
}

impl VillageSpawners {
    fn rng(&mut self, tick: u64) -> &mut Rng {
        self.rng
            .get_or_insert_with(|| Rng::new(tick.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0x51e6e))
    }
}

/// Spawn rules over the whole loaded active world.
pub(crate) struct GameSpawn<'a> {
    game: &'a Game,
    facts: Facts,
}

impl<'a> GameSpawn<'a> {
    pub(crate) fn new(game: &'a Game) -> Self {
        let w = game.world_info();
        Self {
            game,
            facts: Facts {
                dim: w.dim,
                sea: game.sea_level(),
                seed: w.seed,
                difficulty: crate::survival::rules::difficulty(),
                monsters: game.mob_spawn.plugin.allows(true),
                thundering: w.thundering,
                day_time: w.day_time,
                border: (w.border_center, w.border_size),
            },
        }
    }

    fn chunk(&self, p: [i32; 3]) -> Option<&Chunk> {
        self.game.chunks.chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4))
    }

    fn light(&self, p: [i32; 3]) -> (i32, i32) {
        self.chunk(p).map_or((0, 0), |c| {
            let (x, z) = ((p[0] & 15) as usize, (p[2] & 15) as usize);
            (
                i32::from(c.light.sky_at(x, p[1], z)),
                i32::from(c.light.block_at(x, p[1], z)),
            )
        })
    }
}

impl BlockView for GameSpawn<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.game.bs([x, y, z])
    }
}

impl SpawnLevel for GameSpawn<'_> {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.game.bs(p)
    }
    fn sky(&self, p: [i32; 3]) -> i32 {
        self.light(p).0
    }
    fn block_light(&self, p: [i32; 3]) -> i32 {
        self.light(p).1
    }
    fn darken(&self) -> i32 {
        self.game.world_info().sky_darken
    }
    fn biome(&self, p: [i32; 3]) -> Option<u32> {
        let b = crate::world_tick::biome_at(&self.game.chunks, p)?;
        magnetite_data::network::registry("minecraft:worldgen/biome")?.id_of(&b.name)
    }
    fn surface(&self, x: i32, z: i32) -> i32 {
        world_surface(self.game, x, z)
    }
    fn facts(&self) -> &Facts {
        &self.facts
    }
    fn survival_player_near(&self, at: Vec3, range: f64) -> bool {
        players(self.game)
            .iter()
            .any(|p| !p.dead && p.survival() && p.pos.distance_sqr(at) < range * range)
    }
    fn occupied(&self, _b: &Aabb) -> bool {
        false
    }
    fn free_chicken(&self, b: &Aabb) -> Option<i32> {
        let ids = self.game.entities.ids();
        crate::spawning::rules::chicken_in(&self.game.entities, ids, self.game.dims.active, b)
    }
    fn collides(&self, b: &Aabb) -> bool {
        solid_in(&self.game.entities, self.game.dims.active, b)
            || !magnetite_entity::collect_boxes(self, b).is_empty()
    }
    fn in_structure(&self, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool {
        structure_piece_at(self.game, p, accept)
    }
    fn inhabited(&self, p: [i32; 3]) -> i64 {
        self.chunk(p).map_or(0, |c| c.meta.inhabited_time)
    }
}

// Height above the highest non air block of a column.
fn world_surface(game: &Game, x: i32, z: i32) -> i32 {
    let (min_y, max_y) = magnetite_data::dims::y_range(game.dims.active);
    (min_y..=max_y)
        .rev()
        .find(|&y| !magnetite_data::blocks::is_air_state(game.bs([x, y, z])))
        .map_or(min_y, |y| y + 1)
}

// A player of the active world as the world spawners see it.
#[derive(Clone, Copy)]
struct Seen {
    pos: Vec3,
    mode: magnetite_command::GameMode,
    dead: bool,
}

impl Seen {
    fn survival(&self) -> bool {
        matches!(
            self.mode,
            magnetite_command::GameMode::Survival | magnetite_command::GameMode::Adventure
        )
    }

    fn spectator(&self) -> bool {
        self.mode == magnetite_command::GameMode::Spectator
    }
}

// Players of the active world.
fn players(game: &Game) -> Vec<Seen> {
    let mut out = Vec::new();
    for (&id, _) in game.world_views() {
        // Safe because this runs on the tick thread outside the stages.
        let Some(e) = (unsafe { game.entities.get_shared(id) }) else {
            continue;
        };
        let Some(p) = e.player() else {
            continue;
        };
        out.push(Seen {
            pos: e.pos,
            mode: p.game_mode,
            dead: !e.is_alive() || p.survival.dead,
        });
    }
    out
}

/// Places of the players of the active world and whether they only watch.
pub(crate) fn onlookers(game: &Game) -> Vec<(Vec3, bool)> {
    let seen = players(game).into_iter();
    seen.map(|p| (p.pos, p.spectator())).collect()
}

/// Sections from a block to the nearest occupied village point.
pub(crate) fn close_to_village(game: &Game, pos: [i32; 3], sections: i32) -> bool {
    if sections > 6 {
        return false;
    }
    let mut out = Vec::new();
    let s = [pos[0] >> 4, pos[1] >> 4, pos[2] >> 4];
    game.dims.cur.pois.village_sections(s, sections, &mut out);
    !out.is_empty()
}

// A piece of an accepted structure holds a block.
fn structure_piece_at(game: &Game, p: [i32; 3], accept: &dyn Fn(&str) -> bool) -> bool {
    use magnetite_nbt::Tag;
    let get = |c: ChunkPos| game.chunks.chunk(c);
    let Some(here) = get(ChunkPos::new(p[0] >> 4, p[2] >> 4)) else {
        return false;
    };
    let Some(Tag::Compound(refs)) = here.meta.structures.get("References") else {
        return false;
    };
    let inside = |bb: &[i32]| {
        bb.len() == 6
            && (bb[0]..=bb[3]).contains(&p[0])
            && (bb[1]..=bb[4]).contains(&p[1])
            && (bb[2]..=bb[5]).contains(&p[2])
    };
    for (id, list) in refs {
        let Tag::LongArray(chunks) = list else {
            continue;
        };
        if !accept(id.as_str()) {
            continue;
        }
        for packed in chunks {
            let (cx, cz) = (*packed as i32, (*packed >> 32) as i32);
            let Some(Tag::Compound(starts)) = get(ChunkPos::new(cx, cz))
                .and_then(|c| c.meta.structures.get("starts"))
                .cloned()
            else {
                continue;
            };
            let Some(Tag::Compound(start)) = starts.get(id) else {
                continue;
            };
            let Some(Tag::List(children)) = start.get("Children") else {
                continue;
            };
            let hit = children.iter().any(|ch| match ch {
                Tag::Compound(c) => matches!(c.get("BB"), Some(Tag::IntArray(bb)) if inside(bb)),
                _ => false,
            });
            if hit {
                return true;
            }
        }
    }
    false
}

/// Rolls the looks and gear of a new mob and returns what comes with it.
pub(crate) fn finalize_mob(game: &Game, mob: &mut NewMob, reason: Reason) -> Vec<Effect> {
    let Some(m) = mob.mob_mut() else {
        return Vec::new();
    };
    m.x.equip.done = false;
    let level = GameSpawn::new(game);
    let reserve = || game.entities.reserve_id();
    let mut rng = magnetite_entity::entity_rng();
    let mut cx = Ctx {
        level: &level,
        reason,
        rng: &mut rng,
        reserve: &reserve,
        out: Vec::new(),
    };
    groups::finalize(mob, &mut Group::None, &mut cx);
    cx.out
}

/// Adds a new mob with rolled looks and gear and what comes along.
pub(crate) fn add_finished(game: &mut Game, mut mob: NewMob) -> Option<i32> {
    let along = finalize_mob(game, &mut mob, Reason::Command);
    let id = game.add_entity(magnetite_entity::spawned(mob));
    game.entities.get(id)?;
    game.apply_effects(along);
    Some(id)
}

/// Runs the cat spawner and the village siege once per tick.
pub(crate) fn tick(game: &mut Game) {
    if !crate::spawners::special(game) {
        return;
    }
    let rules = &game.world.cmd.rules;
    let mobs = rules.bool(magnetite_command::rules::id::SPAWN_MOBS);
    let monsters = game.mob_spawn.plugin.allows(true);
    if !mobs {
        return;
    }
    tick_cats(game);
    tick_siege(game, monsters);
}

// Cats near villages and swamp huts.
fn tick_cats(game: &mut Game) {
    let s = &mut game.dims.cur.spawners.village;
    s.cat_tick -= 1;
    if s.cat_tick > 0 {
        return;
    }
    s.cat_tick = CAT_TICK_DELAY;
    // Any living player.
    let list: Vec<Vec3> = players(game)
        .into_iter()
        .filter(|p| !p.dead)
        .map(|p| p.pos)
        .collect();
    if list.is_empty() {
        return;
    }
    let tick = game.tick;
    let rng = game.dims.cur.spawners.village.rng(tick);
    let at = list[rng.next_int(list.len() as i32) as usize];
    let dx = (8 + rng.next_int(24)) * if rng.next_bool() { -1 } else { 1 };
    let dz = (8 + rng.next_int(24)) * if rng.next_bool() { -1 } else { 1 };
    let base = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    let p = [base[0] + dx, base[1], base[2] + dz];
    try_cat(game, p);
}

/// One cat attempt at a spot.
pub(crate) fn try_cat(game: &mut Game, p: [i32; 3]) -> bool {
    let loaded = (-10..=10).step_by(10).all(|dx| {
        (-10..=10).step_by(10).all(|dz| {
            game.chunks
                .chunk(ChunkPos::new((p[0] + dx) >> 4, (p[2] + dz) >> 4))
                .is_some()
        })
    });
    let Some(cat) = magnetite_data::entities::by_name("minecraft:cat") else {
        return false;
    };
    if !loaded || !crate::spawning::rules::position_ok(&GameSpawn::new(game), cat, p) {
        return false;
    }
    if close_to_village(game, p, 2) {
        let homes = game
            .dims
            .cur
            .pois
            .in_range(|k| k.name == "minecraft:home", p, 48)
            .into_iter()
            .filter(|r| r.free_tickets < r.kind.max_tickets)
            .count();
        if homes > 4 && cats_near(game, p, 48.0) < 5 {
            return spawn_cat(game, p, false);
        }
    } else if structure_piece_at(game, p, &|id| {
        magnetite_command::cond::in_tag("worldgen/structure", "minecraft:cats_spawn_in", id)
            || id == "minecraft:swamp_hut"
    }) && cats_near(game, p, 16.0) == 0
    {
        return spawn_cat(game, p, true);
    }
    false
}

fn cats_near(game: &Game, p: [i32; 3], h: f64) -> usize {
    let Some(cat) = magnetite_data::entities::by_name("minecraft:cat") else {
        return 0;
    };
    let c = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    let area = Aabb::new(c, c + Vec3::new(1.0, 1.0, 1.0)).inflate(h, 8.0, h);
    let r = (h as i32 >> 4) + 1;
    let mut n = 0;
    for cx in (p[0] >> 4) - r..=(p[0] >> 4) + r {
        for cz in (p[2] >> 4) - r..=(p[2] >> 4) + r {
            let Some(chunk) = game.chunks.chunk(ChunkPos::new(cx, cz)) else {
                continue;
            };
            for &id in &chunk.entities {
                // Safe because this runs on the tick thread outside the stages.
                if unsafe { game.entities.get_shared(id) }
                    .is_some_and(|e| e.kind.id == cat.id && e.bbox().intersects(&area))
                {
                    n += 1;
                }
            }
        }
    }
    n
}

fn spawn_cat(game: &mut Game, p: [i32; 3], persistent: bool) -> bool {
    let at = [
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    ];
    let Some(id) = game.spawn_kind("minecraft:cat", at, SpawnReason::Natural) else {
        return false;
    };
    if let Some(e) = game.entities.get_mut(id) {
        e.yaw = 0.0;
        e.head_yaw = 0.0;
        e.body_yaw = 0.0;
        if persistent && let Some(m) = e.mob_mut() {
            m.x.persistent = true;
        }
    }
    true
}

// Zombies storm a village at midnight one night in ten.
fn tick_siege(game: &mut Game, monsters: bool) {
    let w = game.world_info();
    // The overworld clock rolls the siege at its midnight marker.
    let bright = w.sky_darken < 4;
    if bright || !monsters {
        let s = &mut game.dims.cur.spawners.village;
        s.siege_tonight = false;
        s.siege_set_up = false;
        return;
    }
    let tick = game.tick;
    if w.day_time.rem_euclid(24_000) == 18_000 {
        let roll = game.dims.cur.spawners.village.rng(tick).next_int(10) == 0;
        game.dims.cur.spawners.village.siege_tonight = roll;
    }
    if !game.dims.cur.spawners.village.siege_tonight {
        return;
    }
    if !game.dims.cur.spawners.village.siege_set_up {
        if !set_up_siege(game) {
            return;
        }
        game.dims.cur.spawners.village.siege_set_up = true;
    }
    let s = &mut game.dims.cur.spawners.village;
    if s.next_spawn > 0 {
        s.next_spawn -= 1;
        return;
    }
    s.next_spawn = 2;
    if s.zombies_left > 0 {
        s.zombies_left -= 1;
        siege_zombie(game);
    } else {
        s.siege_tonight = false;
    }
}

/// Finds a village a player stands in and a spot thirty two blocks out.
pub(crate) fn set_up_siege(game: &mut Game) -> bool {
    for at in players(game)
        .into_iter()
        .filter(|p| !p.spectator())
        .map(|p| p.pos)
    {
        let center = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
        if !close_to_village(game, center, 1) || biome_without_siege(game, center) {
            continue;
        }
        let tick = game.tick;
        for _ in 0..10 {
            let angle =
                game.dims.cur.spawners.village.rng(tick).next_float() * std::f32::consts::TAU;
            let spot = [
                center[0] + mth::floor(f64::from(mth::cos(f64::from(angle)) * 32.0)),
                center[1],
                center[2] + mth::floor(f64::from(mth::sin(f64::from(angle)) * 32.0)),
            ];
            game.dims.cur.spawners.village.spawn_at = spot;
            if siege_spot(game, spot).is_some() {
                let s = &mut game.dims.cur.spawners.village;
                s.next_spawn = 0;
                s.zombies_left = SIEGE_ZOMBIES;
                break;
            }
        }
        return true;
    }
    false
}

fn biome_without_siege(game: &Game, p: [i32; 3]) -> bool {
    crate::world_tick::biome_at(&game.chunks, p).is_some_and(|b| {
        magnetite_command::cond::in_tag(
            "worldgen/biome",
            "minecraft:without_zombie_sieges",
            &b.name,
        )
    })
}

// A dark village spot a zombie may spawn at near the siege point.
fn siege_spot(game: &mut Game, around: [i32; 3]) -> Option<Vec3> {
    let zombie = magnetite_data::entities::by_name("minecraft:zombie")?;
    let tick = game.tick;
    for _ in 0..10 {
        let rng = game.dims.cur.spawners.village.rng(tick);
        let x = around[0] + rng.next_int(16) - 8;
        let z = around[2] + rng.next_int(16) - 8;
        let y = world_surface(game, x, z);
        let p = [x, y, z];
        if !close_to_village(game, p, 1) {
            continue;
        }
        let mut rng = game.dims.cur.spawners.village.rng(tick).clone();
        let ok = crate::spawning::rules::rules_ok(&GameSpawn::new(game), zombie, p, &mut rng);
        if let Some(r) = game.dims.cur.spawners.village.rng.as_mut() {
            *r = rng;
        }
        if ok {
            return Some(Vec3::new(
                f64::from(x) + 0.5,
                f64::from(y),
                f64::from(z) + 0.5,
            ));
        }
    }
    None
}

/// Modifier of a zombie that called others.
const CALLER_CHARGE: &str = "minecraft:reinforcement_caller_charge";
/// Modifier of a zombie that was called.
const CALLEE_CHARGE: &str = "minecraft:reinforcement_callee_charge";

/// A hurt zombie may call another one on hard.
pub(crate) fn reinforce(game: &mut Game, zombie: i32, target: i32) {
    let rules = game.world_info().rules;
    let spawns = rules.is_some_and(|r| r.spawn_mobs && r.spawn_monsters);
    if crate::survival::rules::difficulty() < 3 || !spawns {
        return;
    }
    let Some(z) = game.ent(zombie).filter(|e| !e.removed) else {
        return;
    };
    let (kind, at) = (z.kind, z.pos);
    let chance = z
        .mob_attribute("spawn_reinforcements")
        .map_or(0.0, |(_, v)| v);
    let mut rng = magnetite_entity::entity_rng();
    if f64::from(rng.next_float()) >= chance {
        return;
    }
    let Some(spot) = reinforcement_spot(game, kind, at, &mut rng) else {
        return;
    };
    let Some(mut e) = magnetite_entity::new_mob(0, kind, spot, magnetite_entity::entity_rng())
    else {
        return;
    };
    e.birth.reason = SpawnReason::Reinforcements;
    let fx = finalize_mob(game, &mut e, Reason::Command);
    let charge = |id: &str, amount: f64| Modifier {
        id: id.to_owned(),
        amount,
        op: ADD_VALUE,
    };
    let id = game.add_entity(magnetite_entity::spawned(e));
    if game.ent(id).is_none() {
        return;
    }
    game.apply_effects(fx);
    game.retarget(id, target, reason::REINFORCEMENT_TARGET);
    if let Some(e) = game.entities.get_mut(id) {
        let called = charge(CALLEE_CHARGE, -0.05000000074505806);
        e.add_mob_permanent_modifier("spawn_reinforcements", called);
    }
    if let Some(z) = game.entities.get_mut(zombie) {
        let before = z
            .mob_attribute("spawn_reinforcements")
            .and_then(|(a, _)| {
                let m = a.modifiers.iter().find(|m| m.id == CALLER_CHARGE)?;
                Some(m.amount)
            })
            .unwrap_or(0.0);
        z.add_mob_permanent_modifier("spawn_reinforcements", charge(CALLER_CHARGE, before - 0.05));
    }
}

// A dark free spot away from players.
fn reinforcement_spot(
    game: &Game,
    kind: &'static EntityTypeInfo,
    around: Vec3,
    rng: &mut Rng,
) -> Option<Vec3> {
    use crate::spawning::rules;
    let level = GameSpawn::new(game);
    let mut far = |from: f64| {
        let off = 7 + rng.next_int(34);
        mth::floor(from) + off * (rng.next_int(3) - 1)
    };
    let tries: Vec<[i32; 3]> = (0..50)
        .map(|_| [far(around.x), far(around.y), far(around.z)])
        .collect();
    tries.into_iter().find_map(|p| {
        let at = Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        let ok = rules::position_ok(&level, kind, p)
            && rules::rules_ok(&level, kind, p, rng)
            && !level.survival_player_near(at, 7.0)
            && !someone_at(game, &rules::spawn_box(kind, at))
            && !level.collides(&rules::spawn_box(kind, at))
            && rules::obstruction_ok(&level, kind, at);
        ok.then_some(at)
    })
}

// Something solid stands in a box.
fn someone_at(game: &Game, b: &Aabb) -> bool {
    game.ids_in(b)
        .into_iter()
        .filter_map(|id| game.ent(id))
        .any(|e| magnetite_entity::is_living_kind(e.kind.id) && e.bbox().intersects(b))
}

fn siege_zombie(game: &mut Game) {
    let around = game.dims.cur.spawners.village.spawn_at;
    let Some(at) = siege_spot(game, around) else {
        return;
    };
    let tick = game.tick;
    let yaw = game.dims.cur.spawners.village.rng(tick).next_float() * 360.0;
    let Some(id) = game.spawn_kind(
        "minecraft:zombie",
        at.to_array(),
        SpawnReason::VillageInvasion,
    ) else {
        return;
    };
    if let Some(e) = game.entities.get_mut(id) {
        e.yaw = yaw;
        e.head_yaw = yaw;
        e.body_yaw = yaw;
    }
}

/// Effective difficulty of a block.
pub(crate) fn effective_difficulty(dim: u8, day_time: i64, inhabited: i64) -> f32 {
    let moon =
        crate::spawning::rules::MOON_BRIGHTNESS[crate::spawning::rules::moon_phase(dim, day_time)];
    crate::spawning::rules::effective_difficulty(
        crate::survival::rules::difficulty(),
        day_time,
        inhabited,
        moon,
    )
}

/// Effective difficulty at a block of the ticking world.
pub(crate) fn difficulty_at(game: &Game, pos: [i32; 3]) -> f32 {
    let time = game.world_info().day_time;
    let lived = GameSpawn::new(game).inhabited(pos);
    effective_difficulty(game.dims.active, time, lived)
}

/// Looks up whether zombies and skeletons wear pumpkins today.
pub(crate) fn note_day() {
    let now = crate::logs::local_now();
    set_halloween((now.month, now.day) == (10, 31));
}

/// Regional multiplier of a block.
pub(crate) fn special_multiplier(dim: u8, day_time: i64, inhabited: i64) -> f32 {
    ((effective_difficulty(dim, day_time, inhabited) - 2.0) / 2.0).clamp(0.0, 1.0)
}

/// True when a natural strike leaves a skeleton trap.
pub(crate) fn trap_roll(spawn_mobs: bool, difficulty: f32, roll: f64, below: u32) -> bool {
    spawn_mobs
        && roll < f64::from(difficulty) * 0.01
        && !magnetite_block::items::stack::block_in_tag(
            "minecraft:lightning_rods",
            magnetite_block::state::block_id(below),
        )
}

/// Ticks the trap riders take no damage.
pub(crate) const TRAP_INVULNERABLE_TICKS: i32 = 60;

// One armored skeleton horseman of a trap.
fn trap_skeleton(
    game: &mut Game,
    at: Vec3,
    special: f32,
    reason: SpawnReason,
    rng: &mut Rng,
) -> Option<i32> {
    use magnetite_entity::mob::equip::{HEAD, MAINHAND};
    let id = game.spawn_kind("minecraft:skeleton", at.to_array(), reason)?;
    let base = crate::survival::rules::difficulty();
    let e = game.entities.get_mut(id)?;
    e.finalize_equipment(base, special);
    if let Some(m) = e.mob_mut() {
        m.invulnerable_time = TRAP_INVULNERABLE_TICKS;
        m.x.persistent = true;
    }
    if e.equipment(HEAD).is_empty()
        && let Some(helmet) = magnetite_data::registries::ITEM.id("iron_helmet")
    {
        e.set_equipment(
            HEAD,
            magnetite_protocol::types::ItemStack::new(helmet as i32, 1),
        );
    }
    for slot in [MAINHAND, HEAD] {
        let mut s = e.equipment(slot);
        magnetite_entity::mob::equip::enchant_spawn_gear(&mut s, special, rng);
        e.set_equipment(slot, s);
    }
    Some(id)
}

fn ride(game: &mut Game, passenger: i32, vehicle: i32) {
    game.apply_effects(vec![magnetite_entity::Effect::Vehicle(
        magnetite_entity::VehicleOp::Seat { passenger, vehicle },
    )]);
}

/// A trap horse calls down a visual strike and four skeleton horsemen.
pub(crate) fn spring_trap(game: &mut Game, horse: i32) {
    let Some(h) = game.entities.get(horse).filter(|e| e.is_alive()) else {
        return;
    };
    let (at, dim) = (h.pos, h.dim);
    let inhabited = game
        .chunks
        .chunk(ChunkPos::of_block(at.x, at.z))
        .map_or(0, |c| c.meta.inhabited_time);
    let w = game.world_info();
    let special = special_multiplier(dim, w.day_time, inhabited);
    let mut rng = Rng::new(game.tick ^ (horse as u64).wrapping_mul(0x9e37_79b9));
    if let Some(h) = game.entities.get_mut(horse) {
        tame_trap_horse(h);
    }
    spawn_visual_bolt(game, at);
    // The first horseman rides the trap horse.
    let Some(first) = trap_skeleton(game, at, special, SpawnReason::Trap, &mut rng) else {
        return;
    };
    ride(game, first, horse);
    for _ in 0..3 {
        let Some(id) = game.spawn_kind(
            "minecraft:skeleton_horse",
            at.to_array(),
            SpawnReason::Jockey,
        ) else {
            continue;
        };
        if let Some(e) = game.entities.get_mut(id) {
            if let Some(m) = e.mob_mut() {
                m.invulnerable_time = TRAP_INVULNERABLE_TICKS;
                m.x.persistent = true;
            }
            tame_trap_horse(e);
        }
        let Some(rider) = trap_skeleton(game, at, special, SpawnReason::Jockey, &mut rng) else {
            continue;
        };
        ride(game, rider, id);
        if let Some(e) = game.entities.get_mut(id) {
            let push = Vec3::new(rng.triangle(0.0, 1.1485), 0.0, rng.triangle(0.0, 1.1485));
            e.vel = e.vel + push;
            e.sync_velocity = true;
        }
    }
}

// A trap horse becomes a tame grown horse that never despawns.
pub(crate) fn tame_trap_horse(e: &mut crate::game::GameEntity) {
    e.set_horse_trap(false);
    e.apply_age(0);
    let mut fx = Vec::new();
    e.tame_horse(uuid::Uuid::nil(), &mut fx);
    if let Some(h) = e.mob_mut().and_then(|m| m.x.horse.as_mut()) {
        h.owner = None;
    }
}

/// A lightning bolt that only flashes.
pub(crate) fn spawn_visual_bolt(game: &mut Game, at: Vec3) {
    let id = game.entities.reserve_id();
    let Some(mut bolt) = magnetite_entity::new_static(
        id,
        "minecraft:lightning_bolt",
        at,
        magnetite_entity::entity_rng(),
    ) else {
        return;
    };
    bolt.nbt_rest.get_or_insert_with(Default::default).insert(
        magnetite_entity::mob::horse_trap::VISUAL_ONLY_KEY.into(),
        magnetite_nbt::Tag::from(true),
    );
    // A cancelled strike only loses the flash.
    bolt.birth.reason = SpawnReason::Trap;
    game.add_entity(magnetite_entity::spawned(bolt));
}

/// A trap skeleton horse at the corner of the struck block.
pub(crate) fn spawn_trap_horse(game: &mut Game, bolt: [f64; 3]) {
    let at = [bolt[0].floor(), bolt[1].floor(), bolt[2].floor()];
    let Some(id) = game.spawn_plain("minecraft:skeleton_horse", at, SpawnReason::Lightning) else {
        return;
    };
    if let Some(e) = game.entities.get_mut(id) {
        e.set_horse_trap(true);
        e.apply_age(0);
    }
}

#[cfg(test)]
#[path = "mob_world_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "vanish_tests.rs"]
mod vanish_tests;

#[cfg(test)]
#[path = "hatch_tests.rs"]
mod hatch_tests;
