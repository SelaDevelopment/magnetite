// Server numbers behind the Paper subcommands mobcaps, chunkinfo and fixlight, host op 100.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_light::{Changed, Neighbourhood, light_chunk, section_mask};
use magnetite_world::{BitMask, ChunkPos};

/// Sub operations of the Paper information host call.
pub(crate) mod sub {
    /// Spawnable chunks, mob counts per category and the entity types of each category.
    pub const MOBCAPS: i32 = 0;
    /// Loaded chunks of a world by how far they tick.
    pub const CHUNK_INFO: i32 = 1;
    /// Relights the lit chunks around a player and lists them in the order they were relit.
    pub const FIX_LIGHT: i32 = 2;
}

/// Mob categories in the order Paper lists them, the last one never spawns naturally.
pub(crate) const CATEGORIES: [&str; 8] = [
    "monster",
    "creature",
    "ambient",
    "axolotls",
    "underground_water_creature",
    "water_creature",
    "water_ambient",
    "misc",
];

/// Largest fixlight radius in chunks, like Paper.
const MAX_RADIUS: i32 = 32;

/// Chunks around a block position from the center outwards, like Paper MCUtil getSpiralOutChunks.
pub(crate) fn spiral(x: i32, z: i32, radius: i32) -> Vec<ChunkPos> {
    let mut out = vec![ChunkPos::new(x >> 4, z >> 4)];
    for r in 1..=radius {
        let (mut dx, mut dz) = (-r, r);
        while dx <= r && dz > -r {
            out.push(ChunkPos::new((x + (dx << 4)) >> 4, (z + (dz << 4)) >> 4));
            out.push(ChunkPos::new((x - (dx << 4)) >> 4, (z - (dz << 4)) >> 4));
            if dx < r {
                dx += 1;
            } else {
                dz -= 1;
            }
        }
    }
    out
}

impl GameHost {
    /// Op 100, see sub. Every sub operation reads the game, so it only works in the main window.
    pub(crate) fn paper_info(
        &self,
        world: i32,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::MOBCAPS => {
                let dim = self.world_dim(world).ok_or(-1)?;
                crate::world_access::game(|g| g.mobcaps(dim, w)).ok_or(-2)??;
            }
            sub::CHUNK_INFO => {
                let dim = self.world_dim(world).ok_or(-1)?;
                crate::world_access::game(|g| g.chunk_info(dim, w)).ok_or(-2)??;
            }
            sub::FIX_LIGHT => {
                let id = r.int().ok_or(-1)?;
                let radius = r.int().ok_or(-1)?.clamp(0, MAX_RADIUS);
                let done =
                    crate::world_access::game_mut(|g| g.fix_light(id, radius)).ok_or(-2)??;
                w.int(done.len() as i32);
                for c in done {
                    w.int(c.x).int(c.z);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    // Spawnable chunks and mob counts of the last spawn pass, with hover text keys.
    fn mobcaps(&self, dim: u8, w: &mut WireWriter) -> Result<(), i32> {
        let (_, spawn) = self.peek_world(dim).ok_or(-3)?;
        w.int(spawn.spawnable());
        for cat in 0..CATEGORIES.len() - 1 {
            w.int(spawn.count(cat));
        }
        let types: Vec<_> = (0..).map_while(magnetite_data::entities::by_id).collect();
        for cat in CATEGORIES {
            let keys: Vec<String> = types
                .iter()
                .filter(|t| t.category == cat)
                .map(|t| format!("entity.{}", t.name.replace(':', ".")))
                .collect();
            w.int(keys.len() as i32);
            for k in &keys {
                w.str(k);
            }
        }
        Ok(())
    }

    // Loaded chunks of a world by state. Every loaded chunk is accessible.
    fn chunk_info(&self, dim: u8, w: &mut WireWriter) -> Result<(), i32> {
        let (chunks, _) = self.peek_world(dim).ok_or(-3)?;
        let ticking = self
            .simulated_in(dim)
            .map_or(0, |s| s.iter().filter(|c| chunks.contains_key(c)).count());
        let total = chunks.len();
        w.int(total as i32)
            .int(0)
            .int((total - ticking) as i32)
            .int(0)
            .int(ticking as i32);
        Ok(())
    }

    // Relights the lit chunks around a player from their blocks and sends the new light.
    fn fix_light(&mut self, id: i32, radius: i32) -> Result<Vec<ChunkPos>, i32> {
        let dim = self.views.get(&id).ok_or(-1)?.dim;
        let pos = self.entities.get(id).ok_or(-1)?.pos;
        let (x, z) = (pos.x.floor() as i32, pos.z.floor() as i32);
        self.with_dim(dim, |g| g.relight(&spiral(x, z, radius)))
            .ok_or(-3)
    }

    /// Relights loaded lit chunks like Paper fixlight and returns the relit ones.
    pub(crate) fn relight(&mut self, wanted: &[ChunkPos]) -> Vec<ChunkPos> {
        let mut seen = std::collections::HashSet::new();
        let mut lit = Vec::new();
        for &c in wanted {
            if !seen.insert(c) {
                continue;
            }
            // Safe because this runs on the Server thread while no stage holds chunks.
            let Some(chunk) = self.chunks.get(&c).map(|cell| unsafe { cell.get() }) else {
                continue;
            };
            if !chunk.light.lit {
                continue;
            }
            let at = |dx: i32, dz: i32| {
                self.chunks
                    .get(&ChunkPos::new(c.x + dx, c.z + dz))
                    // Safe for the same reason.
                    .map(|cell| unsafe { cell.get() })
            };
            let n = Neighbourhood {
                center: c,
                min_y: chunk.min_y(),
                blocks: std::array::from_fn(|i| {
                    at(i as i32 % 3 - 1, i as i32 / 3 - 1).map(|n| n.sections.as_slice())
                }),
                masks: std::array::from_fn(|i| {
                    at(i as i32 % 5 - 2, i as i32 / 5 - 2)
                        .map_or(BitMask::EMPTY, |n| section_mask(&n.sections))
                }),
            };
            let sections = chunk.sections.len() + 2;
            lit.push((c, light_chunk(&n), sections));
        }
        let mut changed = Vec::with_capacity(lit.len());
        let mut done = Vec::with_capacity(lit.len());
        for (c, light, sections) in lit {
            if let Some(cell) = self.chunks.get_mut(&c) {
                let chunk = cell.inner_mut();
                let edited = chunk.light.edited;
                chunk.light = light;
                chunk.light.edited = edited;
                chunk.clear_packet();
                let all = BitMask::low(sections);
                changed.push(Changed {
                    pos: c,
                    sky: all,
                    block: all,
                });
                done.push(c);
            }
        }
        self.send_light(&changed);
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spiral_goes_outwards_like_paper() {
        let s = spiral(0, 0, 1);
        assert_eq!(s.len(), 9);
        assert_eq!(s[0], ChunkPos::new(0, 0));
        assert_eq!(s[1], ChunkPos::new(-1, 1));
        assert_eq!(s[2], ChunkPos::new(1, -1));
        let all: std::collections::HashSet<_> = s.iter().copied().collect();
        assert_eq!(all.len(), 9);
        assert_eq!(spiral(40, -20, 2).len(), 25);
        assert_eq!(spiral(40, -20, 2)[0], ChunkPos::new(2, -2));
    }
}

#[cfg(test)]
#[path = "console_plugin_tests.rs"]
mod console_plugin_tests;
