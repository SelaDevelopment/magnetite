// Advancements, triggers at gameplay hooks, progress files, rewards and client updates.

mod checks;
mod facts;
#[cfg(test)]
mod flush_tests;
mod hits;
mod hooks;
mod index;
#[cfg(test)]
mod judge_tests;
mod looking;
mod pred;
#[cfg(test)]
mod trigger_tests;
mod watch;

pub(crate) use facts::{Arg, DmgF, EntF, Event, ItemF, LocF};
pub(crate) use hits::{hit_counts, hit_interaction};
pub(crate) use pred::{entity_from, location_at};
pub(crate) use watch::{entered, menu_opened, reborn, watch};

use crate::game::{Game, GameEntity};
use magnetite_command::advancement::{self as adv, Progress, Registry};
use magnetite_lattice::pool;
use magnetite_protocol::packets::play::{SelectAdvancementsTab, UpdateAdvancements};
use magnetite_protocol::types::advancement::{
    AdvancementData, AdvancementHolder, AdvancementProgress, DisplayInfo, PositionedAdvancement,
};
use magnetite_protocol::types::recipe::SlotStackTemplate;
use magnetite_text::Component;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// A player, its judged events and the criteria they earn.
type Judged = (i32, Vec<Event>, Vec<(String, String)>);

// Ticks a player waits for the login to read the saved progress.
const LONGEST_WAIT: u32 = 100;

// A prepared player.
type Taken = (i32, bool, Option<(i32, Vec<Event>)>);

// Players with events from which judging moves to the workers.
const PARALLEL_JUDGES: usize = 8;

// Judging of one player that takes longer is logged at debug level with its triggers.
const SLOW_JUDGE: std::time::Duration = std::time::Duration::from_millis(5);

fn slow_judge_note(started: std::time::Instant, judged: &Judged) {
    let spent = started.elapsed();
    if spent < SLOW_JUDGE || !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for ev in &judged.1 {
        match counts.iter_mut().find(|c| c.0 == ev.trigger) {
            Some(c) => c.1 += 1,
            None => counts.push((ev.trigger, 1)),
        }
    }
    let list: Vec<String> = counts.iter().map(|(t, n)| format!("{t} x{n}")).collect();
    tracing::debug!(
        "slow advancement judge {:.1} ms for player {}, {} hits, {}",
        spent.as_secs_f64() * 1000.0,
        judged.0,
        judged.2.len(),
        list.join(", ")
    );
}

impl PlayerAdv {
    /// Leaves a change of one inventory slot out of the inventory trigger.
    pub(crate) fn skip_slot(&mut self, slot: usize, now: &magnetite_protocol::types::ItemStack) {
        if let Some(last) = self.seen_slots.as_mut().and_then(|l| l.get_mut(slot)) {
            last.clone_from(now);
        }
    }

    /// Where the player entered the nether and where an explosion hit it.
    pub(crate) fn saved_places(&self) -> [Option<[f64; 3]>; 2] {
        [self.nether_start, self.explosion.map(|x| x.0)]
    }

    /// Takes over the places of an earlier session.
    pub(crate) fn load_places(&mut self, [nether, explosion]: [Option<[f64; 3]>; 2]) {
        self.nether_start = nether;
        self.explosion = explosion.map(|at| (at, None));
    }
}

const RIDE_IN_LAVA: &str = "minecraft:ride_entity_in_lava";
const LEVITATION: &str = "minecraft:levitation";

/// Advancement state of one player.
#[derive(Default)]
pub(crate) struct PlayerAdv {
    loaded: bool,
    ver: u64,
    progress: Progress,
    listen: HashSet<String, magnetite_entity::IdBuild>,
    // Triggers that need a look every tick.
    rides_lava: bool,
    levitates: bool,
    visible: HashSet<String>,
    changed: BTreeSet<String>,
    roots: BTreeSet<String>,
    first: bool,
    pending: Vec<Event>,
    // The inventory as the trigger saw it last while somebody waits for it.
    seen_slots: Option<Vec<magnetite_protocol::types::ItemStack>>,
    waited: u32,
    listen_dirty: bool,
    dirty: bool,
    tab: Option<String>,
    nether_start: Option<[f64; 3]>,
    lev: Option<([f64; 3], u64)>,
    fall_start: Option<[f64; 3]>,
    fell: f64,
    explosion: Option<([f64; 3], Option<i32>)>,
    lava_start: Option<[f64; 3]>,
}

impl PlayerAdv {
    fn rebuild_listen(&mut self, reg: &Registry) {
        self.listen.clear();
        for (trigger, list) in &reg.by_trigger {
            let live = list.iter().any(|(a, c)| {
                reg.map
                    .get(a)
                    .is_some_and(|adv| !self.progress.has(a, c) && !self.progress.is_done(adv))
            });
            if live {
                self.listen.insert(trigger.clone());
            }
        }
        self.rides_lava = self.listen.contains(RIDE_IN_LAVA);
        self.levitates = self.listen.contains(LEVITATION);
    }
}

/// Whether a player finished an advancement or one criterion of it.
pub(crate) fn earned(e: &GameEntity, a: &adv::Advancement, criterion: Option<&str>) -> bool {
    e.player().is_some_and(|p| match criterion {
        Some(c) => p.adv.progress.has(&a.id, c),
        None => p.adv.progress.is_done(a),
    })
}

