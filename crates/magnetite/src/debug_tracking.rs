// Debug values vanilla keeps per block, entity and point of interest for subscribed operators.

use crate::game::Game;
use crate::view::View;
use magnetite_nbt::Tag;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    DebugBeeInfo, DebugBlockValue, DebugBrainDump, DebugBreezeInfo, DebugEntityValue, DebugEvent,
    DebugEventValue, DebugGameEventInfo, DebugGoal, DebugGoalInfo, DebugHiveInfo, DebugPathInfo,
    DebugPathNode, DebugPathSearch, DebugPoiInfo, DebugUpdate, DebugValue,
};
use magnetite_protocol::types::{BlockPos, VarInt};
use magnetite_world::ChunkPos;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Registry ids of the vanilla debug subscriptions, in registration order.
pub(crate) mod id {
    pub const BEES: i32 = 1;
    pub const BRAINS: i32 = 2;
    pub const BREEZES: i32 = 3;
    pub const GOAL_SELECTORS: i32 = 4;
    pub const ENTITY_PATHS: i32 = 5;
    pub const ENTITY_BLOCK_INTERSECTIONS: i32 = 6;
    pub const BEE_HIVES: i32 = 7;
    pub const POIS: i32 = 8;
    pub const VILLAGE_SECTIONS: i32 = 10;
    pub const GAME_EVENT_LISTENERS: i32 = 13;
    pub const NEIGHBOR_UPDATES: i32 = 14;
    pub const GAME_EVENTS: i32 = 15;
}

use id::*;

/// The bit of a subscription id in a subscription mask.
pub(crate) const fn bit(id: i32) -> u32 {
    if id >= 0 && id < 32 { 1 << id } else { 0 }
}

/// Subscriptions with values per chunk, block entity or point of interest.
const CHUNK_BITS: u32 =
    bit(POIS) | bit(VILLAGE_SECTIONS) | bit(BEE_HIVES) | bit(GAME_EVENT_LISTENERS);
/// Subscriptions with values per entity.
const ENTITY_BITS: u32 = bit(BEES)
    | bit(BRAINS)
    | bit(BREEZES)
    | bit(GOAL_SELECTORS)
    | bit(ENTITY_PATHS)
    | bit(GAME_EVENT_LISTENERS)
    | bit(ENTITY_BLOCK_INTERSECTIONS);

/// One operator with debug subscriptions this tick.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Subscriber {
    /// Player entity id.
    pub id: i32,
    /// World it is in.
    pub dim: u8,
    /// Wanted subscriptions, see bit.
    pub bits: u32,
}

/// What each subscribed operator got.
#[derive(Default)]
pub(crate) struct Tracking {
    /// Operators allowed to subscribe this tick.
    pub subs: Vec<Subscriber>,
    seen: HashMap<i32, Seen>,
}

/// The values one operator got.
#[derive(Default)]
struct Seen {
    dim: u8,
    bits: u32,
    /// View version at the last chunk scan, none before the first.
    version: Option<u64>,
    chunks: HashSet<ChunkPos>,
    /// Block values last sent, by position and subscription.
    blocks: HashMap<([i32; 3], i32), DebugValue>,
    /// Entity values last sent, by entity and subscription.
    entities: HashMap<(i32, i32), DebugValue>,
    /// Entity positions last seen, for block intersections.
    moved: HashMap<i32, [f64; 3]>,
}

fn block_pos(p: [i32; 3]) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn chunk_of(p: [i32; 3]) -> ChunkPos {
    ChunkPos::new(p[0] >> 4, p[2] >> 4)
}

// Sends a block value when it differs from the last one this operator got, or clears it.
fn send_block(view: &View, seen: &mut Seen, pos: [i32; 3], sub: i32, value: Option<DebugValue>) {
    let key = (pos, sub);
    let update = match value {
        Some(v) => {
            if seen.blocks.get(&key) == Some(&v) {
                return;
            }
            seen.blocks.insert(key, v.clone());
            DebugUpdate::Set(v)
        }
        None => {
            if seen.blocks.remove(&key).is_none() {
                return;
            }
            DebugUpdate::Clear(sub)
        }
    };
    view.link.send(&DebugBlockValue {
        pos: block_pos(pos),
        update,
    });
}

