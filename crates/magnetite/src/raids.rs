// Villages, raid omens, raids, waves, the raid boss bar and the hero of the village.

use crate::game::Game;
use crate::host_species::{Val, read_bar, write_bar};
use crate::survival::effects::{self, ActiveEffect};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::mob::BossBar;
use magnetite_entity::mob::raider::may_lead;
use magnetite_entity::{Effect, NEUTRAL, Rng, Vec3, VehicleOp, entity_rng, sound_packet};
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

#[path = "raid_party.rs"]
mod party;

pub(crate) use party::enlist;

const RAID_TIMEOUT: i64 = 48_000;
// Times a raider was seen outside of the village before it leaves the raid.
const STRAY: i32 = 30;
const MAX_OMEN: i32 = 5;
// Counts of raiders per wave.
const SPAWNS: [[i32; 8]; 5] = [
    [0, 0, 2, 0, 1, 4, 2, 5],
    [0, 0, 0, 0, 0, 1, 1, 2],
    [0, 4, 3, 3, 4, 4, 4, 2],
    [0, 0, 0, 0, 3, 0, 0, 1],
    [0, 0, 0, 1, 0, 1, 0, 2],
];
const TYPES: [&str; 5] = [
    "minecraft:vindicator",
    "minecraft:evoker",
    "minecraft:pillager",
    "minecraft:witch",
    "minecraft:ravager",
];

/// Sub kinds of the raid event.
mod event {
    /// An omen starts or grows a raid.
    pub(super) const TRIGGER: i32 = 0;
    /// A wave spawned.
    pub(super) const WAVE: i32 = 1;
    /// The village won.
    pub(super) const FINISH: i32 = 2;
    /// The raid stopped.
    pub(super) const STOP: i32 = 3;
}

/// Why a raid stops.
mod stop_reason {
    /// The difficulty is peaceful.
    pub(super) const PEACE: &str = "PEACE";
    /// The raid ran too long.
    pub(super) const TIMEOUT: &str = "TIMEOUT";
    /// The celebration after the end is over.
    pub(super) const FINISHED: &str = "FINISHED";
    /// No wave found a place to spawn.
    pub(super) const UNSPAWNABLE: &str = "UNSPAWNABLE";
    /// The raid lost its village before a wave came.
    pub(super) const NOT_IN_VILLAGE: &str = "NOT_IN_VILLAGE";
}

// A raid event with the world index, the sub kind and the raid record first.
fn raid_event(
    dim: u8,
    sub: i32,
    raid: &Raid,
    rest: impl FnOnce(&mut magnetite_jvm::wire::WireWriter),
) -> Option<magnetite_jvm::events::Verdict> {
    crate::plugin_events::fire(magnetite_jvm::events::RAID, |w| {
        w.int(i32::from(dim)).int(sub);
        raid.describe(w);
        rest(w);
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

/// One raid on a village.
pub(crate) struct Raid {
    // Id raiders save to find their raid again.
    id: i32,
    center: [i32; 3],
    started: bool,
    active: bool,
    ticks_active: i64,
    omen_level: i32,
    groups_spawned: i32,
    cooldown: i32,
    post_ticks: i32,
    total_health: f32,
    num_groups: i32,
    status: Status,
    celebration: i32,
    raiders: HashMap<i32, Vec<i32>>,
    leaders: HashMap<i32, i32>,
    heroes: HashSet<Uuid>,
    bar: BossBar,
    sent: crate::bosses::Sent,
    // Health of the raiders at the last look.
    health: f32,
    wave_pos: Option<[i32; 3]>,
    village: bool,
    rng: Rng,
}

fn raid_name() -> Component {
    Component::translate("event.minecraft.raid", vec![])
}

// A red bar with ten notches.
fn raid_bar(id: Uuid) -> BossBar {
    BossBar {
        id,
        name: raid_name(),
        color: 2,
        overlay: 2,
        flags: 0,
        progress: 0.0,
        visible: true,
        players: BTreeSet::new(),
    }
}

fn groups_for(difficulty: u8) -> i32 {
    match difficulty {
        0 => 0,
        1 => 3,
        2 => 5,
        _ => 7,
    }
}

impl Raid {
    fn new(center: [i32; 3], difficulty: u8) -> Self {
        let mut rng = entity_rng();
        let bar = Uuid::from_u128(
            (u128::from(rng.next_long() as u64) << 64) | u128::from(rng.next_long() as u64),
        );
        Self {
            id: 0,
            center,
            started: false,
            active: true,
            ticks_active: 0,
            omen_level: 0,
            groups_spawned: 0,
            cooldown: 300,
            post_ticks: 0,
            total_health: 0.0,
            num_groups: groups_for(difficulty),
            status: Status::Ongoing,
            celebration: 0,
            raiders: HashMap::new(),
            leaders: HashMap::new(),
            heroes: HashSet::new(),
            bar: raid_bar(bar),
            sent: crate::bosses::Sent::default(),
            health: 0.0,
            wave_pos: None,
            village: true,
            rng,
        }
    }

    fn alive(&self) -> usize {
        self.raiders.values().map(Vec::len).sum()
    }

    fn has_bonus_wave(&self) -> bool {
        self.omen_level > 1
    }

    fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.num_groups
    }

    fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() {
            self.groups_spawned <= self.num_groups
        } else {
            !self.is_final_wave()
        }
    }

    fn should_spawn_bonus(&self) -> bool {
        self.is_final_wave() && self.alive() == 0 && self.has_bonus_wave()
    }

    fn should_spawn_group(&self) -> bool {
        self.cooldown == 0
            && (self.groups_spawned < self.num_groups || self.should_spawn_bonus())
            && self.alive() == 0
    }

    fn is_over(&self) -> bool {
        matches!(self.status, Status::Victory | Status::Loss)
    }

    fn stop(&mut self) {
        self.active = false;
        self.status = Status::Stopped;
    }

    // Tells plugins why the raid stops.
    fn stop_for(&mut self, dim: u8, reason: &str) {
        raid_event(dim, event::STOP, self, |w| {
            w.str(reason);
        });
        self.stop();
    }

    // Id.
    fn describe(&self, w: &mut magnetite_jvm::wire::WireWriter) {
        let flags = i32::from(self.started) | i32::from(self.active) << 1;
        let status = match self.status {
            Status::Ongoing => 0,
            Status::Victory => 1,
            Status::Loss => 2,
            Status::Stopped => 3,
        };
        w.int(self.id)
            .int(self.center[0])
            .int(self.center[1])
            .int(self.center[2])
            .int(flags)
            .long(self.ticks_active)
            .int(self.omen_level)
            .int(self.groups_spawned)
            .int(self.num_groups)
            .int(self.total_health.to_bits() as i32)
            .int(status);
        w.int(self.heroes.len() as i32);
        for h in &self.heroes {
            let (hi, lo) = h.as_u64_pair();
            w.long(hi as i64).long(lo as i64);
        }
        let mut raiders: Vec<i32> = self.raiders.values().flatten().copied().collect();
        raiders.sort_unstable();
        w.int(raiders.len() as i32);
        for id in raiders {
            w.int(id);
        }
    }
}

/// The raids of one world.
#[derive(Default)]
struct WorldRaids {
    raids: Vec<Raid>,
    dirty: bool,
    // Last raid id handed out.
    next_id: i32,
    // Ticks of the world.
    ticks: i32,
}

/// The raids of every loaded world and the raid omen positions of players.
#[derive(Default)]
pub(crate) struct Raids {
    root: std::path::PathBuf,
    worlds: HashMap<u8, WorldRaids>,
    // World the raid tick works on.
    active: u8,
    // Where each player got raid omen.
    omen_pos: HashMap<i32, [i32; 3]>,
}

impl Raids {
    /// Centers and states of the running raids of a world.
    pub(crate) fn facts(&self, dim: u8) -> [Option<([i32; 3], magnetite_entity::RaidFacts)>; 8] {
        let mut out = [None; 8];
        let Some(w) = self.worlds.get(&dim) else {
            return out;
        };
        for (slot, r) in out.iter_mut().zip(w.raids.iter().filter(|r| r.active)) {
            let started = r.groups_spawned > 0;
            *slot = Some((
                r.center,
                magnetite_entity::RaidFacts {
                    active: r.active,
                    started,
                    between_waves: started && r.alive() == 0 && r.cooldown > 0,
                    victory: r.status == Status::Victory,
                    loss: r.status == Status::Loss,
                    stopped: r.status == Status::Stopped,
                },
            ));
        }
        out
    }

    /// Centers of every raid of a loaded world.
    pub(crate) fn centers(&self, dim: u8) -> Vec<[i32; 3]> {
        self.worlds
            .get(&dim)
            .map_or_else(Vec::new, |w| w.raids.iter().map(|r| r.center).collect())
    }

    // The raids of a world.
    fn world(&mut self, dim: u8) -> &mut WorldRaids {
        let root = &self.root;
        self.worlds
            .entry(dim)
            .or_insert_with(|| load_world(root, dim))
    }

    // Raids of the world the tick works on.
    fn cur(&self) -> &[Raid] {
        self.worlds
            .get(&self.active)
            .map_or(&[][..], |w| w.raids.as_slice())
    }

    // Raids of the world the tick works on.
    fn cur_mut(&mut self) -> &mut Vec<Raid> {
        &mut self.world(self.active).raids
    }
}

// Village points of interest in one chunk.
fn chunk_poi(game: &mut Game, pos: ChunkPos) -> Vec<[i32; 3]> {
    game.dims
        .cur
        .pois
        .in_chunk(pos)
        .iter()
        .filter(|r| {
            magnetite_command::cond::in_tag(
                "point_of_interest_type",
                "minecraft:village",
                &r.kind.name,
            )
        })
        .map(|r| r.pos)
        .collect()
}

// True when a villager lives within range.
fn villager_near(game: &mut Game, at: [i32; 3], range: f64) -> bool {
    let Some(kind) = magnetite_data::entities::by_name("minecraft:villager") else {
        return false;
    };
    let cx = at[0] >> 4;
    let cz = at[2] >> 4;
    let r = (range / 16.0).ceil() as i32;
    for dx in -r..=r {
        for dz in -r..=r {
            let ids = match game.chunks.get(&ChunkPos::new(cx + dx, cz + dz)) {
                // Safe because this runs in the serial phase.
                Some(c) => unsafe { c.get() }.entities.clone(),
                None => continue,
            };
            for id in ids {
                if let Some(p) = game.entities.published(id).map(|p| p.read())
                    && p.kind == kind.id
                    && p.alive
                    && (p.x - f64::from(at[0])).hypot(p.z - f64::from(at[2])) <= range
                {
                    return true;
                }
            }
        }
    }
    false
}

// Village points of interest within a radius that a villager occupies.
fn village_pois(game: &mut Game, at: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
    let (cx, cz) = (at[0] >> 4, at[2] >> 4);
    let r = (radius + 15) / 16;
    let mut out = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            for p in chunk_poi(game, ChunkPos::new(cx + dx, cz + dz)) {
                let d = (p[0] - at[0]).pow(2) + (p[1] - at[1]).pow(2) + (p[2] - at[2]).pow(2);
                if d <= radius * radius {
                    out.push(p);
                }
            }
        }
    }
    if out.is_empty() || !villager_near(game, at, f64::from(radius) + 16.0) {
        return Vec::new();
    }
    out
}

