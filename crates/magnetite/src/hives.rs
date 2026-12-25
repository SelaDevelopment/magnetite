// Bees entering hives, honey and bees leaving again.

use crate::game::{Game, GameEntity};
use crate::mob_gear::sound_at;
use crate::mob_world::GameSpawn;
use crate::spawning::rules::SpawnLevel;
use crate::survival::is_spectator;
use magnetite_block::BeesOut;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::{Who, change_block};
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::{Aabb, Vec3, entity_rng};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{ChunkPos, local_key};

const MAX_BEES: usize = 3;
/// Ticks between two looks at a hive.
const STEP: u64 = 20;
/// One in this many looks makes a busy hive hum.
const WORK: i32 = 10;
/// Attribute of places and times that keep bees inside.
const STAY: &str = "gameplay/bees_stay_in_hive";
/// Sound category of blocks.
const BLOCKS: i32 = 4;
/// What a bee loses in a hive.
const FORGOTTEN: [&str; 25] = [
    "Air",
    "drop_chances",
    "equipment",
    "Brain",
    "CanPickUpLoot",
    "DeathTime",
    "fall_distance",
    "FallFlying",
    "Fire",
    "HurtTime",
    "LeftHanded",
    "Motion",
    "NoGravity",
    "OnGround",
    "PortalCooldown",
    "Pos",
    "Rotation",
    "sleeping_pos",
    "CannotEnterHiveTicks",
    "TicksSincePollination",
    "CropsGrownSincePollination",
    "hive_pos",
    "Passengers",
    "leash",
    "UUID",
];

/// How a bee comes out of a hive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Its time is over and it leaves its nectar.
    Honey,
    /// Its time is over.
    Done,
    /// A plugin calls it.
    Called,
    /// It flees.
    Flees,
}

// A hive as its bees leave it.
struct Hive {
    pos: [i32; 3],
    state: u32,
    flower: Option<[i32; 3]>,
}

// Ids of the bees that left and the bees that stay.
struct Released {
    left: Vec<i32>,
    stay: Vec<Compound>,
}

