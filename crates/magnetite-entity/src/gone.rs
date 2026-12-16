// The reasons an entity leaves the world for.

/// Why an entity leaves the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    /// It died or was destroyed.
    Death,
    /// Its time was up or nobody was near.
    Despawn,
    /// The server cleared it away.
    Discard,
    /// It turned into an item.
    Drop,
    /// It went into a block.
    EnterBlock,
    /// It blew up.
    Explode,
    /// It hit something.
    Hit,
    /// It joined another entity of its kind.
    Merge,
    /// It left the bounds of the world.
    OutOfWorld,
    /// Something picked it up.
    Pickup,
    /// It left together with a player.
    PlayerQuit,
    /// A plugin removed it.
    Plugin,
    /// It became another entity.
    Transformation,
    /// Its chunk was unloaded.
    Unload,
    /// Plugins do not hear about it.
    Quiet,
}

impl Gone {
    /// The name plugins know the reason by.
    pub fn cause(self) -> Option<&'static str> {
        Some(match self {
            Self::Death => "DEATH",
            Self::Despawn => "DESPAWN",
            Self::Discard => "DISCARD",
            Self::Drop => "DROP",
            Self::EnterBlock => "ENTER_BLOCK",
            Self::Explode => "EXPLODE",
            Self::Hit => "HIT",
            Self::Merge => "MERGE",
            Self::OutOfWorld => "OUT_OF_WORLD",
            Self::Pickup => "PICKUP",
            Self::PlayerQuit => "PLAYER_QUIT",
            Self::Plugin => "PLUGIN",
            Self::Transformation => "TRANSFORMATION",
            Self::Unload => "UNLOAD",
            Self::Quiet => return None,
        })
    }

    /// False when the entity is saved and comes back later.
    pub fn destroys(self) -> bool {
        !matches!(self, Self::PlayerQuit | Self::Unload)
    }
}