// Sends an entity value when it differs from the last one, or clears it, like ValueSource pollUpdate.
fn send_entity(view: &View, seen: &mut Seen, entity: i32, sub: i32, value: Option<DebugValue>) {
    let key = (entity, sub);
    let update = match value {
        Some(v) => {
            if seen.entities.get(&key) == Some(&v) {
                return;
            }
            seen.entities.insert(key, v.clone());
            DebugUpdate::Set(v)
        }
        None => {
            if seen.entities.remove(&key).is_none() {
                return;
            }
            DebugUpdate::Clear(sub)
        }
    };
    view.link.send(&DebugEntityValue {
        entity_id: entity,
        update,
    });
}

/// The name vanilla DebugEntityNameGenerator makes from an entity uuid.
pub(crate) fn entity_name(uuid: uuid::Uuid) -> String {
    const FIRST: [&str; 33] = [
        "Slim", "Far", "River", "Silly", "Fat", "Thin", "Fish", "Bat", "Dark", "Oak", "Sly",
        "Bush", "Zen", "Bark", "Cry", "Slack", "Soup", "Grim", "Hook", "Dirt", "Mud", "Sad",
        "Hard", "Crook", "Sneak", "Stink", "Weird", "Fire", "Soot", "Soft", "Rough", "Cling",
        "Scar",
    ];
    const SECOND: [&str; 30] = [
        "Fox", "Tail", "Jaw", "Whisper", "Twig", "Root", "Finder", "Nose", "Brow", "Blade", "Fry",
        "Seek", "Wart", "Tooth", "Foot", "Leaf", "Stone", "Fall", "Face", "Tongue", "Voice", "Lip",
        "Mouth", "Snail", "Toe", "Ear", "Hair", "Beard", "Shirt", "Fist",
    ];
    let (hi, lo) = uuid.as_u64_pair();
    let both = hi ^ lo;
    let hash = ((both >> 32) as i32) ^ (both as i32);
    let mut r = JavaRandom::new(i64::from(hash >> 2));
    let a = FIRST[r.next_int(FIRST.len() as i32) as usize];
    let b = SECOND[r.next_int(SECOND.len() as i32) as usize];
    format!("{a}{b}")
}

// The linear congruential random of java.util.Random, which vanilla legacy random sources share.
struct JavaRandom(i64);

impl JavaRandom {
    const MULT: i64 = 0x5DEE_CE66D;

    fn new(seed: i64) -> Self {
        Self((seed ^ Self::MULT) & ((1 << 48) - 1))
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MULT).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }
}

impl Game {
    /// Operators with debug subscriptions, like ServerDebugSubscribers.
    pub(crate) fn debug_subscribers(&mut self) -> Vec<Subscriber> {
        if self.admin.debug.is_empty() {
            return Vec::new();
        }
        let views = &self.views;
        self.admin.debug.retain(|id, _| views.contains_key(id));
        let lists = self.lists.lock();
        let mut out: Vec<Subscriber> = self
            .admin
            .debug
            .iter()
            .filter_map(|(&id, subs)| {
                let v = self.views.get(&id)?;
                if lists.level(v.link.uuid()) == 0 {
                    return None;
                }
                let bits = subs.iter().fold(0, |b, s| b | bit(*s));
                (bits != 0).then_some(Subscriber {
                    id,
                    dim: v.dim,
                    bits,
                })
            })
            .collect();
        out.sort_by_key(|s| s.id);
        out
    }

    // Operators in the active world who want one subscription.
    fn debug_watchers(&self, sub: i32) -> Vec<&View> {
        let dim = self.dims.active;
        self.admin
            .tracking
            .subs
            .iter()
            .filter(|s| s.dim == dim && s.bits & bit(sub) != 0)
            .filter_map(|s| self.views.get(&s.id))
            .collect()
    }

    // Sends debug events to watchers that see the chunk of each position.
    fn debug_events(&self, sub: i32, events: impl IntoIterator<Item = ([i32; 3], DebugValue)>) {
        let watchers = self.debug_watchers(sub);
        if watchers.is_empty() {
            return;
        }
        for (pos, value) in events {
            let chunk = chunk_of(pos);
            let mut bytes = None;
            for v in watchers.iter().filter(|v| v.has_chunk(chunk)) {
                let b = bytes.get_or_insert_with(|| {
                    Arc::new(
                        DebugEvent {
                            event: DebugEventValue(value.clone()),
                        }
                        .to_bytes(),
                    )
                });
                v.link.send_raw(b.clone());
            }
        }
    }

