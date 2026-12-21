// Game event dispatch.

use crate::game::{Game, GameEntity, PlayerSim};
use crate::mob_world::GameSpawn;
use crate::plugin_events::pre_spawn;
use crate::spawning::rules::obstruction_ok;
use magnetite_block::sculk::{self, SculkCall};
use magnetite_block::{EntityRef, Level, Pos};
use magnetite_command::GameMode;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::Who;
use magnetite_entity::gameevent::{
    Emission, EventTag, GameEvent, Source, avoided_by, center, containing, in_listener_range,
};
use magnetite_entity::{
    Award, Effect, HOSTILE, IdBuild, OrbReason, Vec3, sound_packet, work_hooks,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::Particle;
use magnetite_world::{BitMask, ChunkPos, local_key};
use std::collections::HashMap;
use std::sync::Arc;

/// A particle by type, point, count, spread and speed.
pub(crate) type ParticleOut = (Particle, [f64; 3], i32, [f32; 3], f32);

/// Game events, particles and sculk work one block stage produced.
#[derive(Default)]
pub(crate) struct BlockVibes {
    /// Emitted game events.
    pub events: Vec<Emission>,
    /// Particles near a point.
    pub particles: Vec<ParticleOut>,
    /// Work for shriekers.
    pub sculk: Vec<SculkCall>,
    /// Blocks that grew taller with their old and new states.
    pub lifts: Vec<(Pos, u32, u32)>,
}

impl BlockVibes {
    /// True when nothing was produced.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
            && self.particles.is_empty()
            && self.sculk.is_empty()
            && self.lifts.is_empty()
    }
}

/// Game events waiting for delivery.
#[derive(Default)]
pub(crate) struct Pending {
    queue: Vec<(u8, Emission)>,
    /// Entities that listen, wardens and allays.
    listening: Vec<i32>,
}

/// Entity kinds with a game event listener.
fn listens(kind: &str) -> bool {
    magnetite_entity::gameevent::entity_listener_radius(kind).is_some()
}

/// Warden spawn tracker of a player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WardenTracker {
    since: i32,
    level: i32,
    cooldown: i32,
}

impl WardenTracker {
    fn tick(&mut self) {
        if self.since >= 12000 {
            self.level = (self.level - 1).clamp(0, 4);
            self.since = 0;
        } else {
            self.since += 1;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
        }
    }

    fn increase(&mut self) {
        if self.cooldown <= 0 {
            self.since = 0;
            self.cooldown = 200;
            self.level = (self.level + 1).clamp(0, 4);
        }
    }

    /// Saved form.
    pub fn to_nbt(self) -> Compound {
        let mut c = Compound::new();
        c.insert("ticks_since_last_warning".into(), Tag::Int(self.since));
        c.insert("warning_level".into(), Tag::Int(self.level));
        c.insert("cooldown_ticks".into(), Tag::Int(self.cooldown));
        c
    }

    /// Reads the saved form.
    pub fn from_nbt(c: &Compound) -> Self {
        let int = |k: &str| c.get(k).and_then(Tag::as_i64).unwrap_or(0).max(0) as i32;
        Self {
            since: int("ticks_since_last_warning"),
            level: int("warning_level").min(4),
            cooldown: int("cooldown_ticks"),
        }
    }
}

/// Sculk state of a player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PlayerSculk {
    tracker: WardenTracker,
    worn: Option<[i32; 4]>,
}

/// Ticks the warden spawn tracker of a player.
pub(crate) fn player_tick(e: &mut GameEntity) {
    if let Some(p) = e.player_mut() {
        p.survival.warden.tracker.tick();
    }
}

/// Warning level, cooldown and ticks since the last warning of a player.
pub(crate) fn warden_state(e: &GameEntity) -> [i32; 3] {
    e.player().map_or([0; 3], |p| {
        let t = &p.survival.warden.tracker;
        [t.level, t.cooldown, t.since]
    })
}

/// Sets the warning level, the cooldown or the ticks since the last warning.
pub(crate) fn warden_set(e: &mut GameEntity, field: u8, value: i32) {
    if let Some(p) = e.player_mut() {
        let t = &mut p.survival.warden.tracker;
        match field {
            0 => t.level = value.clamp(0, 4),
            1 => t.cooldown = value.max(0),
            _ => t.since = value.max(0),
        }
    }
}

/// Armor that broke or was taken away leaves without an event.
pub(crate) fn lose_armor(p: &mut PlayerSim) {
    p.survival.warden.worn = None;
}