/// True when the position is in or next to a section with an occupied village point.
pub(crate) fn is_village(game: &mut Game, at: [i32; 3]) -> bool {
    let (sx, sy, sz) = (at[0] >> 4, at[1] >> 4, at[2] >> 4);
    for (dx, dy, dz) in [
        (0, 0, 0),
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ] {
        let pois = chunk_poi(game, ChunkPos::new(sx + dx, sz + dz));
        let found = pois.iter().find(|p| p[1] >> 4 == sy + dy).copied();
        if let Some(p) = found
            && villager_near(game, p, 48.0)
        {
            return true;
        }
    }
    false
}

fn dist2(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

/// Raid index at a position.
fn raid_at(game: &Game, at: [i32; 3]) -> Option<usize> {
    let mut best = None;
    let mut best_d = 9216;
    for (i, r) in game.raids.cur().iter().enumerate() {
        let d = dist2(r.center, at);
        if r.active && d < best_d {
            best = Some(i);
            best_d = d;
        }
    }
    best
}

fn block_pos(e: &crate::game::GameEntity) -> [i32; 3] {
    [
        e.pos.x.floor() as i32,
        e.pos.y.floor() as i32,
        e.pos.z.floor() as i32,
    ]
}

/// True when a raid may start at a block.
pub(crate) fn can_start_raid(game: &Game, at: [i32; 3]) -> bool {
    const NAME: &str = "minecraft:gameplay/can_start_raid";
    let ty = magnetite_data::dims::type_of(game.dims.active);
    let below = magnetite_data::biomes::apply_flag(ty.attribute(NAME), true);
    crate::world_tick::biome_at(&game.chunks, at).map_or(below, |b| b.flag(NAME, below))
}

fn create_or_extend(game: &mut Game, player: i32, at: [i32; 3]) {
    game.raids.active = game.dims.active;
    if !rule_enabled(game) || !can_start_raid(game, at) {
        return;
    }
    let pois = village_pois(game, at, 64);
    let center = if pois.is_empty() {
        at
    } else {
        let n = pois.len() as f64;
        let sum = pois.iter().fold([0.0; 3], |a, p| {
            [
                a[0] + f64::from(p[0]),
                a[1] + f64::from(p[1]),
                a[2] + f64::from(p[2]),
            ]
        });
        [
            (sum[0] / n).floor() as i32,
            (sum[1] / n).floor() as i32,
            (sum[2] / n).floor() as i32,
        ]
    };
    let dim = game.dims.active;
    let existing = raid_at(game, center);
    let fresh = existing.is_none().then(|| {
        let mut r = Raid::new(center, crate::survival::rules::difficulty());
        let w = game.raids.world(dim);
        w.next_id = w.next_id.max(1) + 1;
        r.id = w.next_id;
        r
    });
    // A new or stronger raid asks the trigger event.
    let raid = match (existing, &fresh) {
        (Some(i), _) => game.raids.cur().get(i),
        (None, r) => r.as_ref(),
    };
    if let Some(r) = raid
        && (!r.started || r.omen_level < MAX_OMEN)
        && raid_event(dim, event::TRIGGER, r, |w| {
            w.int(player);
        })
        .is_some_and(|v| v.cancelled())
    {
        return;
    }
    let idx = match (existing, fresh) {
        (Some(i), _) => i,
        (None, Some(r)) => {
            let w = game.raids.world(dim);
            w.raids.push(r);
            w.raids.len() - 1
        }
        (None, None) => return,
    };
    game.raids.world(dim).dirty = true;
    let (omen, first) = {
        let Some(e) = game.entities.get(player) else {
            return;
        };
        (
            effects::effect_of(e, "raid_omen").map(|f| f.amplifier),
            game.raids.cur()[idx].groups_spawned == 0,
        )
    };
    let r = &mut game.raids.cur_mut()[idx];
    if (!r.started || r.omen_level < MAX_OMEN)
        && let Some(amp) = omen
    {
        r.omen_level = (r.omen_level + amp + 1).clamp(0, MAX_OMEN);
        if first && let Some(e) = game.entities.get_mut(player) {
            crate::stats::custom(e, "minecraft:raid_trigger", 1);
        }
    }
}

fn rule_enabled(game: &Game) -> bool {
    magnetite_command::rules::index_of("raids").is_none_or(|i| game.world.cmd.rules.bool(i))
}

// Highest non air block of a column plus one.
fn surface(game: &Game, x: i32, z: i32) -> Option<i32> {
    crate::maps::surface_y(&game.chunks, x, z)
}

fn block_at(game: &Game, x: i32, y: i32, z: i32) -> u32 {
    game.chunks
        .get(&ChunkPos::new(x >> 4, z >> 4))
        // Safe because this runs in the serial phase.
        .map_or(0, |c| {
            unsafe { c.get() }.block((x & 15) as usize, y, (z & 15) as usize)
        })
}

// A standing spot for a raider.
fn spot_ok(game: &Game, p: [i32; 3]) -> bool {
    let below = block_at(game, p[0], p[1] - 1, p[2]);
    let at = block_at(game, p[0], p[1], p[2]);
    let above = block_at(game, p[0], p[1] + 1, p[2]);
    let passable = |s: u32| {
        magnetite_data::blocks::collision_boxes(s).is_empty()
            && magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::None
    };
    magnetite_data::blocks::is_solid(below)
        && magnetite_data::blocks::fluid(below) == magnetite_data::blocks::Fluid::None
        && passable(at)
        && passable(above)
}

fn find_spawn(game: &mut Game, idx: usize, tries: i32) -> Option<[i32; 3]> {
    let (center, seconds, start) = {
        let r = &mut game.raids.cur_mut()[idx];
        (
            r.center,
            r.cooldown / 20,
            r.rng.next_float() * std::f32::consts::TAU,
        )
    };
    let how_far = 0.22 * seconds as f32 - 0.24;
    for i in 0..tries {
        let angle = start + std::f32::consts::PI * i as f32 / 8.0;
        let (a, b) = {
            let r = &mut game.raids.cur_mut()[idx];
            (r.rng.next_int(3), r.rng.next_int(3))
        };
        let x =
            center[0] + (angle.cos() * 32.0 * how_far).floor() as i32 + a * how_far.floor() as i32;
        let z =
            center[2] + (angle.sin() * 32.0 * how_far).floor() as i32 + b * how_far.floor() as i32;
        let Some(y) = surface(game, x, z) else {
            continue;
        };
        if (y - center[1]).abs() > 96 {
            continue;
        }
        let p = [x, y, z];
        if (!is_village(game, p) || seconds <= 7)
            && (-10..=10).step_by(10).all(|dx| {
                (-10..=10)
                    .step_by(10)
                    .all(|dz| surface(game, x + dx, z + dz).is_some())
            })
            && spot_ok(game, p)
        {
            return Some(p);
        }
    }
    None
}

fn sync_players(game: &mut Game, idx: usize) {
    let center = game.raids.cur()[idx].center;
    let mut now = BTreeSet::new();
    // Only players of the world of the raid see its bar.
    for (&id, _) in game.world_views() {
        if let Some(e) = unsafe { game.entities.get_shared(id) }
            && e.player().is_some()
            && !e.dead
            && dist2(block_pos(e), center) < 9216
        {
            now.insert(id);
        }
    }
    game.raids.cur_mut()[idx].bar.players = now;
}

// Health of every raider of a raid.
fn raiders_health(game: &mut Game, idx: usize) -> f32 {
    let ids: Vec<i32> = game.raids.cur()[idx]
        .raiders
        .values()
        .flatten()
        .copied()
        .collect();
    let health = |id| Some(game.entities.get(id)?.mob()?.health);
    ids.into_iter().filter_map(health).sum()
}

// Moves the bar when a raider was hurt or left.
fn follow_health(game: &mut Game, idx: usize) {
    let health = raiders_health(game, idx);
    let r = &mut game.raids.cur_mut()[idx];
    if health < r.health {
        r.show_health(health);
    }
    r.health = health;
}

impl Raid {
    fn cooldown_progress(&self) -> f32 {
        ((300 - self.cooldown) as f32 / 300.0).clamp(0.0, 1.0)
    }

    fn show_health(&mut self, health: f32) {
        self.bar.progress = if self.total_health > 0.0 {
            (health / self.total_health).clamp(0.0, 1.0)
        } else {
            self.cooldown_progress()
        };
    }
}

fn set_name(game: &mut Game, idx: usize, name: Component) {
    game.raids.cur_mut()[idx].bar.name = name;
}

fn bonus_spawns(kind: usize, rng: &mut Rng, wave: i32, difficulty: u8, bonus_group: bool) -> i32 {
    let easy = difficulty == 1;
    let normal = difficulty == 2;
    let max = match kind {
        0 | 2 => {
            if easy {
                return rng.next_int(2);
            } else if normal {
                1
            } else {
                2
            }
        }
        3 => {
            if easy || wave <= 2 || wave == 4 {
                return 0;
            }
            1
        }
        4 => i32::from(!easy && bonus_group),
        _ => return 0,
    };
    if max > 0 { rng.next_int(max + 1) } else { 0 }
}

fn spawn_group(game: &mut Game, idx: usize, pos: [i32; 3]) {
    let wave = game.raids.cur()[idx].groups_spawned + 1;
    let bonus_group = game.raids.cur()[idx].should_spawn_bonus();
    let difficulty = crate::survival::rules::difficulty();
    let num_groups = game.raids.cur()[idx].num_groups;
    game.raids.cur_mut()[idx].total_health = 0.0;
    let at = [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 1.0,
        f64::from(pos[2]) + 0.5,
    ];
    let mut leader_set = false;
    for (kind, name) in TYPES.iter().enumerate() {
        let base = if bonus_group {
            SPAWNS[kind][num_groups as usize]
        } else {
            SPAWNS[kind][wave as usize]
        };
        let extra = {
            let r = &mut game.raids.cur_mut()[idx];
            bonus_spawns(kind, &mut r.rng, wave, difficulty, bonus_group)
        };
        let mut ravagers = 0;
        for _ in 0..base + extra {
            let Some(id) = game.spawn_kind(name, at, SpawnReason::Raid) else {
                break;
            };
            let can_lead = matches!(kind, 0..=2);
            if !leader_set && can_lead {
                game.raids.cur_mut()[idx].leaders.insert(wave, id);
                leader_set = true;
                if let Some(e) = game.entities.get_mut(id) {
                    e.set_patrol_leader();
                    e.wear_captain_banner();
                }
            }
            join(game, idx, wave, id);
            party::arm(game, idx, wave, id);
            if kind == 4 {
                let rider = if wave == groups_for(2) {
                    Some("minecraft:pillager")
                } else if wave >= groups_for(3) {
                    Some(if ravagers == 0 {
                        "minecraft:evoker"
                    } else {
                        "minecraft:vindicator"
                    })
                } else {
                    None
                };
                ravagers += 1;
                if let Some(rname) = rider
                    && let Some(rid) = game.spawn_kind(rname, at, SpawnReason::Raid)
                {
                    join(game, idx, wave, rid);
                    party::arm(game, idx, wave, rid);
                    game.apply_effects(vec![Effect::Vehicle(VehicleOp::Seat {
                        passenger: rid,
                        vehicle: id,
                    })]);
                }
            }
        }
    }
    let r = &mut game.raids.cur_mut()[idx];
    r.wave_pos = None;
    r.groups_spawned += 1;
    let r = &game.raids.cur()[idx];
    let leader = r.leaders.get(&wave).copied().unwrap_or(-1);
    let ids = r.raiders.get(&wave).cloned().unwrap_or_default();
    raid_event(game.dims.active, event::WAVE, r, |w| {
        w.int(leader).int(ids.len() as i32);
        for id in &ids {
            w.int(*id);
        }
    });
}

fn join(game: &mut Game, idx: usize, wave: i32, id: i32) {
    let health = game
        .entities
        .get(id)
        .and_then(|e| e.mob().map(|m| m.health))
        .unwrap_or(0.0);
    let dim = game.dims.active;
    if let Some(e) = game.entities.get_mut(id)
        && let Some(r) = game.raids.worlds.get(&dim).and_then(|w| w.raids.get(idx))
    {
        party::enroll(e, r, wave);
        if let Some(m) = e.mob_mut() {
            m.x.outside_raid = 0;
        }
    }
    let r = &mut game.raids.cur_mut()[idx];
    r.raiders.entry(wave).or_default().push(id);
    r.total_health += health;
}

fn play_horn(game: &mut Game, idx: usize, at: [i32; 3]) {
    let seed = game.raids.cur_mut()[idx].rng.next_long();
    let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
    let viewers = game.raids.cur()[idx].bar.players.clone();
    for id in ids {
        let Some(e) = (unsafe { game.entities.get_shared(id) }) else {
            continue;
        };
        let (px, pz) = (e.pos.x, e.pos.z);
        let (rx, rz) = (f64::from(at[0]) + 0.5, f64::from(at[2]) + 0.5);
        let dist = (rx - px).hypot(rz - pz);
        if dist <= 64.0 || viewers.contains(&id) {
            let k = 13.0 / dist.max(1.0e-6);
            let pos = Vec3::new(px + k * (rx - px), e.pos.y, pz + k * (rz - pz));
            if let Some(p) =
                sound_packet("minecraft:event.raid.horn", NEUTRAL, pos, 64.0, 1.0, seed)
                && let Some(v) = game.views.get(&id)
            {
                v.link.send_raw(p);
            }
        }
    }
}

fn move_center(game: &mut Game, idx: usize) {
    let c = game.raids.cur()[idx].center;
    let mut best: Option<([i32; 3], i64)> = None;
    for dx in -2..=2 {
        for dy in -2..=2 {
            for dz in -2..=2 {
                let s = [c[0] + dx * 16, c[1] + dy * 16, c[2] + dz * 16];
                let mid = [
                    (s[0] >> 4) * 16 + 8,
                    (s[1] >> 4) * 16 + 8,
                    (s[2] >> 4) * 16 + 8,
                ];
                if is_village(game, mid) {
                    let d = dist2(mid, c);
                    if best.is_none_or(|b| d < b.1) {
                        best = Some((mid, d));
                    }
                }
            }
        }
    }
    if let Some((p, _)) = best {
        game.raids.cur_mut()[idx].center = p;
    }
}

fn tick_raid(game: &mut Game, idx: usize) {
    let difficulty = crate::survival::rules::difficulty();
    let tick = game.tick;
    let dim = game.dims.active;
    if game.raids.cur()[idx].status == Status::Stopped {
        return;
    }
    if game.raids.cur()[idx].status == Status::Ongoing {
        let center = game.raids.cur()[idx].center;
        let loaded = game
            .chunks
            .contains_key(&ChunkPos::new(center[0] >> 4, center[2] >> 4));
        let r = &mut game.raids.cur_mut()[idx];
        if r.active != loaded {
            r.active = loaded;
            r.bar.visible = loaded;
        }
        if difficulty == 0 {
            game.raids.cur_mut()[idx].stop_for(dim, stop_reason::PEACE);
            return;
        }
        if !loaded {
            return;
        }
        if tick.is_multiple_of(20) {
            let v = is_village(game, center);
            game.raids.cur_mut()[idx].village = v;
            if !v {
                move_center(game, idx);
                let c = game.raids.cur()[idx].center;
                let v2 = is_village(game, c);
                game.raids.cur_mut()[idx].village = v2;
            }
        }
        if !game.raids.cur()[idx].village {
            let r = &mut game.raids.cur_mut()[idx];
            if r.groups_spawned > 0 {
                r.status = Status::Loss;
                raid_event(dim, event::FINISH, r, |w| {
                    w.int(0);
                });
            } else {
                r.stop_for(dim, stop_reason::NOT_IN_VILLAGE);
                return;
            }
        }
        if game.raids.cur()[idx].status != Status::Ongoing {
            return;
        }
        {
            let r = &mut game.raids.cur_mut()[idx];
            r.ticks_active += 1;
            if r.ticks_active >= RAID_TIMEOUT {
                r.stop_for(dim, stop_reason::TIMEOUT);
                return;
            }
        }
        // Raiders that died or vanished leave the raid.
        update_raiders(game, idx);
        follow_health(game, idx);
        let alive = game.raids.cur()[idx].alive();
        if alive == 0 && game.raids.cur()[idx].has_more_waves() {
            let cooldown = game.raids.cur()[idx].cooldown;
            if cooldown <= 0 {
                if cooldown == 0 && game.raids.cur()[idx].groups_spawned > 0 {
                    game.raids.cur_mut()[idx].cooldown = 300;
                    set_name(game, idx, raid_name());
                    return;
                }
            } else {
                let need_pos = game.raids.cur()[idx].wave_pos.is_none()
                    && game.raids.cur()[idx].cooldown % 5 == 0;
                if need_pos {
                    let p = find_spawn(game, idx, 8);
                    game.raids.cur_mut()[idx].wave_pos = p;
                }
                if game.raids.cur()[idx].cooldown == 300 || game.raids.cur()[idx].cooldown % 20 == 0
                {
                    sync_players(game, idx);
                }
                let r = &mut game.raids.cur_mut()[idx];
                r.cooldown -= 1;
                r.bar.progress = r.cooldown_progress();
            }
        }
        if game.raids.cur()[idx].ticks_active % 20 == 0 {
            sync_players(game, idx);
            if (1..=2).contains(&alive) {
                set_name(
                    game,
                    idx,
                    Component::translate("event.minecraft.raid", vec![])
                        .append(Component::text(" - "))
                        .append(Component::translate(
                            "event.minecraft.raid.raiders_remaining",
                            vec![Component::text(alive.to_string())],
                        )),
                );
            } else {
                set_name(game, idx, raid_name());
            }
        }
        let mut attempts = 0;
        let mut sound = false;
        while game.raids.cur()[idx].should_spawn_group() {
            let pos = match game.raids.cur()[idx].wave_pos {
                Some(p) => Some(p),
                None => find_spawn(game, idx, 20),
            };
            if let Some(p) = pos {
                game.raids.cur_mut()[idx].started = true;
                spawn_group(game, idx, p);
                let health = raiders_health(game, idx);
                let r = &mut game.raids.cur_mut()[idx];
                r.health = health;
                r.show_health(health);
                if !sound {
                    play_horn(game, idx, p);
                    sound = true;
                }
            } else {
                attempts += 1;
            }
            if attempts > 5 {
                game.raids.cur_mut()[idx].stop_for(dim, stop_reason::UNSPAWNABLE);
                break;
            }
        }
        let (started, more, left) = {
            let r = &game.raids.cur()[idx];
            (r.started, r.has_more_waves(), r.alive())
        };
        if started && !more && left == 0 && game.raids.cur()[idx].status == Status::Ongoing {
            if game.raids.cur()[idx].post_ticks < 40 {
                game.raids.cur_mut()[idx].post_ticks += 1;
            } else {
                victory(game, idx);
            }
        }
    } else if game.raids.cur()[idx].is_over() {
        let r = &mut game.raids.cur_mut()[idx];
        r.celebration += 1;
        if r.celebration >= 600 {
            r.stop_for(dim, stop_reason::FINISHED);
            return;
        }
        if r.celebration % 20 == 0 {
            sync_players(game, idx);
            let won = game.raids.cur()[idx].status == Status::Victory;
            let bar = &mut game.raids.cur_mut()[idx].bar;
            bar.visible = true;
            bar.progress = 0.0;
            let key = if won {
                "event.minecraft.raid.victory.full"
            } else {
                "event.minecraft.raid.defeat.full"
            };
            set_name(game, idx, Component::translate(key, vec![]));
        }
    }
}

fn victory(game: &mut Game, idx: usize) {
    let tick = game.tick;
    let (heroes, level) = {
        let r = &mut game.raids.cur_mut()[idx];
        r.status = Status::Victory;
        (r.heroes.clone(), r.omen_level)
    };
    let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
    let mut winners = Vec::new();
    for id in ids {
        let mut fx = Vec::new();
        if let Some(e) = game.entities.get_mut(id)
            && heroes.contains(&e.uuid)
            && !crate::survival::is_spectator(e)
        {
            winners.push(id);
            if let Some(mut a) =
                ActiveEffect::named("hero_of_the_village", (level - 1).max(0), 48_000)
            {
                a.visible = false;
                let why = magnetite_entity::entity_events::EffectCause::of(
                    magnetite_entity::entity_events::cause::UNKNOWN,
                );
                effects::add_effect(e, a, why, tick, &mut fx);
            }
            crate::stats::custom(e, "minecraft:raid_win", 1);
            crate::advancements::fire(e, "minecraft:hero_of_the_village", Vec::new);
        }
        game.apply_effects(fx);
    }
    let r = &game.raids.cur()[idx];
    raid_event(game.dims.active, event::FINISH, r, |w| {
        w.int(winners.len() as i32);
        for id in &winners {
            w.int(*id);
        }
    });
}

fn update_raiders(game: &mut Game, idx: usize) {
    let center = game.raids.cur()[idx].center;
    let waves: Vec<i32> = game.raids.cur()[idx].raiders.keys().copied().collect();
    let strays = strays(game, idx);
    let mut leader_died = Vec::new();
    let mut removed_health = 0.0;
    for wave in waves {
        let ids = game.raids.cur()[idx].raiders[&wave].clone();
        let mut keep = Vec::new();
        for id in ids {
            let state = game.entities.published(id).map(|p| p.read());
            let alive = state.is_some_and(|s| s.alive);
            let far = state.is_some_and(|s| {
                let at = [s.x.floor() as i32, s.y.floor() as i32, s.z.floor() as i32];
                dist2(at, center) >= 12_544 || strays.contains(&id)
            });
            if alive && !far {
                keep.push(id);
            } else {
                if game.raids.cur()[idx].leaders.get(&wave) == Some(&id) {
                    leader_died.push((wave, id, state.map(|s| Vec3::new(s.x, s.y, s.z))));
                }
                if alive {
                    party::dismiss(game, id);
                    removed_health += game
                        .entities
                        .get(id)
                        .and_then(|e| e.mob().map(|m| m.health))
                        .unwrap_or(0.0);
                }
            }
        }
        game.raids.cur_mut()[idx].raiders.insert(wave, keep);
    }
    let r = &mut game.raids.cur_mut()[idx];
    r.total_health -= removed_health;
    r.raiders.retain(|_, v| !v.is_empty());
    for (wave, ..) in &leader_died {
        r.leaders.remove(wave);
    }
}

// Raiders that idled outside of the village for too long.
fn strays(game: &mut Game, idx: usize) -> Vec<i32> {
    let r = &game.raids.cur()[idx];
    if r.ticks_active % 20 != 0 {
        return Vec::new();
    }
    let ids: Vec<i32> = r.raiders.values().flatten().copied().collect();
    let mut gone = Vec::new();
    for id in ids {
        let Some(e) = game.entities.get(id).filter(|e| e.age > 600) else {
            continue;
        };
        let idle = e.mob().is_some_and(|m| m.idle_for() > 2400);
        let at = block_pos(e);
        let strays = idle && !crate::mob_world::close_to_village(game, at, 1);
        let Some(m) = game.entities.get_mut(id).and_then(|e| e.mob_mut()) else {
            continue;
        };
        m.x.outside_raid += i32::from(strays);
        if m.x.outside_raid >= STRAY {
            gone.push(id);
        }
    }
    gone
}

// Credit for raider kills and hero of the village. Captains drop the bottle far from raids.
fn kills(game: &mut Game) {
    let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
    for killer in ids {
        let (uuid, list) = match game.entities.get_mut(killer) {
            Some(e) => {
                let uuid = e.uuid;
                match e.player_mut() {
                    Some(p) if !p.stats.kills.is_empty() => {
                        (uuid, std::mem::take(&mut p.stats.kills))
                    }
                    _ => continue,
                }
            }
            None => continue,
        };
        for (victim, _) in list {
            for idx in 0..game.raids.cur().len() {
                let r = &mut game.raids.cur_mut()[idx];
                let Some(wave) = r
                    .raiders
                    .iter()
                    .find(|(_, v)| v.contains(&victim))
                    .map(|(&w, _)| w)
                else {
                    continue;
                };
                r.heroes.insert(uuid);
                if r.leaders.get(&wave) == Some(&victim) {
                    r.leaders.remove(&wave);
                }
            }
        }
    }
}

// Bad omen becomes raid omen in a village.
fn omens(game: &mut Game) {
    let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
    let tick = game.tick;
    for id in ids {
        let (pos, spectator, bad, omen) = match game.entities.get(id) {
            Some(e) if !e.dead => (
                block_pos(e),
                crate::survival::is_spectator(e),
                effects::effect_of(e, "bad_omen").map(|f| f.amplifier),
                effects::effect_of(e, "raid_omen").map(|f| (f.duration, f.amplifier)),
            ),
            _ => continue,
        };
        if spectator {
            continue;
        }
        if let Some(amp) = bad
            && crate::survival::rules::difficulty() != 0
            && is_village(game, pos)
        {
            let full =
                raid_at(game, pos).is_some_and(|i| game.raids.cur()[i].omen_level >= MAX_OMEN);
            if !full
                && let Some(e) = game.entities.get_mut(id)
                && !magnetite_entity::body_hooks::effect(e, "minecraft:bad_omen", amp)
            {
                let mut fx = Vec::new();
                let why = magnetite_entity::entity_events::EffectCause::of(
                    magnetite_entity::entity_events::cause::UNKNOWN,
                );
                if let Some(a) = ActiveEffect::named("raid_omen", amp, 600) {
                    effects::add_effect(e, a, why, tick, &mut fx);
                }
                effects::remove_effect(e, "bad_omen", why);
                game.apply_effects(fx);
                game.raids.omen_pos.insert(id, pos);
            }
        }
        if let Some((left, amp)) = omen
            && left <= 1
            && let Some(at) = game.raids.omen_pos.remove(&id)
            && game.entities.get(id).is_some_and(|e| {
                !magnetite_entity::body_hooks::effect(e, "minecraft:raid_omen", amp)
            })
        {
            create_or_extend(game, id, at);
            game.adv_trigger(id, "minecraft:voluntary_exile", Vec::new());
        }
    }
    game.raids
        .omen_pos
        .retain(|id, _| game.views.contains_key(id));
}

// Takes the raid bar from players who went offline or left the world of the raid.
fn drop_departed(game: &mut Game) {
    for (&dim, w) in game.raids.worlds.iter_mut() {
        for r in &mut w.raids {
            let before = r.bar.players.len();
            r.bar
                .players
                .retain(|id| game.views.get(id).is_some_and(|v| v.dim == dim));
            if r.bar.players.len() != before {
                crate::bosses::show(&game.views, &r.bar, &mut r.sent);
            }
        }
    }
}

/// Per tick raid work of the ticking world in the serial phase.
pub(crate) fn tick(game: &mut Game) {
    let dim = game.dims.active;
    game.raids.active = dim;
    if dim == crate::dimension::OVERWORLD {
        drop_departed(game);
    }
    let w = game.raids.world(dim);
    w.ticks = w.ticks.wrapping_add(1);
    if w.ticks % 200 == 0 {
        w.dirty = true;
    }
    if game.raids.cur().is_empty() && game.world_views().next().is_none() {
        return;
    }
    omens(game);
    kills(game);
    if game.raids.cur().is_empty() {
        return;
    }
    party::gather(game);
    if !rule_enabled(game) {
        for r in game.raids.cur_mut() {
            r.stop();
        }
    }
    let mut i = 0;
    while i < game.raids.cur().len() {
        tick_raid(game, i);
        if game.tick.is_multiple_of(5) || game.raids.cur()[i].status == Status::Stopped {
            party::tell(game, i);
        }
        if game.raids.cur()[i].status == Status::Stopped {
            let mut r = game.raids.cur_mut().remove(i);
            game.raids.world(dim).dirty = true;
            r.bar.players.clear();
            crate::bosses::show(&game.views, &r.bar, &mut r.sent);
        } else {
            let r = &mut game.raids.cur_mut()[i];
            crate::bosses::show(&game.views, &r.bar, &mut r.sent);
            i += 1;
        }
    }
}

fn status_name(s: Status) -> &'static str {
    match s {
        Status::Ongoing => "ongoing",
        Status::Victory => "victory",
        Status::Loss => "loss",
        Status::Stopped => "stopped",
    }
}

