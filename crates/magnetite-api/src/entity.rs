use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::error::Result;
use crate::key::Key;
use crate::packet::{ConnectionId, RawPacket};
use crate::snapshot::{EntitySnapshot, PlayerSnapshot};
use crate::text::Component;
use crate::tick::WriteOutcome;
use crate::world::{Location, Vec3};

/// Runtime id of an entity. The server never gives one to two entities while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(u32);

impl EntityId {
    /// Wraps a raw id.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The raw id that packets use.
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entity {}", self.0)
    }
}

/// Player game mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameMode {
    /// Survival.
    #[default]
    Survival,
    /// Creative.
    Creative,
    /// Adventure.
    Adventure,
    /// Spectator.
    Spectator,
}

impl GameMode {
    /// Network id.
    pub const fn id(self) -> u8 {
        match self {
            GameMode::Survival => 0,
            GameMode::Creative => 1,
            GameMode::Adventure => 2,
            GameMode::Spectator => 3,
        }
    }

    /// Game mode for a network id.
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(GameMode::Survival),
            1 => Some(GameMode::Creative),
            2 => Some(GameMode::Adventure),
            3 => Some(GameMode::Spectator),
            _ => None,
        }
    }
}

/// A player's hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Hand {
    /// Main hand.
    #[default]
    Main,
    /// Off hand.
    Off,
}

/// An entity. Writes outside the owning lease wait for P5.
pub trait Entity: Send + Sync {
    /// Runtime id.
    fn id(&self) -> EntityId;

    /// Persistent UUID.
    fn uuid(&self) -> Uuid;

    /// Entity type key.
    fn entity_type(&self) -> &Key;

    /// False once the entity is removed or the handle is stale.
    fn is_valid(&self) -> bool;

    /// True until a freshly spawned entity first appears in the world.
    fn is_embryo(&self) -> bool;

    /// Current location.
    fn location(&self) -> Result<Location>;

    /// Velocity in blocks per tick.
    fn velocity(&self) -> Result<Vec3>;

    /// Health.
    fn health(&self) -> Result<Option<f32>>;

    /// Custom name.
    fn custom_name(&self) -> Result<Option<Component>>;

    /// Moves the entity. Moves beyond the lease or across worlds always go through P5.
    fn teleport(&self, to: Location) -> Result<WriteOutcome>;

    /// Sets the velocity.
    fn set_velocity(&self, velocity: Vec3) -> Result<WriteOutcome>;

    /// Sets health. Fails for entities without health.
    fn set_health(&self, health: f32) -> Result<WriteOutcome>;

    /// Sets or clears the custom name.
    fn set_custom_name(&self, name: Option<Component>) -> Result<WriteOutcome>;

    /// Removes the entity.
    fn remove(&self) -> Result<WriteOutcome>;

    /// Public state from the last published tick.
    fn snapshot(&self) -> Result<EntitySnapshot>;
}

/// An online player. Implemented by the server.
pub trait Player: Entity {
    /// Profile name.
    fn name(&self) -> &str;

    /// Network connection.
    fn connection(&self) -> ConnectionId;

    /// Current game mode.
    fn game_mode(&self) -> Result<GameMode>;

    /// Changes the game mode.
    fn set_game_mode(&self, mode: GameMode) -> Result<WriteOutcome>;

    /// Sends a chat message. Queued on the connection in call order from any thread.
    fn send_message(&self, message: Component) -> Result<()>;

    /// Shows text above the hotbar.
    fn send_action_bar(&self, message: Component) -> Result<()>;

    /// Disconnects the player.
    fn kick(&self, reason: Component) -> Result<()>;

    /// Checks a permission. Only operators have any without Java plugins.
    fn has_permission(&self, permission: &str) -> bool;

    /// True if the player is an operator.
    fn is_op(&self) -> bool;

    /// Latest round trip time.
    fn ping(&self) -> Duration;

    /// Client locale.
    fn locale(&self) -> String;

    /// Client view distance in chunks.
    fn view_distance(&self) -> u8;

    /// Sends a raw play packet.
    fn send_raw_packet(&self, packet: RawPacket) -> Result<()>;

    /// Player state from the last published tick.
    fn player_snapshot(&self) -> Result<PlayerSnapshot>;
}

/// Shared handle to an entity. Compares and hashes by entity id.
#[derive(Clone)]
pub struct EntityHandle(Arc<dyn Entity>);

impl EntityHandle {
    /// Wraps a server entity.
    pub fn new(entity: Arc<dyn Entity>) -> Self {
        Self(entity)
    }
}

impl Deref for EntityHandle {
    type Target = dyn Entity;
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl PartialEq for EntityHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for EntityHandle {}

impl Hash for EntityHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

impl fmt::Debug for EntityHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EntityHandle({}, {})", self.id(), self.entity_type())
    }
}

/// Shared handle to a player. Compares and hashes by entity id.
#[derive(Clone)]
pub struct PlayerHandle(Arc<dyn Player>);

impl PlayerHandle {
    /// Wraps a server player.
    pub fn new(player: Arc<dyn Player>) -> Self {
        Self(player)
    }

    /// The same player as a plain entity handle.
    pub fn entity(&self) -> EntityHandle {
        let entity: Arc<dyn Entity> = self.0.clone();
        EntityHandle(entity)
    }
}

impl Deref for PlayerHandle {
    type Target = dyn Player;
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl PartialEq for PlayerHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Eq for PlayerHandle {}

impl Hash for PlayerHandle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id().hash(state);
    }
}

impl fmt::Debug for PlayerHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PlayerHandle({}, {})", self.id(), self.name())
    }
}

impl From<PlayerHandle> for EntityHandle {
    fn from(player: PlayerHandle) -> Self {
        player.entity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mode_ids() {
        for id in 0..4 {
            assert_eq!(GameMode::from_id(id).unwrap().id(), id);
        }
        assert_eq!(GameMode::from_id(9), None);
    }
}