/// Equip and unequip events when a player changes its armor.
pub(crate) fn equip_events(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    const SLOTS: [usize; 4] = [36, 37, 38, 39];
    let Some(p) = e.player() else {
        return;
    };
    if p.game_mode == GameMode::Spectator {
        return;
    }
    let now = SLOTS.map(|i| {
        let s = &p.inventory.slots[i];
        if s.is_empty() { 0 } else { s.item + 1 }
    });
    let before = p.survival.warden.worn;
    let mut events = Vec::new();
    if let Some(old) = before {
        for (k, &i) in SLOTS.iter().enumerate() {
            if old[k] == now[k] {
                continue;
            }
            let stack = &p.inventory.slots[i];
            let worn = magnetite_entity::item_info::equippable(stack).is_some();
            events.push(if worn {
                GameEvent::Equip
            } else {
                GameEvent::Unequip
            });
        }
    }
    let source = source_of(e);
    let at = e.pos.to_array();
    if let Some(p) = e.player_mut() {
        p.survival.warden.worn = Some(now);
    }
    for ev in events {
        fx.push(Effect::GameEvent(Box::new(
            Emission::new(ev, at).by(Some(source)),
        )));
    }
}

/// Writes the warden spawn tracker into player data.
pub(crate) fn save_player(e: &GameEntity, tag: &mut Compound) {
    if let Some(p) = e.player() {
        tag.insert(
            "warden_spawn_tracker".into(),
            Tag::Compound(p.survival.warden.tracker.to_nbt()),
        );
    }
}

/// Reads the warden spawn tracker from player data.
pub(crate) fn load_player(e: &mut GameEntity, tag: &Compound) {
    let t = tag
        .get("warden_spawn_tracker")
        .and_then(Tag::as_compound)
        .map(WardenTracker::from_nbt)
        .unwrap_or_default();
    if let Some(p) = e.player_mut() {
        p.survival.warden.tracker = t;
    }
}

fn sneaking(e: &GameEntity) -> bool {
    e.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0
    })
}

/// Facts about an entity as the cause of an event.
pub(crate) fn source_of(e: &GameEntity) -> Source {
    let mut s = e.game_source();
    if let Some(p) = e.player() {
        s.spectator = p.game_mode == GameMode::Spectator;
        s.careful = sneaking(e);
        s.targetable = matches!(p.game_mode, GameMode::Survival | GameMode::Adventure)
            && !p.survival.dead
            && p.survival.health > 0.0;
    }
    s
}

/// Step and hit ground events of a player move.
pub(crate) fn player_moved(
    e: &mut GameEntity,
    view: &impl magnetite_entity::BlockView,
    delta: Vec3,
    landed: Option<f64>,
    fx: &mut Vec<Effect>,
) {
    let Some(p) = e.player() else {
        return;
    };
    let flying =
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::FLYING != 0;
    if p.game_mode == GameMode::Spectator || e.vehicle.is_some() {
        return;
    }
    let careful = sneaking(e);
    let swimming = p.sprinting && e.in_water;
    let source = source_of(e);
    if let Some(d) = landed
        && d > 0.0
    {
        let at = e.support.unwrap_or_else(|| e.on_pos(0.2));
        let state = view.block(at[0], at[1], at[2]);
        fx.push(Effect::GameEvent(Box::new(
            Emission::new(GameEvent::HitGround, e.pos.to_array())
                .by(Some(source))
                .with_state(Some(state)),
        )));
    }
    // Elytra flight makes a glide event every ten ticks.
    let gliding = matches!(e.meta.get(0), Some(magnetite_protocol::types::MetaValue::Byte(b)) if *b as u8 & 0x80 != 0);
    if gliding && !e.on_ground {
        e.walk.glide += 1;
        if e.walk.glide.is_multiple_of(10) {
            fx.push(Effect::GameEvent(Box::new(
                Emission::new(GameEvent::ElytraGlide, e.pos.to_array()).by(Some(source)),
            )));
        }
    } else {
        e.walk.glide = 0;
    }
    let mut batch = Vec::new();
    e.splash_events(&mut batch);
    if flying || (e.on_ground && careful) {
        e.walk.crouching = careful;
    } else {
        e.walk.crouching = careful;
        e.walk.swimming = swimming;
        e.movement_events(view, delta, &mut batch);
    }
    // Entity code knows no game modes.
    for fx_one in batch {
        if let Effect::GameEvent(mut em) = fx_one {
            em.source = Some(source);
            fx.push(Effect::GameEvent(em));
        } else {
            fx.push(fx_one);
        }
    }
}

/// Queues a game event caused by an entity known by id.
pub(crate) fn emit(fx: &mut Vec<Effect>, event: GameEvent, at: [f64; 3], by: Option<i32>) {
    fx.push(Effect::GameEvent(Box::new(
        Emission::new(event, at).by(by.map(Source::by_id)),
    )));
}

