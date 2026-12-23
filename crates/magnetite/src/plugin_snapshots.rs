// Copies of entities, players and chunks for the snapshot service of the Java API.

use crate::game::{Game, GameEntity};
use crate::host::{GameHost, field, flag};
use crate::host_world::{heightmaps, section_light};
use crate::world_access;
use magnetite_entity::PubState;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_lattice::pool;
use magnetite_world::{Chunk, ChunkLight, ChunkPos, Section};
use parking_lot::{Mutex, RwLock};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

/// Host call of the snapshot service.
pub(crate) const SNAPSHOTS: i32 = 172;

/// Sub operations of the snapshot call.
mod sub {
    /// The tick that was published last.
    pub const TICK: i32 = 0;
    /// One entity by its UUID.
    pub const ENTITY: i32 = 1;
    /// Every player.
    pub const PLAYERS: i32 = 2;
    /// Queues a capture of a world.
    pub const SUBMIT: i32 = 3;
    /// Takes the ids of finished captures.
    pub const DONE: i32 = 4;
    /// The world and the entities of a capture.
    pub const WORLD: i32 = 5;
    /// One chunk of a capture.
    pub const CHUNK: i32 = 6;
    /// Forgets a capture.
    pub const DROP: i32 = 7;
}

/// Answer while the game cannot be read.
const NOT_NOW: i32 = -2;

/// Ticks entities are still copied after the last question.
const PATIENCE: i32 = 1200;

/// Finished captures one call tells.
const TOLD: usize = 256;

/// Flag bits of an entity record.
mod bit {
    pub const GROUND: i32 = 1;
    pub const SNEAKING: i32 = 2;
    pub const SPRINTING: i32 = 4;
    pub const INVISIBLE: i32 = 8;
    pub const PLAYER: i32 = 16;
}

/// What plugins read of a player beside the entity.
struct SeenPlayer {
    name: String,
    mode: i32,
    ping: i32,
    food: i32,
    flying: bool,
    slot: i32,
    view: i32,
}

/// What plugins read of an entity.
struct Seen {
    id: i32,
    uuid: Uuid,
    kind: &'static str,
    state: PubState,
    health: Option<f32>,
    flags: i32,
    player: Option<SeenPlayer>,
}

impl Seen {
    // Reads an entity. The distances are what each player sees in chunks.
    fn new(e: &GameEntity, id: i32, state: PubState, views: &HashMap<i32, i32>) -> Self {
        let on = |set: bool, bit: i32| if set { bit } else { 0 };
        let player = e.player().map(|p| {
            let mut rec = p.host.record();
            crate::survival::live_record(e, p.host.written.load(Ordering::Relaxed), &mut rec);
            SeenPlayer {
                name: p.link.profile.name.clone(),
                mode: i32::from(p.game_mode.id()),
                ping: p.link.latency.load(Ordering::Relaxed),
                food: rec[field::FOOD] as i32,
                flying: rec[field::FLAGS] & flag::FLYING != 0,
                slot: rec[field::HELD_SLOT] as i32,
                view: views
                    .get(&id)
                    .copied()
                    .unwrap_or(rec[field::VIEW_DISTANCE] as i32),
            }
        });
        let health = match e.player() {
            Some(p) => Some(p.survival.health),
            None => e.mob().map(|m| m.health).or_else(|| e.stand_health()),
        };
        Self {
            id,
            uuid: e.uuid,
            kind: e.kind.name,
            state,
            health,
            flags: on(state.on_ground, bit::GROUND)
                | on(e.shared_flag(1), bit::SNEAKING)
                | on(e.shared_flag(3), bit::SPRINTING)
                | on(e.shared_flag(5), bit::INVISIBLE)
                | on(player.is_some(), bit::PLAYER),
            player,
        }
    }

    fn write(&self, w: &mut WireWriter) {
        let (hi, lo) = self.uuid.as_u64_pair();
        let s = &self.state;
        w.int(self.id).long(hi as i64).long(lo as i64);
        w.str(self.kind).int(i32::from(s.dim));
        for v in [s.x, s.y, s.z, s.vx, s.vy, s.vz] {
            w.double(v);
        }
        w.int(s.yaw.to_bits() as i32).int(s.pitch.to_bits() as i32);
        // Only living entities have a health.
        w.double(self.health.map_or(f64::NAN, f64::from));
        w.int(self.flags);
        if let Some(p) = &self.player {
            w.str(&p.name)
                .int(p.mode)
                .int(p.ping)
                .int(p.food)
                .int(i32::from(p.flying))
                .int(p.slot)
                .int(p.view);
        }
    }
}

/// Every entity of all worlds at the end of one tick.
struct Frame {
    tick: i64,
    entities: Vec<Seen>,
    // Made by the first question for a UUID.
    index: OnceLock<HashMap<Uuid, usize>>,
}

impl Frame {
    fn new(tick: i64, entities: Vec<Seen>) -> Self {
        Self {
            tick,
            entities,
            index: OnceLock::new(),
        }
    }

