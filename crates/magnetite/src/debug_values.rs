// Chunk debug values for subscribed operators, the structures and raid centers of tracked chunks.

use crate::game::Game;
use magnetite_nbt::Tag;
use magnetite_protocol::packets::play::{
    DebugBoundingBox, DebugChunkValue, DebugStructureInfo, DebugStructurePiece, DebugUpdate,
    DebugValue, PackedChunkPos,
};
use magnetite_protocol::types::BlockPos;
use magnetite_world::ChunkPos;
use std::collections::{HashMap, HashSet};

/// Registry id of the raids subscription.
const RAIDS: i32 = 11;
/// Registry id of the structures subscription.
const STRUCTURES: i32 = 12;

/// What each subscribed operator got, and the raid centers last sent.
#[derive(Default)]
pub(crate) struct ChunkValues {
    /// Per player, the chunks whose values it got.
    seen: HashMap<i32, Tracked>,
    /// Raid centers last sent per world and chunk, only chunks that had some.
    raids: HashMap<(u8, ChunkPos), Vec<BlockPos>>,
}

/// The chunks one operator got values for.
struct Tracked {
    dim: u8,
    raids: bool,
    structures: bool,
    /// View version at the last scan, none before the first.
    version: Option<u64>,
    chunks: HashSet<ChunkPos>,
}

/// One subscriber this tick, its id, world and the chunk subscriptions it wants.
struct Sub {
    id: i32,
    dim: u8,
    raids: bool,
    structures: bool,
}

fn block_pos(p: [i32; 3]) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn packet(chunk: ChunkPos, value: DebugValue) -> DebugChunkValue {
    DebugChunkValue {
        chunk: PackedChunkPos {
            x: chunk.x,
            z: chunk.z,
        },
        update: DebugUpdate::Set(value),
    }
}

