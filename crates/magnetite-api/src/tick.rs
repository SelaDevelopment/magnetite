use std::fmt;

use crate::tile::TileId;

/// One phase of the global tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Phase {
    /// P0 Ingest. Promotes loaded chunks, rebuilds the active tile set and drains input.
    Ingest = 0,
    /// P1 Global. Time, weather, world border, raids and global tasks.
    Global = 1,
    /// P2 Players. Movement, digging, placing and commands, in four color sub-steps.
    Players = 2,
    /// P3 World. Block and fluid ticks, random ticks, spawning and tile tasks.
    World = 3,
    /// P4 Entities. Entities, block entities and entity tasks.
    Entities = 4,
    /// P5 Commit. Deferred writes, migrations and the escape queue.
    Commit = 5,
    /// P6 Main window. Runs on the Server thread while the whole world is paused.
    MainWindow = 6,
    /// P7 Publish. Read only tracking and packet building.
    Publish = 7,
}

impl Phase {
    /// All phases in tick order.
    pub const ALL: [Phase; 8] = [
        Phase::Ingest,
        Phase::Global,
        Phase::Players,
        Phase::World,
        Phase::Entities,
        Phase::Commit,
        Phase::MainWindow,
        Phase::Publish,
    ];

    /// Phase number from 0 to 7.
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// Short name of the phase.
    pub const fn name(self) -> &'static str {
        match self {
            Phase::Ingest => "Ingest",
            Phase::Global => "Global",
            Phase::Players => "Players",
            Phase::World => "World",
            Phase::Entities => "Entities",
            Phase::Commit => "Commit",
            Phase::MainWindow => "Main window",
            Phase::Publish => "Publish",
        }
    }

    /// True for P2, P3 and P4, which run as four color sub-steps.
    pub const fn is_colored(self) -> bool {
        matches!(self, Phase::Players | Phase::World | Phase::Entities)
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P{} {}", self.index(), self.name())
    }
}

/// Where the calling code runs and what it may touch directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionContext {
    /// Inside a tile lease during P2, P3 or P4.
    Tile {
        /// Tile whose lease is held.
        tile: TileId,
        /// Current phase.
        phase: Phase,
        /// True when the Server thread borrows a blocked worker's lease.
        lent: bool,
    },
    /// P1. World level state is live, chunks and entities are not.
    Global,
    /// P5 with a whole world lease, replaying escaped operations.
    Commit,
    /// P6 on the Server thread. Everything is live and writable.
    MainWindow,
    /// The Server thread between phases, holding no lease.
    ServerThread,
    /// The async pool.
    Async,
    /// A network thread.
    Network,
    /// A thread the server does not manage.
    Foreign,
}

impl ExecutionContext {
    /// True on the Server thread, including while it borrows a lease.
    pub const fn is_server_thread(self) -> bool {
        matches!(
            self,
            ExecutionContext::MainWindow
                | ExecutionContext::ServerThread
                | ExecutionContext::Tile { lent: true, .. }
        )
    }

    /// True when at least some chunks can be written immediately.
    pub const fn holds_lease(self) -> bool {
        matches!(
            self,
            ExecutionContext::Tile { .. } | ExecutionContext::Commit | ExecutionContext::MainWindow
        )
    }

    /// Phase this context belongs to, if any.
    pub const fn phase(self) -> Option<Phase> {
        match self {
            ExecutionContext::Tile { phase, .. } => Some(phase),
            ExecutionContext::Global => Some(Phase::Global),
            ExecutionContext::Commit => Some(Phase::Commit),
            ExecutionContext::MainWindow => Some(Phase::MainWindow),
            _ => None,
        }
    }
}

impl fmt::Display for ExecutionContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecutionContext::Tile { tile, phase, lent } => {
                write!(f, "{phase} in {tile}")?;
                if *lent {
                    f.write_str(", lent to the Server thread")?;
                }
                Ok(())
            }
            ExecutionContext::Global => f.write_str("P1 Global"),
            ExecutionContext::Commit => f.write_str("P5 Commit"),
            ExecutionContext::MainWindow => f.write_str("P6 Main window"),
            ExecutionContext::ServerThread => f.write_str("Server thread"),
            ExecutionContext::Async => f.write_str("async pool"),
            ExecutionContext::Network => f.write_str("network thread"),
            ExecutionContext::Foreign => f.write_str("foreign thread"),
        }
    }
}

/// Which thread runs a listener or command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Affinity {
    /// Runs on the thread that fires it, under that thread's lease, with no handoff.
    #[default]
    Inline,
    /// Runs on the Server thread through lease lending, in order with legacy plugins.
    ServerThread,
}

/// Whether a write took effect now or was queued for P5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub enum WriteOutcome {
    /// Applied immediately inside the current lease.
    Immediate,
    /// Queued for P5. Your own reads already see it through the overlay.
    Deferred,
}

impl WriteOutcome {
    /// True if the write was applied immediately.
    pub const fn is_immediate(self) -> bool {
        matches!(self, WriteOutcome::Immediate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::{TileId, TilePos};
    use crate::world::WorldId;

    #[test]
    fn phases_are_ordered() {
        for (i, phase) in Phase::ALL.iter().enumerate() {
            assert_eq!(phase.index() as usize, i);
        }
        assert_eq!(Phase::Players.to_string(), "P2 Players");
        assert!(Phase::World.is_colored());
        assert!(!Phase::Commit.is_colored());
    }

    #[test]
    fn lent_tile_is_server_thread() {
        let tile = TileId::new(WorldId::from_raw(0), TilePos::new(1, 2));
        let lent = ExecutionContext::Tile {
            tile,
            phase: Phase::Players,
            lent: true,
        };
        let own = ExecutionContext::Tile {
            tile,
            phase: Phase::Players,
            lent: false,
        };
        assert!(lent.is_server_thread());
        assert!(!own.is_server_thread());
        assert!(own.holds_lease());
        assert!(!ExecutionContext::Async.holds_lease());
        assert_eq!(
            ExecutionContext::MainWindow.phase(),
            Some(Phase::MainWindow)
        );
    }
}