    fn find(&self, uuid: Uuid) -> Option<&Seen> {
        let index = self.index.get_or_init(|| {
            let all = self.entities.iter().enumerate();
            all.map(|(i, e)| (e.uuid, i)).collect()
        });
        index.get(&uuid).map(|&i| &self.entities[i])
    }

    // Writes the tick and either one entity or every player.
    fn answer(&self, wanted: Option<Uuid>, w: &mut WireWriter) {
        let found: Vec<&Seen> = match wanted {
            Some(uuid) => self.find(uuid).into_iter().collect(),
            None => self
                .entities
                .iter()
                .filter(|e| e.player.is_some())
                .collect(),
        };
        w.long(self.tick).int(found.len() as i32);
        for e in found {
            e.write(w);
        }
    }
}

/// A capture a plugin asked for.
struct Ask {
    id: i64,
    dim: u8,
    entities: bool,
    // Corners of the wanted chunks.
    chunks: Vec<[i32; 4]>,
}

/// A chunk copied at the end of a tick.
struct ChunkCopy {
    pos: ChunkPos,
    min_section: i32,
    sections: Vec<Section>,
    light: ChunkLight,
}

impl ChunkCopy {
    fn new(c: &Chunk) -> Self {
        Self {
            pos: c.pos,
            min_section: c.min_section(),
            sections: c.sections.clone(),
            light: c.light.clone(),
        }
    }

    fn write(&self, w: &mut WireWriter) {
        w.int(self.pos.x).int(self.pos.z);
        w.int(self.sections.len() as i32);
        for s in &self.sections {
            let (bits, words) = s.blocks.packed();
            let palette = s.blocks.palette().unwrap_or_default();
            w.int(i32::from(bits)).int(palette.len() as i32);
            for &state in palette {
                w.int(state as i32);
            }
            w.int(words.len() as i32);
            for &word in words {
                w.long(word as i64);
            }
        }
        for i in 0..self.sections.len() {
            let (sky, block) = section_light(&self.light, i);
            for layer in [sky, block] {
                // One byte stands for a layer of the same light everywhere.
                let same = layer.iter().all(|b| *b == layer[0]);
                w.bytes(if same { &layer[..1] } else { &layer });
            }
        }
        for h in heightmaps(&self.sections)[2] {
            w.int(h);
        }
        w.int(self.min_section * 16)
            .int(self.sections.len() as i32 * 16);
        let biomes = self.sections.iter().map(|s| &s.biomes);
        crate::plugin_gen::write_biome_runs(w, biomes);
    }
}

/// A world at the end of one tick.
struct Capture {
    tick: i64,
    dim: u8,
    // The time and the weather or nothing for a world that closed.
    sky: Option<[i64; 2]>,
    frame: Option<Arc<Frame>>,
    chunks: Vec<ChunkCopy>,
}

impl Capture {
    fn write(&self, w: &mut WireWriter) {
        let [time, weather] = self.sky.unwrap_or_default();
        w.int(i32::from(self.sky.is_some())).long(self.tick);
        w.long(time).long(weather).int(self.chunks.len() as i32);
        let here = self.frame.iter().flat_map(|f| &f.entities);
        let here: Vec<&Seen> = here.filter(|e| e.state.dim == self.dim).collect();
        w.int(here.len() as i32);
        for e in here {
            e.write(w);
        }
    }
}

/// Published copies and the captures plugins wait for.
#[derive(Default)]
pub(crate) struct Snapshots {
    tick: AtomicI64,
    // Ticks in which entities are still copied.
    wanted: AtomicI32,
    frame: RwLock<Option<Arc<Frame>>>,
    asked: Mutex<Vec<Ask>>,
    ready: Mutex<HashMap<i64, Arc<Capture>>>,
    done: Mutex<VecDeque<i64>>,
}

impl Snapshots {
    // A finished capture.
    fn capture(&self, id: i64) -> Result<Arc<Capture>, i32> {
        self.ready.lock().get(&id).cloned().ok_or(-1)
    }
}

