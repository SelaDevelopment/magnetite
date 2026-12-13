// Advancements, triggers at gameplay hooks, progress files, rewards and client updates.

mod facts;
#[cfg(test)]
mod flush_tests;
mod hooks;
mod index;
#[cfg(test)]
mod judge_tests;
mod pred;
#[cfg(test)]
mod pred_oracle;

pub(crate) use facts::{Arg, DmgF, EntF, Event, ItemF, LocF};
pub(crate) use pred::{entity_from, location_at};

use crate::game::{Game, GameEntity};
use magnetite_command::advancement::{self as adv, Progress, Registry};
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

// A prepared player, whether its progress must go out, and its taken events.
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

/// Advancement state of one player.
#[derive(Default)]
pub(crate) struct PlayerAdv {
    loaded: bool,
    ver: u64,
    progress: Progress,
    listen: HashSet<String, magnetite_entity::IdBuild>,
    visible: HashSet<String>,
    changed: BTreeSet<String>,
    roots: BTreeSet<String>,
    first: bool,
    pending: Vec<Event>,
    last_inv: Vec<magnetite_protocol::types::ItemStack>,
    primed: bool,
    waited: u32,
    listen_dirty: bool,
    dirty: bool,
    tab: Option<String>,
    nether_start: Option<[f64; 3]>,
    lev: Option<([f64; 3], u64)>,
    fall_start: Option<[f64; 3]>,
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
    }
}

/// Writes the progress of one advancement for plugins, Err minus one if unknown or two if unloaded.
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

/// Fires the kill triggers of a player for a melee kill.
pub(crate) fn killed_by_player(p: &mut GameEntity, id: i32, victim: &GameEntity) {
    let blow = || DmgF {
        kind: "minecraft:player_attack".into(),
        source: Some(id),
        direct: Some(id),
        ..Default::default()
    };
    for trigger in [
        "minecraft:player_killed_entity",
        "minecraft:kill_mob_near_sculk_catalyst",
    ] {
        fire(p, trigger, || {
            vec![
                ("entity", Arg::Entity(EntF::of(victim))),
                ("killing_blow", Arg::Dmg(blow())),
            ]
        });
    }
}