impl Raid {
    fn to_nbt(&self) -> magnetite_nbt::Compound {
        use magnetite_nbt::Tag;
        let mut c = magnetite_nbt::Compound::new();
        c.insert("started".into(), Tag::from(self.started));
        c.insert("active".into(), Tag::from(self.active));
        c.insert("ticks_active".into(), Tag::Long(self.ticks_active));
        c.insert("raid_omen_level".into(), Tag::Int(self.omen_level));
        c.insert("groups_spawned".into(), Tag::Int(self.groups_spawned));
        c.insert("cooldown_ticks".into(), Tag::Int(self.cooldown));
        c.insert("post_raid_ticks".into(), Tag::Int(self.post_ticks));
        c.insert("total_health".into(), Tag::Float(self.total_health));
        c.insert("group_count".into(), Tag::Int(self.num_groups));
        c.insert(
            "status".into(),
            Tag::String(status_name(self.status).into()),
        );
        c.insert("center".into(), Tag::IntArray(self.center.to_vec()));
        let heroes = self
            .heroes
            .iter()
            .map(|u| {
                let n = u.as_u128();
                Tag::IntArray(vec![
                    (n >> 96) as i32,
                    (n >> 64) as i32,
                    (n >> 32) as i32,
                    n as i32,
                ])
            })
            .collect();
        c.insert("heroes_of_the_village".into(), Tag::List(heroes));
        c
    }

