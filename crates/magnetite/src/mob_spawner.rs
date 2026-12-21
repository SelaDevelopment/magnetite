// Mob spawner blocks and minecarts. Blocks tick in the world stage.

use super::groups::{self, Ctx, Group};
use super::rules::{self, Facts, Reason, SpawnLevel, chicken_in};
use super::{SpawnState, blocks_building};
use crate::blocks::{ChunkAccess, GameLevel, WorldInfo};
use crate::game::{Game, GameEntity};
use magnetite_block::{GameEvent, Gear, Level, Pos, TrialMob};
use magnetite_data::entities;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::loot::roll_equipment;
use magnetite_entity::{Aabb, Effect, Ext, LootContext, Rng, Store, Trust, Vec3, VehicleOp, mth};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::EntityEvent;
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Block entity type of mob spawner blocks.
pub(crate) const KIND: &str = "minecraft:mob_spawner";

/// Farthest player range the world stage answers from its lease.
const LEASE_RANGE: f64 = 32.0;

/// Equipment slots by vanilla name.
const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

type NewMob = magnetite_entity::Entity<Infallible>;

fn num(t: Option<&Tag>) -> Option<f64> {
    match t? {
        Tag::Float(f) => Some(f64::from(*f)),
        Tag::Double(d) => Some(*d),
        t => t.as_i64().map(|v| v as f64),
    }
}

// An id with its namespace.
fn normalize_id(id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':').unwrap_or(("", id));
    let ns = if ns.is_empty() { "minecraft" } else { ns };
    let ok_ns = ns
        .chars()
        .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.'));
    let ok_path = path
        .chars()
        .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/'));
    (ok_ns && ok_path).then(|| format!("{ns}:{path}"))
}

// Merges a compound into another.
fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in from {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Every light level.
const ALL_LIGHT: (i32, i32) = (0, 15);

// Light limit of custom spawn rules. Missing or unreadable limits allow all light.
fn light_range(t: Option<&Tag>) -> (i32, i32) {
    let int = |t: &Tag| num(Some(t)).map(|v| v as i32);
    let range = match t {
        None => None,
        Some(Tag::Compound(c)) => c
            .get("min_inclusive")
            .and_then(int)
            .zip(c.get("max_inclusive").and_then(int)),
        Some(Tag::List(l)) if l.len() == 2 => int(&l[0]).zip(int(&l[1])),
        Some(Tag::IntArray(a)) if a.len() == 2 => Some((a[0], a[1])),
        Some(t) => int(t).map(|v| (v, v)),
    };
    range.filter(|r| r.0 <= r.1).unwrap_or(ALL_LIGHT)
}

// A light limit in its saved form.
fn light_tag(r: (i32, i32)) -> Tag {
    if r.0 == r.1 {
        Tag::Int(r.0)
    } else {
        Tag::List(vec![Tag::Int(r.0), Tag::Int(r.1)])
    }
}

/// Light limits that replace the spawn rules of the type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LightRules {
    block: (i32, i32),
    sky: (i32, i32),
}

impl LightRules {
    // The rules from their saved form.
    fn from_tag(c: &Compound) -> Option<LightRules> {
        let r = LightRules {
            block: light_range(c.get("block_light_limit")),
            sky: light_range(c.get("sky_light_limit")),
        };
        let fits = |l: (i32, i32)| l.0 >= 0 && l.1 <= 15;
        (fits(r.block) && fits(r.sky)).then_some(r)
    }

    // The saved form.
    fn to_tag(self) -> Compound {
        let mut c = Compound::new();
        for (k, r) in [
            ("block_light_limit", self.block),
            ("sky_light_limit", self.sky),
        ] {
            if r != ALL_LIGHT {
                c.insert(k.into(), light_tag(r));
            }
        }
        c
    }

    // The light at a block fits.
    fn hold(self, level: &dyn Level, at: Pos) -> bool {
        let block = level.block_light(at);
        let sky = (level.sky_light(at) - level.sky_darken()).max(0);
        (self.block.0..=self.block.1).contains(&block) && (self.sky.0..=self.sky.1).contains(&sky)
    }
}

/// One thing a spawner spawns.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SpawnData {
    /// Entity data with its type id.
    pub entity: Compound,
    /// Light limits that replace the spawn rules of the type.
    pub rules: Option<LightRules>,
    /// Equipment table with its drop chances.
    pub equipment: Option<Compound>,
}

impl SpawnData {
    /// An entry from its saved form.
    pub fn from_tag(t: &Tag) -> Option<SpawnData> {
        let c = t.as_compound()?;
        let mut entity = c.get("entity")?.as_compound()?.clone();
        match entity
            .get("id")
            .and_then(Tag::as_str)
            .and_then(normalize_id)
        {
            Some(id) => {
                entity.insert("id".into(), Tag::String(id));
            }
            None => {
                entity.shift_remove("id");
            }
        }
        let rules = match c.get("custom_spawn_rules") {
            None => None,
            Some(t) => Some(LightRules::from_tag(t.as_compound()?)?),
        };
        let equipment = match c.get("equipment") {
            None => None,
            Some(Tag::Compound(e)) if e.get("loot_table").and_then(Tag::as_str).is_some() => {
                Some(e.clone())
            }
            Some(_) => return None,
        };
        Some(SpawnData {
            entity,
            rules,
            equipment,
        })
    }

