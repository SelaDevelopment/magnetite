// Ops 136 to 139 of the ABI 4 host call, the rest of the World, Chunk, Server and Player API.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::NOT_NOW;
use crate::world_access;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use std::sync::atomic::{AtomicI32, Ordering};

/// Operation numbers of this module.
pub(crate) mod op {
    /// Void damage, distances, generated structures and the legacy block table.
    pub const WORLD_QUERIES: i32 = 136;
    /// The dragon fight of an end world.
    pub const DRAGON: i32 = 137;
    /// Structure templates of the structure manager.
    pub const TEMPLATE: i32 = 138;
    /// Entity bytes, combat trackers and post effects.
    pub const ENTITY_STATE: i32 = 139;
}

/// The first and the last operation of this module.
pub(crate) const OPS: std::ops::RangeInclusive<i32> = op::WORLD_QUERIES..=op::ENTITY_STATE;

/// Kinds of op 136.
mod kind {
    pub const VOID: i32 = 0;
    pub const SET_VOID: i32 = 1;
    pub const DISTANCES: i32 = 2;
    pub const SET_DISTANCE: i32 = 3;
    pub const STRUCTURES: i32 = 4;
    pub const STRUCTURE_AT: i32 = 5;
    pub const LEGACY: i32 = 6;
    pub const SHAPE: i32 = 7;
}

// Distances plugins set per world, zero for the server value.
static VIEW: [AtomicI32; 256] = [const { AtomicI32::new(0) }; 256];
static SIM: [AtomicI32; 256] = [const { AtomicI32::new(0) }; 256];
static SEND: [AtomicI32; 256] = [const { AtomicI32::new(0) }; 256];

// A distance a plugin set for a world, the server one when it set none.
fn distance_of(table: &[AtomicI32; 256], dim: u8, server: i32) -> i32 {
    match table[dim as usize].load(Ordering::Relaxed) {
        0 => server,
        v => v,
    }
}

/// The view distance of a world, the server one unless a plugin set its own.
pub(crate) fn view_of(dim: u8, server: i32) -> i32 {
    distance_of(&VIEW, dim, server)
}

/// The simulation distance of a world, the server one unless a plugin set its own.
pub(crate) fn sim_of(dim: u8, server: i32) -> i32 {
    distance_of(&SIM, dim, server)
}

/// The distance chunks are sent to players of a world, never beyond its view distance.
pub(crate) fn send_of(dim: u8, server_view: i32) -> i32 {
    let view = view_of(dim, server_view);
    match SEND[dim as usize].load(Ordering::Relaxed) {
        0 => view,
        v => v.min(view),
    }
}

/// Forgets the view or the simulation distances of every world, as a new server value wins.
pub(crate) fn clear_distances(view: bool) {
    let table = if view { &VIEW } else { &SIM };
    for slot in table {
        slot.store(0, Ordering::Relaxed);
    }
    if view {
        for slot in &SEND {
            slot.store(0, Ordering::Relaxed);
        }
    }
}

/// Puts the vanilla void and distance settings back for a world that is created or unloaded.
pub(crate) fn reset_world(dim: u8) {
    magnetite_entity::void_damage::reset(dim);
    for table in [&VIEW, &SIM, &SEND] {
        table[dim as usize].store(0, Ordering::Relaxed);
    }
}

impl GameHost {
    /// Handles one host call of this module.
    pub(crate) fn world_entity_call(
        &self,
        op: i32,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match op {
            op::WORLD_QUERIES => self.world_queries(world, r, w),
            op::DRAGON => self.dragon_call(world, r, w),
            op::TEMPLATE => self.template_call(world, r, w),
            op::ENTITY_STATE => self.entity_state(r, w),
            _ => Err(-1),
        }
    }