/// Writes the progress of one advancement for plugins.
pub(crate) fn progress_of(
    e: &GameEntity,
    id: &str,
    w: &mut magnetite_jvm::wire::WireWriter,
) -> Result<(), i32> {
    let p = e.player().ok_or(-1)?;
    if !p.adv.loaded {
        return Err(-2);
    }
    let reg = adv::registry();
    let a = reg.map.get(id).ok_or(-1)?;
    let got = p.adv.progress.done.get(id);
    w.int(i32::from(p.adv.progress.is_done(a)));
    let awarded: Vec<(&String, &i64)> = got.map(|m| m.iter().collect()).unwrap_or_default();
    w.int(awarded.len() as i32);
    for (name, at) in awarded {
        w.str(name).long(*at);
    }
    let left: Vec<&str> = a
        .criteria
        .iter()
        .map(|c| c.name.as_str())
        .filter(|c| !got.is_some_and(|m| m.contains_key(*c)))
        .collect();
    w.int(left.len() as i32);
    for name in left {
        w.str(name);
    }
    Ok(())
}

/// Whether any unfinished advancement of the player waits for a trigger.
pub(crate) fn listens(e: &GameEntity, trigger: &str) -> bool {
    e.player().is_some_and(|p| p.adv.listen.contains(trigger))
}

/// Counts the way of a player from one world to another.
pub(crate) fn changed_dimension(e: &mut GameEntity, (from, to): (u8, u8)) {
    let name = |dim| Arg::Str(crate::dimension::name(dim).to_owned());
    fire(e, "minecraft:changed_dimension", || {
        vec![("to", name(to)), ("from", name(from))]
    });
}

/// Counts the way home after the credits whatever world it leads to.
pub(crate) fn won(e: &mut GameEntity) {
    use magnetite_data::dims::{END, OVERWORLD};
    if let Some(p) = e.player_mut() {
        p.adv.nether_start = None;
    }
    watch::reborn(e);
    changed_dimension(e, (END, OVERWORLD));
}

/// Tracks the way into the nether and fires nether_travel on the way back.
pub(crate) fn nether_travel(e: &mut GameEntity, (from, to): (u8, u8), root: [f64; 3]) {
    use magnetite_data::dims::{NETHER, OVERWORLD};
    let Some(p) = e.player_mut() else { return };
    if (from, to) == (OVERWORLD, NETHER) {
        p.adv.nether_start = Some(root);
    } else if to != NETHER
        && let Some(start) = p.adv.nether_start.take()
        && (from, to) == (NETHER, OVERWORLD)
    {
        fire(e, "minecraft:nether_travel", || {
            vec![("start_position", Arg::Pos(start))]
        });
    }
}

/// Remembers where an explosion hit a player for fall_after_explosion.
pub(crate) fn explosion_hit(e: &mut GameEntity, cause: Option<i32>) {
    let pos = [e.pos.x, e.pos.y, e.pos.z];
    if let Some(p) = e.player_mut() {
        p.adv.explosion = Some((pos, cause));
    }
}

/// Follows falls for fall_from_height and fall_after_explosion.
pub(crate) fn track_fall(e: &mut GameEntity) {
    let pos = e.pos.to_array();
    let fell = e.fall_distance;
    // Lava only slows a fall down.
    let slowed = e.in_lava;
    let alive = !crate::survival::is_dead(e);
    let Some(p) = e.player_mut() else { return };
    let before = std::mem::replace(&mut p.adv.fell, fell);
    let ended = fell <= 0.0 || fell < before && !slowed;
    let landed = p.adv.fall_start.take_if(|_| ended);
    let begins = fell > 0.0 && p.adv.fall_start.is_none();
    let mut blast = None;
    if begins {
        p.adv.fall_start = Some(pos);
        blast = p.adv.explosion.take().filter(|(at, _)| at[1] <= pos[1]);
    }
    if let Some(start) = landed.filter(|_| alive) {
        fire(e, "minecraft:fall_from_height", || {
            vec![("start_position", Arg::Pos(start))]
        });
    }
    if let Some((at, cause)) = blast {
        fire(e, "minecraft:fall_after_explosion", || {
            let cause = cause.map(|c| ("cause", Arg::EntId(c)));
            let start = ("start_position", Arg::Pos(at));
            std::iter::once(start).chain(cause).collect()
        });
    }
}

/// Counts an effect change of a player with the entity behind it.
pub(crate) fn effect_changed(e: &mut GameEntity, source: Option<i32>) {
    fire(e, "minecraft:effects_changed", || {
        let by = source.map(|id| ("source", Arg::EntId(id)));
        by.into_iter().collect()
    });
}

/// Remembers where a player began to levitate or forgets it without a tick.
pub(crate) fn levitates(e: &mut GameEntity, since: Option<u64>) {
    let pos = e.pos.to_array();
    if let Some(p) = e.player_mut() {
        p.adv.lev = since.map(|tick| (pos, tick));
    }
}

/// Queues an event of a player for the main window.
pub(crate) fn push(e: &mut GameEntity, ev: Event) {
    if let Some(p) = e.player_mut() {
        p.adv.pending.push(ev);
    }
}