    /// The saved form.
    pub fn to_tag(&self) -> Tag {
        let mut c = Compound::new();
        c.insert("entity".into(), Tag::Compound(self.entity.clone()));
        if let Some(r) = self.rules {
            c.insert("custom_spawn_rules".into(), Tag::Compound(r.to_tag()));
        }
        if let Some(e) = &self.equipment {
            c.insert("equipment".into(), Tag::Compound(e.clone()));
        }
        Tag::Compound(c)
    }

    /// The entity type id.
    pub fn id(&self) -> Option<&str> {
        self.entity.get("id").and_then(Tag::as_str)
    }
}

// Which entry is next.
#[derive(Clone, Debug, PartialEq)]
enum Next {
    None,
    Own(SpawnData),
    Potential(usize),
}

/// Where a spawner is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    /// A spawner block.
    Block,
    /// A spawner minecart by id.
    Cart(i32),
}

/// Timers, limits and entries of a spawner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BaseSpawner {
    /// Ticks until the next try.
    pub delay: i32,
    /// Shortest delay after a try.
    pub min_delay: i32,
    /// Longest delay after a try.
    pub max_delay: i32,
    /// Spawn attempts per try.
    pub count: i32,
    /// Mobs of the type nearby that stop a try.
    pub max_nearby: i32,
    /// Distance a player must be within.
    pub player_range: i32,
    /// Horizontal reach of the spawn spots.
    pub spawn_range: i32,
    /// Weighted entries the next spawn is picked from.
    pub potentials: Vec<(SpawnData, i32)>,
    next: Next,
}

impl Default for BaseSpawner {
    fn default() -> Self {
        Self {
            delay: 20,
            min_delay: 200,
            max_delay: 800,
            count: 4,
            max_nearby: 6,
            player_range: 16,
            spawn_range: 4,
            potentials: Vec::new(),
            next: Next::None,
        }
    }
}

// A weighted pick.
fn pick<T>(list: &[(T, i32)], rng: &mut Rng) -> Option<usize> {
    let total: i32 = list.iter().map(|e| e.1.max(0)).sum();
    if total <= 0 {
        return None;
    }
    let mut r = rng.next_int(total);
    list.iter().position(|e| {
        r -= e.1.max(0);
        r < 0
    })
}

// A weighted list of entries.
fn potentials_from(t: &Tag) -> Option<Vec<(SpawnData, i32)>> {
    let Tag::List(list) = t else {
        return None;
    };
    list.iter()
        .map(|e| {
            let e = e.as_compound()?;
            let w = num(e.get("weight"))? as i32;
            (w >= 0).then_some(())?;
            Some((SpawnData::from_tag(e.get("data")?)?, w))
        })
        .collect()
}

impl BaseSpawner {
    /// A spawner from saved data. Missing potentials give an empty one.
    pub fn load(c: &Compound) -> BaseSpawner {
        let int = |k: &str, d: i32| num(c.get(k)).map_or(d, |v| v as i32);
        let mut s = BaseSpawner {
            delay: num(c.get("Delay")).map_or(20, |v| v as i32 as i16 as i32),
            min_delay: int("MinSpawnDelay", 200),
            max_delay: int("MaxSpawnDelay", 800),
            count: int("SpawnCount", 4),
            max_nearby: int("MaxNearbyEntities", 6),
            player_range: int("RequiredPlayerRange", 16),
            spawn_range: int("SpawnRange", 4),
            ..BaseSpawner::default()
        };
        let next = c.get("SpawnData").and_then(SpawnData::from_tag);
        match (c.get("SpawnPotentials").and_then(potentials_from), next) {
            (Some(list), next) => {
                s.potentials = list;
                s.next = next.map_or(Next::None, Next::Own);
            }
            (None, Some(n)) => {
                s.potentials = vec![(n, 1)];
                s.next = Next::Potential(0);
            }
            (None, None) => s.potentials = vec![(SpawnData::default(), 1)],
        }
        s
    }

    /// Writes the vanilla keys.
    pub fn save(&self, c: &mut Compound) {
        let short = |v: i32| Tag::Short(v as i16);
        c.insert("Delay".into(), short(self.delay));
        c.insert("MinSpawnDelay".into(), short(self.min_delay));
        c.insert("MaxSpawnDelay".into(), short(self.max_delay));
        c.insert("SpawnCount".into(), short(self.count));
        c.insert("MaxNearbyEntities".into(), short(self.max_nearby));
        c.insert("RequiredPlayerRange".into(), short(self.player_range));
        c.insert("SpawnRange".into(), short(self.spawn_range));
        match self.next_data() {
            Some(d) => {
                c.insert("SpawnData".into(), d.to_tag());
            }
            None => {
                c.shift_remove("SpawnData");
            }
        }
        let list = self
            .potentials
            .iter()
            .map(|(d, w)| {
                let mut e = Compound::new();
                e.insert("data".into(), d.to_tag());
                e.insert("weight".into(), Tag::Int(*w));
                Tag::Compound(e)
            })
            .collect();
        c.insert("SpawnPotentials".into(), Tag::List(list));
    }

    /// The next entry.
    pub fn next_data(&self) -> Option<&SpawnData> {
        match &self.next {
            Next::None => None,
            Next::Own(d) => Some(d),
            Next::Potential(i) => self.potentials.get(*i).map(|p| &p.0),
        }
    }