    /// Sends the positions neighbor updates touched to operators that see them.
    pub(crate) fn debug_neighbor_updates(&self, positions: &[[i32; 3]]) {
        if positions.is_empty() {
            return;
        }
        self.debug_events(
            NEIGHBOR_UPDATES,
            positions
                .iter()
                .map(|&p| (p, DebugValue::NeighborUpdates(block_pos(p)))),
        );
    }

    /// Sends a game event that reached a listener to operators that see it, like vanilla.
    pub(crate) fn debug_game_event(&self, event: i32, pos: [f64; 3]) {
        if !self.admin.debug_wanted(GAME_EVENTS) {
            return;
        }
        let at = [
            pos[0].floor() as i32,
            pos[1].floor() as i32,
            pos[2].floor() as i32,
        ];
        let value = DebugValue::GameEvents(DebugGameEventInfo {
            event,
            x: pos[0],
            y: pos[1],
            z: pos[2],
        });
        self.debug_events(GAME_EVENTS, [(at, value)]);
    }

    /// Sends tracked block, point of interest and entity values to subscribed operators.
    pub(crate) fn debug_tracked_values(&mut self, subs: &[Subscriber]) {
        self.admin.tracking.subs = subs.to_vec();
        let wanted: Vec<Subscriber> = subs
            .iter()
            .filter(|s| s.bits & (CHUNK_BITS | ENTITY_BITS) != 0)
            .cloned()
            .collect();
        if wanted.is_empty() {
            // Like the vanilla synchronizers going to sleep, everything starts over later.
            self.admin.tracking.seen.clear();
            self.dims.cur.pois.debug_log = None;
            return;
        }
        self.admin
            .tracking
            .seen
            .retain(|id, _| wanted.iter().any(|s| s.id == *id));
        let dims: BTreeSet<u8> = wanted.iter().map(|s| s.dim).collect();
        for dim in dims {
            let here: Vec<Subscriber> = wanted.iter().filter(|s| s.dim == dim).cloned().collect();
            self.with_dim(dim, |g| g.debug_world(&here));
        }
    }

    // One world with its subscribers.
    fn debug_world(&mut self, subs: &[Subscriber]) {
        let pois = subs
            .iter()
            .any(|s| s.bits & (bit(POIS) | bit(VILLAGE_SECTIONS)) != 0);
        let log = &mut self.dims.cur.pois.debug_log;
        let changed = if pois {
            log.replace(Vec::new()).unwrap_or_default()
        } else {
            *log = None;
            Vec::new()
        };
        let mut all = std::mem::take(&mut self.admin.tracking.seen);
        for s in subs {
            let Some(view) = self.views.get(&s.id) else {
                continue;
            };
            let seen = all.entry(s.id).or_default();
            if (seen.dim, seen.bits) != (s.dim, s.bits) {
                *seen = Seen {
                    dim: s.dim,
                    bits: s.bits,
                    ..Seen::default()
                };
            }
            if s.bits & CHUNK_BITS != 0 {
                self.debug_chunks(s.bits, view, seen, &changed);
            }
            if s.bits & ENTITY_BITS != 0 {
                self.debug_entities(s.bits, view, seen);
            }
        }
        self.admin.tracking.seen.extend(all);
    }

    // Points of interest, village sections, hives and block listeners of chunks an operator sees.
    fn debug_chunks(&self, bits: u32, view: &View, seen: &mut Seen, changed: &[[i32; 3]]) {
        let pois = &self.dims.cur.pois;
        let version = view.chunks_version();
        if seen.version != Some(version) {
            seen.version = Some(version);
            seen.chunks.retain(|&c| view.has_chunk(c));
            let kept = &seen.chunks;
            seen.blocks.retain(|(p, _), _| kept.contains(&chunk_of(*p)));
            let mut fresh = Vec::new();
            if let Some(center) = view.center() {
                let r = view.view_distance() + 1;
                for dx in -r..=r {
                    for dz in -r..=r {
                        let c = ChunkPos::new(center.x + dx, center.z + dz);
                        if view.has_chunk(c) && seen.chunks.insert(c) {
                            fresh.push(c);
                        }
                    }
                }
            }
            // Like PoiSynchronizer and VillageSectionSynchronizer sendInitialChunk.
            for c in fresh {
                for r in pois.in_chunk(c) {
                    if bits & bit(POIS) != 0 {
                        send_block(view, seen, r.pos, POIS, Some(poi_value(r)));
                    }
                    if bits & bit(VILLAGE_SECTIONS) != 0 {
                        self.debug_village_sections(view, seen, r.pos);
                    }
                }
            }
        }
        for &pos in changed {
            if !seen.chunks.contains(&chunk_of(pos)) {
                continue;
            }
            if bits & bit(POIS) != 0 {
                send_block(view, seen, pos, POIS, pois.at(pos).as_ref().map(poi_value));
            }
            if bits & bit(VILLAGE_SECTIONS) != 0 {
                self.debug_village_sections(view, seen, pos);
            }
        }
        if bits & (bit(BEE_HIVES) | bit(GAME_EVENT_LISTENERS)) != 0 {
            self.debug_block_entities(bits, view, seen);
        }
    }