    fn from_nbt(c: &magnetite_nbt::Compound) -> Option<Self> {
        use magnetite_nbt::Tag;
        let int = |k: &str| c.get(k).and_then(Tag::as_i64).unwrap_or(0) as i32;
        let flag = |k: &str| c.get(k).and_then(Tag::as_i64).is_some_and(|v| v != 0);
        let Some(Tag::IntArray(p)) = c.get("center") else {
            return None;
        };
        if p.len() != 3 {
            return None;
        }
        let mut r = Raid::new([p[0], p[1], p[2]], 0);
        r.started = flag("started");
        r.active = flag("active");
        r.ticks_active = c.get("ticks_active").and_then(Tag::as_i64).unwrap_or(0);
        r.omen_level = int("raid_omen_level");
        r.groups_spawned = int("groups_spawned");
        r.cooldown = int("cooldown_ticks");
        r.post_ticks = int("post_raid_ticks");
        r.num_groups = int("group_count");
        r.total_health = match c.get("total_health") {
            Some(Tag::Float(f)) => *f,
            _ => 0.0,
        };
        r.status = match c.get("status") {
            Some(Tag::String(s)) if s == "victory" => Status::Victory,
            Some(Tag::String(s)) if s == "loss" => Status::Loss,
            Some(Tag::String(s)) if s == "stopped" => Status::Stopped,
            _ => Status::Ongoing,
        };
        if let Some(Tag::List(list)) = c.get("heroes_of_the_village") {
            for t in list {
                if let Tag::IntArray(v) = t
                    && v.len() == 4
                {
                    let n = v
                        .iter()
                        .fold(0u128, |a, &x| (a << 32) | u128::from(x as u32));
                    r.heroes.insert(Uuid::from_u128(n));
                }
            }
        }
        Some(r)
    }
}