    // The next entry. True when picked now.
    fn next_or_pick(&mut self, rng: &mut Rng) -> (&mut SpawnData, bool) {
        let picked = matches!(self.next, Next::None)
            || matches!(self.next, Next::Potential(i) if i >= self.potentials.len());
        if picked {
            self.next = match pick(&self.potentials, rng) {
                Some(i) => Next::Potential(i),
                None => Next::Own(SpawnData::default()),
            };
        }
        let d = match &mut self.next {
            Next::Potential(i) => &mut self.potentials[*i].0,
            Next::Own(d) => d,
            Next::None => unreachable!("picked above"),
        };
        (d, picked)
    }

    /// Sets the type of the next entry.
    pub fn set_entity_id(&mut self, kind: &str, rng: &mut Rng) {
        let (d, _) = self.next_or_pick(rng);
        d.entity.insert("id".into(), Tag::String(kind.to_owned()));
    }

    /// Merges entity data of an egg into the next entry.
    pub fn set_entity_data(&mut self, kind: &str, data: &Compound, rng: &mut Rng) {
        let (d, _) = self.next_or_pick(rng);
        d.entity.insert("id".into(), Tag::String(kind.to_owned()));
        let mut rest = data.clone();
        rest.shift_remove("id");
        merge(&mut d.entity, &rest);
    }

    /// A new delay and next entry. True when a potential was picked.
    pub fn roll(&mut self, rng: &mut Rng) -> bool {
        self.delay = if self.max_delay <= self.min_delay {
            self.min_delay
        } else {
            self.min_delay + rng.next_int(self.max_delay - self.min_delay)
        };
        let Some(i) = pick(&self.potentials, rng) else {
            return false;
        };
        self.next = Next::Potential(i);
        true
    }

    // A new delay and next entry.
    fn reset<A: ChunkAccess>(&mut self, w: &mut World<'_, '_, A>, pos: Pos) {
        if self.roll(&mut w.rng) {
            w.next_changed = true;
        }
        w.broadcast(pos, 1);
    }

    /// One tick.
    pub fn server_tick<A: ChunkAccess>(&mut self, w: &mut World<'_, '_, A>, pos: Pos) {
        let at = center(pos);
        if w.level.rule("spawner_blocks_work") == 0
            || !player_near(w.level, w.facts.dim, at, f64::from(self.player_range))
        {
            return;
        }
        self.tick_near(w, pos);
    }

    // The tick once a player is near and spawners work.
    fn tick_near<A: ChunkAccess>(&mut self, w: &mut World<'_, '_, A>, pos: Pos) {
        if self.delay == -1 {
            self.reset(w, pos);
        }
        if self.delay > 0 {
            self.delay -= 1;
            return;
        }
        let (next, picked) = self.next_or_pick(&mut w.rng);
        w.next_changed |= picked;
        let data = next.clone();
        let mut spawned = false;
        for _ in 0..self.count {
            match self.try_spawn(w, pos, &data) {
                Try::Skip => {}
                Try::Spawned => spawned = true,
                Try::Stop => {
                    self.reset(w, pos);
                    return;
                }
            }
        }
        if spawned {
            self.reset(w, pos);
        }
    }

