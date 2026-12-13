// Points of interest of loaded chunks, like the vanilla PoiManager, saved when chunks unload.

use magnetite_anvil::{IoWorker, RegionStorage};
use magnetite_data::poi::{self, PoiType};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{Chunk, ChunkPos};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

/// One point of interest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PoiRecord {
    /// Block position.
    pub pos: [i32; 3],
    /// Its type.
    pub kind: &'static PoiType,
    /// Tickets left for villagers to claim.
    pub free_tickets: i32,
}

impl PoiRecord {
    fn new(pos: [i32; 3], kind: &'static PoiType) -> Self {
        Self {
            pos,
            kind,
            free_tickets: kind.max_tickets,
        }
    }
}

/// Points of interest by chunk.
#[derive(Default)]
pub(crate) struct PoiIndex {
    by_chunk: HashMap<ChunkPos, Vec<PoiRecord>>,
    // Chunks whose records changed since they were written.
    dirty: HashSet<ChunkPos>,
    io: Option<Arc<IoWorker>>,
    /// Positions whose record changed, kept only while an operator watches points of interest.
    pub(crate) debug_log: Option<Vec<[i32; 3]>>,
}

/// Most changed positions the debug log keeps between two debug passes.
const DEBUG_LOG_MAX: usize = 4096;

// Saved free tickets of a chunk by position and type.
fn saved_tickets(tag: &Compound) -> HashMap<([i32; 3], String), i32> {
    let mut out = HashMap::new();
    let Some(Tag::Compound(sections)) = tag.get("Sections") else {
        return out;
    };
    for sec in sections.values().filter_map(Tag::as_compound) {
        let Some(Tag::List(records)) = sec.get("Records") else {
            continue;
        };
        for r in records.iter().filter_map(Tag::as_compound) {
            if let (Some(Tag::IntArray(p)), Some(kind)) =
                (r.get("pos"), r.get("type").and_then(Tag::as_str))
                && p.len() == 3
            {
                let free = r.get("free_tickets").and_then(Tag::as_i64).unwrap_or(0) as i32;
                out.insert(([p[0], p[1], p[2]], kind.to_owned()), free);
            }
        }
    }
    out
}

// Saved form of the records of one chunk, like a vanilla poi region entry.
fn chunk_tag(records: &[PoiRecord]) -> Compound {
    let mut sections: BTreeMap<i32, Vec<Tag>> = BTreeMap::new();
    for r in records {
        let mut c = Compound::new();
        c.insert("pos".into(), Tag::IntArray(r.pos.to_vec()));
        c.insert("type".into(), Tag::String(r.kind.name.clone()));
        c.insert("free_tickets".into(), Tag::Int(r.free_tickets));
        sections
            .entry(r.pos[1] >> 4)
            .or_default()
            .push(Tag::Compound(c));
    }
    let mut secs = Compound::new();
    for (y, list) in sections {
        let mut sec = Compound::new();
        sec.insert("Valid".into(), Tag::Byte(1));
        sec.insert("Records".into(), Tag::List(list));
        secs.insert(y.to_string(), Tag::Compound(sec));
    }
    let mut root = Compound::new();
    root.insert("Sections".into(), Tag::Compound(secs));
    root.insert(
        "DataVersion".into(),
        Tag::Int(magnetite_anvil::DATA_VERSION),
    );
    root
}

// True for points villages are made of, the village point of interest tag.
fn is_village(kind: &PoiType) -> bool {
    magnetite_command::cond::in_tag("point_of_interest_type", "minecraft:village", &kind.name)
}

impl PoiIndex {
    /// Opens the poi region folder of a dimension folder, once.
    pub(crate) fn open(&mut self, dim_dir: &Path, compression: magnetite_anvil::Compression) {
        if self.io.is_none() {
            let storage = RegionStorage::new(dim_dir.join("poi"), compression);
            self.io = Some(Arc::new(IoWorker::new(storage, "poi")));
        }
    }

    /// Queues the records of a chunk for writing when they changed.
    pub(crate) fn save_chunk(&mut self, pos: ChunkPos) {
        if !self.dirty.remove(&pos) {
            return;
        }
        let Some(io) = &self.io else {
            return;
        };
        match self.by_chunk.get(&pos) {
            Some(list) => io.store(pos.x, pos.z, Arc::new(chunk_tag(list))),
            None => io.remove(pos.x, pos.z),
        }
    }