// Farthest a plugin may let a game event reach.
const MAX_RADIUS: i32 = 128;

// Sections a radius around a block covers.
fn section_span(c: Pos, r: i32) -> ([i32; 3], [i32; 3]) {
    (
        [(c[0] - r) >> 4, (c[1] - r) >> 4, (c[2] - r) >> 4],
        [(c[0] + r) >> 4, (c[1] + r) >> 4, (c[2] + r) >> 4],
    )
}

fn in_span(p: Pos, lo: [i32; 3], hi: [i32; 3]) -> bool {
    (0..3).all(|i| (lo[i]..=hi[i]).contains(&(p[i] >> 4)))
}

impl Game {
    /// Queues a game event in the active dimension.
    pub(crate) fn queue_game_event(&mut self, mut e: Emission) {
        let dim = self.dims.active;
        // The source may be gone when the event is sent.
        if let Some(known) = e.source.and_then(|s| self.resolve(s)) {
            e.source = Some(known);
        }
        self.game_events.queue.push((dim, e));
    }

    /// Remembers a new entity that listens for game events.
    pub(crate) fn track_listener(&mut self, id: i32, kind: &str) {
        if listens(kind) && !self.game_events.listening.contains(&id) {
            self.game_events.listening.push(id);
        }
    }

    /// Game events, particles and shrieker work from block code.
    pub(crate) fn apply_vibes(&mut self, v: BlockVibes) {
        if v.is_empty() {
            return;
        }
        for e in v.events {
            self.queue_game_event(e);
        }
        for (particle, pos, count, spread, speed) in v.particles {
            let packet = LevelParticles {
                particle,
                override_limiter: false,
                always_show: false,
                x: pos[0],
                y: pos[1],
                z: pos[2],
                x_dist: spread[0],
                y_dist: spread[1],
                z_dist: spread[2],
                x_max_speed: speed,
                y_max_speed: speed,
                z_max_speed: speed,
                count,
                randomization: 0,
            };
            let at = Vec3::from_array(pos);
            self.outbox.push(crate::view::Outgoing::EventExcept(
                at,
                Arc::new(packet.to_bytes()),
                -1,
            ));
        }
        for (pos, old, new) in v.lifts {
            self.push_entities_up(pos, old, new);
        }
        for call in v.sculk {
            match call {
                SculkCall::Shriek { pos, player } => {
                    if let Some(p) = self.player_behind(player) {
                        self.try_shriek(pos, p);
                    }
                }
                SculkCall::Respond { pos, warning } => self.try_respond(pos, warning),
            }
        }
    }