/// Bees a hive takes.
pub(crate) fn most_bees(be: &magnetite_world::BlockEntity) -> usize {
    be.data
        .get("Bukkit.MaxEntities")
        .and_then(Tag::as_i64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
        .unwrap_or(MAX_BEES)
}

/// True when a lit campfire within five blocks below smokes a hive.
pub(crate) fn smoked(pos: [i32; 3], block: impl Fn([i32; 3]) -> u32) -> bool {
    let lit = |s: u32| {
        magnetite_block::state::name(s).ends_with("campfire")
            && magnetite_block::state::flag(s, "lit")
    };
    for d in 1..=5 {
        let s = block([pos[0], pos[1] - d, pos[2]]);
        if lit(s) {
            return true;
        }
        // Anything in the four pixel wide middle column stops the smoke one block later.
        let blocked = magnetite_data::blocks::collision_boxes(s)
            .iter()
            .any(|b| b[0] < 0.625 && b[3] > 0.375 && b[2] < 0.625 && b[5] > 0.375);
        if blocked {
            return lit(block([pos[0], pos[1] - d - 1, pos[2]]));
        }
    }
    false
}

pub(crate) fn bees_of(be: &magnetite_world::BlockEntity) -> Vec<Tag> {
    match be.data.get("bees") {
        Some(Tag::List(l)) => l.clone(),
        _ => Vec::new(),
    }
}

// The bees of a hive as its data lists them.
fn residents(data: &Compound) -> Vec<Compound> {
    let Some(Tag::List(l)) = data.get("bees") else {
        return Vec::new();
    };
    let bee = |t: &Tag| match t {
        Tag::Compound(c) => Some(c.clone()),
        _ => None,
    };
    l.iter().filter_map(bee).collect()
}

fn place(data: &Compound, key: &str) -> Option<[i32; 3]> {
    match data.get(key)? {
        Tag::IntArray(a) if a.len() == 3 => Some([a[0], a[1], a[2]]),
        _ => None,
    }
}

fn number(data: &Compound, key: &str) -> Option<i32> {
    data.get(key).and_then(Tag::as_i64).map(|n| n as i32)
}

#[cfg(test)]
#[path = "saved_block_tests.rs"]
mod saved_block_tests;

// A bee grows up and calms down while it is inside.
fn pass_time(bee: &mut Compound, ticks: i32) {
    if number(bee, "AgeLocked").unwrap_or(0) == 0
        && let Some(age) = number(bee, "Age").filter(|a| *a != 0)
    {
        let age = if age < 0 {
            age.saturating_add(ticks).min(0)
        } else {
            age.saturating_sub(ticks).max(0)
        };
        bee.insert("Age".into(), Tag::Int(age));
    }
    if let Some(love) = number(bee, "InLove") {
        bee.insert("InLove".into(), Tag::Int(love.saturating_sub(ticks).max(0)));
    }
}

impl Game {
    /// A bee flew into a hive.
    pub(crate) fn hive_enter(&mut self, pos: [i32; 3], nectar: bool, data: Compound) {
        let key = local_key(pos[0], pos[1], pos[2]);
        let flower = place(&data, "flower_pos");
        let mut bee = data.clone();
        for k in FORGOTTEN {
            bee.shift_remove(k);
        }
        let mut entry = Compound::new();
        entry.insert("entity_data".into(), Tag::Compound(bee));
        entry.insert("ticks_in_hive".into(), Tag::Int(0));
        let least = if nectar { 2400 } else { 600 };
        entry.insert("min_ticks_in_hive".into(), Tag::Int(least));
        let stored = self
            .chunks
            .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            .and_then(|c| {
                let chunk = c.inner_mut();
                let be = chunk.block_entities.get_mut(&key)?;
                let mut list = bees_of(be);
                if list.len() >= most_bees(be) {
                    return None;
                }
                list.push(Tag::Compound(entry));
                be.data.insert("bees".into(), Tag::List(list));
                let known = be.data.get("flower_pos").is_some();
                if let Some(f) = flower
                    && (!known || entity_rng().next_int(2) == 0)
                {
                    be.data
                        .insert("flower_pos".into(), Tag::IntArray(f.to_vec()));
                }
                chunk.unsaved = true;
                Some(())
            })
            .is_some();
        if stored {
            self.dims.cur.spawners.hives.insert(pos);
            let at = Vec3::from_array(pos.map(f64::from));
            sound_at(self, "minecraft:block.beehive.enter", BLOCKS, at, 1.0, 1.0);
            return;
        }
        // The hive filled up while the bee flew in.
        let id = self.entities.reserve_id();
        if let Some(mut e) = magnetite_entity::nbt::entity_from_tag(&data, id) {
            e.birth.asked = true;
            self.add_entity(magnetite_entity::spawned(e));
        }
    }

    // True when bees stay inside at a place.
    fn bees_stay(&self, pos: [i32; 3]) -> bool {
        let Some(attr) = crate::environment::attribute_index(STAY) else {
            return false;
        };
        let level = GameSpawn::new(self);
        let biome = |p: [i32; 3]| level.biome(p);
        let (dim, sky) = (self.dims.active, self.world_info().moment());
        crate::environment::flag_at(dim, attr, pos.map(f64::from), sky, &biome)
    }

    // Lets one bee out in front of its hive. None when it stays inside.
    fn release_bee(&mut self, hive: &Hive, bee: &Compound, way: Way) -> Option<i32> {
        let Some(Tag::Compound(data)) = bee.get("entity_data") else {
            return None;
        };
        if matches!(way, Way::Honey | Way::Done) && self.bees_stay(hive.pos) {
            return None;
        }
        let facing = magnetite_block::state::prop(hive.state, "facing")
            .and_then(magnetite_block::Dir::from_name)?;
        let ahead = self.bs(magnetite_block::offset(hive.pos, facing));
        let blocked = !magnetite_data::blocks::collision_boxes(ahead).is_empty();
        if blocked && way != Way::Flees {
            return None;
        }
        let mut tag = data.clone();
        for k in FORGOTTEN {
            tag.shift_remove(k);
        }
        pass_time(&mut tag, number(bee, "ticks_in_hive").unwrap_or(0));
        tag.insert("hive_pos".into(), Tag::IntArray(hive.pos.to_vec()));
        let middle = hive.pos.map(|v| f64::from(v) + 0.5);
        tag.insert("Pos".into(), Tag::List(middle.map(Tag::Double).to_vec()));
        let id = self.entities.reserve_id();
        let mut e = magnetite_entity::nbt::entity_from_tag(&tag, id)?;
        if !crate::mounts::in_entity_tag(e.kind.id, "minecraft:beehive_inhabitors") {
            return None;
        }
        e.birth.reason = SpawnReason::Beehive;
        let body = e.bbox();
        let out = if blocked {
            0.0
        } else {
            0.55 + (body.max.x - body.min.x) / 2.0
        };
        let step = magnetite_block::offset([0; 3], facing).map(f64::from);
        let low = (body.max.y - body.min.y) / 2.0;
        e.pos = Vec3::from_array(middle) + Vec3::new(out * step[0], -low, out * step[2]);
        let e = crate::spawn_hooks::admit(magnetite_entity::spawned(e), self.dims.active)?;
        let source = crate::gameevents::source_of(&e);
        self.add_entity(e);
        let flower = hive.flower.filter(|_| entity_rng().next_float() < 0.9);
        if let Some(e) = self.entities.get_mut(id) {
            e.leave_hive(flower, way == Way::Honey);
        }
        if way == Way::Honey {
            self.fill_honey(hive, id);
        }
        let at = Vec3::from_array(middle);
        sound_at(self, "minecraft:block.beehive.exit", BLOCKS, at, 1.0, 1.0);
        self.queue_game_event(Emission {
            event: GameEvent::BlockChange,
            pos: middle,
            source: Some(source),
            state: Some(self.bs(hive.pos)),
        });
        Some(id)
    }

    // A bee left its nectar in the hive.
    fn fill_honey(&mut self, hive: &Hive, bee: i32) {
        let honey = magnetite_block::state::int(hive.state, "honey_level");
        if honey >= 5 {
            return;
        }
        let more = if entity_rng().next_int(100) == 0 {
            2
        } else {
            1
        };
        let full = (honey + more).min(5);
        let state = magnetite_block::state::with_int(hive.state, "honey_level", full);
        let Some(who) = self.entities.get(bee).map(|e| Who::of(e)) else {
            return;
        };
        if !change_block(who, hive.pos, state) {
            self.with_level(|l| {
                magnetite_block::set_block(l, hive.pos, state, magnetite_block::flags::ALL);
            });
        }
    }

    // The data of a hive in the world.
    fn hive_data(&self, pos: [i32; 3]) -> Option<&Compound> {
        let c = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
        // Safe because this runs on the tick thread outside the stages.
        let chunk = unsafe { c.get() };
        let key = local_key(pos[0], pos[1], pos[2]);
        Some(&chunk.block_entities.get(&key)?.data)
    }

    fn hive_at(&self, pos: [i32; 3]) -> Hive {
        Hive {
            pos,
            state: self.bs(pos),
            flower: self.hive_data(pos).and_then(|d| place(d, "flower_pos")),
        }
    }

    // Writes the bees that stay in a hive.
    fn set_bees(&mut self, pos: [i32; 3], bees: Vec<Compound>, unsaved: bool) {
        let key = local_key(pos[0], pos[1], pos[2]);
        let at = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        let Some(chunk) = self.chunks.get_mut(&at).map(|c| c.inner_mut()) else {
            return;
        };
        if let Some(be) = chunk.block_entities.get_mut(&key) {
            let bees = bees.into_iter().map(Tag::Compound).collect();
            be.data.insert("bees".into(), Tag::List(bees));
            chunk.unsaved |= unsaved;
        }
    }

    // Lets the bees of a hive out.
    fn release_all(&mut self, hive: &Hive, bees: Vec<Compound>, way: Way) -> Released {
        let (mut left, mut stay) = (Vec::new(), Vec::new());
        for bee in bees {
            match self.release_bee(hive, &bee, way) {
                Some(id) => left.push(id),
                None => stay.push(bee),
            }
        }
        Released { left, stay }
    }

    /// Lets every bee out at any time for a plugin and returns their ids.
    pub(crate) fn empty_hive(&mut self, pos: [i32; 3]) -> Vec<i32> {
        let bees = self.hive_data(pos).map(residents).unwrap_or_default();
        let r = self.release_all(&self.hive_at(pos), bees, Way::Called);
        if !r.left.is_empty() {
            self.set_bees(pos, r.stay, true);
        }
        r.left
    }

    /// Lets the bees out of a hive that lost its honey or broke.
    pub(crate) fn release_hive(&mut self, pos: [i32; 3], out: &BeesOut) {
        let smoked = smoked(pos, |p| self.bs(p));
        let harvest = matches!(out, BeesOut::Harvest(_));
        // Smoke keeps them calm inside.
        if harvest && smoked {
            return;
        }
        let way = match out {
            BeesOut::Dispensed => Way::Done,
            _ => Way::Flees,
        };
        let (player, broken) = match out {
            BeesOut::Harvest(p) => (Some(*p), None),
            BeesOut::Dispensed | BeesOut::Fire => (None, None),
            BeesOut::Broken {
                player,
                state,
                data,
            } => (*player, Some((*state, data))),
        };
        let (hive, bees) = match broken {
            Some((state, data)) => {
                let flower = place(data, "flower_pos");
                (Hive { pos, state, flower }, residents(data))
            }
            None => {
                let bees = self.hive_data(pos).map(residents).unwrap_or_default();
                (self.hive_at(pos), bees)
            }
        };
        if harvest && !bees.is_empty() {
            self.anger_bees(pos);
        }
        let r = self.release_all(&hive, bees, way);
        if broken.is_none() && !r.left.is_empty() {
            self.set_bees(pos, r.stay, true);
        }
        for bee in r.left {
            if let Some(p) = player {
                self.bee_meets(bee, p, smoked);
            }
        }
        if broken.is_some() {
            self.anger_bees(pos);
        }
    }

    // A released bee goes for a player who stands close.
    fn bee_meets(&mut self, bee: i32, player: i32, smoked: bool) {
        let Some(at) = self.ent(player).map(|e| e.pos) else {
            return;
        };
        let near = self.ent(bee).map(|b| b.pos.distance_sqr(at) <= 16.0);
        if near != Some(true) {
            return;
        }
        if smoked {
            if let Some(b) = self.entities.get_mut(bee) {
                b.stay_out_of_hives(400);
            }
        } else {
            self.anger_bee(bee, player);
        }
    }

    // The angry bee asks the target event about the player.
    fn anger_bee(&mut self, bee: i32, player: i32) {
        let now = self.bee_target(bee, player);
        if let Some(m) = self.entities.get_mut(bee).and_then(|b| b.mob_mut())
            && let Some(now) = now
        {
            m.x.target = now;
        }
    }

    // Bees around a robbed hive go for players around it.
    pub(crate) fn anger_bees(&mut self, pos: [i32; 3]) {
        let low = Vec3::from_array(pos.map(f64::from));
        let area = Aabb::new(low, low + Vec3::new(1.0, 1.0, 1.0)).inflate(8.0, 6.0, 8.0);
        let bee = magnetite_data::entities::by_name("bee").map(|k| k.id);
        let bees = self.living_in(&area, |k| Some(k) == bee);
        let person = magnetite_entity::player_type().id;
        let mut players = self.living_in(&area, |k| k == person);
        players.retain(|id| self.ent(*id).is_some_and(|e| !is_spectator(e)));
        if players.is_empty() {
            return;
        }
        for id in bees {
            let calm = |b: &GameEntity| b.mob().is_some_and(|m| m.x.target.is_none());
            if self.ent(id).is_some_and(calm) {
                let one = entity_rng().next_int(players.len() as i32);
                self.anger_bee(id, players[one as usize]);
            }
        }
    }

    // Counts the time of the bees in one hive.
    fn hive_tick(&mut self, pos: [i32; 3]) {
        let bees = self.hive_data(pos).map(residents).unwrap_or_default();
        if bees.is_empty() {
            self.dims.cur.spawners.hives.remove(&pos);
            return;
        }
        let hive = self.hive_at(pos);
        let before = bees.len();
        let mut stay = Vec::new();
        for mut bee in bees {
            let ticks = number(&bee, "ticks_in_hive").unwrap_or(0);
            let ticks = ticks.saturating_add(STEP as i32);
            bee.insert("ticks_in_hive".into(), Tag::Int(ticks));
            let least = number(&bee, "min_ticks_in_hive").unwrap_or(600);
            let nectar = match bee.get("entity_data") {
                Some(Tag::Compound(d)) => number(d, "HasNectar") == Some(1),
                _ => false,
            };
            let way = if nectar { Way::Honey } else { Way::Done };
            if ticks <= least || self.release_bee(&hive, &bee, way).is_none() {
                stay.push(bee);
            }
        }
        let busy = !stay.is_empty();
        let left = stay.len() < before;
        self.set_bees(pos, stay, left);
        if busy && entity_rng().next_int(WORK) == 0 {
            let at = Vec3::from_array(pos.map(f64::from)) + Vec3::new(0.5, 0.0, 0.5);
            sound_at(self, "minecraft:block.beehive.work", BLOCKS, at, 1.0, 1.0);
        }
    }

    // The target event of a bee a player angered at its hive. None when cancelled.
    fn bee_target(&mut self, bee: i32, player: i32) -> Option<Option<i32>> {
        use magnetite_entity::entity_events::{Who, listening_target, reason, target_who};
        if !listening_target() {
            return Some(Some(player));
        }
        let me = Who::of(self.entities.get(bee)?);
        let next = Who::of(self.entities.get(player)?);
        match target_who(me, Some(next), reason::CLOSEST_PLAYER)? {
            Some(id) if id != player && self.entities.get(id).is_none() => None,
            now => Some(now),
        }
    }
}

/// Counts down the bees in known hives.
pub(crate) fn tick(game: &mut Game) {
    if game.tick.is_multiple_of(600) {
        let mut found = Vec::new();
        for cell in game.chunks.values() {
            // Safe because this runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            for (key, be) in &chunk.block_entities {
                if be.kind == "minecraft:beehive" && !bees_of(be).is_empty() {
                    found.push(chunk.key_pos(*key));
                }
            }
        }
        game.dims.cur.spawners.hives.extend(found);
    }
    if !game.tick.is_multiple_of(STEP) || game.dims.cur.spawners.hives.is_empty() {
        return;
    }
    let hives: Vec<[i32; 3]> = game.dims.cur.spawners.hives.iter().copied().collect();
    for pos in hives {
        game.hive_tick(pos);
    }
}

#[cfg(test)]
#[path = "hives_tests.rs"]
mod tests;