/// Queues an event through the player state when it waits for the trigger.
pub(crate) fn fire_sim(
    sim: &mut crate::game::PlayerSim,
    trigger: &'static str,
    args: impl FnOnce() -> Vec<(&'static str, Arg)>,
) {
    if sim.adv.listen.contains(trigger) {
        sim.adv.pending.push(Event {
            trigger,
            args: args(),
        });
    }
}

/// Queues an event when the player waits for its trigger.
pub(crate) fn fire(
    e: &mut GameEntity,
    trigger: &'static str,
    args: impl FnOnce() -> Vec<(&'static str, Arg)>,
) {
    if listens(e, trigger) {
        let args = args();
        push(e, Event { trigger, args });
    }
}

fn file(root: &Path, uuid: uuid::Uuid) -> PathBuf {
    root.join(format!("players/advancements/{uuid}.json"))
}

/// Writes the progress file of a player.
pub(crate) fn save(root: &Path, e: &GameEntity) {
    let Some(p) = e.player() else { return };
    if !p.adv.loaded {
        return;
    }
    let reg = adv::registry();
    let path = file(root, e.uuid);
    if p.adv.progress.done.is_empty() && !crate::textsave::exists(&path) {
        return;
    }
    let json = p
        .adv
        .progress
        .to_json(&reg, i64::from(magnetite_data::version::DATA_VERSION));
    // The write runs on a background thread.
    crate::textsave::write(
        path,
        serde_json::to_string_pretty(&json).unwrap_or_default(),
    );
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Handles the advancement screen packets.
pub(crate) fn packet(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>, body: &[u8]) {
    use magnetite_protocol::Decode;
    use magnetite_protocol::packets::play::SeenAdvancements;
    let Ok(p) = SeenAdvancements::decode(&mut &body[..]) else {
        return;
    };
    let reg = adv::registry();
    let Some(sim) = ctx.player.player_mut() else {
        return;
    };
    let want = match p {
        SeenAdvancements::OpenedTab(t) => reg
            .map
            .get(&t)
            .filter(|a| a.parent.is_none() && a.display.is_some())
            .map(|a| a.id.clone()),
        SeenAdvancements::ClosedScreen => None,
    };
    if sim.adv.tab != want {
        sim.adv.tab.clone_from(&want);
        sim.link.send(&SelectAdvancementsTab { tab: want });
    }
}

fn icon(d: &adv::Display) -> SlotStackTemplate {
    let tag = magnetite_command::util::json_to_nbt(&d.icon_json);
    let stack = tag
        .as_compound()
        .and_then(magnetite_entity::item_from_nbt)
        .unwrap_or_default();
    SlotStackTemplate {
        item: stack.item,
        count: stack.count.max(1),
        components: stack.components,
    }
}

// Roots of trees with an advancement that is done without any progress.
fn vacuous_roots(reg: &Registry) -> Arc<HashSet<String>> {
    type Cache = std::sync::Mutex<(u64, Arc<HashSet<String>>)>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new((u64::MAX, Arc::default())));
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    let ver = adv::generation();
    if c.0 != ver {
        let none = Progress::default();
        let roots = reg
            .map
            .values()
            .filter(|a| none.is_done(a))
            .map(|a| reg.root_of(&a.id))
            .collect();
        *c = (ver, Arc::new(roots));
    }
    c.1.clone()
}

// Roots of the trees with something done.
fn lively_roots(progress: &Progress, reg: &Registry) -> Option<HashSet<String>> {
    if progress.done.len() > 64 {
        return None;
    }
    let mut roots: HashSet<String> = progress
        .done
        .keys()
        .filter(|n| reg.map.get(*n).is_some_and(|a| progress.is_done(a)))
        .map(|n| reg.root_of(n))
        .collect();
    roots.extend(vacuous_roots(reg).iter().cloned());
    Some(roots)
}

// Advancement as the client wants it.
fn positioned(id: &str, reg: &Registry) -> Option<PositionedAdvancement> {
    type Cache = std::sync::Mutex<(
        u64,
        std::collections::HashMap<String, PositionedAdvancement>,
    )>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    let ver = adv::generation();
    if c.0 != ver {
        c.0 = ver;
        c.1.clear();
    }
    if let Some(p) = c.1.get(id) {
        return Some(p.clone());
    }
    let a = reg.map.get(id)?;
    let (x, y) = reg.positions.get(id).copied().unwrap_or((0.0, 0.0));
    let p = PositionedAdvancement {
        advancement: AdvancementHolder {
            id: id.to_owned(),
            value: data_of(a, reg),
        },
        x,
        y,
    };
    c.1.insert(id.to_owned(), p.clone());
    Some(p)
}

fn data_of(a: &adv::Advancement, reg: &Registry) -> AdvancementData {
    AdvancementData {
        parent: a.parent.clone().filter(|p| reg.map.contains_key(p)),
        display: a.display.as_ref().map(|d| DisplayInfo {
            title: d.title.clone(),
            description: d.description.clone(),
            icon: icon(d),
            frame: d.frame,
            background: d.background.clone(),
            show_toast: d.show_toast,
            hidden: d.hidden,
        }),
        requirements: a.requirements.clone(),
        sends_telemetry_event: a.telemetry,
    }
}

// A loaded chunk of a world.
fn chunk_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<&magnetite_world::Chunk> {
    let (chunks, _) = game.peek_world_gen(world)?;
    let cell = chunks.get(&magnetite_world::ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
    // Safe because judging only reads while no stage holds chunks.
    Some(unsafe { cell.get() })
}

/// Block state at a position of a world.
pub(crate) fn block_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<u32> {
    let chunk = chunk_in(game, world, pos)?;
    Some(chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize))
}

/// Biome id at a position of a world.
pub(crate) fn biome_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<String> {
    let (chunks, _) = game.peek_world_gen(world)?;
    crate::world_tick::biome_at(chunks, pos).map(|b| b.name.clone())
}

/// Structure starts a chunk holds references to.
pub(crate) fn referenced_starts(game: &Game, world: u8, pos: [i32; 3]) -> StartList {
    use magnetite_worldgen::structure::StructureGenerator;
    let Some((_, Some(cg))) = game.peek_world_gen(world) else {
        return Vec::new();
    };
    let Some(chunk) = chunk_in(game, world, pos) else {
        return Vec::new();
    };
    let sg = StructureGenerator::new(cg.generator());
    starts_referenced(chunk, |at| sg.cached_starts(at))
}

type StartList = Vec<Arc<magnetite_worldgen::structure::StructureStart>>;

// The starts a chunk saved references to.
fn starts_referenced(
    chunk: &magnetite_world::Chunk,
    starts_of: impl Fn(magnetite_world::ChunkPos) -> Arc<StartList>,
) -> StartList {
    use magnetite_nbt::Tag;
    let Some(Tag::Compound(refs)) = chunk.meta.structures.get("References") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (id, list) in refs {
        let Tag::LongArray(list) = list else {
            continue;
        };
        for &packed in list {
            let at = magnetite_world::ChunkPos::new(packed as i32, (packed >> 32) as i32);
            let starts = starts_of(at);
            out.extend(
                starts
                    .iter()
                    .filter(|s| full_id(&s.structure) == *id)
                    .cloned(),
            );
        }
    }
    out
}

fn full_id(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// Whether a structure id predicate holds at a block position among the starts reaching it.
pub(crate) fn structure_in(
    starts: &[Arc<magnetite_worldgen::structure::StructureStart>],
    want: &serde_json::Value,
    pos: [i32; 3],
) -> bool {
    let ids: Vec<String> = match want {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    starts.iter().any(|s| {
        let name = if s.structure.contains(':') {
            s.structure.clone()
        } else {
            format!("minecraft:{}", s.structure)
        };
        let named = ids.iter().any(|i| match i.strip_prefix('#') {
            Some(t) => magnetite_command::cond::in_tag("worldgen/structure", t, &name),
            None => *i == name || format!("minecraft:{i}") == name,
        });
        named
            && s.pieces
                .iter()
                .any(|p| p.bbox.is_inside(pos[0], pos[1], pos[2]))
    })
}

/// Criteria conditions of one registry.
struct Compiled {
    ver: u64,
    reg: std::sync::Weak<Registry>,
    by_trigger: HashMap<String, index::Table>,
}

// The compiled criteria of the current registry.
fn compiled(reg: &Arc<Registry>) -> Arc<Compiled> {
    static TABLE: std::sync::Mutex<Option<Arc<Compiled>>> = std::sync::Mutex::new(None);
    let ver = adv::generation();
    let mut t = TABLE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = t.as_ref()
        && c.ver == ver
        && std::ptr::eq(c.reg.as_ptr(), Arc::as_ptr(reg))
    {
        return c.clone();
    }
    let by_trigger = reg
        .by_trigger
        .iter()
        .map(|(trigger, list)| {
            let preds = list
                .iter()
                .map(|(a_id, crit)| {
                    let a = reg.map.get(a_id)?;
                    let c = a.criteria.iter().find(|c| &c.name == crit)?;
                    Some(pred::TriggerP::of(trigger, &c.conditions))
                })
                .collect();
            (trigger.clone(), index::Table::new(preds))
        })
        .collect();
    let c = Arc::new(Compiled {
        ver,
        reg: Arc::downgrade(reg),
        by_trigger,
    });
    *t = Some(c.clone());
    c
}

impl Game {
    fn adv_peek(&self, id: i32) -> Option<&GameEntity> {
        // Safe because this runs in the main window while no stage touches entities.
        unsafe { self.entities.get_shared(id) }
    }

    pub(super) fn adv_state(&mut self, id: i32) -> Option<&mut PlayerAdv> {
        self.entities
            .get_mut(id)
            .and_then(|e| e.player_mut())
            .map(|p| &mut p.adv)
    }

    /// Runs advancements for every online player once per tick.
    pub(crate) fn advancements_tick(&mut self) {
        let reg = adv::registry();
        let ids: Vec<i32> = self.views.keys().copied().collect();
        let mut work = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(busy) = self.adv_prepare(id, &reg) {
                work.push((id, busy, self.adv_take_events(id)));
            }
        }
        let mut c = crate::tick_detail::Clock::start();
        let judged = self.adv_judge_all(work, &reg);
        c.lap(crate::tick_detail::Part::AdvJudge);
        for (id, busy, judged) in judged {
            self.adv_finish(id, busy, judged, &reg);
        }
        c.lap(crate::tick_detail::Part::AdvFlush);
    }

    // Judges the taken events of every player. Judging only reads the world.
    fn adv_judge_all(
        &self,
        work: Vec<Taken>,
        reg: &Arc<Registry>,
    ) -> Vec<(i32, bool, Option<Judged>)> {
        let judge = |(id, busy, events): Taken| {
            let judged = events.map(|(id, events)| {
                let started = std::time::Instant::now();
                let judged = self.adv_judge(id, events, reg);
                slow_judge_note(started, &judged);
                judged
            });
            (id, busy, judged)
        };
        if work.iter().filter(|w| w.2.is_some()).count() < PARALLEL_JUDGES {
            return work.into_iter().map(judge).collect();
        }
        self.lattice
            .pool()
            .install(|| pool::filter_map_vec(work, 1, |w| Some(judge(w))))
    }

    fn adv_player(&mut self, id: i32, reg: &Arc<Registry>) {
        let Some(busy) = self.adv_prepare(id, reg) else {
            return;
        };
        let mut c = crate::tick_detail::Clock::start();
        let judged = self
            .adv_take_events(id)
            .map(|(id, events)| self.adv_judge(id, events, reg));
        c.lap(crate::tick_detail::Part::AdvJudge);
        self.adv_finish(id, busy, judged, reg);
        c.lap(crate::tick_detail::Part::AdvFlush);
    }

    // The events a player queued.
    fn adv_take_events(&mut self, id: i32) -> Option<(i32, Vec<Event>)> {
        let a = self.adv_state(id)?;
        (!a.pending.is_empty()).then(|| (id, std::mem::take(&mut a.pending)))
    }

    // Earns the judged criteria of a player and sends its progress when anything changed.
    fn adv_finish(&mut self, id: i32, busy: bool, judged: Option<Judged>, reg: &Arc<Registry>) {
        let judged_now = judged.is_some();
        if let Some((_, _events, hits)) = judged {
            #[cfg(test)]
            judge_tests::shadow(self, id, reg, &_events, &hits);
            for (a_id, crit) in hits {
                self.adv_award_inner(id, &a_id, Some(&crit));
            }
        }
        if busy || judged_now {
            self.adv_flush(id, reg);
        }
    }

    // Judges queued events.
    fn adv_judge(&self, id: i32, mut events: Vec<Event>, reg: &Arc<Registry>) -> Judged {
        for ev in &mut events {
            self.adv_resolve(ev);
        }
        let hits = self.adv_hits(id, reg, &events);
        (id, events, hits)
    }

    // The per tick work of a player before judging. True when progress must go out without events.
    fn adv_prepare(&mut self, id: i32, reg: &Arc<Registry>) -> Option<bool> {
        let ver = adv::generation();
        let st = self.adv_state(id)?;
        if (!st.loaded || st.ver != ver) && !self.adv_load(id, reg, ver) {
            return None;
        }
        let st = self.adv_state(id)?;
        if st.listen_dirty {
            st.listen_dirty = false;
            st.rebuild_listen(reg);
        }
        if st.rides_lava {
            let e = self.entities.get(id)?;
            let pos = e.pos.to_array();
            let in_lava = e
                .vehicle
                .and_then(|v| self.entities.get(v))
                .is_some_and(|v| v.in_lava);
            if let Some(st) = self.adv_state(id) {
                match (in_lava, st.lava_start) {
                    (true, None) => st.lava_start = Some(pos),
                    (true, Some(start)) => st.pending.push(Event {
                        trigger: RIDE_IN_LAVA,
                        args: vec![("start_position", Arg::Pos(start))],
                    }),
                    (false, _) => st.lava_start = None,
                }
            }
        }
        let tick = self.tick;
        let st = self.adv_state(id)?;
        if let Some((start, from)) = st.lev
            && st.levitates
        {
            st.pending.push(Event {
                trigger: LEVITATION,
                args: vec![
                    ("start_position", Arg::Pos(start)),
                    ("duration", Arg::Num(tick.saturating_sub(from) as f64)),
                ],
            });
        }
        Some(st.first || !st.roots.is_empty() || !st.changed.is_empty())
    }

    // Loads the progress of a player.
    fn adv_load(&mut self, id: i32, reg: &Arc<Registry>, ver: u64) -> bool {
        let Some(uuid) = self.adv_peek(id).map(|e| e.uuid) else {
            return false;
        };
        let was_loaded = self.adv_state(id).is_some_and(|a| a.loaded);
        let mut json: Option<serde_json::Value> = None;
        if !was_loaded {
            match self.store.prefetch.take_adv(uuid) {
                Some(v) => json = v,
                None => {
                    // The login read ahead normally finished long ago.
                    let Some(a) = self.adv_state(id) else {
                        return false;
                    };
                    a.waited += 1;
                    if a.waited < LONGEST_WAIT {
                        return false;
                    }
                    self.store.prefetch.forget_adv(uuid);
                    json = crate::textsave::read_json(&file(&self.store.root, uuid));
                }
            }
        }
        let Some(a) = self.adv_state(id) else {
            return false;
        };
        if let Some(v) = &json {
            a.progress = Progress::from_json(reg, v);
        } else if was_loaded {
            // Keep what is earned and drop what no longer exists.
            let kept = a
                .progress
                .to_json(reg, i64::from(magnetite_data::version::DATA_VERSION));
            a.progress = Progress::from_json(reg, &kept);
        } else {
            a.progress = Progress::default();
        }
        a.loaded = true;
        a.ver = ver;
        a.first = true;
        a.seen_slots = Some(Vec::new());
        a.visible.clear();
        a.changed = a.progress.done.keys().cloned().collect();
        a.roots = reg.roots.iter().cloned().collect();
        a.rebuild_listen(reg);
        // Advancements without criteria are earned at once.
        for a_id in reg.auto.clone() {
            self.adv_award_inner(id, &a_id, None);
        }
        true
    }

    // Looks up the entities an event only named by id.
    fn adv_resolve(&self, ev: &mut Event) {
        let ent = |id: i32| self.adv_peek(id).map(EntF::of);
        for (_, a) in &mut ev.args {
            match a {
                Arg::EntId(id) => {
                    *a = Arg::Ents(ent(*id).into_iter().collect());
                }
                Arg::Player(uuid) => {
                    let same = |id: i32| self.adv_peek(id).filter(|e| e.uuid == *uuid);
                    let player = self.views.keys().find_map(|id| same(*id));
                    let found = player.or_else(|| self.entities.ids().into_iter().find_map(same));
                    *a = Arg::Ents(found.map(EntF::of).into_iter().collect());
                }
                Arg::EntIds(ids) => {
                    *a = Arg::Ents(ids.iter().filter_map(|i| ent(*i)).collect());
                }
                Arg::Dmg(d) => {
                    d.source_f = d.source_f.take().or_else(|| d.source.and_then(ent));
                    d.direct_f = d.direct_f.take().or_else(|| d.direct.and_then(ent));
                }
                _ => {}
            }
        }
    }

    /// Queues an event of a player from the commit phase.
    pub(crate) fn adv_trigger(
        &mut self,
        player: i32,
        trigger: &'static str,
        args: Vec<(&'static str, magnetite_entity::TArg)>,
    ) {
        self.adv_raise(player, trigger, || {
            args.into_iter().map(|(k, a)| (k, Arg::from_t(a))).collect()
        });
    }

    /// Queues an event of a player that waits for it with entities as they are now.
    pub(crate) fn adv_raise(
        &mut self,
        player: i32,
        trigger: &'static str,
        args: impl FnOnce() -> Vec<(&'static str, Arg)>,
    ) {
        if !self
            .entities
            .get(player)
            .is_some_and(|e| listens(e, trigger))
        {
            return;
        }
        let mut event = Event {
            trigger,
            args: args(),
        };
        self.adv_resolve(&mut event);
        if let Some(e) = self.entities.get_mut(player) {
            push(e, event);
        }
    }

    // The criteria the events earn in award order.
    fn adv_hits(&self, id: i32, reg: &Arc<Registry>, events: &[Event]) -> Vec<(String, String)> {
        let table = compiled(reg);
        let Some(e) = self.adv_peek(id) else {
            return Vec::new();
        };
        let Some(p) = e.player() else {
            return Vec::new();
        };
        let dim = crate::dimension::name(e.dim);
        let cx = pred::Cx::new(self, e, dim);
        let mut hits: Vec<(String, String)> = Vec::new();
        for ev in events {
            let (Some(list), Some(t)) = (
                reg.by_trigger.get(ev.trigger),
                table.by_trigger.get(ev.trigger),
            ) else {
                continue;
            };
            let mut judge = |i: usize| {
                let ((a_id, crit), pred) = (&list[i], &t.preds[i]);
                // Conditions only read the world.
                if p.adv.progress.has(a_id, crit)
                    || !pred.as_ref().is_some_and(|c| c.matches(&cx, ev))
                {
                    return;
                }
                let Some(a) = reg.map.get(a_id) else { return };
                if !p.adv.progress.is_done(a) && !hits.iter().any(|(x, y)| x == a_id && y == crit) {
                    hits.push((a_id.clone(), crit.clone()));
                }
            };
            match t.candidates(&cx, ev) {
                Some(picked) => picked.into_iter().for_each(|i| judge(i as usize)),
                None => (0..list.len().min(t.preds.len())).for_each(judge),
            }
        }
        hits
    }

    // Earns a criterion or every remaining one.
    fn adv_award_inner(&mut self, id: i32, adv_id: &str, crit: Option<&str>) -> bool {
        let reg = adv::registry();
        let Some(a) = reg.map.get(adv_id) else {
            return false;
        };
        let mut changed = false;
        let crits: Vec<&str> = match crit {
            Some(c) => vec![c],
            None if a.criteria.is_empty() => vec![""],
            None => a.criteria.iter().map(|c| c.name.as_str()).collect(),
        };
        for c in crits {
            let Some(st) = self.adv_state(id) else {
                return changed;
            };
            let was_done = st.progress.is_done(a);
            if !st.progress.grant(a, c, now_ms()) {
                continue;
            }
            // Plugins may refuse the criterion.
            let refused = !c.is_empty() && crate::player_events::advancement_grant(id, adv_id, c);
            // A listener may change this very state.
            let Some(st) = self.adv_state(id) else {
                return changed;
            };
            if refused {
                st.progress.revoke(a, c);
                continue;
            }
            changed = true;
            st.dirty = true;
            st.changed.insert(adv_id.to_owned());
            st.listen_dirty = true;
            if !was_done && st.progress.is_done(a) {
                st.roots.insert(reg.root_of(adv_id));
                self.adv_complete(id, a);
            }
        }
        changed
    }

    fn adv_revoke_inner(&mut self, id: i32, adv_id: &str, crit: Option<&str>) -> bool {
        let reg = adv::registry();
        let Some(a) = reg.map.get(adv_id) else {
            return false;
        };
        let Some(mut st) = self.adv_state(id) else {
            return false;
        };
        let was_done = st.progress.is_done(a);
        let mut changed = false;
        let crits: Vec<String> = match crit {
            Some(c) => vec![c.to_owned()],
            None => st
                .progress
                .done
                .get(adv_id)
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default(),
        };
        for c in crits {
            let before = st.progress.is_done(a);
            if !st.progress.revoke(a, &c) {
                continue;
            }
            let undone = before && !st.progress.is_done(a);
            // Plugins may keep the criterion.
            let kept = crate::player_events::advancement_revoke(id, adv_id, &c, undone);
            st = match self.adv_state(id) {
                Some(st) => st,
                None => return changed,
            };
            if kept {
                st.progress.grant(a, &c, now_ms());
                continue;
            }
            changed = true;
        }
        if !changed {
            return false;
        }
        st.dirty = true;
        st.changed.insert(adv_id.to_owned());
        st.listen_dirty = true;
        if was_done && !st.progress.is_done(a) {
            st.roots.insert(reg.root_of(adv_id));
        }
        true
    }

    // Rewards and the chat announcement of a finished advancement.
    fn adv_complete(&mut self, id: i32, a: &adv::Advancement) {
        let mut message = None;
        if a.display.as_ref().is_some_and(|d| d.announce_to_chat)
            && let Some(v) = self.views.get(&id)
        {
            let name = v.link.profile.name.clone();
            message = Some(magnetite_command::lang::tr(
                &format!("chat.type.advancement.{}", a.frame_name()),
                vec![Component::text(name), a.chat_name()],
            ));
        }
        if let Some(m) = crate::player_events::advancement(id, &a.id, message.as_ref()) {
            message = m;
        }
        let r = &a.rewards;
        if r.experience != 0 {
            let tick = self.tick;
            let mut fx = Vec::new();
            if let Some(e) = self.entities.get_mut(id) {
                crate::survival::xp::give_experience_points(e, r.experience, tick, &mut fx);
            }
            self.apply_effects(fx);
        }
        if !r.recipes.is_empty()
            && let Some(e) = self.entities.get_mut(id)
        {
            crate::containers::set_recipes(e, true, &r.recipes);
        }
        for table in &r.loot {
            self.adv_loot(id, table);
        }
        if let Some(f) = &r.function {
            self.run_command_silent(id, &format!("function {f}"));
        }
        let shown = self
            .world
            .cmd
            .rules
            .bool(magnetite_command::rules::id::SHOW_ADVANCEMENT_MESSAGES);
        if shown && let Some(msg) = message {
            for v in self.views.values() {
                v.link.send(&magnetite_protocol::packets::play::SystemChat {
                    message: msg.clone(),
                    overlay: false,
                });
            }
        }
    }

    fn adv_loot(&mut self, id: i32, table: &str) {
        let Some(pos) = self.adv_peek(id).map(|e| e.pos) else {
            return;
        };
        let path = format!(
            "loot_table/{}.json",
            table.strip_prefix("minecraft:").unwrap_or(table)
        );
        let ipos = [
            pos.x.floor() as i32,
            pos.y.floor() as i32,
            pos.z.floor() as i32,
        ];
        let stacks = self.with_level(|l| {
            magnetite_block::loot::roll_path(l, &path, 0, ipos, &Default::default())
        });
        for s in stacks {
            self.hand_over(id, s, false);
        }
    }

    // Sends visibility and progress changes to the client.
    fn adv_flush(&mut self, id: i32, reg: &Registry) {
        let Some(st) = self.adv_state(id) else { return };
        if !(st.first || !st.roots.is_empty() || !st.changed.is_empty()) {
            return;
        }
        let first = st.first;
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let roots = std::mem::take(&mut st.roots);
        // A tree with nothing done stays empty while nothing is shown.
        let lively = if st.visible.is_empty() {
            lively_roots(&st.progress, reg)
        } else {
            None
        };
        for root in roots {
            // Trees without display show only what is done and its parents.
            if reg.map.get(&root).is_some_and(|r| r.display.is_none()) {
                let mut shown: HashSet<String> = HashSet::new();
                for (n, _) in st.progress.done.iter() {
                    let done = reg.map.get(n).is_some_and(|a| st.progress.is_done(a));
                    if done && reg.root_of(n) == root {
                        shown.extend(reg.ancestors(n));
                    }
                }
                let current: Vec<String> = st
                    .visible
                    .iter()
                    .filter(|n| reg.root_of(n) == root)
                    .cloned()
                    .collect();
                for node in &shown {
                    if st.visible.insert(node.clone()) {
                        added.push(node.clone());
                        if st.progress.done.contains_key(node) {
                            st.changed.insert(node.clone());
                        }
                    }
                }
                for node in current {
                    if !shown.contains(&node) && st.visible.remove(&node) {
                        removed.push(node);
                    }
                }
                continue;
            }
            if lively.as_ref().is_some_and(|b| !b.contains(&root)) {
                continue;
            }
            let shown: HashSet<String> = {
                let progress = &st.progress;
                reg.visible(&root, &|i| {
                    reg.map.get(i).is_some_and(|a| progress.is_done(a))
                })
                .into_iter()
                .collect()
            };
            for node in reg.descendants(&root) {
                if shown.contains(&node) {
                    if st.visible.insert(node.clone()) {
                        added.push(node.clone());
                        if st.progress.done.contains_key(&node) {
                            st.changed.insert(node);
                        }
                    }
                } else if st.visible.remove(&node) {
                    removed.push(node);
                }
            }
        }
        let changed = std::mem::take(&mut st.changed);
        let mut progress = Vec::new();
        for c in changed {
            if !st.visible.contains(&c) {
                continue;
            }
            let Some(a) = reg.map.get(&c) else { continue };
            let got = st.progress.done.get(&c);
            let criteria = if a.criteria.is_empty() {
                vec![(String::new(), got.and_then(|m| m.get("")).copied())]
            } else {
                a.criteria
                    .iter()
                    .map(|x| (x.name.clone(), got.and_then(|m| m.get(&x.name)).copied()))
                    .collect()
            };
            progress.push((c, AdvancementProgress { criteria }));
        }
        st.first = false;
        if progress.is_empty() && added.is_empty() && removed.is_empty() && !first {
            return;
        }
        let packet = UpdateAdvancements {
            reset: first,
            added: added.iter().filter_map(|n| positioned(n, reg)).collect(),
            removed,
            progress,
            show_advancements: true,
        };
        if let Some(v) = self.views.get(&id) {
            v.link.send(&packet);
        }
    }

    /// Earns advancements for a player on behalf of a command.
    pub(crate) fn adv_award(&mut self, id: i32, adv_id: &str, crit: Option<&str>) -> bool {
        self.adv_ready(id);
        self.adv_award_inner(id, adv_id, crit)
    }

    /// Takes advancements from a player on behalf of a command.
    pub(crate) fn adv_revoke(&mut self, id: i32, adv_id: &str, crit: Option<&str>) -> bool {
        self.adv_ready(id);
        self.adv_revoke_inner(id, adv_id, crit)
    }

    // Makes sure the progress of a player is loaded before a command changes it.
    fn adv_ready(&mut self, id: i32) {
        let reg = adv::registry();
        let Some(a) = self.adv_state(id).filter(|a| !a.loaded) else {
            return;
        };
        // The change would be lost when the saved progress comes later.
        a.waited = LONGEST_WAIT;
        self.adv_player(id, &reg);
    }
}

#[cfg(test)]
mod structure_tests {
    use super::*;
    use magnetite_nbt::{Compound, Tag};
    use magnetite_world::ChunkPos;
    use magnetite_worldgen::structure::{BoundingBox, Piece, PieceData, StructureStart};

    fn start(structure: &str, chunk: ChunkPos, bbox: BoundingBox) -> Arc<StructureStart> {
        Arc::new(StructureStart {
            structure: structure.into(),
            index: 0,
            chunk,
            pieces: vec![Piece {
                kind: "test",
                bbox,
                orientation: None,
                gen_depth: 0,
                data: PieceData::None,
            }],
            bbox,
        })
    }

    #[test]
    fn only_referenced_starts_of_the_chunk_count() {
        let origin = ChunkPos::new(2, -3);
        let village = start(
            "village_plains",
            origin,
            BoundingBox::new(32, 60, -48, 40, 70, -40),
        );
        let shaft = start(
            "minecraft:mineshaft",
            origin,
            BoundingBox::new(32, 0, -48, 47, 40, -33),
        );
        let mut refs = Compound::new();
        let packed = (origin.x as u32 as u64 | (origin.z as u32 as u64) << 32) as i64;
        refs.insert(
            "minecraft:village_plains".into(),
            Tag::LongArray(vec![packed]),
        );
        let mut chunk = magnetite_world::Chunk::new(ChunkPos::new(2, -3), 0);
        chunk
            .meta
            .structures
            .insert("References".into(), Tag::Compound(refs));
        let asked = std::cell::Cell::new(0);
        let found = starts_referenced(&chunk, |at| {
            asked.set(asked.get() + 1);
            assert_eq!(at, origin);
            Arc::new(vec![village.clone(), shaft.clone()])
        });
        // The mineshaft begins in the same chunk but this chunk holds no reference to it.
        assert_eq!(asked.get(), 1);
        assert_eq!(found.len(), 1);
        let want = serde_json::json!("minecraft:village_plains");
        assert!(structure_in(&found, &want, [35, 65, -45]));
        assert!(!structure_in(&found, &want, [35, 20, -45]));
        let shaft_id = serde_json::json!("minecraft:mineshaft");
        assert!(!structure_in(&found, &shaft_id, [35, 20, -45]));
        // A chunk without references never asks for starts.
        let bare = magnetite_world::Chunk::new(ChunkPos::new(9, 9), 0);
        assert!(starts_referenced(&bare, |_| unreachable!()).is_empty());
    }
}