    // Entities in the new solid part stand on its top afterwards.
    fn push_entities_up(&mut self, pos: Pos, old: u32, new: u32) {
        let top = |s: u32| {
            magnetite_data::blocks::collision_boxes(s)
                .iter()
                .map(|b| b[4])
                .fold(0.0f64, f64::max)
        };
        let (low, high) = (top(old), top(new));
        if high <= low {
            return;
        }
        let base = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
        let region = magnetite_entity::Aabb::new(
            Vec3::new(base[0], base[1] + low, base[2]),
            Vec3::new(base[0] + 1.0, base[1] + high, base[2] + 1.0),
        );
        let Some(cell) = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4)) else {
            return;
        };
        // Safe because this runs on the tick thread outside the stages.
        let ids: Vec<i32> = unsafe { cell.get() }.entities.clone();
        for id in ids {
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            if e.dim != self.dims.active || !e.bbox().intersects(&region) {
                continue;
            }
            let to = [e.pos.x, base[1] + high, e.pos.z];
            if e.is_player() {
                crate::game::teleport(e, to);
            } else {
                e.pos = Vec3::from_array(to);
                e.needs_sync = true;
            }
        }
    }

    /// Moves game events out of stage work that has not been applied yet.
    pub(crate) fn take_stage_events(&mut self) {
        let dim = self.dims.active;
        let queue = &mut self.game_events.queue;
        for w in self.tile_out.lock().iter_mut() {
            queue.extend(w.blocks.vibes.events.drain(..).map(|e| (dim, e)));
            let moved = w
                .effects
                .extract_if(.., |fx| matches!(fx, Effect::GameEvent(_)));
            queue.extend(moved.filter_map(|fx| match fx {
                Effect::GameEvent(e) => Some((dim, *e)),
                _ => None,
            }));
        }
    }

    /// Delivers player stage events with the time vanilla handles packets at.
    pub(crate) fn flush_player_events(&mut self) {
        self.take_stage_events();
        let stamp = self.world.game_time - 1;
        self.flush_game_events(stamp);
    }

    /// Delivers every queued event of the active dimension.
    pub(crate) fn flush_game_events(&mut self, stamp: i64) {
        if self.game_events.queue.is_empty() {
            return;
        }
        let dim = self.dims.active;
        let index = self.listener_index();
        let mut sections = SectionMasks::default();
        // Listeners may cause more events.
        for _ in 0..8 {
            let queue = &mut self.game_events.queue;
            let now: Vec<(u8, Emission)> = if queue.iter().all(|(d, _)| *d == dim) {
                std::mem::take(queue)
            } else {
                queue.extract_if(.., |(d, _)| *d == dim).collect()
            };
            if now.is_empty() {
                break;
            }
            for (_, e) in now {
                self.deliver(e, stamp, &index, &mut sections);
            }
        }
    }

    // Listening entities of the active dimension by chunk.
    fn listener_index(&mut self) -> ListenerIndex {
        let dim = self.dims.active;
        let mut index = ListenerIndex::default();
        let ids = std::mem::take(&mut self.game_events.listening);
        let mut keep = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(e) = self.ent(id) else {
                continue;
            };
            keep.push(id);
            if e.dim != dim || e.removed {
                continue;
            }
            let at = e.listener_pos();
            let b = containing(at);
            index
                .entry(ChunkPos::new(b[0] >> 4, b[2] >> 4))
                .or_default()
                .push((id, at));
        }
        self.game_events.listening = keep;
        index
    }

    // Fills in an id only source.
    fn resolve(&self, s: Source) -> Option<Source> {
        if !s.unresolved {
            return Some(s);
        }
        self.ent(s.id)
            .filter(|e| s.uuid.is_nil() || e.uuid == s.uuid)
            .map(source_of)
    }

    // The player behind an entity.
    fn player_behind(&self, id: i32) -> Option<i32> {
        let e = self.ent(id)?;
        if e.is_player() {
            return Some(id);
        }
        let s = e.game_source();
        if let Some(p) = s
            .player
            .filter(|p| self.ent(*p).is_some_and(|e| e.is_player()))
        {
            return Some(p);
        }
        let thrower = e.item().and_then(|i| i.thrower)?;
        self.views
            .keys()
            .copied()
            .find(|p| self.ent(*p).is_some_and(|e| e.uuid == thrower))
    }

    fn deliver(
        &mut self,
        mut e: Emission,
        stamp: i64,
        index: &ListenerIndex,
        sections: &mut SectionMasks,
    ) {
        if let Some(s) = e.source {
            e.source = self.resolve(s);
            if let Some(src) = &mut e.source
                && let Some((oid, uuid)) = &mut src.owner
                && uuid.is_nil()
            {
                match self.ent(*oid) {
                    Some(o) => {
                        *uuid = o.uuid;
                        if o.is_player() {
                            src.player = Some(*oid);
                        }
                    }
                    None => src.owner = None,
                }
            }
        }
        let mut r = e.event.radius();
        if work_hooks::game_event_listening() {
            let gone = |s: &Source| Who {
                id: s.id,
                kind: magnetite_data::entities::by_id(s.kind).map_or("", |k| k.name),
                pos: e.pos,
            };
            let by = e.source.as_ref();
            let by = by.map(|s| self.ent(s.id).map_or_else(|| gone(s), Who::of));
            match work_hooks::game_event(&e.event.name(), e.pos, by, r) {
                Some(radius) => r = radius.clamp(0, MAX_RADIUS),
                None => return,
            }
        }
        let c = e.block_pos();
        let (lo, hi) = section_span(c, r);
        let mut blocks: Vec<(Pos, &'static str)> = Vec::new();
        let mut catalysts: Vec<(f64, Pos)> = Vec::new();
        let (min_y, max_y) = magnetite_data::dims::y_range(self.dims.active);
        let y0 = (lo[1] * 16).max(min_y);
        let y1 = (hi[1] * 16 + 15).min(max_y);
        if y0 <= y1 {
            let (k0, k1) = (local_key(0, y0, 0), local_key(15, y1, 15));
            let s0 = ((y0 - min_y) >> 4) as usize;
            let s1 = ((y1 - min_y) >> 4) as usize;
            let wanted = (BitMask::low(s1 + 1) >> s0) << s0;
            for cx in lo[0]..=hi[0] {
                for cz in lo[2]..=hi[2] {
                    let pos = ChunkPos::new(cx, cz);
                    // Most sections hold no sculk at all.
                    if (sections.of(&self.chunks, pos) & wanted).is_empty() {
                        continue;
                    }
                    let Some(cell) = self.chunks.get(&pos) else {
                        continue;
                    };
                    // Safe because delivery runs on the tick thread outside the stages.
                    let chunk = unsafe { cell.get() };
                    for (key, be) in chunk.block_entities.range(k0..=k1) {
                        let Some(radius) = sculk::listener_range(be) else {
                            continue;
                        };
                        let pos = chunk.key_pos(*key);
                        if !in_listener_range(center(pos), e.pos, radius) {
                            continue;
                        }
                        if sculk::is_catalyst(&be.kind) {
                            let d =
                                Vec3::from_array(e.pos).distance_sqr(Vec3::from_array(center(pos)));
                            catalysts.push((d, pos));
                        } else {
                            blocks.push((pos, kind_name(&be.kind)));
                        }
                    }
                }
            }
        }
        let mut mobs: Vec<i32> = Vec::new();
        for cx in lo[0]..=hi[0] {
            for cz in lo[2]..=hi[2] {
                let Some(list) = index.get(&ChunkPos::new(cx, cz)) else {
                    continue;
                };
                for &(id, at) in list {
                    let b = containing(at);
                    if in_span(b, lo, hi) && in_listener_range(at, e.pos, 16) {
                        mobs.push(id);
                    }
                }
            }
        }
        // Operators see the event once a listener was in range.
        if !blocks.is_empty() || !catalysts.is_empty() || !mobs.is_empty() {
            self.debug_game_event(e.event.id() as i32, e.pos);
        }
        if !blocks.is_empty() {
            self.with_level(|level| {
                for (pos, kind) in &blocks {
                    sculk::hear(level, *pos, kind, &e, stamp);
                }
            });
            sections.clear();
        }
        for id in mobs {
            self.entity_hears(id, &e, stamp);
        }
        let mut consumed = false;
        if e.event == GameEvent::EntityDie && !catalysts.is_empty() {
            catalysts.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, pos) in catalysts {
                if consumed {
                    break;
                }
                let bloom = self.with_level(|level| sculk::catalyst_hear(level, pos, &e));
                if bloom.is_some_and(|b| b.took_xp)
                    && let Some(dead) = &e.source
                {
                    self.fed_catalyst(dead.id);
                }
                consumed |= bloom.is_some();
                sections.clear();
            }
        }
        if e.event == GameEvent::EntityDie
            && !consumed
            && let Some(s) = e.source
            && s.xp_drop > 0
        {
            let reason = match s.player {
                Some(_) => OrbReason::PlayerDeath,
                None => OrbReason::EntityDeath,
            };
            let award = Award::new(Vec3::from_array(e.pos), s.xp_drop, reason);
            self.award(award.by(s.killer, Some(s.uuid)));
            // Spawning orbs may load a chunk.
            sections.clear();
        }
    }

    // The player who kept a warden from hearing a step.
    fn hushed_for(&self, warden: i32, e: &Emission) -> Option<i32> {
        let w = self.ent(warden)?;
        let mob = w.mob().filter(|_| w.kind.name == "minecraft:warden")?;
        let busy = mob.x.vibrations.as_ref();
        if w.removed || busy.is_some_and(|v| v.current.is_some()) {
            return None;
        }
        avoided_by(EventTag::WardenCanListen, e)
    }

    // A listening entity hears an event.
    fn entity_hears(&mut self, id: i32, e: &Emission, stamp: i64) {
        if let Some(player) = self.hushed_for(id, e) {
            self.adv_trigger(player, "minecraft:avoid_vibration", Vec::new());
        }
        let view = MapView {
            chunks: &self.chunks,
            dim: self.dims.active,
        };
        if let Some(ent) = self.entities.get_mut(id) {
            ent.hear_game_event(e, stamp, &view);
        }
    }

    fn rule_on(&self, id: usize) -> bool {
        self.world.cmd.rules.bool(id)
    }

    // Vanilla canRespond of a shrieker.
    fn can_respond(&self, pos: Pos) -> bool {
        let Some(c) = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4)) else {
            return false;
        };
        // Safe because this runs on the tick thread outside the stages.
        let s = unsafe { c.get() }.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        magnetite_block::state::flag(s, "can_summon")
            && crate::survival::rules::difficulty() != 0
            && self.rule_on(magnetite_command::rules::id::SPAWN_WARDENS)
    }

    fn shrieker_state(&self, pos: Pos) -> u32 {
        self.chunks
            .get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            // Safe because this runs on the tick thread outside the stages.
            .map_or(0, |c| {
                unsafe { c.get() }.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize)
            })
    }

    /// A shrieker heard or felt a player.
    pub(crate) fn try_shriek(&mut self, pos: Pos, player: i32) {
        let s = self.shrieker_state(pos);
        if !magnetite_block::state::is(s, "minecraft:sculk_shrieker")
            || magnetite_block::state::flag(s, "shrieking")
        {
            return;
        }
        self.with_level(|level| sculk::reset_warning(level, pos));
        let warning = if !self.can_respond(pos) {
            Some(0)
        } else {
            self.try_warn(pos, player)
        };
        if let Some(w) = warning {
            self.with_level(|level| sculk::shriek(level, pos, w, Some(player)));
        }
    }

    // The new warning level when the warning counts.
    fn try_warn(&mut self, pos: Pos, player: i32) -> Option<i32> {
        let mid = Vec3::from_array(center(pos));
        let dim = self.dims.active;
        let area = magnetite_entity::Aabb::new(mid, mid).inflate(24.0, 24.0, 24.0);
        let near_warden = (((pos[0] - 26) >> 4)..=((pos[0] + 26) >> 4)).any(|cx| {
            (((pos[2] - 26) >> 4)..=((pos[2] + 26) >> 4)).any(|cz| {
                self.chunks.get(&ChunkPos::new(cx, cz)).is_some_and(|c| {
                    // Safe because this runs on the tick thread outside the stages.
                    unsafe { c.get() }.entities.iter().any(|id| {
                        self.ent(*id).is_some_and(|e| {
                            e.kind.name == "minecraft:warden"
                                && e.dim == dim
                                && !e.removed
                                && e.bbox().intersects(&area)
                        })
                    })
                })
            })
        });
        if near_warden {
            return None;
        }
        let mut players: Vec<i32> = self
            .world_views()
            .map(|(id, _)| *id)
            .filter(|id| {
                self.ent(*id).is_some_and(|e| {
                    !crate::survival::is_spectator(e)
                        && !crate::survival::is_dead(e)
                        && e.pos.distance_sqr(mid) < 256.0
                })
            })
            .collect();
        players.sort_unstable();
        if !players.contains(&player) {
            players.push(player);
        }
        let tracker = |g: &Game, id: i32| {
            g.ent(id)
                .and_then(|e| e.player())
                .map(|p| p.survival.warden.tracker)
        };
        if players
            .iter()
            .any(|&id| tracker(self, id).is_some_and(|t| t.cooldown > 0))
        {
            return None;
        }
        let mut best: Option<WardenTracker> = None;
        for &id in &players {
            if let Some(t) = tracker(self, id)
                && best.is_none_or(|b| t.level > b.level)
            {
                best = Some(t);
            }
        }
        let mut t = best?;
        t.increase();
        for id in players {
            if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                p.survival.warden.tracker = t;
            }
        }
        Some(t.level)
    }

    /// A shriek ended.
    pub(crate) fn try_respond(&mut self, pos: Pos, warning: i32) {
        if !self.can_respond(pos) || warning <= 0 {
            return;
        }
        if !self.summon_warden(pos, warning) {
            let sound = match warning {
                1 => "minecraft:entity.warden.nearby_close",
                2 => "minecraft:entity.warden.nearby_closer",
                3 => "minecraft:entity.warden.nearby_closest",
                _ => "minecraft:entity.warden.listening_angry",
            };
            let mut rng = magnetite_entity::entity_rng();
            let mut off = || rng.next_int(21) - 10;
            let at = Vec3::new(
                (pos[0] + off()) as f64,
                (pos[1] + off()) as f64,
                (pos[2] + off()) as f64,
            );
            let seed = self.tick as i64;
            if let Some(packet) = sound_packet(sound, HOSTILE, at, 5.0, 1.0, seed) {
                self.outbox.push(crate::view::Outgoing::Sound(at, packet));
            }
        }
        self.darkness_around(center(pos), None, 40.0);
    }

    /// Darkness for survival players near a point.
    pub(crate) fn darkness_around(&mut self, at: [f64; 3], source: Option<i32>, radius: f64) {
        let Some(darkness) = magnetite_data::registries::MOB_EFFECT.id("darkness") else {
            return;
        };
        let mid = Vec3::from_array(at);
        let targets: Vec<i32> = self
            .world_views()
            .map(|(id, _)| *id)
            .filter(|id| {
                self.ent(*id).is_some_and(|e| {
                    let survival = e.player().is_some_and(|p| {
                        matches!(p.game_mode, GameMode::Survival | GameMode::Adventure)
                    });
                    let has = e.player().is_some_and(|p| {
                        p.survival.effects.iter().any(|f| {
                            f.effect == darkness as i32
                                && f.amplifier >= 0
                                && (f.duration < 0 || f.duration > 199)
                        })
                    });
                    survival && !has && e.pos.distance_sqr(mid) < radius * radius
                })
            })
            .collect();
        for target in targets {
            crate::vehicles::potions::apply_effect(
                self,
                magnetite_entity::EffectApply {
                    target,
                    spec: magnetite_entity::EffectSpec {
                        effect: darkness as i32,
                        amplifier: 0,
                        duration: 260,
                        ambient: false,
                        visible: false,
                        icon: false,
                        hidden: None,
                    },
                    scale: 1.0,
                    source,
                    origin: None,
                    cause: magnetite_entity::entity_events::cause::WARDEN,
                },
            );
        }
    }

    // Vanilla trySummonWarden with SpawnUtil on top of a collider.
    fn summon_warden(&mut self, pos: Pos, warning: i32) -> bool {
        if warning < 4 {
            return false;
        }
        let Some(kind) = magnetite_data::entities::by_name("minecraft:warden") else {
            return false;
        };
        let mut rng = magnetite_entity::entity_rng();
        let block_at = |g: &Game, p: Pos| -> u32 {
            if !crate::dimension::in_build_height(g.dims.active, p[1]) {
                return 0;
            }
            g.chunks
                .get(&ChunkPos::new(p[0] >> 4, p[2] >> 4))
                // Safe because this runs on the tick thread outside the stages.
                .map_or(0, |c| {
                    unsafe { c.get() }.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize)
                })
        };
        let info = self.world_info();
        for _ in 0..20 {
            let dx = rng.next_int(11) - 5;
            let dz = rng.next_int(11) - 5;
            let mut p = [pos[0] + dx, pos[1] + 6, pos[2] + dz];
            if info.outside_border(p) {
                continue;
            }
            let mut above = block_at(self, p);
            let mut found = false;
            for _ in (-6..=6).rev() {
                p[1] -= 1;
                let cur = block_at(self, p);
                let above_empty = magnetite_data::blocks::collision_boxes(above).is_empty();
                if above_empty
                    && magnetite_block::ticking::face_sturdy(cur, magnetite_block::Dir::Up)
                {
                    p[1] += 1;
                    found = true;
                    break;
                }
                above = cur;
            }
            if !found {
                continue;
            }
            // The warden needs room.
            let w = kind.width as f64 / 2.0;
            let at = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
            let mut clear = true;
            for x in (at[0] - w).floor() as i32..=(at[0] + w).floor() as i32 {
                for y in p[1]..p[1] + kind.height.ceil() as i32 {
                    for z in (at[2] - w).floor() as i32..=(at[2] + w).floor() as i32 {
                        if !magnetite_data::blocks::collision_boxes(block_at(self, [x, y, z]))
                            .is_empty()
                        {
                            clear = false;
                        }
                    }
                }
            }
            if !clear {
                continue;
            }
            if !pre_spawn(kind.name, p, SpawnReason::Natural, None).allowed() {
                return false;
            }
            if !obstruction_ok(&GameSpawn::new(self), kind, Vec3::from_array(at)) {
                continue;
            }
            if let Some(id) = self.spawn_kind(kind.name, at, SpawnReason::Natural) {
                let mut fx = Vec::new();
                if let Some(w) = self.entities.get_mut(id) {
                    w.warden_emerge(&mut fx);
                }
                self.apply_effects(fx);
                return true;
            }
        }
        false
    }
}