    // One spawn attempt of the loop in serverTick.
    fn try_spawn<A: ChunkAccess>(
        &mut self,
        w: &mut World<'_, '_, A>,
        pos: Pos,
        data: &SpawnData,
    ) -> Try {
        let Some(kind) = data.id().and_then(entities::by_name) else {
            return Try::Stop;
        };
        let range = f64::from(self.spawn_range);
        let at = match data.entity.get("Pos") {
            Some(Tag::List(l)) if l.len() == 3 => {
                let f = |i: usize| num(Some(&l[i])).unwrap_or(0.0);
                Vec3::new(f(0), f(1), f(2))
            }
            _ => {
                let r = &mut w.rng;
                let x = pos[0] as f64 + (r.next_double() - r.next_double()) * range + 0.5;
                let y = f64::from(pos[1] + r.next_int(3) - 1);
                let z = pos[2] as f64 + (r.next_double() - r.next_double()) * range + 0.5;
                Vec3::new(x, y, z)
            }
        };
        if w.collides(&rules::spawn_box(kind, at)) {
            return Try::Skip;
        }
        let block = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
        match data.rules {
            Some(r) => {
                // Every category but monsters is friendly.
                let hostile = kind.category == "monster";
                if (hostile && w.facts.difficulty == 0) || !r.hold(&*w.level, block) {
                    return Try::Skip;
                }
            }
            None => {
                let mut rng = std::mem::replace(&mut w.rng, Rng::new(0));
                let ok = rules::rules_ok_as(&*w, kind, block, &mut rng, Reason::Spawner);
                w.rng = rng;
                if !ok {
                    return Try::Skip;
                }
            }
        }
        // Plugins may stop the attempt before the entity loads.
        use crate::plugin_events::PreSpawn;
        match crate::plugin_events::pre_spawner_spawn(kind.name, at.to_array(), w.facts.dim, pos) {
            PreSpawn::Try => {}
            PreSpawn::Cancelled => return Try::Spawned,
            PreSpawn::Abort => return Try::Stop,
        }
        let Some(store) = w.level.store() else {
            return Try::Stop;
        };
        let mut riders = Vec::new();
        let mut mounts = Vec::new();
        let Some(mut mob) = load_recursive(&data.entity, at, store, &mut riders, &mut mounts)
        else {
            return Try::Stop;
        };
        let lo = Vec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]));
        let area = Aabb::new(lo, lo + Vec3::new(1.0, 1.0, 1.0)).inflate(range, range, range);
        if w.count_kind(kind.id, &area) >= self.max_nearby.max(0) as usize {
            return Try::Stop;
        }
        mob.yaw = w.rng.next_float() * 360.0;
        mob.head_yaw = mob.yaw;
        mob.body_yaw = mob.yaw;
        mob.pitch = 0.0;
        let mut extra = Vec::new();
        if mob.mob().is_some() {
            if (data.rules.is_none() && !rules::mob_ok(&*w, kind, block))
                || !rules::obstruction_ok(&*w, kind, at)
            {
                return Try::Skip;
            }
            let plain = data.entity.len() == 1 && data.id().is_some();
            if plain {
                let reserve = || store.reserve_id();
                let mut rng = std::mem::replace(&mut w.rng, Rng::new(0));
                let mut cx = Ctx {
                    level: &*w,
                    reason: Reason::Spawner,
                    rng: &mut rng,
                    reserve: &reserve,
                    out: Vec::new(),
                };
                groups::finalize(&mut mob, &mut Group::None, &mut cx);
                extra = cx.out;
                w.rng = rng;
            } else if let Some(m) = mob.mob_mut() {
                // Saved data has its own gear.
                m.x.equip.done = true;
            }
            if let Some(table) = &data.equipment {
                equip(&mut mob, table, &mut w.rng);
            }
        }
        // Plugins hear of the spawn.
        use crate::plugin_events::SpawnerRefusal;
        let mob = match crate::plugin_events::spawner_spawn(mob, w.facts.dim, pos) {
            Ok(mob) => mob,
            Err(SpawnerRefusal::Spawner) => return Try::Spawned,
            Err(SpawnerRefusal::Creature) => return Try::Stop,
        };
        let id = mob.id;
        let is_mob = mob.mob().is_some();
        w.fresh.push((mob.kind.id, mob.pos));
        w.fx.push(Effect::Spawn(Box::new(mob)));
        for mut r in riders {
            w.fresh.push((r.kind.id, r.pos));
            r.birth.reason = SpawnReason::Spawner;
            w.fx.push(Effect::Spawn(Box::new(r)));
        }
        for (passenger, vehicle) in mounts {
            w.fx.push(Effect::Vehicle(VehicleOp::Seat { passenger, vehicle }));
        }
        w.fx.extend(extra);
        w.level.level_event(2004, pos, 0);
        magnetite_block::game_event(w.level, GameEvent::EntityPlace, block, Some(id), None);
        if is_mob {
            w.fx.push(Effect::Tracking {
                id,
                packet: Arc::new(
                    EntityEvent {
                        entity_id: id,
                        event: 20,
                    }
                    .to_bytes(),
                ),
            });
        }
        Try::Spawned
    }
}

// What one spawn attempt did.
enum Try {
    Skip,
    Spawned,
    Stop,
}

fn center(pos: Pos) -> [f64; 3] {
    [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ]
}

// Gear from an equipment table with its drop chances.
fn equip(mob: &mut NewMob, table: &Compound, rng: &mut Rng) {
    let Some(name) = table.get("loot_table").and_then(Tag::as_str) else {
        return;
    };
    let chance = |slot: usize| match table.get("slot_drop_chances") {
        Some(Tag::Compound(m)) => num(m.get(SLOTS[slot])).map(|v| v as f32),
        t => num(t).map(|v| v as f32),
    };
    let mut loot_rng = Rng::new(rng.next_long() as u64);
    let gear = roll_equipment(name, &LootContext::default(), &mut loot_rng);
    let gear = gear.into_iter().map(|(slot, s)| (slot, s, chance(slot)));
    put_gear(mob, gear.collect());
}

// Gear by slot with the chance to drop it.
fn put_gear(mob: &mut NewMob, gear: Gear) {
    for (slot, item, chance) in gear {
        mob.set_equipment(slot, item);
        if let Some(c) = chance
            && let Some(m) = mob.mob_mut()
            && let Some(d) = m.x.equip.drop.get_mut(slot)
        {
            *d = c;
        }
    }
}

// The entity of an entry with its riders at a spot.
fn load_recursive(
    tag: &Compound,
    at: Vec3,
    store: &Store<GameEntity>,
    riders: &mut Vec<NewMob>,
    mounts: &mut Vec<(i32, i32)>,
) -> Option<NewMob> {
    let kind = tag.get("id")?.as_str()?;
    let id = store.reserve_for(kind);
    let mut e = magnetite_entity::nbt::entity_from_nbt(kind, at, tag, id)?;
    e.pos = at;
    if let Some(Tag::List(list)) = tag.get("Passengers") {
        for p in list.iter().filter_map(Tag::as_compound) {
            if let Some(r) = load_recursive(p, at, store, riders, mounts) {
                mounts.push((r.id, id));
                riders.push(r);
            }
        }
    }
    Some(e)
}

