use super::StructureStart;
use super::geom::Pos;
use super::level::{BlockEntity, EntitySpawn, FeatureRunner, Placed};
use magnetite_world::{Chunk, ChunkPos};

/// Who places a structure start.
#[derive(Clone, Copy)]
pub enum PlacedBy<'a> {
    /// World generation with a runner for jigsaw feature elements.
    World(Option<&'a dyn FeatureRunner>),
    Command,
}

/// Plugins that watch structures.
pub trait StructureEvents: Send + Sync {
    /// Whether a start that was just made may stay.
    fn starts(&self, start: &StructureStart) -> bool;
    /// Tells that a start goes into a chunk. Some when plugins change what it places.
    fn places(&self, start: &StructureStart, chunk: ChunkPos, command: bool) -> Option<i32>;
    /// Runs the changes of plugins over a placement.
    fn transform(&self, token: i32, placement: &Placement) -> Option<Transformed>;
}

/// What a structure start puts into one chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// The chunk.
    pub chunk: ChunkPos,
    /// Lowest y of the states.
    pub min_y: i32,
    /// Block states before the placement by y, z and x.
    pub before: Vec<u32>,
    /// Blocks that change with their new state.
    pub blocks: Vec<(Pos, u32)>,
    /// Block entities of the chunk after the placement.
    pub tiles: Vec<BlockEntity>,
    /// Entities of the start.
    pub entities: Vec<EntitySpawn>,
}

/// What plugins made of a placement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transformed {
    /// Every block state of the chunk by y, z and x.
    pub states: Vec<u32>,
    /// Every block entity of the chunk.
    pub tiles: Vec<BlockEntity>,
    /// Entities to spawn.
    pub entities: Vec<EntitySpawn>,
}

impl Placement {
    /// Notes a chunk before a start is placed.
    pub(super) fn begin(chunk: &Chunk, min_y: i32, height: i32) -> Self {
        Self {
            chunk: chunk.pos,
            min_y,
            before: cells(min_y, height).map(|c| at(chunk, c)).collect(),
            blocks: Vec::new(),
            tiles: Vec::new(),
            entities: Vec::new(),
        }
    }

    fn holds(&self, p: Pos) -> bool {
        (p.0 >> 4, p.2 >> 4) == (self.chunk.x, self.chunk.z)
    }

    /// Lets plugins change what was placed since the beginning.
    pub(super) fn finish(
        mut self,
        events: &dyn StructureEvents,
        token: i32,
        chunk: &mut Chunk,
        out: &mut Placed,
        entities: usize,
    ) {
        let height = (self.before.len() / 256) as i32;
        let (bx, bz) = (self.chunk.x * 16, self.chunk.z * 16);
        for (c, old) in cells(self.min_y, height).zip(&self.before) {
            let new = at(chunk, c);
            if new != *old {
                self.blocks.push(((bx + c.0, c.1, bz + c.2), new));
            }
        }
        let tiles = out.block_entities.iter().filter(|b| self.holds(b.pos));
        self.tiles = tiles.cloned().collect();
        self.entities = out.entities[entities..].to_vec();
        let Some(changed) = events.transform(token, &self) else {
            return;
        };
        for (c, new) in cells(self.min_y, height).zip(&changed.states) {
            if at(chunk, c) != *new {
                chunk.set_block(c.0 as usize, c.1, c.2 as usize, *new);
            }
        }
        out.block_entities.retain(|b| !self.holds(b.pos));
        out.block_entities.extend(changed.tiles);
        out.entities.truncate(entities);
        out.entities.extend(changed.entities);
    }
}

// Block positions of a chunk column by y, z and x.
fn cells(min_y: i32, height: i32) -> impl Iterator<Item = (i32, i32, i32)> {
    (min_y..min_y + height).flat_map(|y| (0..16).flat_map(move |z| (0..16).map(move |x| (x, y, z))))
}