impl GameHost {
    /// Answers the snapshot call.
    pub(crate) fn snapshot_call(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let s = &self.snapshots;
        match r.int().ok_or(-1)? {
            sub::TICK => {
                w.long(s.tick.load(Ordering::Acquire));
            }
            sub::ENTITY => {
                let (hi, lo) = (r.long().ok_or(-1)?, r.long().ok_or(-1)?);
                let uuid = Uuid::from_u64_pair(hi as u64, lo as u64);
                self.read_frame(Some(uuid), w)?;
            }
            sub::PLAYERS => self.read_frame(None, w)?,
            sub::SUBMIT => {
                let ask = Ask {
                    id: r.long().ok_or(-1)?,
                    dim: self.world_dim(world).ok_or(-1)?,
                    entities: r.int().ok_or(-1)? != 0,
                    chunks: (0..r.int().ok_or(-1)?)
                        .map(|_| Some([r.int()?, r.int()?, r.int()?, r.int()?]))
                        .collect::<Option<_>>()
                        .ok_or(-1)?,
                };
                s.asked.lock().push(ask);
            }
            sub::DONE => {
                let mut done = s.done.lock();
                let n = done.len().min(TOLD);
                w.int(n as i32);
                for id in done.drain(..n) {
                    w.long(id);
                }
            }
            sub::WORLD => s.capture(r.long().ok_or(-1)?)?.write(w),
            sub::CHUNK => {
                let capture = s.capture(r.long().ok_or(-1)?)?;
                let index = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                capture.chunks.get(index).ok_or(-1)?.write(w);
            }
            sub::DROP => {
                s.ready.lock().remove(&r.long().ok_or(-1)?);
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // Answers from the last published tick. The first question reads the game itself.
    fn read_frame(&self, wanted: Option<Uuid>, w: &mut WireWriter) -> Result<(), i32> {
        self.snapshots.wanted.store(PATIENCE, Ordering::Relaxed);
        let frame = self.snapshots.frame.read().clone();
        if let Some(f) = frame {
            f.answer(wanted, w);
            return Ok(());
        }
        world_access::game(|g| {
            let found = g.seen_now(wanted);
            Frame::new(g.plugin_tick() as i64, found).answer(wanted, w);
        })
        .ok_or(NOT_NOW)
    }
}

impl Game {
    // How far each player sees in chunks.
    fn view_distances(&self) -> HashMap<i32, i32> {
        let views = self.views.iter();
        views.map(|(&id, v)| (id, v.view_distance())).collect()
    }

    // Copies what plugins read of every entity.
    fn seen(&self) -> Vec<Seen> {
        let ids = self.entities.ids();
        let entities = &self.entities;
        let views = self.view_distances();
        self.lattice.pool().install(|| {
            pool::filter_map(&ids, 64, |&id| {
                let state = entities.published(id)?.read();
                // Safe because no stage runs at the end of a tick.
                let e = unsafe { entities.get_shared(id) }?;
                Some(Seen::new(e, id, state, &views))
            })
        })
    }

    // Copies one entity or every player on this thread alone.
    fn seen_now(&self, wanted: Option<Uuid>) -> Vec<Seen> {
        let views = self.view_distances();
        let ids = self.entities.ids().into_iter();
        ids.filter_map(|id| {
            // Safe because no tile moves while the game is readable.
            let e = unsafe { self.entities.get_shared(id) }?;
            let asked = wanted.map_or(e.player().is_some(), |uuid| e.uuid == uuid);
            let state = self.entities.published(id).filter(|_| asked)?.read();
            Some(Seen::new(e, id, state, &views))
        })
        .collect()
    }

    /// Publishes the end of a tick to the snapshot service.
    pub(crate) fn publish_snapshots(&mut self) {
        let host = self.host.clone();
        let s = &host.snapshots;
        let tick = self.plugin_tick() as i64;
        let asked = std::mem::take(&mut *s.asked.lock());
        let wanted = s.wanted.load(Ordering::Relaxed) > 0;
        if wanted {
            s.wanted.fetch_sub(1, Ordering::Relaxed);
        }
        let frame = (wanted || asked.iter().any(|a| a.entities))
            .then(|| Arc::new(Frame::new(tick, self.seen())));
        // A frame nobody reads any more goes away.
        *s.frame.write() = frame.clone().filter(|_| wanted);
        s.tick.store(tick, Ordering::Release);
        for ask in asked {
            let capture = self.capture_world(&ask, tick, frame.clone());
            s.ready.lock().insert(ask.id, Arc::new(capture));
            s.done.lock().push_back(ask.id);
            crate::plugin_packets::note_waiting();
        }
    }

    // Copies the wanted parts of a world.
    fn capture_world(&self, ask: &Ask, tick: i64, frame: Option<Arc<Frame>>) -> Capture {
        let map = self.chunk_map_of(ask.dim);
        let mut wanted: BTreeSet<ChunkPos> = BTreeSet::new();
        for &[x0, z0, x1, z1] in &ask.chunks {
            let Some(map) = map else { break };
            let side = |lo: i32, hi: i32| i64::from(hi) - i64::from(lo) + 1;
            if side(x0, x1).saturating_mul(side(z0, z1)) > map.len() as i64 {
                let here = |p: &&ChunkPos| (x0..=x1).contains(&p.x) && (z0..=z1).contains(&p.z);
                wanted.extend(map.keys().filter(here));
            } else {
                wanted.extend((x0..=x1).flat_map(|x| (z0..=z1).map(move |z| ChunkPos::new(x, z))));
            }
        }
        let wanted: Vec<ChunkPos> = wanted.into_iter().collect();
        let chunks = map.map_or_else(Vec::new, |map| {
            self.lattice.pool().install(|| {
                pool::filter_map(&wanted, 4, |at| {
                    // Safe because no stage runs while the copies are made.
                    map.get(at).map(|c| ChunkCopy::new(unsafe { c.get() }))
                })
            })
        });
        Capture {
            tick,
            dim: ask.dim,
            sky: map.map(|_| {
                let [time, weather, ..] = self.glance(ask.dim);
                [time, weather]
            }),
            frame: frame.filter(|_| ask.entities),
            chunks,
        }
    }
}

#[cfg(test)]
#[path = "plugin_snapshots_tests.rs"]
mod tests;