// Ids listed in the chunks a box touches.
fn ids_in<A: ChunkAccess>(level: &GameLevel<'_, A>, min: [f64; 3], max: [f64; 3]) -> Vec<i32> {
    let mut out = Vec::new();
    let (x0, x1) = (mth::floor(min[0] - 2.0) >> 4, mth::floor(max[0] + 2.0) >> 4);
    let (z0, z1) = (mth::floor(min[2] - 2.0) >> 4, mth::floor(max[2] + 2.0) >> 4);
    for cx in x0..=x1 {
        for cz in z0..=z1 {
            if let Some(c) = level.chunk_ref(ChunkPos::new(cx, cz)) {
                out.extend_from_slice(&c.entities);
            }
        }
    }
    out
}

/// True when a boat or another solid entity of a world is in a box.
pub(crate) fn solid_in(store: &Store<GameEntity>, dim: u8, b: &Aabb) -> bool {
    store.solid().iter().any(|&id| {
        let s = store.published(id).map(|p| p.read());
        s.is_some_and(|s| s.dim == dim && s.contact.solid && s.bbox().intersects(b))
    })
}

/// True when a living non spectator player is within range.
pub(crate) fn player_near<A: ChunkAccess>(
    level: &GameLevel<'_, A>,
    dim: u8,
    at: [f64; 3],
    range: f64,
) -> bool {
    let Some(store) = level.store() else {
        return false;
    };
    let player = entities::by_name("minecraft:player").map_or(0, |k| k.id);
    let ok = |id: i32| {
        let Some(s) = store.published(id).map(|p| p.read()) else {
            return false;
        };
        let d2 = (s.x - at[0]).powi(2) + (s.y - at[1]).powi(2) + (s.z - at[2]).powi(2);
        if s.kind != player || !s.alive || (range >= 0.0 && d2 >= range * range) {
            return false;
        }
        // Safe because entities do not change while spawners run.
        unsafe { store.get_shared(id) }
            .is_some_and(|e| e.dim == dim && !crate::survival::is_spectator(e))
    };
    if (0.0..=LEASE_RANGE).contains(&range) {
        let r = range;
        let ids = ids_in(
            level,
            [at[0] - r, at[1] - r, at[2] - r],
            [at[0] + r, at[1] + r, at[2] + r],
        );
        ids.into_iter().any(ok)
    } else {
        store.ids().into_iter().any(ok)
    }
}

/// The world one spawner tick sees.
pub(crate) struct World<'w, 'a, A: ChunkAccess> {
    level: &'w mut GameLevel<'a, A>,
    facts: Facts,
    rng: Rng,
    holder: Holder,
    fx: &'w mut Vec<Effect>,
    /// The next entry changed.
    next_changed: bool,
    // Types and spots of what this tick spawned.
    fresh: Vec<(u32, Vec3)>,
}

/// The spawn rule facts of a dimension.
pub(crate) fn facts(info: &WorldInfo, spawn: &SpawnState) -> Facts {
    Facts {
        dim: info.dim,
        sea: spawn.sea.load(Ordering::Relaxed),
        seed: info.seed,
        difficulty: crate::survival::rules::difficulty(),
        monsters: spawn.plugin.allows(true),
        thundering: info.thundering,
        day_time: info.day_time,
        border: (info.border_center, info.border_size),
    }
}

impl<'w, 'a, A: ChunkAccess> World<'w, 'a, A> {
    /// A spawner world over a level with the facts of the dimension.
    pub fn new(
        level: &'w mut GameLevel<'a, A>,
        facts: Facts,
        holder: Holder,
        fx: &'w mut Vec<Effect>,
    ) -> Self {
        let seed = (level.next_int(i32::MAX) as u64) << 31 | level.next_int(i32::MAX) as u64;
        World {
            level,
            facts,
            rng: Rng::new(seed),
            holder,
            fx,
            next_changed: false,
            fresh: Vec::new(),
        }
    }

    fn broadcast(&mut self, pos: Pos, event: u8) {
        match self.holder {
            Holder::Block => {
                let block = magnetite_block::state::block_id(self.level.block(pos));
                self.level.block_event(pos, block, event, 0);
            }
            Holder::Cart(id) => self.fx.push(Effect::Tracking {
                id,
                packet: Arc::new(
                    EntityEvent {
                        entity_id: id,
                        event: event as i8,
                    }
                    .to_bytes(),
                ),
            }),
        }
    }

    fn count_kind(&self, kind: u32, b: &Aabb) -> usize {
        let Some(store) = self.level.store() else {
            return 0;
        };
        // Mobs spawned earlier this tick count too.
        let fresh = self
            .fresh
            .iter()
            .filter(|(k, at)| {
                *k == kind
                    && entities::by_id(*k)
                        .is_some_and(|t| Aabb::of_entity(*at, t.width, t.height).intersects(b))
            })
            .count();
        let min = [b.min.x, b.min.y, b.min.z];
        let max = [b.max.x, b.max.y, b.max.z];
        ids_in(self.level, min, max)
            .into_iter()
            .filter(|&id| {
                store.published(id).map(|p| p.read()).is_some_and(|s| {
                    let Some(k) = entities::by_id(s.kind) else {
                        return false;
                    };
                    // Dying mobs still count.
                    s.kind == kind
                        && Aabb::of_entity(Vec3::new(s.x, s.y, s.z), k.width, k.height)
                            .intersects(b)
                })
            })
            .count()
            + fresh
    }
}