// Raids are saved data of each world in its data folder.
fn raids_file(root: &std::path::Path, dim: u8) -> std::path::PathBuf {
    root.join(crate::worlds::folder(dim))
        .join("data/minecraft/raids.dat")
}

// The raids a world saved.
fn load_world(root: &std::path::Path, dim: u8) -> WorldRaids {
    use magnetite_nbt::Tag;
    // A world without the file starts dirty so its raids.dat gets written.
    let mut out = WorldRaids {
        dirty: true,
        next_id: 1,
        ..WorldRaids::default()
    };
    if root.as_os_str().is_empty() {
        return out;
    }
    let mut file = crate::storage::read_file(&raids_file(root, dim));
    if file.is_none() && dim == crate::dimension::OVERWORLD {
        file = crate::storage::read_file(&root.join("data/minecraft/raids.dat"));
    }
    let Some(data) = file.and_then(|c| c.get("data").and_then(Tag::as_compound).cloned()) else {
        return out;
    };
    out.dirty = false;
    let int = |k: &str| data.get(k).and_then(Tag::as_i64).unwrap_or(0) as i32;
    out.next_id = int("next_id").max(1);
    out.ticks = int("tick");
    if let Some(Tag::List(list)) = data.get("raids") {
        for t in list {
            let Some(c) = t.as_compound() else { continue };
            if let Some(mut r) = Raid::from_nbt(c)
                && r.status != Status::Stopped
            {
                r.id = c.get("id").and_then(Tag::as_i64).unwrap_or(0) as i32;
                if r.id <= 0 {
                    out.next_id += 1;
                    r.id = out.next_id;
                }
                out.next_id = out.next_id.max(r.id);
                out.raids.push(r);
            }
        }
    }
    out
}