    // The 27 sections around a point of interest, set where vanilla isVillage holds.
    fn debug_village_sections(&self, view: &View, seen: &mut Seen, pos: [i32; 3]) {
        let pois = &self.dims.cur.pois;
        let center = [pos[0] >> 4, pos[1] >> 4, pos[2] >> 4];
        let mut found = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let s = [center[0] + dx, center[1] + dy, center[2] + dz];
                    found.clear();
                    pois.village_sections(s, 1, &mut found);
                    let at = [s[0] * 16 + 8, s[1] * 16 + 8, s[2] * 16 + 8];
                    if !view.has_chunk(chunk_of(at)) {
                        continue;
                    }
                    let value = (!found.is_empty()).then_some(DebugValue::VillageSections);
                    send_block(view, seen, at, VILLAGE_SECTIONS, value);
                }
            }
        }
    }

    // Polls hives and sculk listeners of the seen chunks, like the block entity value sources.
    fn debug_block_entities(&self, bits: u32, view: &View, seen: &mut Seen) {
        let hives = bits & bit(BEE_HIVES) != 0;
        let listeners = bits & bit(GAME_EVENT_LISTENERS) != 0;
        let mut present: HashSet<([i32; 3], i32)> = HashSet::new();
        let chunks: Vec<ChunkPos> = seen.chunks.iter().copied().collect();
        for c in chunks {
            let Some(cell) = self.chunks.get(&c) else {
                continue;
            };
            // Safe because the debug pass runs on the tick thread outside the stages.
            let chunk = unsafe { cell.get() };
            for (key, be) in &chunk.block_entities {
                let pos = chunk.key_pos(*key);
                if hives && matches!(be.kind.as_str(), "minecraft:beehive" | "minecraft:bee_nest") {
                    present.insert((pos, BEE_HIVES));
                    send_block(view, seen, pos, BEE_HIVES, Some(self.hive_value(pos, be)));
                }
                if listeners && let Some(radius) = magnetite_block::sculk::listener_radius(&be.kind)
                {
                    present.insert((pos, GAME_EVENT_LISTENERS));
                    let value = DebugValue::GameEventListeners(radius);
                    send_block(view, seen, pos, GAME_EVENT_LISTENERS, Some(value));
                }
            }
        }
        let gone: Vec<([i32; 3], i32)> = seen
            .blocks
            .keys()
            .filter(|(_, sub)| *sub == BEE_HIVES || *sub == GAME_EVENT_LISTENERS)
            .filter(|k| !present.contains(k))
            .copied()
            .collect();
        for (pos, sub) in gone {
            send_block(view, seen, pos, sub, None);
        }
    }

    // Like DebugHiveInfo pack, the block, bees inside, honey level and smoke below.
    fn hive_value(&self, pos: [i32; 3], be: &magnetite_world::BlockEntity) -> DebugValue {
        let state = self.bs(pos);
        let bees = match be.data.get("bees") {
            Some(Tag::List(l)) => l.len() as i32,
            _ => 0,
        };
        let sedated = (1..=5).any(|d| {
            let below = self.bs([pos[0], pos[1] - d, pos[2]]);
            magnetite_block::state::name(below).ends_with("campfire")
                && magnetite_block::state::prop(below, "lit") == Some("true")
        });
        DebugValue::BeeHives(DebugHiveInfo {
            block: magnetite_block::state::block_id(state) as i32,
            occupant_count: bees,
            honey_level: magnetite_block::state::int(state, "honey_level"),
            sedated,
        })
    }

    // Values of the entities one operator tracks, sent when they change.
    fn debug_entities(&self, bits: u32, view: &View, seen: &mut Seen) {
        let tracked: HashSet<i32> = view.tracked_entities().collect();
        seen.entities.retain(|(e, _), _| tracked.contains(e));
        seen.moved.retain(|e, _| tracked.contains(e));
        let subs = [
            BEES,
            BRAINS,
            BREEZES,
            GOAL_SELECTORS,
            ENTITY_PATHS,
            GAME_EVENT_LISTENERS,
        ];
        let mut ids: Vec<i32> = tracked.into_iter().collect();
        ids.sort_unstable();
        for id in ids {
            // Safe because the debug pass runs on the tick thread while no stage touches entities.
            let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                continue;
            };
            for sub in subs {
                if bits & bit(sub) != 0 {
                    send_entity(view, seen, id, sub, self.entity_value(e, sub));
                }
            }
            if bits & bit(ENTITY_BLOCK_INTERSECTIONS) != 0 {
                self.debug_intersections(view, seen, e);
            }
        }
    }

    // One debug value of an entity, none when vanilla registers no source for it.
    fn entity_value(&self, e: &crate::game::GameEntity, sub: i32) -> Option<DebugValue> {
        let kind = e.kind.name;
        if sub == GAME_EVENT_LISTENERS {
            return magnetite_entity::gameevent::entity_listener_radius(kind)
                .map(DebugValue::GameEventListeners);
        }
        let m = e.mob()?;
        match sub {
            BEES => {
                let (hive, flower) = m.x.bee.as_deref()?.places();
                Some(DebugValue::Bees(DebugBeeInfo {
                    hive_pos: hive.map(block_pos),
                    flower_pos: flower.map(block_pos),
                    travel_ticks: 0,
                    blacklisted_hives: Vec::new(),
                }))
            }
            BREEZES => {
                let (target, jump) = m.x.breeze.as_deref()?.debug_targets();
                Some(DebugValue::Breezes(DebugBreezeInfo {
                    attack_target: target.map(VarInt),
                    jump_target: jump.map(block_pos),
                }))
            }
            GOAL_SELECTORS => Some(DebugValue::GoalSelectors(DebugGoalInfo {
                goals: m
                    .debug_goals()
                    .into_iter()
                    .map(|(priority, is_running, name)| DebugGoal {
                        priority,
                        is_running,
                        name: name.to_owned(),
                    })
                    .collect(),
            })),
            ENTITY_PATHS => path_value(e, m.debug_path(), m.stuck_countdown()),
            BRAINS => self.brain_value(e, m),
            _ => None,
        }
    }

    // Like DebugBrainDump takeBrainDump for the mobs whose brain Magnetite keeps.
    fn brain_value(
        &self,
        e: &crate::game::GameEntity,
        m: &magnetite_entity::mob::Mob,
    ) -> Option<DebugValue> {
        let villager = m.x.villager.as_deref();
        let warden = m.x.warden.as_deref();
        if villager.is_none() && warden.is_none() && m.x.breeze.is_none() && m.x.allay.is_none() {
            return None;
        }
        let dim = self.dims.active;
        let trading = m.x.trading.as_deref();
        let (profession, xp) = match (villager, trading) {
            (Some(_), Some(t)) => (format!("minecraft:{}", t.profession), t.xp),
            _ => (String::new(), 0),
        };
        let mut activities = vec!["core".to_owned()];
        let mut memories = Vec::new();
        let mut pois = Vec::new();
        let mut potential = Vec::new();
        let mut inventory = String::new();
        if let Some(b) = villager {
            activities.push(b.debug_activity().to_owned());
            let slots = [
                (magnetite_entity::mob::brain::HOME, "home"),
                (magnetite_entity::mob::brain::JOB_SITE, "job_site"),
                (3, "meeting_point"),
            ];
            for (slot, name) in slots {
                match b.poi(slot, dim) {
                    Some(p) => {
                        memories.push(format!("{name}: {} {} {}", p[0], p[1], p[2]));
                        pois.push(block_pos(p));
                    }
                    None => memories.push(format!("{name}: -")),
                }
            }
            if let Some(p) = b.poi(magnetite_entity::mob::brain::POTENTIAL_JOB_SITE, dim) {
                memories.push(format!("potential_job_site: {} {} {}", p[0], p[1], p[2]));
                potential.push(block_pos(p));
            }
            let held: Vec<String> = b
                .inventory
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let name = magnetite_data::registries::ITEM
                        .name(s.item as u32)
                        .unwrap_or("minecraft:air");
                    format!(
                        "{} {}",
                        s.count,
                        name.strip_prefix("minecraft:").unwrap_or(name)
                    )
                })
                .collect();
            if !held.is_empty() {
                inventory = format!("[{}]", held.join(", "));
            }
        }
        memories.sort();
        Some(DebugValue::Brains(Box::new(DebugBrainDump {
            name: entity_name(e.uuid),
            profession,
            xp,
            health: m.health,
            max_health: m.max_health,
            inventory,
            wants_golem: false,
            anger_level: if warden.is_some() { 0 } else { -1 },
            activities,
            behaviors: Vec::new(),
            memories,
            gossips: Vec::new(),
            pois,
            potential_pois: potential,
        })))
    }

    // Like Entity debugBlockIntersection, the blocks an entity box touches after it moved.
    fn debug_intersections(&self, view: &View, seen: &mut Seen, e: &crate::game::GameEntity) {
        let now = [e.pos.x, e.pos.y, e.pos.z];
        let last = seen.moved.insert(e.id, now);
        if last.is_none_or(|l| l == now) {
            return;
        }
        let half = f64::from(e.kind.width) / 2.0 - 1.0e-5;
        let height = f64::from(e.kind.height) - 2.0e-5;
        let lo = [
            (now[0] - half).floor() as i32,
            (now[1] + 1.0e-5).floor() as i32,
            (now[2] - half).floor() as i32,
        ];
        let hi = [
            (now[0] + half).floor() as i32,
            (now[1] + 1.0e-5 + height).floor() as i32,
            (now[2] + half).floor() as i32,
        ];
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let pos = [x, y, z];
                    if !view.has_chunk(chunk_of(pos)) {
                        continue;
                    }
                    let state = self.bs(pos);
                    let fluid = magnetite_data::blocks::fluid(state);
                    let kind = if fluid != magnetite_data::blocks::Fluid::None {
                        1
                    } else if magnetite_block::state::name(state).ends_with("air") {
                        2
                    } else {
                        0
                    };
                    // A temporary value that the client lets expire, so it always goes out.
                    seen.blocks.remove(&(pos, ENTITY_BLOCK_INTERSECTIONS));
                    send_block(
                        view,
                        seen,
                        pos,
                        ENTITY_BLOCK_INTERSECTIONS,
                        Some(DebugValue::EntityBlockIntersections(kind)),
                    );
                    seen.blocks.remove(&(pos, ENTITY_BLOCK_INTERSECTIONS));
                }
            }
        }
    }
}