impl<A: ChunkAccess> SpawnLevel for World<'_, '_, A> {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.level.block(p)
    }

    fn sky(&self, p: [i32; 3]) -> i32 {
        self.level.sky_light(p)
    }

    fn block_light(&self, p: [i32; 3]) -> i32 {
        Level::block_light(&*self.level, p)
    }

    fn darken(&self) -> i32 {
        self.level.sky_darken()
    }

    fn biome(&self, p: [i32; 3]) -> Option<u32> {
        let c = self.level.chunk_ref(ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
        super::original::chunk_biome(c, p)
    }

    fn surface(&self, x: i32, z: i32) -> i32 {
        let Some(c) = self.level.chunk_ref(ChunkPos::new(x >> 4, z >> 4)) else {
            return i32::MIN;
        };
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut y = c.max_y();
        while y >= c.min_y() {
            if !magnetite_data::blocks::is_air_state(c.block(lx, y, lz)) {
                return y + 1;
            }
            y -= 1;
        }
        c.min_y()
    }

    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn survival_player_near(&self, at: Vec3, range: f64) -> bool {
        let Some(store) = self.level.store() else {
            return false;
        };
        let r = range;
        let ids = ids_in(
            self.level,
            [at.x - r, at.y - r, at.z - r],
            [at.x + r, at.y + r, at.z + r],
        );
        ids.into_iter().any(|id| {
            let Some(s) = store.published(id).map(|p| p.read()) else {
                return false;
            };
            let d2 = Vec3::new(s.x, s.y, s.z).distance_sqr(at);
            s.alive
                && d2 <= r * r
                && self
                    .level
                    .player_facts(id)
                    .is_some_and(|f| !f.creative && !f.spectator)
        })
    }

    fn occupied(&self, b: &Aabb) -> bool {
        let Some(store) = self.level.store() else {
            return false;
        };
        let min = [b.min.x, b.min.y, b.min.z];
        let max = [b.max.x, b.max.y, b.max.z];
        ids_in(self.level, min, max).into_iter().any(|id| {
            let Some(s) = store.published(id).map(|p| p.read()) else {
                return false;
            };
            let Some(kind) = entities::by_id(s.kind) else {
                return false;
            };
            let spectator = self.level.player_facts(id).is_some_and(|f| f.spectator);
            s.alive && blocks_building(kind) && !spectator && s.bbox().intersects(b)
        })
    }

    fn free_chicken(&self, b: &Aabb) -> Option<i32> {
        let store = self.level.store()?;
        let (min, max) = (b.min.to_array(), b.max.to_array());
        chicken_in(store, ids_in(self.level, min, max), self.level.dim(), b)
    }

    fn collides(&self, b: &Aabb) -> bool {
        if self
            .level
            .store()
            .is_some_and(|s| solid_in(s, self.level.dim(), b))
        {
            return true;
        }
        let (x0, x1) = (mth::floor(b.min.x) - 1, mth::floor(b.max.x) + 1);
        let (y0, y1) = (mth::floor(b.min.y) - 1, mth::floor(b.max.y) + 1);
        let (z0, z1) = (mth::floor(b.min.z) - 1, mth::floor(b.max.z) + 1);
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    let cell = [x as f64, y as f64, z as f64];
                    let lo = [b.min.x, b.min.y, b.min.z];
                    let hi = [b.max.x, b.max.y, b.max.z];
                    let hit = magnetite_data::blocks::collision_boxes(self.level.block([x, y, z]))
                        .iter()
                        .any(|c| {
                            (0..3).all(|i| cell[i] + c[i] < hi[i] && cell[i] + c[i + 3] > lo[i])
                        });
                    if hit {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn in_structure(&self, _p: [i32; 3], _accept: &dyn Fn(&str) -> bool) -> bool {
        false
    }

    fn inhabited(&self, p: [i32; 3]) -> i64 {
        self.level
            .chunk_ref(ChunkPos::new(p[0] >> 4, p[2] >> 4))
            .map_or(0, |c| c.meta.inhabited_time)
    }
}

/// One tick of a spawner block. Only the player check runs when idle.
pub(crate) fn tick_block<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    pos: Pos,
    info: &WorldInfo,
    spawn: &SpawnState,
    fx: &mut Vec<Effect>,
) {
    if level.rule("spawner_blocks_work") == 0 {
        return;
    }
    let Some(be) = level.block_entity(pos).filter(|b| b.kind == KIND) else {
        return;
    };
    let range = num(be.data.get("RequiredPlayerRange")).map_or(16.0, |v| v as i32 as f64);
    if !player_near(level, info.dim, center(pos), range) {
        return;
    }
    let mut sp = BaseSpawner::load(&be.data);
    let changed = {
        let mut w = World::new(level, facts(info, spawn), Holder::Block, fx);
        sp.tick_near(&mut w, pos);
        w.next_changed
    };
    // A new entry reaches clients.
    let be = if changed {
        level.block_entity_mut(pos)
    } else {
        level.block_entity_quiet(pos)
    };
    if let Some(be) = be {
        sp.save(&mut be.data);
    }
}

/// True when the rules of a type let a trial spawner use a block.
pub(crate) fn trial_spot<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    known: Facts,
    kind: &str,
    block: Pos,
) -> bool {
    let Some(kind) = entities::by_name(kind) else {
        return false;
    };
    let mut rng = Rng::new(level.next_int(i32::MAX) as u64);
    let mut fx = Vec::new();
    let w = World::new(level, known, Holder::Block, &mut fx);
    rules::rules_ok_as(&w, kind, block, &mut rng, Reason::TrialSpawner)
}