impl WorldRaids {
    // The raids.dat contents in the vanilla format.
    fn to_file(&self) -> magnetite_nbt::Compound {
        use magnetite_nbt::Tag;
        let mut data = magnetite_nbt::Compound::new();
        let list = self.raids.iter().map(|r| {
            let mut c = r.to_nbt();
            c.insert("id".into(), Tag::Int(r.id));
            Tag::Compound(c)
        });
        data.insert("raids".into(), Tag::List(list.collect()));
        data.insert("next_id".into(), Tag::Int(self.next_id.max(1)));
        data.insert("tick".into(), Tag::Int(self.ticks));
        let mut c = magnetite_nbt::Compound::new();
        c.insert("data".into(), Tag::Compound(data));
        c.insert(
            "DataVersion".into(),
            Tag::Int(magnetite_data::version::DATA_VERSION),
        );
        c
    }
}

impl Raids {
    /// Raids of a world folder.
    pub(crate) fn load(root: &std::path::Path) -> Self {
        Self {
            root: root.to_owned(),
            ..Self::default()
        }
    }

    /// The raid files to write for every loaded world that changed since its last save.
    pub(crate) fn take_saves(&mut self) -> Vec<(std::path::PathBuf, magnetite_nbt::Compound)> {
        let mut out = Vec::new();
        for (&dim, w) in self.worlds.iter_mut() {
            if w.dirty {
                w.dirty = false;
                out.push((raids_file(&self.root, dim), w.to_file()));
            }
        }
        out
    }