// Listening entities by chunk with their listener positions.
type ListenerIndex = HashMap<ChunkPos, Vec<(i32, [f64; 3])>, IdBuild>;

// Sections per chunk whose palettes may hold listener blocks.
#[derive(Default)]
struct SectionMasks(HashMap<ChunkPos, BitMask, IdBuild>);

impl SectionMasks {
    // Bits of the sections of a chunk that may hold listeners.
    fn of(&mut self, chunks: &magnetite_lattice::ChunkMap, pos: ChunkPos) -> BitMask {
        *self.0.entry(pos).or_insert_with(|| {
            let mut m = BitMask::EMPTY;
            if let Some(cell) = chunks.get(&pos) {
                // Safe because delivery runs on the tick thread outside the stages.
                let chunk = unsafe { cell.get() };
                for (i, sec) in chunk.sections.iter().enumerate() {
                    if sec.blocks.maybe_has(listener_block) {
                        m.set(i);
                    }
                }
            }
            m
        })
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}

// True for the states of blocks that listen.
fn listener_block(state: u32) -> bool {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        (0..magnetite_data::blocks::STATE_COUNT)
            .map(|s| {
                matches!(
                    magnetite_block::state::name(s),
                    "minecraft:sculk_sensor"
                        | "minecraft:calibrated_sculk_sensor"
                        | "minecraft:sculk_shrieker"
                        | "minecraft:sculk_catalyst"
                )
            })
            .collect()
    })
    .get(state as usize)
    .copied()
    .unwrap_or(false)
}