/// The mob of a trial spawner with what comes along. None when something is in its way.
pub(crate) fn trial_mob<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    known: Facts,
    mob: TrialMob<'_>,
) -> Option<(NewMob, Vec<Effect>)> {
    let store = level.store()?;
    let at = Vec3::from_array(mob.at);
    let id = store.reserve_for(mob.kind);
    let mut e = magnetite_entity::nbt::entity_from_nbt(mob.kind, at, &mob.data, id)?;
    let mut along = Vec::new();
    if e.mob().is_some() {
        let mut rng = Rng::new(level.next_int(i32::MAX) as u64);
        let mut fx = Vec::new();
        let w = World::new(level, known, Holder::Block, &mut fx);
        if !rules::obstruction_ok(&w, e.kind, at) {
            return None;
        }
        if mob.plain {
            let reserve = || store.reserve_id();
            let mut cx = Ctx {
                level: &w,
                reason: Reason::TrialSpawner,
                rng: &mut rng,
                reserve: &reserve,
                out: Vec::new(),
            };
            groups::finalize(&mut e, &mut Group::None, &mut cx);
            along = cx.out;
        }
        if let Some(m) = e.mob_mut() {
            m.x.equip.done = true;
            m.x.persistent = true;
        }
        put_gear(&mut e, mob.gear);
    }
    Some((e, along))
}

/// What an egg brings into a world.
pub(crate) struct Hatch<'a> {
    pub kind: &'a str,
    pub at: [f64; 3],
    pub reason: SpawnReason,
    /// The item that may name or change it.
    pub egg: &'a ItemStack,
    pub trust: Trust,
}

/// The entity of an egg with rolled looks and gear and what comes along.
pub(crate) fn hatch<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    known: Facts,
    what: Hatch<'_>,
) -> Option<(NewMob, Vec<Effect>)> {
    let store = level.store()?;
    let at = Vec3::from_array(what.at);
    let id = store.reserve_for(what.kind);
    let mut e = magnetite_entity::nbt::entity_from_nbt(what.kind, at, &Compound::new(), id)?;
    let mut along = Vec::new();
    if e.mob().is_some() {
        let mut rng = magnetite_entity::entity_rng();
        let mut fx = Vec::new();
        let w = World::new(level, known, Holder::Block, &mut fx);
        let reserve = || store.reserve_id();
        let mut cx = Ctx {
            level: &w,
            reason: Reason::Command,
            rng: &mut rng,
            reserve: &reserve,
            out: Vec::new(),
        };
        groups::finalize(&mut e, &mut Group::None, &mut cx);
        along = cx.out;
        let here = what.at.map(|v| v.floor() as i32);
        let special = rules::special_multiplier(&w, here);
        e.finalize_equipment(known.difficulty, special);
    }
    let mut e = crate::interact::place::item_config(e, what.egg, what.trust);
    e.birth.reason = what.reason;
    e.first_voice(&mut along);
    Some((e, along))
}

/// The creaking of a heart with its first sounds. None when something is in its way.
pub(crate) fn heart_creaking<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    known: Facts,
    at: [f64; 3],
    heart: Pos,
) -> Option<(NewMob, Vec<Effect>)> {
    let store = level.store()?;
    let kind = entities::by_name("minecraft:creaking")?;
    let at = Vec3::from_array(at);
    let mut rng = Rng::new(level.next_int(i32::MAX) as u64);
    let mut fx = Vec::new();
    let w = World::new(level, known, Holder::Block, &mut fx);
    if !rules::obstruction_ok(&w, kind, at) {
        return None;
    }
    let seed = rng.next_long() as u64;
    let mut e = magnetite_entity::new_mob(store.reserve_for(kind.name), kind, at, Rng::new(seed))?;
    let reserve = || store.reserve_id();
    let mut cx = Ctx {
        level: &w,
        reason: Reason::Spawner,
        rng: &mut rng,
        reserve: &reserve,
        out: Vec::new(),
    };
    groups::finalize(&mut e, &mut Group::None, &mut cx);
    let mut along = cx.out;
    e.birth.reason = SpawnReason::Default;
    e.set_creaking_home(heart);
    e.creaking_rises(&mut along);
    Some((e, along))
}

/// One tick of a spawner minecart on the main thread.
pub(crate) fn tick_cart(game: &mut Game, cart: i32) {
    let Some(e) = game.entities.get(cart) else {
        return;
    };
    let Some(Ext::Cart(c)) = e.ext() else {
        return;
    };
    if e.removed || e.dim != game.dims.active {
        return;
    }
    let mut sp = BaseSpawner::load(&c.spawner);
    let pos = [
        mth::floor(e.pos.x),
        mth::floor(e.pos.y),
        mth::floor(e.pos.z),
    ];
    let known = facts(&game.world_info(), &game.mob_spawn);
    let mut fx = Vec::new();
    game.with_level(|level| {
        let mut w = World::new(level, known, Holder::Cart(cart), &mut fx);
        sp.server_tick(&mut w, pos);
    });
    if let Some(Ext::Cart(c)) = game.entities.get_mut(cart).and_then(|e| e.ext_mut()) {
        sp.save(&mut c.spawner);
    }
    game.apply_effects(fx);
}