fn at(chunk: &Chunk, c: (i32, i32, i32)) -> u32 {
    chunk.block(c.0 as usize, c.1, c.2 as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{Dimension, WorldGenerator};
    use crate::structure::StructureGenerator;
    use std::sync::{Arc, Mutex};

    const STONE: u32 = 1;

    #[derive(Default)]
    struct Watcher {
        refuse: bool,
        seen: Mutex<Vec<String>>,
    }

    impl StructureEvents for Watcher {
        fn starts(&self, start: &StructureStart) -> bool {
            self.seen.lock().unwrap().push(start.structure.clone());
            !self.refuse
        }

        fn places(&self, _: &StructureStart, _: ChunkPos, command: bool) -> Option<i32> {
            command.then_some(4)
        }

        // Everything the start places turns into stone.
        fn transform(&self, token: i32, placement: &Placement) -> Option<Transformed> {
            assert_eq!(token, 4);
            assert!(!placement.blocks.is_empty());
            let mut states = placement.before.clone();
            for ((x, y, z), _) in &placement.blocks {
                let row = ((y - placement.min_y) * 16 + (z & 15)) * 16 + (x & 15);
                states[row as usize] = STONE;
            }
            Some(Transformed {
                states,
                ..Default::default()
            })
        }
    }

    // The first chunk near the origin with a start.
    fn start_near(g: &WorldGenerator) -> (ChunkPos, StructureStart) {
        let sg = StructureGenerator::new(g);
        (0..1600)
            .map(|i| ChunkPos::new(i % 40, i / 40))
            .find_map(|p| Some((p, sg.starts_in_chunk(p).into_iter().next()?)))
            .expect("a structure")
    }

    #[test]
    fn a_search_skips_foreign_structures_and_refused_starts() {
        let names = ["village_plains", "ruined_portal", "ruined_portal_nether"]
            .map(|n| format!("minecraft:{n}"));
        for refuse in [false, true] {
            let g = WorldGenerator::new(Dimension::Nether, 5).unwrap();
            let watcher = Arc::new(Watcher {
                refuse,
                ..Default::default()
            });
            g.set_structure_events(watcher.clone());
            let sg = StructureGenerator::new(&g);
            let find = || sg.locate(&names, [0, 64, 0], 2, |_, _, _| true);
            let found = find();
            assert_eq!(found.is_none(), refuse);
            assert!(found.iter().all(|f| f.1 == names[2]));
            // Plugins hear about each start once.
            let asked = watcher.seen.lock().unwrap().len();
            assert!(asked > 0);
            assert_eq!(find(), found);
            assert_eq!(watcher.seen.lock().unwrap().len(), asked);
            // Starts made a second time keep the first answer.
            sg.trim_shared([]);
            assert_eq!(find(), found);
            assert_eq!(watcher.seen.lock().unwrap().len(), asked);
        }
    }

    #[test]
    fn dropped_starts_come_back_the_same() {
        let g = WorldGenerator::new(Dimension::Overworld, 5).unwrap();
        let (pos, _) = start_near(&g);
        let starts = Arc::default();
        let sg = StructureGenerator::with_starts(&g, &starts);
        let near = ChunkPos::new(pos.x + 3, pos.z - 4);
        let boxes = || {
            let all = sg
                .starts_reaching(near)
                .into_iter()
                .chain(sg.cached_starts(pos).to_vec());
            all.map(|s| (s.structure.clone(), s.chunk, s.bbox, s.pieces.len()))
                .collect::<Vec<_>>()
        };
        let first = boxes();
        assert!(!first.is_empty());
        starts.trim([near], |_| false);
        assert_eq!(starts.kept(), 17 * 17);
        starts.trim([ChunkPos::new(near.x + 40, near.z)], |_| false);
        assert_eq!(starts.kept(), 0);
        assert_eq!(boxes(), first);
    }

    #[test]
    fn a_start_stays_until_all_of_it_is_placed() {
        let g = WorldGenerator::new(Dimension::Overworld, 5).unwrap();
        let starts = Arc::default();
        let sg = StructureGenerator::with_starts(&g, &starts);
        let hut = sg
            .defs()
            .structures
            .iter()
            .position(|s| s.id.ends_with("swamp_hut"));
        let sets = sg.defs().sets.iter();
        let set = sets
            .enumerate()
            .position(|(_, s)| s.structures.iter().any(|o| Some(o.0) == hut));
        let (set, hut) = (set.unwrap(), hut.unwrap());
        let start = (0..1_000_000)
            .map(|i| ChunkPos::new(i % 1000, i / 1000))
            .filter(|p| sg.is_structure_chunk(set, p.x, p.z))
            .find_map(|p| sg.cached_starts(p).iter().find(|s| s.index == hut).cloned())
            .expect("a hut");
        let far = [ChunkPos::new(start.chunk.x + 40, start.chunk.z)];
        let (mut chunk, _) = sg.noise_chunk(start.chunk, false);
        assert!(sg.place_in_chunk(&start, &mut chunk) > 0);
        starts.trim(far, |_| false);
        assert_eq!(starts.kept(), 1);
        assert!(Arc::ptr_eq(&sg.cached_starts(start.chunk)[0], &start));
        let b = start.bbox;
        let part = |p: ChunkPos| {
            let (x, z) = (p.x * 16, p.z * 16);
            b.intersects_xz(x, z, x + 15, z + 15)
        };
        starts.trim(far, part);
        assert_eq!(starts.kept(), 0);
    }

    #[test]
    fn plugins_refuse_starts_and_change_their_blocks() {
        let plain = WorldGenerator::new(Dimension::Overworld, 5).unwrap();
        let (pos, start) = start_near(&plain);
        for refuse in [false, true] {
            let g = WorldGenerator::new(Dimension::Overworld, 5).unwrap();
            let watcher = Arc::new(Watcher {
                refuse,
                ..Default::default()
            });
            g.set_structure_events(watcher.clone());
            let found = StructureGenerator::new(&g).starts_in_chunk(pos);
            assert_eq!(found.is_empty(), refuse);
            assert_eq!(
                *watcher.seen.lock().unwrap(),
                std::slice::from_ref(&start.structure)
            );
        }

        let g = WorldGenerator::new(Dimension::Overworld, 5).unwrap();
        g.set_structure_events(Arc::new(Watcher::default()));
        let sg = StructureGenerator::new(&g);
        let first = start.pieces[0].bbox.center();
        let mut chunk = Chunk::with_height(
            ChunkPos::new(first.0 >> 4, first.2 >> 4),
            0,
            g.min_y(),
            g.height(),
        );
        let mut random = crate::random::WorldgenRandom::new(crate::random::Random::new(false, 0));
        let mut out = Placed::default();
        sg.place_start_told(
            &start,
            &mut chunk,
            &sg,
            &mut random,
            &mut out,
            PlacedBy::Command,
        );
        let placed: Vec<u32> = cells(g.min_y(), g.height())
            .map(|c| at(&chunk, c))
            .filter(|s| *s != 0)
            .collect();
        assert!(!placed.is_empty());
        assert!(placed.iter().all(|s| *s == STONE));
        assert!(out.block_entities.is_empty() && out.entities.is_empty());
    }
}
