use std::time::Duration;

use uuid::Uuid;

use crate::entity::{EntityId, GameMode};
use crate::error::{Error, Result};
use crate::key::Key;
use crate::world::{BlockPos, BlockState, Location, Vec3};

/// Entity state from one published tick. Plain data, safe to keep and send anywhere.
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySnapshot {
    /// Entity id.
    pub id: EntityId,
    /// Persistent UUID.
    pub uuid: Uuid,
    /// Entity type key.
    pub entity_type: Key,
    /// World, position and rotation at the end of the tick.
    pub location: Location,
    /// Velocity in blocks per tick.
    pub velocity: Vec3,
    /// Health, if the entity has health.
    pub health: Option<f32>,
    /// Tick the values were published in.
    pub tick: u64,
}

/// Player state from one published tick.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    /// Entity part.
    pub entity: EntitySnapshot,
    /// Profile name.
    pub name: String,
    /// Game mode.
    pub game_mode: GameMode,
    /// Round trip time.
    pub ping: Duration,
}

/// Block states of a box from one published tick, stored by Y, then Z, then X.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionSnapshot {
    min: BlockPos,
    max: BlockPos,
    tick: u64,
    states: Vec<BlockState>,
}

impl RegionSnapshot {
    /// Builds a snapshot from two corners and states in storage order.
    pub fn new(a: BlockPos, b: BlockPos, tick: u64, states: Vec<BlockState>) -> Result<Self> {
        let min = BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z));
        let max = BlockPos::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z));
        let snapshot = Self {
            min,
            max,
            tick,
            states,
        };
        let expected = snapshot.volume_u64();
        if expected != snapshot.states.len() as u64 {
            return Err(Error::InvalidArgument(format!(
                "region holds {expected} blocks but {} states were given",
                snapshot.states.len()
            )));
        }
        Ok(snapshot)
    }

    /// Lowest corner.
    pub fn min(&self) -> BlockPos {
        self.min
    }

    /// Highest corner, inclusive.
    pub fn max(&self) -> BlockPos {
        self.max
    }

    /// Tick the states were published in.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Size along X, Y and Z.
    pub fn size(&self) -> (u32, u32, u32) {
        (
            (self.max.x as i64 - self.min.x as i64 + 1) as u32,
            (self.max.y as i64 - self.min.y as i64 + 1) as u32,
            (self.max.z as i64 - self.min.z as i64 + 1) as u32,
        )
    }

    fn volume_u64(&self) -> u64 {
        let (x, y, z) = self.size();
        x as u64 * y as u64 * z as u64
    }

    /// Number of blocks.
    pub fn volume(&self) -> usize {
        self.states.len()
    }

    fn index(&self, pos: BlockPos) -> Option<usize> {
        let inside = (self.min.x..=self.max.x).contains(&pos.x)
            && (self.min.y..=self.max.y).contains(&pos.y)
            && (self.min.z..=self.max.z).contains(&pos.z);
        if !inside {
            return None;
        }
        let (sx, _, sz) = self.size();
        let (dx, dy, dz) = (
            (pos.x - self.min.x) as usize,
            (pos.y - self.min.y) as usize,
            (pos.z - self.min.z) as usize,
        );
        Some((dy * sz as usize + dz) * sx as usize + dx)
    }

    /// State at a position, or None outside the box.
    pub fn get(&self, pos: BlockPos) -> Option<BlockState> {
        self.index(pos).map(|i| self.states[i])
    }

    /// All positions with their states.
    pub fn iter(&self) -> impl Iterator<Item = (BlockPos, BlockState)> + '_ {
        let (sx, _, sz) = self.size();
        let (sx, sz) = (sx as usize, sz as usize);
        self.states.iter().enumerate().map(move |(i, state)| {
            let dx = (i % sx) as i32;
            let dz = ((i / sx) % sz) as i32;
            let dy = (i / (sx * sz)) as i32;
            (self.min.offset(dx, dy, dz), *state)
        })
    }

    /// How many blocks have the given state.
    pub fn count(&self, state: BlockState) -> usize {
        self.states.iter().filter(|s| **s == state).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_indexing_matches_iteration() {
        let a = BlockPos::new(1, 10, -2);
        let b = BlockPos::new(-1, 11, 0);
        let states: Vec<BlockState> = (0..18).map(BlockState::from_id).collect();
        let snap = RegionSnapshot::new(a, b, 5, states).unwrap();
        assert_eq!(snap.size(), (3, 2, 3));
        assert_eq!(snap.volume(), 18);
        for (pos, state) in snap.iter() {
            assert_eq!(snap.get(pos), Some(state));
        }
        assert_eq!(snap.get(BlockPos::new(2, 10, 0)), None);
        assert_eq!(snap.count(BlockState::AIR), 1);
    }

    #[test]
    fn wrong_length_is_rejected() {
        let p = BlockPos::ORIGIN;
        assert!(RegionSnapshot::new(p, p, 0, vec![]).is_err());
    }
}