// Blocks of the whole active world for occlusion checks of entity listeners.
pub(crate) struct MapView<'a> {
    chunks: &'a magnetite_lattice::ChunkMap,
    dim: u8,
}

impl magnetite_entity::BlockView for MapView<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        if !crate::dimension::in_build_height(self.dim, y) {
            return 0;
        }
        self.chunks
            .get(&ChunkPos::new(x >> 4, z >> 4))
            // Safe because delivery runs on the tick thread outside the stages.
            .map_or(0, |c| {
                unsafe { c.get() }.block((x & 15) as usize, y, (z & 15) as usize)
            })
    }
}

impl crate::game::Game {
    /// Runs code that reads blocks of the active world outside the stages.
    pub(crate) fn view_blocks<R>(&self, f: impl FnOnce(&MapView<'_>) -> R) -> R {
        f(&MapView {
            chunks: &self.chunks,
            dim: self.dims.active,
        })
    }
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "minecraft:sculk_sensor" => "minecraft:sculk_sensor",
        "minecraft:calibrated_sculk_sensor" => "minecraft:calibrated_sculk_sensor",
        "minecraft:sculk_shrieker" => "minecraft:sculk_shrieker",
        _ => "minecraft:sculk_catalyst",
    }
}

/// A sensor or shrieker under an entity.
pub(crate) fn step_on(level: &mut dyn Level, pos: Pos, s: &Source, by: &EntityRef) {
    let st = level.block(pos);
    if magnetite_block::state::is(st, "minecraft:sculk_shrieker") {
        if let Some(p) = s.player {
            level.sculk(SculkCall::Shriek { pos, player: p });
        }
    } else {
        let warden = by.kind == "minecraft:warden";
        magnetite_block::redstone::sculk_step_on(level, pos, s, by, warden);
    }
}