fn poi_value(r: &crate::poi::PoiRecord) -> DebugValue {
    DebugValue::Pois(DebugPoiInfo {
        pos: block_pos(r.pos),
        poi_type: magnetite_data::registries::POINT_OF_INTEREST_TYPE
            .id(&r.kind.name)
            .map_or(0, |i| i as i32),
        free_ticket_count: r.free_tickets,
    })
}

// Like DebugPathInfo, the nodes walked so far closed, the rest open, the end as the target.
fn path_value(
    e: &crate::game::GameEntity,
    (path, next): (&[[i32; 3]], usize),
    stuck_countdown: i32,
) -> Option<DebugValue> {
    let end = *path.last()?;
    let mut walked = 0.0f32;
    let mut last = path[0];
    let nodes: Vec<DebugPathNode> = path
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = (0..3)
                .map(|k| ((p[k] - last[k]) as f32).powi(2))
                .sum::<f32>()
                .sqrt();
            walked += d;
            last = *p;
            DebugPathNode {
                x: p[0],
                y: p[1],
                z: p[2],
                walked_distance: walked,
                cost_malus: 0.0,
                closed: i < next,
                path_type: 2,
                f: walked,
            }
        })
        .collect();
    let target = nodes.last().cloned()?;
    let width = e.kind.width;
    let max_node_distance = if width > 0.75 {
        width / 2.0
    } else {
        0.75 - width / 2.0
    };
    Some(DebugValue::EntityPaths(Box::new(DebugPathInfo {
        reached: next >= path.len(),
        next_node_index: next as i32,
        target: block_pos(end),
        nodes,
        search: DebugPathSearch {
            open_set: Vec::new(),
            closed_set: Vec::new(),
            targets: vec![target],
        },
        max_node_distance,
        stuck_countdown,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_java_util_random() {
        // A java.util.Random seeded with 42 gives 0 and then 3 for a bound of ten.
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(10), 0);
        assert_eq!(r.next_int(10), 3);
        assert_eq!(bit(14), 1 << 14);
        assert_eq!(bit(40), 0);
    }
}

#[cfg(test)]
#[path = "debug_tracking_tests.rs"]
mod tracking_tests;
