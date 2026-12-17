// The event before the server tries a spawn.

use crate::birth::SpawnReason;
use crate::plugin_hooks::{self as hooks, ids};

/// What listeners made of a spawn that is about to be tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreSpawn {
    /// The spawn goes on.
    Try,
    /// Cancelled.
    Cancelled,
    /// Cancelled and the rest of the attempts of this try are skipped.
    Abort,
}

/// Result flag that skips the rest of the attempts.
pub const ABORT_SPAWN: u8 = 2;

impl PreSpawn {
    /// What the answer flags of a listener mean.
    pub fn of(cancelled: bool, abort: bool) -> Self {
        match (cancelled, abort) {
            (false, _) => Self::Try,
            (true, false) => Self::Cancelled,
            (true, true) => Self::Abort,
        }
    }

    /// True when the spawn goes on.
    pub fn allowed(self) -> bool {
        self == Self::Try
    }
}

/// Asks plugins before a spawn at a block. Phantoms name the player they come for.
pub fn pre_spawn(kind: &str, pos: [i32; 3], reason: SpawnReason, player: Option<i32>) -> PreSpawn {
    let Some(v) = hooks::fire(ids::PRE_SPAWN, |p| {
        p.str(kind).pos(pos).str(reason.name());
        p.int(player.unwrap_or(-1));
    }) else {
        return PreSpawn::Try;
    };
    PreSpawn::of(v.cancelled(), v.has(ABORT_SPAWN))
}
