use std::time::Duration;

use super::{Cancellable, Event, EventInfo, FiredOn};
use crate::entity::{EntityHandle, Hand, PlayerHandle};
use crate::key::Key;
use crate::text::Component;
use crate::tick::Phase;
use crate::world::{BlockPos, BlockState, Location, WorldId};

macro_rules! cancellable {
    ($ty:ty) => {
        impl Cancellable for $ty {
            fn set_cancelled(&mut self, cancelled: bool) {
                self.cancelled = cancelled;
            }
        }
    };
}

/// A player finished joining and is about to become visible. Fires in P2 on the spawn tile.
#[derive(Debug, Clone)]
pub struct PlayerJoinEvent {
    player: PlayerHandle,
    /// Message broadcast to everyone. None for no message.
    pub join_message: Option<Component>,
}

impl PlayerJoinEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, join_message: Option<Component>) -> Self {
        Self {
            player,
            join_message,
        }
    }

    /// The joining player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }
}

impl Event for PlayerJoinEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerJoinEvent",
        java_classes: &["org.bukkit.event.player.PlayerJoinEvent"],
        cancellable: false,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
}

/// Why a player left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuitReason {
    /// The client disconnected.
    Disconnected,
    /// The player was kicked.
    Kicked,
    /// The keep alive timed out.
    TimedOut,
    /// A protocol or server error.
    Error,
}

/// A player is leaving. Fires in P2 on the tile that owns the player.
#[derive(Debug, Clone)]
pub struct PlayerQuitEvent {
    player: PlayerHandle,
    reason: QuitReason,
    /// Message broadcast to everyone. None for no message.
    pub quit_message: Option<Component>,
}

impl PlayerQuitEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, reason: QuitReason, quit_message: Option<Component>) -> Self {
        Self {
            player,
            reason,
            quit_message,
        }
    }

    /// The leaving player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// Why the player left.
    pub fn reason(&self) -> QuitReason {
        self.reason
    }
}

impl Event for PlayerQuitEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerQuitEvent",
        java_classes: &["org.bukkit.event.player.PlayerQuitEvent"],
        cancellable: false,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
}

/// A player moved or turned. Fires in P2, batched so a lease is lent once per tile.
#[derive(Debug, Clone)]
pub struct PlayerMoveEvent {
    player: PlayerHandle,
    from: Location,
    /// Destination. Listeners may change it.
    pub to: Location,
    cancelled: bool,
}

impl PlayerMoveEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, from: Location, to: Location) -> Self {
        Self {
            player,
            from,
            to,
            cancelled: false,
        }
    }

    /// The moving player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// Location before the move.
    pub fn from(&self) -> Location {
        self.from
    }

    /// True if the position changed, not only the rotation.
    pub fn has_changed_position(&self) -> bool {
        self.from.world != self.to.world || self.from.position != self.to.position
    }

    /// True if the player entered a different block.
    pub fn has_changed_block(&self) -> bool {
        self.from.world != self.to.world || self.from.block_pos() != self.to.block_pos()
    }
}

impl Event for PlayerMoveEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerMoveEvent",
        java_classes: &["org.bukkit.event.player.PlayerMoveEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(PlayerMoveEvent);

/// A player sent a chat message. Fires on the async pool, never on a tile.
#[derive(Debug, Clone)]
pub struct PlayerChatEvent {
    player: PlayerHandle,
    /// Message text. Listeners may change it.
    pub message: String,
    cancelled: bool,
}

impl PlayerChatEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, message: String) -> Self {
        Self {
            player,
            message,
            cancelled: false,
        }
    }

    /// The sender.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }
}

impl Event for PlayerChatEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerChatEvent",
        java_classes: &[
            "io.papermc.paper.event.player.AsyncChatEvent",
            "org.bukkit.event.player.AsyncPlayerChatEvent",
        ],
        cancellable: true,
        fired_on: FiredOn::Async,
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(PlayerChatEvent);