/// True when a living non spectator player is near the spawner centre.
pub(crate) fn activated(pos: Pos, range: i32, players: impl IntoIterator<Item = [f64; 3]>) -> bool {
    let at = center(pos);
    let range = f64::from(range);
    players.into_iter().any(|p| {
        let d2 = (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2);
        range < 0.0 || d2 < range * range
    })
}

/// Restarts the timer of saved spawner data.
pub(crate) fn reset_timer(data: &mut Compound, rng: &mut Rng) {
    let mut sp = BaseSpawner::load(data);
    sp.roll(rng);
    sp.save(data);
}

/// Host op 35. Kind 0 is activated.
pub(crate) fn host_op(
    host: &crate::host::GameHost,
    dim: u8,
    r: &mut magnetite_jvm::wire::WireReader<'_>,
    w: &mut magnetite_jvm::wire::WireWriter,
) -> Result<Option<crate::host_ops::Pending>, i32> {
    use crate::host::field;
    fn pos(r: &mut magnetite_jvm::wire::WireReader<'_>) -> Result<Pos, i32> {
        Ok([r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?])
    }
    let kind = r.int().ok_or(-1)?;
    match kind {
        0 => {
            let at = pos(r)?;
            let range = r.int().ok_or(-1)?;
            // Each mirror is read on its own.
            let ids: Vec<i32> = host
                .player_dims
                .read()
                .iter()
                .filter(|(_, d)| **d == dim)
                .map(|(id, _)| *id)
                .collect();
            let living: Vec<i32> = {
                let players = host.players.read();
                ids.into_iter()
                    .filter(|id| {
                        players.get(id).is_some_and(|p| {
                            let rec = p.record();
                            f64::from_bits(rec[field::HEALTH] as u64) > 0.0
                                && rec[field::GAME_MODE]
                                    != magnetite_command::GameMode::Spectator.id() as i64
                        })
                    })
                    .collect()
            };
            let spots: Vec<[f64; 3]> = {
                let positions = host.positions.read();
                living
                    .iter()
                    .filter_map(|id| positions.get(id).map(|l| [l[0], l[1], l[2]]))
                    .collect()
            };
            w.int(i32::from(activated(at, range, spots)));
            Ok(None)
        }
        1 => {
            let at = pos(r)?;
            let mut bytes = r.bytes().ok_or(-1)?;
            let Ok(Some(Tag::Compound(mut data))) = magnetite_nbt::read_network(&mut bytes) else {
                return Err(-1);
            };
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64);
            let seed = nanos ^ (host.tick.load(Ordering::Relaxed) as u64).rotate_left(32);
            reset_timer(&mut data, &mut Rng::new(seed));
            let mut out = Vec::new();
            magnetite_nbt::write_network(&mut out, Some(&Tag::Compound(data)));
            w.bytes(&out);
            Ok(Some(crate::host_ops::Pending::SpawnerDelay {
                dim,
                pos: at,
            }))
        }
        2 => {
            let stack = crate::plugin_events::parse_item(r.bytes().ok_or(-1)?);
            if stack.is_empty() {
                return Err(-1);
            }
            let mut out = Vec::new();
            let tag = Tag::Compound(magnetite_entity::item_to_nbt(&stack));
            magnetite_nbt::write_network(&mut out, Some(&tag));
            w.bytes(&out);
            Ok(None)
        }
        _ => Err(-1),
    }
}

/// Tells clients of a spawner block to restart their delay.
pub(crate) fn delay_event<A: ChunkAccess>(level: &mut GameLevel<'_, A>, pos: Pos) {
    let state = level.block(pos);
    if magnetite_data::block_data::block_entity(state) == Some(KIND) {
        level.block_event(pos, magnetite_block::state::block_id(state), 1, 0);
    }
}

/// Points a mob or trial spawner at a type with an egg. None when no spawner.
pub(crate) fn use_egg<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    pos: Pos,
    kind: &str,
    data: Option<&Compound>,
    player: i32,
) -> Option<bool> {
    let be = level
        .block_entity(pos)
        .filter(|b| b.kind == KIND || b.kind == magnetite_block::blocks::TRIAL_SPAWNER)?;
    let trial = be.kind != KIND;
    let saved = be.data.clone();
    if level.rule("spawner_blocks_work") == 0 {
        return Some(false);
    }
    if trial {
        // A new entry with the type and the egg data.
        let mut entity = Compound::new();
        entity.insert("id".into(), Tag::String(kind.to_owned()));
        if let Some(d) = data {
            let mut rest = d.clone();
            rest.shift_remove("id");
            merge(&mut entity, &rest);
        }
        let mut entry = Compound::new();
        entry.insert("entity".into(), Tag::Compound(entity));
        magnetite_block::blocks::override_trial_spawner(level, pos, &entry);
    } else {
        let mut sp = BaseSpawner::load(&saved);
        let mut rng = Rng::new(level.next_int(i32::MAX) as u64);
        match data {
            Some(d) => sp.set_entity_data(kind, d, &mut rng),
            None => sp.set_entity_id(kind, &mut rng),
        }
        if let Some(be) = level.block_entity_mut(pos) {
            sp.save(&mut be.data);
        }
    }
    // Clients get the new data.
    level.block_entity_mut(pos);
    magnetite_block::game_event(level, GameEvent::BlockChange, pos, Some(player), None);
    Some(true)
}

#[cfg(test)]
#[path = "mob_spawner_tests.rs"]
mod tests;