    fn world_queries(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let kind = r.int().ok_or(-1)?;
        match kind {
            kind::LEGACY => {
                crate::legacy_blocks::write_table(w);
                return Ok(());
            }
            kind::SHAPE => return crate::legacy_blocks::shape(r, w),
            _ => {}
        }
        let dim = self.world_dim(world).ok_or(-1)?;
        match kind {
            kind::VOID => {
                let (on, amount, offset) = magnetite_entity::void_damage::settings(dim);
                w.int(i32::from(on)).int(amount.to_bits() as i32);
                w.double(offset);
            }
            kind::SET_VOID => {
                let field = r.int().ok_or(-1)?;
                let value = r.long().ok_or(-1)?;
                match field {
                    0 => magnetite_entity::void_damage::set_enabled(dim, value != 0),
                    1 => {
                        let amount = f32::from_bits(value as u32);
                        if !amount.is_finite() {
                            return Err(-1);
                        }
                        magnetite_entity::void_damage::set_amount(dim, amount);
                    }
                    2 => {
                        let offset = f64::from_bits(value as u64);
                        if !offset.is_finite() {
                            return Err(-1);
                        }
                        magnetite_entity::void_damage::set_offset(dim, offset);
                    }
                    _ => return Err(-1),
                }
            }
            kind::DISTANCES => {
                let (view, sim) = self.server_distances();
                w.int(view_of(dim, view))
                    .int(sim_of(dim, sim))
                    .int(send_of(dim, view))
                    .int(SEND[dim as usize].load(Ordering::Relaxed));
            }
            kind::SET_DISTANCE => {
                let field = r.int().ok_or(-1)?;
                let value = r.int().ok_or(-1)?;
                let ok = if field == 2 {
                    value == -1 || (2..=32).contains(&value)
                } else {
                    (2..=32).contains(&value)
                };
                if !ok || !(0..3).contains(&field) {
                    return Err(-1);
                }
                let table = [&VIEW, &SIM, &SEND][field as usize];
                table[dim as usize].store(value.max(0), Ordering::Relaxed);
                if world_access::game_mut(|g| g.apply_world_distances(dim)).is_none() {
                    self.ops.lock().world_queries.distances.push(dim);
                }
            }
            kind::STRUCTURES => {
                let at = ChunkPos::new(r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                let wanted = r.str().ok_or(-1)?.to_owned();
                let found = world_access::game_mut(|g| {
                    g.with_dim(dim, |g| starts_reaching(g, at, &wanted))
                })
                .ok_or(NOT_NOW)?
                .ok_or(-1)?;
                w.int(found.len() as i32);
                for s in found {
                    s.write(w);
                }
            }
            kind::STRUCTURE_AT => {
                let pos = [r.int().ok_or(-1)?, r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                let wanted = r.str().ok_or(-1)?.to_owned();
                let at = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
                let found = world_access::game_mut(|g| {
                    g.with_dim(dim, |g| starts_reaching(g, at, &wanted))
                })
                .ok_or(NOT_NOW)?
                .ok_or(-1)?;
                let hit = found
                    .iter()
                    .any(|s| s.pieces.iter().any(|b| inside(b, pos)));
                w.int(i32::from(hit));
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // The server view and simulation distances as the last commit published them.
    fn server_distances(&self) -> (i32, i32) {
        let ops = self.ops.lock();
        (ops.world_queries.server_view, ops.world_queries.server_sim)
    }
}

/// Work of this module that waits for the main window, and what plugins read without the game.
pub(crate) struct WorldQueries {
    /// Worlds whose distances changed.
    distances: Vec<u8>,
    /// The server view distance.
    server_view: i32,
    /// The server simulation distance.
    server_sim: i32,
}

impl Default for WorldQueries {
    fn default() -> Self {
        Self {
            distances: Vec::new(),
            server_view: 10,
            server_sim: 10,
        }
    }
}

/// A generated structure start as plugins see it.
pub(crate) struct FoundStart {
    pub name: String,
    pub bbox: [i32; 6],
    pub pieces: Vec<[i32; 6]>,
    /// Plugin data kept on the start.
    pub values: Compound,
}

impl FoundStart {
    fn write(&self, w: &mut WireWriter) {
        w.str(&self.name);
        for v in self.bbox {
            w.int(v);
        }
        w.int(self.pieces.len() as i32);
        for p in &self.pieces {
            for v in p {
                w.int(*v);
            }
        }
        let mut bytes = Vec::new();
        magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(self.values.clone())));
        w.bytes(&bytes);
    }
}

fn inside(b: &[i32; 6], p: [i32; 3]) -> bool {
    (b[0]..=b[3]).contains(&p[0]) && (b[1]..=b[4]).contains(&p[1]) && (b[2]..=b[5]).contains(&p[2])
}

fn bbox_of(t: Option<&Tag>) -> Option<[i32; 6]> {
    match t? {
        Tag::IntArray(a) if a.len() == 6 => Some([a[0], a[1], a[2], a[3], a[4], a[5]]),
        _ => None,
    }
}

// The saved structure data of a chunk, loading it first.
fn chunk_structures(g: &mut Game, at: ChunkPos) -> Option<Compound> {
    g.ensure_chunk(at);
    let cell = g.chunks.get(&at)?;
    // Safe because this runs in the main window while no stage holds chunks.
    Some(unsafe { cell.get() }.meta.structures.clone())
}

/// The valid starts that reach a chunk, of one structure or all for an empty name, like vanilla.
pub(crate) fn starts_reaching(g: &mut Game, at: ChunkPos, wanted: &str) -> Vec<FoundStart> {
    let Some(here) = chunk_structures(g, at) else {
        return Vec::new();
    };
    let Some(Tag::Compound(refs)) = here.get("References") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, keys) in refs {
        if !wanted.is_empty() && name != wanted {
            continue;
        }
        let Tag::LongArray(keys) = keys else {
            continue;
        };
        for &key in keys {
            let start = ChunkPos::new(key as i32, (key >> 32) as i32);
            let Some(data) = chunk_structures(g, start) else {
                continue;
            };
            let Some(Tag::Compound(starts)) = data.get("starts") else {
                continue;
            };
            if let Some(s) = starts.get(name).and_then(Tag::as_compound)
                && let Some(found) = read_start(name, s)
            {
                out.push(found);
            }
        }
    }
    out
}

// A saved start with its pieces, none for an invalid one without pieces.
fn read_start(name: &str, s: &Compound) -> Option<FoundStart> {
    if s.get("id").and_then(Tag::as_str) == Some("INVALID") {
        return None;
    }
    let Some(Tag::List(children)) = s.get("Children") else {
        return None;
    };
    let pieces: Vec<[i32; 6]> = children
        .iter()
        .filter_map(|c| bbox_of(c.as_compound()?.get("BB")))
        .collect();
    let first = *pieces.first()?;
    let bbox = pieces.iter().fold(first, |a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].min(b[2]),
            a[3].max(b[3]),
            a[4].max(b[4]),
            a[5].max(b[5]),
        ]
    });
    let values = s
        .get("PublicBukkitValues")
        .and_then(Tag::as_compound)
        .cloned()
        .unwrap_or_default();
    Some(FoundStart {
        name: name.to_owned(),
        bbox,
        pieces,
        values,
    })
}