    /// Queues every changed chunk, for a full save.
    pub(crate) fn save_all(&mut self) {
        let all: Vec<ChunkPos> = self.dirty.iter().copied().collect();
        for p in all {
            self.save_chunk(p);
        }
    }

    /// Indexes every point of interest block of a chunk that just loaded.
    pub(crate) fn scan(&mut self, chunk: &Chunk) {
        let pos = chunk.pos;
        // Saved records keep their tickets when the block still holds the same type.
        let saved = match &self.io {
            Some(io) if io.contains(pos.x, pos.z) => io
                .load(pos.x, pos.z)
                .ok()
                .flatten()
                .map(|t| saved_tickets(&t))
                .unwrap_or_default(),
            _ => HashMap::new(),
        };
        let mut found = Vec::new();
        let mut kept = 0;
        for (si, s) in chunk.sections.iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            let y0 = chunk.section_y(si);
            s.blocks.for_each_where(
                |v| poi::of_state(v).is_some(),
                |i, v| {
                    if let Some(kind) = poi::of_state(v) {
                        let at = [
                            pos.x * 16 + (i & 15) as i32,
                            y0 + (i >> 8) as i32,
                            pos.z * 16 + ((i >> 4) & 15) as i32,
                        ];
                        let mut r = PoiRecord::new(at, kind);
                        if let Some(&free) = saved.get(&(at, kind.name.clone())) {
                            r.free_tickets = free;
                            kept += 1;
                        }
                        found.push(r);
                    }
                },
            );
        }
        // Records that do not match the saved ones are written again, like the consistency check.
        if kept != found.len() || kept != saved.len() {
            self.dirty.insert(pos);
        }
        if found.is_empty() {
            self.by_chunk.remove(&pos);
        } else {
            self.by_chunk.insert(pos, found);
        }
    }

    /// Saves and forgets a chunk that unloaded.
    pub(crate) fn remove_chunk(&mut self, pos: ChunkPos) {
        self.save_chunk(pos);
        self.by_chunk.remove(&pos);
    }

    /// Updates the records after one block changed.
    pub(crate) fn changed(&mut self, pos: [i32; 3], old: u32, now: u32) {
        let (was, is) = (poi::of_state(old), poi::of_state(now));
        if was.is_none() && is.is_none() {
            return;
        }
        let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        self.dirty.insert(cpos);
        self.note_debug(pos);
        let list = self.by_chunk.entry(cpos).or_default();
        list.retain(|r| r.pos != pos);
        if let Some(kind) = is {
            list.push(PoiRecord::new(pos, kind));
        }
        if list.is_empty() {
            self.by_chunk.remove(&cpos);
        }
    }

    /// Records of one chunk.
    pub(crate) fn in_chunk(&self, pos: ChunkPos) -> &[PoiRecord] {
        self.by_chunk.get(&pos).map_or(&[], Vec::as_slice)
    }

    /// Matching records within a radius, in the search order of the vanilla getInRange.
    pub(crate) fn in_range(
        &self,
        wanted: impl Fn(&PoiType) -> bool,
        center: [i32; 3],
        radius: i32,
    ) -> Vec<PoiRecord> {
        let r = radius.div_euclid(16) + 1;
        let (cx, cz) = (center[0] >> 4, center[2] >> 4);
        let max = i64::from(radius) * i64::from(radius);
        let mut out = Vec::new();
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                let mut list: Vec<&PoiRecord> = self.in_chunk(ChunkPos::new(x, z)).iter().collect();
                // Sections are searched from the bottom up.
                list.sort_by_key(|p| p.pos[1] >> 4);
                for p in list {
                    let d: Vec<i64> = (0..3).map(|i| i64::from(p.pos[i] - center[i])).collect();
                    if d[0].abs() > i64::from(radius) || d[2].abs() > i64::from(radius) {
                        continue;
                    }
                    if d.iter().map(|v| v * v).sum::<i64>() <= max && wanted(p.kind) {
                        out.push(*p);
                    }
                }
            }
        }
        out
    }

    /// The record at a block.
    pub(crate) fn at(&self, pos: [i32; 3]) -> Option<PoiRecord> {
        self.in_chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
            .iter()
            .find(|r| r.pos == pos)
            .copied()
    }

    // Changes the free tickets of the record at a block within its limits.
    fn tickets(&mut self, pos: [i32; 3], change: i32) -> bool {
        let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        let Some(r) = self
            .by_chunk
            .get_mut(&cpos)
            .and_then(|l| l.iter_mut().find(|r| r.pos == pos))
        else {
            return false;
        };
        let next = r.free_tickets + change;
        if next < 0 || next > r.kind.max_tickets {
            return false;
        }
        r.free_tickets = next;
        self.dirty.insert(cpos);
        self.note_debug(pos);
        true
    }

    // Remembers a changed record for the debug pass while one runs.
    fn note_debug(&mut self, pos: [i32; 3]) {
        if let Some(log) = &mut self.debug_log
            && log.len() < DEBUG_LOG_MAX
        {
            log.push(pos);
        }
    }

    /// Claims one ticket of the record at a block, like PoiManager take.
    pub(crate) fn take(&mut self, pos: [i32; 3]) -> bool {
        self.tickets(pos, -1)
    }

    /// Gives back one ticket of the record at a block, like PoiManager release.
    pub(crate) fn release(&mut self, pos: [i32; 3]) -> bool {
        self.tickets(pos, 1)
    }

    /// Village points a villager claimed within a radius, as find searches them.
    pub(crate) fn village_points(&self, center: [i32; 3], radius: i32, out: &mut Vec<[i32; 3]>) {
        out.extend(
            self.in_range(is_village, center, radius)
                .into_iter()
                .filter(|r| r.free_tickets < r.kind.max_tickets)
                .map(|r| r.pos),
        );
    }

    /// Sections within a section radius holding a village point a villager claimed.
    pub(crate) fn village_sections(&self, center: [i32; 3], radius: i32, out: &mut Vec<[i32; 3]>) {
        for cz in center[2] - radius..=center[2] + radius {
            for cx in center[0] - radius..=center[0] + radius {
                for r in self.in_chunk(ChunkPos::new(cx, cz)) {
                    let s = [r.pos[0] >> 4, r.pos[1] >> 4, r.pos[2] >> 4];
                    if (s[1] - center[1]).abs() > radius
                        || r.free_tickets >= r.kind.max_tickets
                        || out.contains(&s)
                    {
                        continue;
                    }
                    if is_village(r.kind) {
                        out.push(s);
                    }
                }
            }
        }
    }

    /// The closest record of a matching type within a radius, as findClosestWithType searches.
    pub(crate) fn find_closest(
        &self,
        wanted: impl Fn(&PoiType) -> bool,
        center: [i32; 3],
        radius: i32,
    ) -> Option<PoiRecord> {
        let sq = |p: &PoiRecord| {
            (0..3)
                .map(|i| i64::from(p.pos[i] - center[i]).pow(2))
                .sum::<i64>()
        };
        let mut best: Option<PoiRecord> = None;
        for p in self.in_range(wanted, center, radius) {
            if best.as_ref().is_none_or(|b| sq(&p) < sq(b)) {
                best = Some(p);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_block_changes() {
        let bell = poi::by_name("minecraft:meeting").expect("meeting poi");
        let state = bell.states[0];
        let mut idx = PoiIndex::default();
        idx.changed([5, 70, 5], 0, state);
        idx.changed([40, 70, 5], 0, state);
        let near = idx.find_closest(|t| t.name == "minecraft:meeting", [0, 64, 0], 256);
        assert_eq!(near.map(|r| r.pos), Some([5, 70, 5]));
        idx.changed([5, 70, 5], state, 0);
        let near = idx.find_closest(|t| t.name == "minecraft:meeting", [0, 64, 0], 256);
        assert_eq!(near.map(|r| r.pos), Some([40, 70, 5]));
        assert!(idx.find_closest(|_| true, [10_000, 64, 0], 256).is_none());
    }

    #[test]
    fn tickets_survive_a_save() {
        let home = poi::by_name("minecraft:home").expect("home poi");
        let mut r = PoiRecord::new([1, 70, 2], home);
        assert_eq!(r.free_tickets, 1);
        r.free_tickets = 0;
        let back = saved_tickets(&chunk_tag(&[r]));
        assert_eq!(
            back.get(&([1, 70, 2], "minecraft:home".to_owned())),
            Some(&0)
        );
    }
}