/// The structure starts of a chunk with their pieces, like the vanilla LevelChunk value.
pub(crate) fn structures(chunk: &magnetite_world::Chunk) -> Vec<DebugStructureInfo> {
    let Some(Tag::Compound(starts)) = chunk.meta.structures.get("starts") else {
        return Vec::new();
    };
    let boxed = |b: &[i32]| DebugBoundingBox {
        min: block_pos([b[0], b[1], b[2]]),
        max: block_pos([b[3], b[4], b[5]]),
    };
    let mut out = Vec::new();
    for start in starts.values() {
        let Tag::Compound(start) = start else {
            continue;
        };
        if matches!(start.get("id"), Some(Tag::String(id)) if id == "INVALID") {
            continue;
        }
        let Some(Tag::List(children)) = start.get("Children") else {
            continue;
        };
        let boxes: Vec<&[i32]> = children
            .iter()
            .filter_map(|c| match c {
                Tag::Compound(c) => match c.get("BB") {
                    Some(Tag::IntArray(b)) if b.len() == 6 => Some(b.as_slice()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let Some(first) = boxes.first() else {
            continue;
        };
        // The start box holds every piece, like vanilla encapsulatingBoxes.
        let mut all = [first[0], first[1], first[2], first[3], first[4], first[5]];
        for b in &boxes {
            for i in 0..3 {
                all[i] = all[i].min(b[i]);
                all[i + 3] = all[i + 3].max(b[i + 3]);
            }
        }
        out.push(DebugStructureInfo {
            bounds: boxed(&all),
            pieces: boxes
                .iter()
                .enumerate()
                .map(|(i, b)| DebugStructurePiece {
                    bounds: boxed(b),
                    is_start: i == 0,
                })
                .collect(),
        });
    }
    out
}

impl Game {
    /// Sends chunk debug values to subscribed operators. Does nothing while nobody subscribes.
    pub(crate) fn debug_chunk_values(&mut self) {
        let subs: Vec<Sub> = {
            let lists = self.lists.lock();
            self.admin
                .debug
                .iter()
                .filter_map(|(&id, wanted)| {
                    let v = self.views.get(&id)?;
                    let (raids, structures) =
                        (wanted.contains(&RAIDS), wanted.contains(&STRUCTURES));
                    // Only operators get debug data, like vanilla hasRequiredPermissions.
                    ((raids || structures) && lists.level(v.link.uuid()) > 0).then_some(Sub {
                        id,
                        dim: v.dim,
                        raids,
                        structures,
                    })
                })
                .collect()
        };
        if subs.is_empty() {
            // Like the vanilla synchronizers going to sleep, everything starts over later.
            if !self.admin.chunk_values.seen.is_empty() || !self.admin.chunk_values.raids.is_empty()
            {
                self.admin.chunk_values = ChunkValues::default();
            }
            return;
        }
        self.raid_changes(&subs);
        self.new_chunks(&subs);
    }

    // Sends raid centers that moved to subscribers that already got the chunk.
    fn raid_changes(&mut self, subs: &[Sub]) {
        let mut now: HashMap<(u8, ChunkPos), Vec<BlockPos>> = HashMap::new();
        let dims: HashSet<u8> = subs.iter().filter(|s| s.raids).map(|s| s.dim).collect();
        for &dim in &dims {
            for c in self.raids.centers(dim) {
                now.entry((dim, ChunkPos::new(c[0] >> 4, c[2] >> 4)))
                    .or_default()
                    .push(block_pos(c));
            }
        }
        let values = &mut self.admin.chunk_values;
        let changed: Vec<(u8, ChunkPos)> = now
            .keys()
            .chain(values.raids.keys())
            .filter(|&&k| now.get(&k) != values.raids.get(&k))
            .copied()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for (dim, chunk) in changed {
            let list = now.get(&(dim, chunk)).cloned().unwrap_or_default();
            let bytes = std::sync::Arc::new(magnetite_protocol::Packet::to_bytes(&packet(
                chunk,
                DebugValue::Raids(list),
            )));
            for s in subs.iter().filter(|s| s.raids && s.dim == dim) {
                let got = values
                    .seen
                    .get(&s.id)
                    .is_some_and(|t| t.raids && t.dim == dim && t.chunks.contains(&chunk));
                if got && let Some(v) = self.views.get(&s.id) {
                    v.link.send_raw(bytes.clone());
                }
            }
        }
        values.raids = now;
    }

    // Sends the values of chunks each subscriber started tracking since the last scan.
    fn new_chunks(&mut self, subs: &[Sub]) {
        let values = &mut self.admin.chunk_values;
        values.seen.retain(|id, _| subs.iter().any(|s| s.id == *id));
        // Fresh chunks per subscriber, found from the view without touching chunk data.
        let mut fresh: Vec<(i32, u8, Vec<ChunkPos>)> = Vec::new();
        for s in subs {
            let Some(v) = self.views.get(&s.id) else {
                continue;
            };
            let t = values.seen.entry(s.id).or_insert_with(|| Tracked {
                dim: s.dim,
                raids: s.raids,
                structures: s.structures,
                version: None,
                chunks: HashSet::new(),
            });
            if (t.dim, t.raids, t.structures) != (s.dim, s.raids, s.structures) {
                *t = Tracked {
                    dim: s.dim,
                    raids: s.raids,
                    structures: s.structures,
                    version: None,
                    chunks: HashSet::new(),
                };
            }
            let version = v.chunks_version();
            if t.version == Some(version) {
                continue;
            }
            t.version = Some(version);
            t.chunks.retain(|&c| v.has_chunk(c));
            let Some(center) = v.center() else {
                continue;
            };
            let r = v.view_distance() + 1;
            let mut list = Vec::new();
            for dx in -r..=r {
                for dz in -r..=r {
                    let c = ChunkPos::new(center.x + dx, center.z + dz);
                    if v.has_chunk(c) && t.chunks.insert(c) {
                        list.push(c);
                    }
                }
            }
            if !list.is_empty() {
                fresh.push((s.id, s.dim, list));
            }
        }
        for (id, dim, chunks) in fresh {
            let Some(s) = subs.iter().find(|s| s.id == id) else {
                continue;
            };
            let mut packets = Vec::new();
            if s.raids {
                for &c in &chunks {
                    let list = self
                        .admin
                        .chunk_values
                        .raids
                        .get(&(dim, c))
                        .cloned()
                        .unwrap_or_default();
                    packets.push(packet(c, DebugValue::Raids(list)));
                }
            }
            if s.structures {
                let found = self.with_dim(dim, |g| {
                    chunks
                        .iter()
                        .filter_map(|c| {
                            let cell = g.chunks.get(c)?;
                            // Safe because this runs on the tick thread outside the stages.
                            let list = structures(unsafe { cell.get() });
                            (!list.is_empty()).then(|| packet(*c, DebugValue::Structures(list)))
                        })
                        .collect::<Vec<_>>()
                });
                packets.extend(found.unwrap_or_default());
            }
            if let Some(v) = self.views.get(&id) {
                for p in &packets {
                    v.link.send(p);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_nbt::Compound;

    #[test]
    fn structure_value_from_saved_starts() {
        let mut chunk = magnetite_world::Chunk::new(ChunkPos::new(0, 0), 0);
        let piece = |bb: [i32; 6]| {
            let mut c = Compound::new();
            c.insert("BB".into(), Tag::IntArray(bb.to_vec()));
            Tag::Compound(c)
        };
        let mut start = Compound::new();
        start.insert("id".into(), Tag::String("minecraft:village_plains".into()));
        start.insert(
            "Children".into(),
            Tag::List(vec![
                piece([0, 60, 0, 8, 70, 8]),
                piece([-4, 62, 2, 2, 66, 20]),
            ]),
        );
        let mut starts = Compound::new();
        starts.insert("minecraft:village_plains".into(), Tag::Compound(start));
        chunk
            .meta
            .structures
            .insert("starts".into(), Tag::Compound(starts));
        let found = structures(&chunk);
        assert_eq!(found.len(), 1);
        let s = &found[0];
        assert_eq!(s.bounds.min, block_pos([-4, 60, 0]));
        assert_eq!(s.bounds.max, block_pos([8, 70, 20]));
        assert_eq!(
            s.pieces.iter().map(|p| p.is_start).collect::<Vec<_>>(),
            [true, false]
        );
        assert!(structures(&magnetite_world::Chunk::new(ChunkPos::new(1, 0), 0)).is_empty());
    }
}