/// Tracks the way into the nether and fires nether_travel on the way back.
pub(crate) fn nether_travel(e: &mut GameEntity, from: u8, to: u8, root: [f64; 3]) {
    let Some(p) = e.player_mut() else { return };
    if from == 0 && to == 1 {
        p.adv.nether_start = Some(root);
    } else if from == 1
        && to == 0
        && let Some(start) = p.adv.nether_start.take()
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

/// Forgets where a fall began, used for teleports.
pub(crate) fn fall_abort(e: &mut GameEntity) {
    if let Some(p) = e.player_mut() {
        p.adv.fall_start = None;
    }
}

/// Follows falls for fall_from_height and fall_after_explosion.
pub(crate) fn track_fall(e: &mut GameEntity) {
    let pos = [e.pos.x, e.pos.y, e.pos.z];
    let falling = e.fall_distance > 0.0;
    let alive = crate::survival::state(e).is_some_and(|s| s.health > 0.0);
    let Some(p) = e.player_mut() else { return };
    if falling && p.adv.fall_start.is_none() {
        p.adv.fall_start = Some(pos);
        if let Some((at, cause)) = p.adv.explosion.take()
            && at[1] <= pos[1]
        {
            fire(e, "minecraft:fall_after_explosion", || {
                let mut args = vec![("start_position", Arg::Pos(at))];
                if let Some(c) = cause {
                    args.push(("cause", Arg::EntId(c)));
                }
                args
            });
        }
    } else if !falling
        && let Some(start) = p.adv.fall_start.take()
        && alive
    {
        fire(e, "minecraft:fall_from_height", || {
            vec![("start_position", Arg::Pos(start))]
        });
    }
}

/// Notes an effect change of a player for effects_changed and levitation.
pub(crate) fn effect_changed(e: &mut GameEntity, name: &str, added: bool, tick: u64) {
    if name == "levitation" {
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        if let Some(p) = e.player_mut() {
            if !added {
                p.adv.lev = None;
            } else if p.adv.lev.is_none() {
                p.adv.lev = Some((pos, tick));
            }
        }
    }
    fire(e, "minecraft:effects_changed", Vec::new);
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
    // The write runs on a background thread, the tick only builds the text.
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

// Roots of trees with an advancement that is done without any progress, once per registry.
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

// Roots of the trees with something done, the only ones that can show anything.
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

// Advancement as the client wants it, built once per registry.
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

// A loaded chunk of a world, active or parked.
fn chunk_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<&magnetite_world::Chunk> {
    let (chunks, _) = game.peek_world_gen(world)?;
    let cell = chunks.get(&magnetite_world::ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
    // Safe because judging only reads while no stage holds chunks.
    Some(unsafe { cell.get() })
}

/// Block state at a position of a world, none when its chunk is not loaded.
pub(crate) fn block_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<u32> {
    let chunk = chunk_in(game, world, pos)?;
    Some(chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize))
}

/// Biome id at a position of a world, none when its chunk is not loaded.
pub(crate) fn biome_in(game: &Game, world: u8, pos: [i32; 3]) -> Option<String> {
    let (chunks, _) = game.peek_world_gen(world)?;
    crate::world_tick::biome_at(chunks, pos).map(|b| b.name.clone())
}

/// Structure starts a chunk holds references to, like vanilla, so a check never searches the area.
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

// The starts a chunk saved references to, each taken from the starts of the chunk it begins in.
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

// Whether a structure id predicate holds at a block position.
#[cfg(test)]
pub(crate) fn structure_at(game: &Game, want: &serde_json::Value, pos: [i32; 3]) -> bool {
    structure_in(&referenced_starts(game, game.dims.active, pos), want, pos)
}

/// Criteria conditions of one registry, compiled in the order of its trigger lists.
struct Compiled {
    ver: u64,
    reg: std::sync::Weak<Registry>,
    by_trigger: HashMap<String, index::Table>,
}

// The compiled criteria of the current registry, made again when it is replaced.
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
                    Some(pred::TriggerP::of(&c.conditions))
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

    // Judges the taken events of every player. Judging only reads the world, so workers share.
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
        use rayon::prelude::*;
        self.lattice
            .pool()
            .install(|| work.into_par_iter().map(judge).collect())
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

    // The events a player queued, taken for judging, none when there are none.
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

    // Judges queued events, the criteria they earn in award order.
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
        let tick = self.tick;
        let st = self.adv_state(id)?;
        if (!st.loaded || st.ver != ver) && !self.adv_load(id, reg, ver) {
            return None;
        }
        let st = self.adv_state(id)?;
        if st.listen_dirty {
            st.listen_dirty = false;
            st.rebuild_listen(reg);
        }
        // Players are staggered so the polled triggers do not all run in the same tick.
        let phase = (id as u64).wrapping_add(tick);
        let poll_inv = phase.is_multiple_of(5)
            && (st.listen.contains("minecraft:inventory_changed")
                || st.listen.contains("minecraft:item_durability_changed"));
        let poll_slow = phase.is_multiple_of(20)
            && (st.listen.contains("minecraft:tick") || st.listen.contains("minecraft:location"));
        if poll_inv || poll_slow {
            let mut c = crate::tick_detail::Clock::start();
            self.adv_scan(id, poll_inv, poll_slow);
            c.lap(crate::tick_detail::Part::AdvScan);
        }
        if self
            .adv_state(id)
            .is_some_and(|s| s.listen.contains("minecraft:ride_entity_in_lava"))
        {
            let in_lava = self
                .entities
                .get(id)
                .and_then(|e| e.vehicle)
                .and_then(|v| self.entities.get(v))
                .is_some_and(|v| v.in_lava);
            let pos = self.entities.get(id).map(|e| [e.pos.x, e.pos.y, e.pos.z]);
            if let (Some(st), Some(pos)) = (self.adv_state(id), pos) {
                match (in_lava, st.lava_start) {
                    (true, None) => st.lava_start = Some(pos),
                    (true, Some(start)) => st.pending.push(Event {
                        trigger: "minecraft:ride_entity_in_lava",
                        args: vec![("start_position", Arg::Pos(start))],
                    }),
                    (false, _) => st.lava_start = None,
                }
            }
        }
        if phase.is_multiple_of(5)
            && self
                .adv_state(id)
                .is_some_and(|s| s.listen.contains("minecraft:enter_block"))
        {
            self.adv_inside(id);
        }
        let tick = self.tick;
        if let Some(st) = self.adv_state(id)
            && let Some((start, from)) = st.lev
            && st.listen.contains("minecraft:levitation")
        {
            st.pending.push(Event {
                trigger: "minecraft:levitation",
                args: vec![
                    ("start_position", Arg::Pos(start)),
                    ("duration", Arg::Num(tick.saturating_sub(from) as f64)),
                ],
            });
        }
        let st = self.adv_state(id)?;
        Some(st.first || !st.roots.is_empty() || !st.changed.is_empty())
    }

    // Loads the progress of a player, false while the read ahead is still running.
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
                    // The login read ahead normally finished long ago, fall back to reading here.
                    let Some(a) = self.adv_state(id) else {
                        return false;
                    };
                    a.waited += 1;
                    if a.waited < 100 {
                        return false;
                    }
                    json = crate::textsave::read(&file(&self.store.root, uuid))
                        .and_then(|b| serde_json::from_slice(&b).ok());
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
        a.visible.clear();
        a.changed = a.progress.done.keys().cloned().collect();
        a.roots = reg.roots.iter().cloned().collect();
        a.rebuild_listen(reg);
        // Advancements without criteria are earned at once.
        for a_id in reg.auto.clone() {
            self.adv_award_inner(id, &a_id, None);
        }
        // Like vanilla the tick and location triggers run at once for a new player.
        if let Some(a) = self.adv_state(id) {
            for t in ["minecraft:tick", "minecraft:location"] {
                if a.listen.contains(t) {
                    a.pending.push(Event {
                        trigger: t,
                        args: Vec::new(),
                    });
                }
            }
        }
        true
    }

    // Queues triggers that come from watching the player.
    fn adv_scan(&mut self, id: i32, inventory: bool, slow: bool) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if e.removed || e.dead {
            return;
        }
        let Some(p) = e.player_mut() else { return };
        let mut changed_slots: Vec<usize> = Vec::new();
        let mut worn: Vec<(usize, i64, i64)> = Vec::new();
        let watch_wear = p.adv.listen.contains("minecraft:item_durability_changed");
        if inventory {
            let slots = &p.inventory.slots;
            let last = &mut p.adv.last_inv;
            if last.len() != slots.len() {
                *last = slots.clone();
                // The first look only records the inventory.
                p.adv.primed = false;
            }
            for (i, s) in slots.iter().enumerate() {
                if last[i] != *s {
                    if watch_wear && last[i].item == s.item && !s.is_empty() {
                        let dmg = |x: &magnetite_protocol::types::ItemStack| {
                            ItemF::of(x)
                                .comps
                                .get("minecraft:damage")
                                .and_then(magnetite_nbt::Tag::as_i64)
                                .unwrap_or(0)
                        };
                        let (a, b) = (dmg(&last[i]), dmg(s));
                        if a != b {
                            worn.push((i, a, b));
                        }
                    }
                    last[i] = s.clone();
                    changed_slots.push(i);
                }
            }
            if !p.adv.primed {
                p.adv.primed = true;
                changed_slots.clear();
            }
        }
        for (i, a, b) in worn {
            let stack = &p.inventory.slots[i];
            let max = i64::from(magnetite_entity::item_info::max_damage(stack));
            p.adv.pending.push(Event {
                trigger: "minecraft:item_durability_changed",
                args: vec![
                    ("item", Arg::Item(ItemF::of(stack))),
                    ("durability", Arg::Num((max - b) as f64)),
                    ("delta", Arg::Num((b - a) as f64)),
                ],
            });
        }
        // Vanilla fires once for every changed slot, item and component changes alike.
        if !changed_slots.is_empty() && p.adv.listen.contains("minecraft:inventory_changed") {
            let stacks = &p.inventory.slots;
            let (mut full, mut empty, mut occupied) = (0.0, 0.0, 0.0);
            for s in stacks {
                if s.is_empty() {
                    empty += 1.0;
                } else {
                    occupied += 1.0;
                    if s.count >= magnetite_inventory::stack::max_stack(s) {
                        full += 1.0;
                    }
                }
            }
            let items: Vec<ItemF> = stacks
                .iter()
                .filter(|s| !s.is_empty())
                .map(ItemF::of)
                .collect();
            for slot in changed_slots {
                p.adv.pending.push(Event {
                    trigger: "minecraft:inventory_changed",
                    args: vec![
                        ("item", Arg::Item(ItemF::of(&stacks[slot]))),
                        ("items", Arg::Items(items.clone())),
                        ("slots_full", Arg::Num(full)),
                        ("slots_empty", Arg::Num(empty)),
                        ("slots_occupied", Arg::Num(occupied)),
                    ],
                });
            }
        }
        if slow {
            for t in ["minecraft:tick", "minecraft:location"] {
                if p.adv.listen.contains(t) {
                    p.adv.pending.push(Event {
                        trigger: t,
                        args: Vec::new(),
                    });
                }
            }
        }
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
                    let found = self
                        .views
                        .keys()
                        .find_map(|id| self.adv_peek(*id).filter(|e| e.uuid == *uuid));
                    *a = Arg::Ents(found.map(EntF::of).into_iter().collect());
                }
                Arg::EntIds(ids) => {
                    *a = Arg::Ents(ids.iter().filter_map(|i| ent(*i)).collect());
                }
                Arg::Dmg(d) => {
                    d.source_f = d.source.and_then(ent);
                    d.direct_f = d.direct.and_then(ent);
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
        let Some(e) = self.entities.get_mut(player) else {
            return;
        };
        if !listens(e, trigger) {
            return;
        }
        let args = args.into_iter().map(|(k, a)| (k, Arg::from_t(a))).collect();
        push(e, Event { trigger, args });
    }

    // The criteria the events earn in award order, looking only at those an event can meet.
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
                // Conditions only read the world, so the registry lookup waits for a match.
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

    // Earns a criterion or every remaining one, runs completion effects.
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
            // Plugins may refuse the criterion, like PlayerAdvancements award in Paper.
            let refused = !c.is_empty() && crate::player_events::advancement_grant(id, adv_id, c);
            // A listener may change this very state, so it is looked up again.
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
            // Plugins may keep the criterion, like PlayerAdvancements revoke in Paper.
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

    // Rewards and the chat announcement of a finished advancement, the done event first like Paper.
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
            let Some(e) = self.entities.get_mut(id) else {
                return;
            };
            let rest = crate::containers::give(e, s);
            if !rest.is_empty() {
                self.drop_stack([pos.x, pos.y + 1.3, pos.z], rest);
            }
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
        // While nothing is shown, a tree with nothing done stays empty, as for a new player.
        let lively = if st.visible.is_empty() {
            lively_roots(&st.progress, reg)
        } else {
            None
        };
        for root in roots {
            // Trees without display, such as recipes, show only what is done and its parents.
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
        if self.adv_state(id).is_some_and(|a| !a.loaded) {
            self.adv_player(id, &reg);
        }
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