/// Takes one reference of a structure start in a chunk when it has none, like tryAddReference.
pub(crate) fn take_reference(g: &mut Game, start: ChunkPos, name: &str) -> bool {
    g.ensure_chunk(start);
    let Some(cell) = g.chunks.get_mut(&start) else {
        return false;
    };
    let chunk = cell.inner_mut();
    let Some(Tag::Compound(starts)) = chunk.meta.structures.get_mut("starts") else {
        return false;
    };
    let Some(Tag::Compound(s)) = starts.get_mut(name) else {
        return false;
    };
    let valid = matches!(s.get("Children"), Some(Tag::List(l)) if !l.is_empty());
    let refs = s.get("references").and_then(Tag::as_i64).unwrap_or(0);
    // A vanilla start may be referenced once.
    if !valid || refs >= 1 {
        return false;
    }
    s.insert("references".into(), Tag::Int(refs as i32 + 1));
    chunk.unsaved = true;
    true
}

impl Game {
    /// Sends the view, send and simulation distances of a world to its players.
    pub(crate) fn apply_world_distances(&mut self, dim: u8) {
        use magnetite_protocol::packets::play::{SetChunkCacheRadius, SetSimulationDistance};
        let send = send_of(dim, self.config.view_distance);
        let sim = sim_of(dim, self.config.simulation_distance);
        for v in self.views.values_mut() {
            if v.dim != dim {
                continue;
            }
            v.set_server_view(send);
            v.link.send(&SetChunkCacheRadius { radius: send });
            v.link.send(&SetSimulationDistance { distance: sim });
        }
    }

    /// Runs the changes of this module plugins queued outside the main window.
    pub(crate) fn apply_world_query_ops(&mut self) {
        let dims = {
            let mut ops = self.host.ops.lock();
            ops.world_queries.server_view = self.config.view_distance;
            ops.world_queries.server_sim = self.config.simulation_distance;
            std::mem::take(&mut ops.world_queries.distances)
        };
        for dim in dims {
            self.apply_world_distances(dim);
        }
    }
}

#[cfg(test)]
#[path = "host_world_queries_jvm_tests.rs"]
mod jvm_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_distances_fall_back_to_the_server() {
        let dim = 201;
        reset_world(dim);
        assert_eq!(view_of(dim, 10), 10);
        assert_eq!(sim_of(dim, 6), 6);
        assert_eq!(send_of(dim, 10), 10);
        VIEW[dim as usize].store(8, Ordering::Relaxed);
        SEND[dim as usize].store(12, Ordering::Relaxed);
        assert_eq!(send_of(dim, 10), 8, "send never passes the view distance");
        SEND[dim as usize].store(4, Ordering::Relaxed);
        assert_eq!(send_of(dim, 10), 4);
        reset_world(dim);
        assert_eq!(view_of(dim, 10), 10);
    }

    #[test]
    fn saved_starts_read_like_vanilla() {
        let mut child = Compound::new();
        child.insert("BB".into(), Tag::IntArray(vec![0, 60, 0, 10, 70, 10]));
        let mut other = Compound::new();
        other.insert("BB".into(), Tag::IntArray(vec![-5, 50, 3, 2, 64, 20]));
        let mut s = Compound::new();
        s.insert("id".into(), Tag::String("minecraft:igloo".into()));
        s.insert(
            "Children".into(),
            Tag::List(vec![Tag::Compound(child), Tag::Compound(other)]),
        );
        let found = read_start("minecraft:igloo", &s).expect("valid");
        assert_eq!(found.bbox, [-5, 50, 0, 10, 70, 20]);
        assert_eq!(found.pieces.len(), 2);
        assert!(inside(&found.pieces[0], [10, 70, 10]));
        assert!(!inside(&found.pieces[0], [11, 70, 10]));
        let mut empty = Compound::new();
        empty.insert("Children".into(), Tag::List(Vec::new()));
        assert!(read_start("minecraft:igloo", &empty).is_none());
    }
}
