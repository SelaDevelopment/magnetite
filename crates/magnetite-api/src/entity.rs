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

/// Generational entity id. A stale id never matches a newer entity in the same slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId {
    index: u32,
    generation: u32,
}

impl EntityId {
    /// Creates an id from a slot index and a generation.
    pub const fn new(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    /// Slot index in the entity slab.
    pub const fn index(self) -> u32 {
        self.index
    }

    /// Generation of the slot.
    pub const fn generation(self) -> u32 {
        self.generation
    }

    /// Packs into the 64 bit handle the Java bridge uses, generation in the high half.
    pub const fn to_bits(self) -> u64 {
        ((self.generation as u64) << 32) | self.index as u64
    }

    /// Unpacks a 64 bit bridge handle.
    pub const fn from_bits(bits: u64) -> Self {
        Self {
            index: bits as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entity {}v{}", self.index, self.generation)
    }
}

/// Player game mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameMode {
    /// Survival, id 0, with health, hunger and block breaking time.
    #[default]
    Survival,
    /// Creative, id 1, with flight and instant block breaking.
    Creative,
    /// Adventure, id 2, where blocks only break with the right tools.
    Adventure,
    /// Spectator, id 3, with no collision and no block interaction.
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

/// An entity, safe from any thread. Writes outside the owning lease wait for P5.
pub trait Entity: Send + Sync {
    /// Generational id.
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

    /// Health, or None for entities without health.
    fn health(&self) -> Result<Option<f32>>;

    /// Custom name, if any.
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

    /// Checks a permission against the player's cached permission set.
    fn has_permission(&self, permission: &str) -> bool;

    /// True if the player is an operator.
    fn is_op(&self) -> bool;

    /// Latest round trip time.
    fn ping(&self) -> Duration;

    /// Client locale, such as en_us.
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
    fn id_bits_round_trip() {
        let id = EntityId::new(7, 3);
        assert_eq!(id.to_bits(), (3 << 32) | 7);
        assert_eq!(EntityId::from_bits(id.to_bits()), id);
        assert_ne!(EntityId::new(7, 4), id);
    }

    #[test]
    fn game_mode_ids() {
        for id in 0..4 {
            assert_eq!(GameMode::from_id(id).unwrap().id(), id);
        }
        assert_eq!(GameMode::from_id(9), None);
    }
}