/// A player is breaking a block. Fires in P2 and the block is always inside the lease.
#[derive(Debug, Clone)]
pub struct BlockBreakEvent {
    player: PlayerHandle,
    world: WorldId,
    pos: BlockPos,
    state: BlockState,
    /// Whether the block drops items.
    pub drop_items: bool,
    /// Experience dropped.
    pub experience: u32,
    cancelled: bool,
}

impl BlockBreakEvent {
    /// Creates the event. Used by the server.
    pub fn new(
        player: PlayerHandle,
        world: WorldId,
        pos: BlockPos,
        state: BlockState,
        experience: u32,
    ) -> Self {
        Self {
            player,
            world,
            pos,
            state,
            drop_items: true,
            experience,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// World of the block.
    pub fn world(&self) -> WorldId {
        self.world
    }

    /// Position of the block.
    pub fn pos(&self) -> BlockPos {
        self.pos
    }

    /// State being broken.
    pub fn state(&self) -> BlockState {
        self.state
    }
}

impl Event for BlockBreakEvent {
    const INFO: EventInfo = EventInfo {
        name: "BlockBreakEvent",
        java_classes: &["org.bukkit.event.block.BlockBreakEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(BlockBreakEvent);

/// A player is placing a block. Fires in P2 on the player's tile.
#[derive(Debug, Clone)]
pub struct BlockPlaceEvent {
    player: PlayerHandle,
    world: WorldId,
    pos: BlockPos,
    placed: BlockState,
    replaced: BlockState,
    against: BlockPos,
    hand: Hand,
    cancelled: bool,
}

impl BlockPlaceEvent {
    /// Creates the event. Used by the server.
    pub fn new(
        player: PlayerHandle,
        world: WorldId,
        pos: BlockPos,
        placed: BlockState,
        replaced: BlockState,
        against: BlockPos,
        hand: Hand,
    ) -> Self {
        Self {
            player,
            world,
            pos,
            placed,
            replaced,
            against,
            hand,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// World of the block.
    pub fn world(&self) -> WorldId {
        self.world
    }

    /// Position being placed at.
    pub fn pos(&self) -> BlockPos {
        self.pos
    }

    /// State being placed.
    pub fn placed(&self) -> BlockState {
        self.placed
    }

    /// State being replaced.
    pub fn replaced(&self) -> BlockState {
        self.replaced
    }

    /// Block the player clicked.
    pub fn against(&self) -> BlockPos {
        self.against
    }

    /// Hand holding the item.
    pub fn hand(&self) -> Hand {
        self.hand
    }
}

impl Event for BlockPlaceEvent {
    const INFO: EventInfo = EventInfo {
        name: "BlockPlaceEvent",
        java_classes: &["org.bukkit.event.block.BlockPlaceEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(BlockPlaceEvent);

/// An entity is about to take damage. Fires in P2 for player attacks, otherwise in P4.
#[derive(Debug, Clone)]
pub struct EntityDamageEvent {
    entity: EntityHandle,
    damage_type: Key,
    attacker: Option<EntityHandle>,
    /// Damage amount. Listeners may change it.
    pub amount: f64,
    cancelled: bool,
}

impl EntityDamageEvent {
    /// Creates the event. Used by the server.
    pub fn new(
        entity: EntityHandle,
        damage_type: Key,
        attacker: Option<EntityHandle>,
        amount: f64,
    ) -> Self {
        Self {
            entity,
            damage_type,
            attacker,
            amount,
            cancelled: false,
        }
    }

    /// The victim.
    pub fn entity(&self) -> &EntityHandle {
        &self.entity
    }

    /// Damage type key from the damage type registry.
    pub fn damage_type(&self) -> &Key {
        &self.damage_type
    }

    /// Entity responsible, if any.
    pub fn attacker(&self) -> Option<&EntityHandle> {
        self.attacker.as_ref()
    }
}

impl Event for EntityDamageEvent {
    const INFO: EventInfo = EventInfo {
        name: "EntityDamageEvent",
        java_classes: &[
            "org.bukkit.event.entity.EntityDamageEvent",
            "org.bukkit.event.entity.EntityDamageByEntityEvent",
        ],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players, Phase::Entities]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(EntityDamageEvent);

/// Start or end of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TickStage {
    /// Before sync tasks run.
    Start,
    /// After sync tasks ran.
    End,
}

/// The main window of a tick is starting or ending. Fires on the Server thread in P6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerTickEvent {
    tick: u64,
    stage: TickStage,
    last_tick: Duration,
}

impl ServerTickEvent {
    /// Creates the event. Used by the server.
    pub fn new(tick: u64, stage: TickStage, last_tick: Duration) -> Self {
        Self {
            tick,
            stage,
            last_tick,
        }
    }

    /// Tick number.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Start or end.
    pub fn stage(&self) -> TickStage {
        self.stage
    }

    /// Duration of the previous full tick.
    pub fn last_tick(&self) -> Duration {
        self.last_tick
    }
}

impl Event for ServerTickEvent {
    const INFO: EventInfo = EventInfo {
        name: "ServerTickEvent",
        java_classes: &[
            "com.destroystokyo.paper.event.server.ServerTickStartEvent",
            "com.destroystokyo.paper.event.server.ServerTickEndEvent",
        ],
        cancellable: false,
        fired_on: FiredOn::ServerThread(Phase::MainWindow),
    };
}

/// A player ran a command. Fires on the Server thread, and listeners may cancel or rewrite it.
#[derive(Debug, Clone)]
pub struct PlayerCommandEvent {
    player: PlayerHandle,
    /// The command line without the slash. Listeners may change it.
    pub command: String,
    cancelled: bool,
}

impl PlayerCommandEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, command: String) -> Self {
        Self {
            player,
            command,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }
}

impl Event for PlayerCommandEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerCommandEvent",
        java_classes: &["org.bukkit.event.player.PlayerCommandPreprocessEvent"],
        cancellable: true,
        fired_on: FiredOn::ServerThread(Phase::MainWindow),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(PlayerCommandEvent);

/// What a player did with a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractAction {
    /// Left click on a block.
    LeftClickBlock,
    /// Left click with nothing targeted.
    LeftClickAir,
    /// Right click on a block.
    RightClickBlock,
    /// Right click with nothing targeted.
    RightClickAir,
}

/// A player used an item or clicked a block. Fires in P2 on the player's tile.
#[derive(Debug, Clone)]
pub struct PlayerInteractEvent {
    player: PlayerHandle,
    action: InteractAction,
    block: Option<BlockPos>,
    hand: Hand,
    cancelled: bool,
}

impl PlayerInteractEvent {
    /// Creates the event. Used by the server.
    pub fn new(
        player: PlayerHandle,
        action: InteractAction,
        block: Option<BlockPos>,
        hand: Hand,
    ) -> Self {
        Self {
            player,
            action,
            block,
            hand,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// The click.
    pub fn action(&self) -> InteractAction {
        self.action
    }

    /// The clicked block, if any.
    pub fn block(&self) -> Option<BlockPos> {
        self.block
    }

    /// The hand used.
    pub fn hand(&self) -> Hand {
        self.hand
    }
}

impl Event for PlayerInteractEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerInteractEvent",
        java_classes: &["org.bukkit.event.player.PlayerInteractEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(PlayerInteractEvent);

/// A living entity died. Fires in P2 or P4 on its tile, after the death is certain.
#[derive(Debug, Clone)]
pub struct EntityDeathEvent {
    entity: EntityHandle,
    damage_type: Key,
    killer: Option<EntityHandle>,
}

impl EntityDeathEvent {
    /// Creates the event. Used by the server.
    pub fn new(entity: EntityHandle, damage_type: Key, killer: Option<EntityHandle>) -> Self {
        Self {
            entity,
            damage_type,
            killer,
        }
    }

    /// The entity that died.
    pub fn entity(&self) -> &EntityHandle {
        &self.entity
    }

    /// Damage type key from the damage type registry.
    pub fn damage_type(&self) -> &Key {
        &self.damage_type
    }

    /// The killer, if any.
    pub fn killer(&self) -> Option<&EntityHandle> {
        self.killer.as_ref()
    }
}

impl Event for EntityDeathEvent {
    const INFO: EventInfo = EventInfo {
        name: "EntityDeathEvent",
        java_classes: &[
            "org.bukkit.event.entity.EntityDeathEvent",
            "org.bukkit.event.entity.PlayerDeathEvent",
        ],
        cancellable: false,
        fired_on: FiredOn::Tile(&[Phase::Players, Phase::Entities]),
    };
}

/// A player clicked a slot of an open menu or their inventory. Fires in P2 on their tile.
#[derive(Debug, Clone)]
pub struct InventoryClickEvent {
    player: PlayerHandle,
    window: i32,
    slot: i32,
    button: i32,
    mode: i32,
    cancelled: bool,
}

impl InventoryClickEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, window: i32, slot: i32, button: i32, mode: i32) -> Self {
        Self {
            player,
            window,
            slot,
            button,
            mode,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// Window id, zero for the player inventory.
    pub fn window(&self) -> i32 {
        self.window
    }

    /// Clicked slot, negative outside the window.
    pub fn slot(&self) -> i32 {
        self.slot
    }

    /// Mouse button or key number as the protocol sends it.
    pub fn button(&self) -> i32 {
        self.button
    }

    /// Click mode as the protocol sends it, zero is a plain click.
    pub fn mode(&self) -> i32 {
        self.mode
    }
}

impl Event for InventoryClickEvent {
    const INFO: EventInfo = EventInfo {
        name: "InventoryClickEvent",
        java_classes: &["org.bukkit.event.inventory.InventoryClickEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(InventoryClickEvent);

/// A player used an entity, for example a villager or a boat. Fires in P2 on their tile.
#[derive(Debug, Clone)]
pub struct PlayerInteractEntityEvent {
    player: PlayerHandle,
    entity: EntityHandle,
    hand: Hand,
    cancelled: bool,
}

impl PlayerInteractEntityEvent {
    /// Creates the event. Used by the server.
    pub fn new(player: PlayerHandle, entity: EntityHandle, hand: Hand) -> Self {
        Self {
            player,
            entity,
            hand,
            cancelled: false,
        }
    }

    /// The player.
    pub fn player(&self) -> &PlayerHandle {
        &self.player
    }

    /// The entity used.
    pub fn entity(&self) -> &EntityHandle {
        &self.entity
    }

    /// The hand used.
    pub fn hand(&self) -> Hand {
        self.hand
    }
}

impl Event for PlayerInteractEntityEvent {
    const INFO: EventInfo = EventInfo {
        name: "PlayerInteractEntityEvent",
        java_classes: &["org.bukkit.event.player.PlayerInteractEntityEvent"],
        cancellable: true,
        fired_on: FiredOn::Tile(&[Phase::Players]),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(PlayerInteractEntityEvent);

/// An explosion is about to break blocks and hurt entities. Listeners may trim the block list.
#[derive(Debug, Clone)]
pub struct ExplosionEvent {
    world: WorldId,
    position: crate::world::Vec3,
    power: f32,
    /// Blocks the explosion will break. Listeners may change the list.
    pub blocks: Vec<BlockPos>,
    cancelled: bool,
}

impl ExplosionEvent {
    /// Creates the event. Used by the server.
    pub fn new(
        world: WorldId,
        position: crate::world::Vec3,
        power: f32,
        blocks: Vec<BlockPos>,
    ) -> Self {
        Self {
            world,
            position,
            power,
            blocks,
            cancelled: false,
        }
    }

    /// World of the explosion.
    pub fn world(&self) -> WorldId {
        self.world
    }

    /// Center of the explosion.
    pub fn position(&self) -> crate::world::Vec3 {
        self.position
    }

    /// Power, four for TNT.
    pub fn power(&self) -> f32 {
        self.power
    }
}

impl Event for ExplosionEvent {
    const INFO: EventInfo = EventInfo {
        name: "ExplosionEvent",
        java_classes: &[
            "org.bukkit.event.entity.EntityExplodeEvent",
            "org.bukkit.event.block.BlockExplodeEvent",
        ],
        cancellable: true,
        fired_on: FiredOn::ServerThread(Phase::MainWindow),
    };
    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

cancellable!(ExplosionEvent);