/// True for the blocks an entity triggers by standing on them.
pub(crate) fn is_step_listener(state: u32) -> bool {
    matches!(
        magnetite_block::state::name(state),
        "minecraft:sculk_sensor" | "minecraft:calibrated_sculk_sensor" | "minecraft:sculk_shrieker"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;

    #[test]
    fn tracker_decays_and_cools_down() {
        let mut t = WardenTracker::default();
        t.increase();
        assert_eq!((t.level, t.cooldown), (1, 200));
        t.increase();
        assert_eq!(t.level, 1);
        for _ in 0..200 {
            t.tick();
        }
        t.increase();
        assert_eq!(t.level, 2);
        for _ in 0..12001 {
            t.tick();
        }
        assert_eq!(t.level, 1);
        let back = WardenTracker::from_nbt(&t.to_nbt());
        assert_eq!(back, t);
    }

    #[test]
    fn sections_cover_radius() {
        let (lo, hi) = section_span([0, 64, 15], 16);
        assert_eq!(lo, [-1, 3, -1]);
        assert_eq!(hi, [1, 5, 1]);
        assert_eq!(
            magnetite_entity::gameevent::block_dist_sqr([0, 0, 0], [3, 4, 0]),
            25
        );
    }

    #[test]
    fn sculk_sensor_hears_steps_in_range() {
        use magnetite_entity::gameevent::{Emission, GameEvent};
        use magnetite_world::{BlockEntity, ChunkPos};
        let mut s = TestServer::new("sculk");
        s.join(0, 1, false);
        s.ingest();
        for x in -2..=4 {
            for z in -2..=4 {
                s.game.ensure_chunk(ChunkPos::new(x, z));
            }
        }
        let y = s.game.spawn[1] as i32;
        let sensor = magnetite_data::blocks::default_state("sculk_sensor").expect("sensor");
        let cell = ChunkPos::new(1, 1);
        {
            let c = s.game.chunks.get_mut(&cell).expect("chunk").inner_mut();
            c.set_block(4, y, 4, sensor);
            c.set_block_entity(4, y, 4, BlockEntity::new("minecraft:sculk_sensor"));
        }
        let heard = |s: &mut TestServer| {
            let c = s.game.chunks.get_mut(&cell).expect("chunk").inner_mut();
            !c.block_entity(4, y, 4)
                .expect("sensor entity")
                .data
                .is_empty()
        };
        let id = *s.game.views.keys().next().expect("player");
        let src = crate::gameevents::source_of(s.game.entities.get(id).expect("player"));
        let step = |x: f64, z: f64| Emission::new(GameEvent::Step, [x, y as f64, z]).by(Some(src));
        // Steps out of range.
        s.game.queue_game_event(step(60.5, 60.5));
        s.game.queue_game_event(step(-20.5, 20.5));
        s.game.flush_player_events();
        assert!(!heard(&mut s), "too far to hear");
        s.game.queue_game_event(step(70.5, 20.5));
        s.game.queue_game_event(step(24.5, 20.5));
        s.game.flush_player_events();
        assert!(heard(&mut s), "the sensor took the vibration");
    }
}
