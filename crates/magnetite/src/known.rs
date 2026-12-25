// What a client knew last tick about the entities in the chunks around it.

use magnetite_world::ChunkPos;

/// Which entities of a chunk a client tracks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Known {
    Every,
    Nobody,
}

#[derive(Clone, Copy)]
struct Slot {
    at: ChunkPos,
    // The tick of the note.
    tick: u32,
    known: Known,
}

const EMPTY: Slot = Slot {
    at: ChunkPos {
        x: i32::MIN,
        z: i32::MIN,
    },
    tick: 0,
    known: Known::Nobody,
};

/// Notes about the chunks of a view square. No two chunks of one square share a slot.
#[derive(Default)]
pub(crate) struct KnownChunks {
    side: i32,
    slots: Vec<Slot>,
}

impl KnownChunks {
    /// Takes the chunks per side of the square. Forgets everything when it changed.
    pub fn fit(&mut self, side: i32) {
        if self.side != side {
            self.side = side;
            self.slots = vec![EMPTY; (side * side) as usize];
        }
    }

    /// Forgets every chunk.
    pub fn clear(&mut self) {
        self.slots.fill(EMPTY);
    }

    /// Forgets one chunk.
    pub fn forget(&mut self, at: ChunkPos) {
        if self.side > 0 {
            let slot = self.slot(at);
            if self.slots[slot].at == at {
                self.slots[slot] = EMPTY;
            }
        }
    }

    /// The note of the tick before.
    pub fn get(&self, at: ChunkPos, tick: u64) -> Option<Known> {
        let slot = &self.slots[self.slot(at)];
        (slot.at == at && slot.tick.wrapping_add(1) == tick as u32).then_some(slot.known)
    }

    /// Notes a chunk for the next tick.
    pub fn note(&mut self, at: ChunkPos, tick: u64, known: Known) {
        let slot = self.slot(at);
        self.slots[slot] = Slot {
            at,
            tick: tick as u32,
            known,
        };
    }

    fn slot(&self, at: ChunkPos) -> usize {
        (at.x.rem_euclid(self.side) * self.side + at.z.rem_euclid(self.side)) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_counts_for_the_next_tick_only() {
        let mut k = KnownChunks::default();
        k.forget(ChunkPos::new(1, 1));
        k.fit(5);
        let square = || (-9..-4).flat_map(|x| (7..12).map(move |z| ChunkPos::new(x, z)));
        for (i, at) in square().enumerate() {
            let known = if i % 2 == 0 {
                Known::Every
            } else {
                Known::Nobody
            };
            k.note(at, 40, known);
        }
        for (i, at) in square().enumerate() {
            assert_eq!(k.get(at, 41) == Some(Known::Every), i % 2 == 0);
            assert_eq!((k.get(at, 40), k.get(at, 42)), (None, None));
            // The chunk one square further uses the same slot.
            assert_eq!(k.get(ChunkPos::new(at.x + 5, at.z), 41), None);
        }
        let first = ChunkPos::new(-9, 7);
        k.forget(ChunkPos::new(-4, 7));
        assert!(k.get(first, 41).is_some());
        k.forget(first);
        assert_eq!(k.get(first, 41), None);
        assert!(k.get(ChunkPos::new(-9, 8), 41).is_some());
        k.clear();
        assert!(square().all(|at| k.get(at, 41).is_none()));
    }
}