    /// Forgets the raids of a world that unloads.
    pub(crate) fn unload(
        &mut self,
        dim: u8,
        save: bool,
    ) -> Option<(std::path::PathBuf, magnetite_nbt::Compound)> {
        let w = self.worlds.remove(&dim)?;
        (save && w.dirty).then(|| (raids_file(&self.root, dim), w.to_file()))
    }

    /// Makes a raider the leader of its wave.
    pub(crate) fn lead(&mut self, id: i32) {
        for w in self.worlds.values_mut() {
            for r in &mut w.raids {
                let wave = r.raiders.iter().find(|(_, ids)| ids.contains(&id));
                if let Some(wave) = wave.map(|(w, _)| *w) {
                    r.leaders.insert(wave, id);
                    w.dirty = true;
                    return;
                }
            }
        }
    }

    /// The raid id, wave and captain flag of a raider.
    pub(crate) fn membership(&self, id: i32) -> Option<(i32, i32, bool)> {
        for r in self.worlds.values().flat_map(|w| &w.raids) {
            for (wave, ids) in &r.raiders {
                if ids.contains(&id) {
                    return Some((r.id, *wave, r.leaders.get(wave) == Some(&id)));
                }
            }
        }
        None
    }

    /// The raids host call.
    pub(crate) fn host_op(
        &mut self,
        dim: u8,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
        w: &mut magnetite_jvm::wire::WireWriter,
    ) -> Result<(), i32> {
        let world = self.world(dim);
        match r.int().ok_or(-1)? {
            0 => {
                w.int(world.raids.len() as i32);
                for raid in &world.raids {
                    raid.describe(w);
                }
            }
            1 => {
                let (id, level) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                if !(0..=MAX_OMEN).contains(&level) {
                    return Err(-1);
                }
                let raid = world.raids.iter_mut().find(|x| x.id == id).ok_or(-1)?;
                raid.omen_level = level;
                world.dirty = true;
            }
            2 => {
                let (id, waves) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                let raid = world.raids.iter_mut().find(|x| x.id == id).ok_or(-1)?;
                // At least one wave and at most the seven of hard.
                if !(1..=7).contains(&waves) || waves < raid.groups_spawned {
                    return Err(-1);
                }
                raid.num_groups = waves;
                world.dirty = true;
            }
            3 => {
                let id = r.int().ok_or(-1)?;
                let key = r.str().ok_or(-1)?;
                let write = r.int().ok_or(-1)? != 0;
                let raid = world.raids.iter_mut().find(|x| x.id == id).ok_or(-1)?;
                if write {
                    let v = Val::read(r).ok_or(-1)?;
                    write_bar(&mut raid.bar, key, &v).ok_or(-1)?;
                } else {
                    read_bar(&raid.bar, key).ok_or(-1)?.write(w);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// Puts a raider loaded in a world back into its saved raid.
    pub(crate) fn rejoin(&mut self, dim: u8, raid: i32, wave: i32, id: i32, leader: bool) -> bool {
        let w = self.world(dim);
        let Some(r) = w.raids.iter_mut().find(|r| r.id == raid) else {
            return false;
        };
        if r.status == Status::Stopped {
            return false;
        }
        let list = r.raiders.entry(wave).or_default();
        if !list.contains(&id) {
            list.push(id);
        }
        if leader {
            r.leaders.insert(wave, id);
        }
        w.dirty = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::dims;

    #[test]
    fn raid_roundtrips_through_nbt() {
        let mut r = Raid::new([10, 64, -20], 2);
        r.groups_spawned = 3;
        r.omen_level = 2;
        r.heroes
            .insert(Uuid::from_u128(0x1234_5678_9abc_def0_1111_2222_3333_4444));
        let back = Raid::from_nbt(&r.to_nbt()).expect("parses");
        assert_eq!(back.center, [10, 64, -20]);
        assert_eq!(back.groups_spawned, 3);
        assert_eq!(back.omen_level, 2);
        assert_eq!(back.heroes, r.heroes);
        let root = std::env::temp_dir().join(format!("magnetite-raids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut all = Raids::load(&root);
        r.id = 2;
        r.raiders.insert(1, vec![40]);
        r.leaders.insert(1, 40);
        let w = all.world(dims::NETHER);
        w.raids.push(r);
        w.next_id = 2;
        assert_eq!(all.membership(40), Some((2, 1, true)));
        assert!(all.facts(dims::NETHER)[0].is_some());
        assert!(all.facts(dims::OVERWORLD)[0].is_none());
        let saves = all.take_saves();
        assert_eq!(saves.len(), 1, "only the nether has raids loaded");
        let (path, tag) = &saves[0];
        assert!(path.ends_with("dimensions/minecraft/the_nether/data/minecraft/raids.dat"));
        assert!(all.take_saves().is_empty(), "saved worlds are clean");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut raw = Vec::new();
        magnetite_nbt::write_named(&mut raw, "", tag);
        std::fs::write(path, raw).unwrap();
        let mut again = Raids::load(&root);
        assert!(again.world(dims::OVERWORLD).raids.is_empty());
        assert_eq!(again.world(dims::NETHER).raids.len(), 1);
        assert_eq!(again.world(dims::NETHER).raids[0].id, 2);
        assert!(
            again.membership(40).is_none(),
            "raiders come back with their entities"
        );
        assert!(!again.rejoin(dims::OVERWORLD, 2, 1, 77, true));
        assert!(again.rejoin(dims::NETHER, 2, 1, 77, true));
        assert_eq!(again.membership(77), Some((2, 1, true)));
        // Plugins list the raids of a world and change their omen level and waves.
        let mut w = magnetite_jvm::wire::WireWriter::new();
        let list = [0i32.to_le_bytes()].concat();
        again
            .host_op(
                dims::NETHER,
                &mut magnetite_jvm::wire::WireReader::new(&list),
                &mut w,
            )
            .unwrap();
        let bytes = w.finish();
        let mut rd = magnetite_jvm::wire::WireReader::new(&bytes);
        assert_eq!(rd.int(), Some(1));
        assert_eq!(rd.int(), Some(2), "the raid id");
        assert_eq!(
            (rd.int(), rd.int(), rd.int()),
            (Some(10), Some(64), Some(-20))
        );
        let set = |op: i32, a: i32, b: i32| {
            [op, a, b]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<u8>>()
        };
        let mut sink = magnetite_jvm::wire::WireWriter::new();
        let mut call = |input: Vec<u8>| {
            again.host_op(
                dims::NETHER,
                &mut magnetite_jvm::wire::WireReader::new(&input),
                &mut sink,
            )
        };
        assert!(call(set(1, 2, 4)).is_ok());
        assert_eq!(call(set(1, 2, 6)), Err(-1), "omen above five");
        assert_eq!(call(set(2, 2, 2)), Err(-1), "fewer waves than spawned");
        assert!(call(set(2, 2, 6)).is_ok());
        assert_eq!(call(set(2, 9, 6)), Err(-1), "unknown raid");
        let raid = &again.world(dims::NETHER).raids[0];
        assert_eq!((raid.omen_level, raid.num_groups), (4, 6));
        assert!(again.unload(dims::NETHER, false).is_none());
        assert!(
            again.membership(77).is_none(),
            "an unloaded world forgets its raids"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn raids_start_tick_and_save_in_their_own_world() {
        use crate::worlds::{Creator, Env};
        let mut s = crate::game::test_server::TestServer::new("raids-worlds");
        let c = Creator {
            key: "raids_test:town".into(),
            name: "town".into(),
            env: Env::Normal,
            seed: 3,
            kind: "flat".into(),
            settings: String::new(),
            structures: false,
            hardcore: false,
            plugin: 0,
        };
        let town = s.game.plugin_create_world(&c).expect("created").id;
        // A data pack dimension type where raids may not start.
        let calm_type = crate::worlds::add_type(
            "raids_test:calm",
            serde_json::json!({
                "min_y": -64, "height": 384, "logical_height": 384, "has_skylight": true,
                "attributes": {"minecraft:gameplay/can_start_raid": false}
            }),
        );
        let calm = dims::register("raids_test:calm", calm_type.key).unwrap();
        let mut def = s.game.worlds.get(town).unwrap().clone();
        def.id = calm;
        def.key = "raids_test:calm".into();
        def.name = "calm".into();
        s.game.worlds.insert(def);
        let at = [8, -60, 8];
        let blocked = s
            .game
            .with_dim(calm, |g| {
                create_or_extend(g, -1, at);
                !can_start_raid(g, at) && g.raids.world(calm).raids.is_empty()
            })
            .unwrap();
        assert!(blocked, "the dimension type stops raids");
        // A biome that forbids raids stops them where it lies.
        let still = magnetite_data::biomes::add(
            "raids_test:still",
            serde_json::json!({"attributes": {"minecraft:gameplay/can_start_raid": false}}),
            Vec::new(),
        );
        let (by_biome, elsewhere) = s
            .game
            .with_dim(town, |g| {
                g.ensure_chunk(ChunkPos::new(0, 0));
                g.ensure_chunk(ChunkPos::new(1, 0));
                let name = magnetite_data::biomes::name_of(still).unwrap();
                g.cmd_fill_biome([16, -64, 0], [31, -48, 15], name, None)
                    .expect("filled");
                (can_start_raid(g, [20, -60, 4]), can_start_raid(g, at))
            })
            .unwrap();
        assert!(!by_biome && elsewhere);
        s.game.with_dim(town, |g| create_or_extend(g, -1, at));
        assert_eq!(s.game.raids.world(town).raids.len(), 1);
        assert!(s.game.raids.world(dims::OVERWORLD).raids.is_empty());
        assert!(s.game.raids.facts(town)[0].is_some());
        assert!(s.game.raids.facts(dims::OVERWORLD)[0].is_none());
        // The overworld tick leaves the raid of the town alone.
        s.game.tick = 20;
        tick(&mut s.game);
        assert_eq!(s.game.raids.world(town).raids.len(), 1);
        let saves = s.game.raids.take_saves();
        assert!(
            saves
                .iter()
                .any(|(p, _)| p.ends_with("dimensions/raids_test/town/data/minecraft/raids.dat"))
        );
        // Its own world ticks it.
        s.game.with_dim(town, tick);
        assert!(s.game.raids.world(town).raids.is_empty());
        // The town saves its raids when it unloads.
        s.game.with_dim(town, |g| create_or_extend(g, -1, at));
        s.game.plugin_unload_world(town, true).expect("unloads");
        let file = s
            .game
            .store
            .root
            .join("dimensions/raids_test/town/data/minecraft/raids.dat");
        let saved = crate::storage::read_file(&file).expect("raids.dat");
        let data = saved.get("data").and_then(magnetite_nbt::Tag::as_compound);
        let raids = match data.and_then(|d| d.get("raids")) {
            Some(magnetite_nbt::Tag::List(l)) => l.len(),
            _ => 0,
        };
        assert_eq!(raids, 1);
        assert!(s.game.raids.facts(town)[0].is_none());
    }

    #[test]
    fn plugins_change_the_bar_of_a_raid() {
        use magnetite_jvm::wire::{WireReader, WireWriter};
        let mut raids = Raids::default();
        let mut raid = Raid::new([0, 64, 0], 2);
        raid.id = 5;
        raids.world(dims::OVERWORLD).raids.push(raid);
        let mut call = |key: &str, value: Option<Val>| {
            let mut w = WireWriter::new();
            w.int(3).int(5).str(key).int(i32::from(value.is_some()));
            if let Some(v) = &value {
                v.write(&mut w);
            }
            let (bytes, mut out) = (w.finish(), WireWriter::new());
            let mut r = WireReader::new(&bytes);
            raids.host_op(dims::OVERWORLD, &mut r, &mut out)?;
            Ok::<_, i32>(Val::read(&mut WireReader::new(&out.finish())))
        };
        assert_eq!(call("bar_color", None), Ok(Some(Val::Long(2))), "red");
        assert_eq!(
            call("bar_style", None),
            Ok(Some(Val::Long(2))),
            "ten notches"
        );
        call("bar_progress", Some(Val::Double(0.25))).expect("progress");
        assert_eq!(call("bar_progress", None), Ok(Some(Val::Double(0.25))));
        call("bar_add", Some(Val::Long(9))).expect("player");
        assert_eq!(call("bar_players", None), Ok(Some(Val::Text("9".into()))));
        assert_eq!(call("bar_progress", Some(Val::Double(2.0))), Err(-1));
        assert_eq!(call("bar_nothing", None), Err(-1));
    }

    #[test]
    fn the_bar_follows_hurt_raiders_only_down() {
        let mut r = Raid::new([0, 64, 0], 2);
        r.total_health = 40.0;
        r.show_health(10.0);
        assert_eq!(r.bar.progress, 0.25);
        r.show_health(80.0);
        assert_eq!(r.bar.progress, 1.0);
        r.total_health = 0.0;
        r.cooldown = 150;
        r.show_health(0.0);
        assert_eq!(r.bar.progress, 0.5, "before the first wave it fills");
    }

    #[test]
    fn raid_files_match_the_vanilla_layout() {
        let mut w = WorldRaids {
            next_id: 3,
            ticks: 400,
            ..WorldRaids::default()
        };
        let mut r = Raid::new([1, 2, 3], 3);
        r.id = 3;
        w.raids.push(r);
        let file = w.to_file();
        let data = file
            .get("data")
            .and_then(magnetite_nbt::Tag::as_compound)
            .unwrap();
        for key in ["raids", "next_id", "tick"] {
            assert!(data.contains_key(key), "{key}");
        }
        let raid = match data.get("raids") {
            Some(magnetite_nbt::Tag::List(l)) => l[0].as_compound().unwrap().clone(),
            _ => panic!("raids list"),
        };
        for key in [
            "id",
            "started",
            "active",
            "ticks_active",
            "raid_omen_level",
            "groups_spawned",
            "cooldown_ticks",
            "post_raid_ticks",
            "total_health",
            "group_count",
            "status",
            "center",
            "heroes_of_the_village",
        ] {
            assert!(raid.contains_key(key), "{key}");
        }
    }
}
