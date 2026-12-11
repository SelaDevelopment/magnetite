use uuid::Uuid;

use crate::config::ConfigError;
use crate::entity::EntityId;
use crate::key::InvalidKey;
use crate::tick::ExecutionContext;
use crate::tile::OutOfLease;
use crate::world::{ChunkPos, WorldId};

/// Error returned by API calls.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The entity was removed or the handle is stale.
    #[error("{0} no longer exists")]
    EntityGone(EntityId),
    /// The player is not online.
    #[error("player {0} is offline")]
    PlayerOffline(Uuid),
    /// The world is not loaded.
    #[error("{0} is not loaded")]
    WorldNotLoaded(WorldId),
    /// The chunk is not loaded.
    #[error("{0} is not loaded")]
    ChunkNotLoaded(ChunkPos),
    /// An immediate write was asked for outside the current lease.
    #[error(transparent)]
    OutOfLease(#[from] OutOfLease),
    /// The call is not allowed from the current context.
    #[error("this call requires {required}, but it ran in {actual}")]
    WrongContext {
        /// What the call needs.
        required: &'static str,
        /// Where it was made.
        actual: ExecutionContext,
    },
    /// An argument was out of range or malformed.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    /// The feature is not implemented in this server version yet.
    #[error("not supported yet: {0}")]
    Unsupported(&'static str),
    /// The plugin is disabled, so new work is refused.
    #[error("the plugin is disabled")]
    PluginDisabled,
    /// Plugin configuration failed.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// A key failed to parse.
    #[error(transparent)]
    Key(#[from] InvalidKey),
    /// A plugin defined failure.
    #[error("{0}")]
    Plugin(String),
    /// Any other error.
    #[error(transparent)]
    Other(Box<dyn std::error::Error + Send + Sync>),
}

impl Error {
    /// A plugin defined failure with a message.
    pub fn plugin(message: impl Into<String>) -> Self {
        Error::Plugin(message.into())
    }

    /// Wraps any other error.
    pub fn other(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Error::Other(Box::new(error))
    }
}

/// Result with the API error as default.
pub type Result<T, E = Error> = std::result::Result<T, E>;
