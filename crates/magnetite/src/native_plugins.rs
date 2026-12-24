// Host side of the native Rust plugin API. Rust listeners run before Java ones.

use crate::game::Game;
use crate::host::{GameHost, field, right};
use magnetite_api::command::{CommandSource, SourceKind};
use magnetite_api::entity::{Entity, EntityHandle, EntityId, GameMode, Hand, Player, PlayerHandle};
use magnetite_api::event::{
    BlockBreakEvent, BlockPlaceEvent, Cancellable, EntityDamageEvent, EntityDeathEvent, Event,
    EventBus, EventKey, ExplosionEvent, InteractAction, InventoryClickEvent, PlayerChatEvent,
    PlayerCommandEvent, PlayerInteractEntityEvent, PlayerInteractEvent, PlayerJoinEvent,
    PlayerMoveEvent, PlayerQuitEvent, QuitReason, ServerTickEvent, TickStage,
};
use magnetite_api::key::Key;
use magnetite_api::packet::{
    ConnectionId, ConnectionState, PacketDirection, PacketFilter, PacketHooks, PacketListener,
    RawPacket,
};
use magnetite_api::plugin::{PluginId, PluginStats};
use magnetite_api::scheduler::SchedulerBackend;
use magnetite_api::server::{Server, ServerSettings, ServerVersion};
use magnetite_api::snapshot::{EntitySnapshot, PlayerSnapshot};
use magnetite_api::text::{self as api_text, Component as ApiComponent};
use magnetite_api::tick::{ExecutionContext, Phase, WriteOutcome};
use magnetite_api::tile::{TileGeometry, TileId, TileInfo, TilePos, TileStats};
use magnetite_api::world::{
    BlockPos, BlockRegistry, BlockState, Location, Vec3, WorldHandle, WorldId,
};
use magnetite_api::{Error, Result, Uuid};
use magnetite_jvm::Host;
pub(crate) use magnetite_native::Stage;
use magnetite_native::{Band, Runtime};
use magnetite_text::Component;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

// Text conversion.

fn color_of(c: api_text::TextColor) -> magnetite_text::Color {
    match c {
        api_text::TextColor::Named(n) => magnetite_text::NamedColor::from_name(n.name()).map_or(
            magnetite_text::Color::Rgb(n.rgb()),
            magnetite_text::Color::Named,
        ),
        api_text::TextColor::Rgb(v) => magnetite_text::Color::Rgb(v),
    }
}

/// Converts plugin text to the server text model.
pub(crate) fn to_text(c: &ApiComponent) -> Component {
    let content = match c.content() {
        api_text::Content::Text(t) => magnetite_text::Content::Text(t.clone()),
        api_text::Content::Translatable {
            key,
            fallback,
            args,
        } => magnetite_text::Content::Translate {
            key: key.clone(),
            args: args.iter().map(to_text).collect(),
            fallback: fallback.clone(),
        },
        api_text::Content::Keybind(k) => magnetite_text::Content::Keybind(k.clone()),
    };
    let s = c.style();
    Component {
        content,
        style: magnetite_text::Style {
            color: s.color.map(color_of),
            bold: s.bold,
            italic: s.italic,
            underlined: s.underlined,
            strikethrough: s.strikethrough,
            obfuscated: s.obfuscated,
            font: s.font.as_ref().map(ToString::to_string),
            insertion: s.insertion.clone(),
            shadow_color: None,
            hover: s.hover.as_ref().map(|api_text::HoverEvent::ShowText(t)| {
                Box::new(magnetite_text::HoverEvent::Text(to_text(t)))
            }),
            click: s.click.as_ref().and_then(click_of).map(Box::new),
        },
        extra: c.children().iter().map(to_text).collect(),
    }
}

// A plugin click event.
fn click_of(c: &api_text::ClickEvent) -> Option<magnetite_text::ClickEvent> {
    use api_text::ClickEvent as C;
    let (action, key, value) = match c {
        C::OpenUrl(u) => ("open_url", "url", serde_json::json!(u)),
        C::RunCommand(t) => ("run_command", "command", serde_json::json!(t)),
        C::SuggestCommand(t) => ("suggest_command", "command", serde_json::json!(t)),
        C::CopyToClipboard(t) => ("copy_to_clipboard", "value", serde_json::json!(t)),
        C::ChangePage(p) => ("change_page", "page", serde_json::json!(p)),
    };
    magnetite_text::ClickEvent::from_json(&serde_json::json!({"action": action, key: value}))
}

// A server click event in the plugin model.
fn api_click(c: &magnetite_text::ClickEvent) -> Option<api_text::ClickEvent> {
    use magnetite_text::ClickEvent as C;
    Some(match c {
        C::OpenUrl(u) => api_text::ClickEvent::OpenUrl(u.clone()),
        C::RunCommand(t) => api_text::ClickEvent::RunCommand(t.clone()),
        C::SuggestCommand(t) => api_text::ClickEvent::SuggestCommand(t.clone()),
        C::CopyToClipboard(t) => api_text::ClickEvent::CopyToClipboard(t.clone()),
        C::ChangePage(p) => api_text::ClickEvent::ChangePage(u32::try_from(*p).ok()?),
        _ => return None,
    })
}

fn api_color(c: magnetite_text::Color) -> api_text::TextColor {
    match c {
        magnetite_text::Color::Named(n) => api_text::NamedColor::from_name(n.name()).map_or(
            api_text::TextColor::Rgb(0xff_ffff),
            api_text::TextColor::Named,
        ),
        magnetite_text::Color::Rgb(v) => api_text::TextColor::Rgb(v),
    }
}

/// Converts server text to the plugin text model.
pub(crate) fn from_text(c: &Component) -> ApiComponent {
    let mut out = match &c.content {
        magnetite_text::Content::Text(t) => ApiComponent::text(t.clone()),
        // The plugin model has no way to set a fallback.
        magnetite_text::Content::Translate { key, args, .. } => {
            ApiComponent::translatable(key.clone(), args.iter().map(from_text).collect())
        }
        magnetite_text::Content::Keybind(k) => ApiComponent::keybind(k.clone()),
        // The plugin model has none of the other contents.
        magnetite_text::Content::Other(_) => ApiComponent::text(""),
    };
    let s = &c.style;
    let style = out.style_mut();
    style.color = s.color.map(api_color);
    style.bold = s.bold;
    style.italic = s.italic;
    style.underlined = s.underlined;
    style.strikethrough = s.strikethrough;
    style.obfuscated = s.obfuscated;
    style.font = s.font.as_deref().and_then(|f| Key::parse(f).ok());
    style.insertion.clone_from(&s.insertion);
    style.hover = match s.hover.as_deref() {
        Some(magnetite_text::HoverEvent::Text(t)) => {
            Some(api_text::HoverEvent::ShowText(Box::new(from_text(t))))
        }
        _ => None,
    };
    style.click = s.click.as_deref().and_then(api_click);
    for child in &c.extra {
        out.push(from_text(child));
    }
    out
}

// Players.

struct NativePlayer {
    id: i32,
    host: Arc<GameHost>,
    uuid: Uuid,
    name: String,
    link: Arc<magnetite_net::Link>,
    kind: Key,
    mirror: Arc<crate::native_entity::Mirror>,
}

impl NativePlayer {
    fn state(&self, f: usize) -> Option<i64> {
        self.host.player_state(self.id).map(|s| s[f])
    }

    fn dim(&self) -> u8 {
        self.host
            .player_dims
            .read()
            .get(&self.id)
            .copied()
            .unwrap_or(0)
    }

    fn gone<T>(&self) -> Result<T> {
        Err(Error::PlayerOffline(self.uuid))
    }
}

fn float(bits: i64) -> f64 {
    f64::from_bits(bits as u64)
}

impl Entity for NativePlayer {
    fn id(&self) -> EntityId {
        EntityId::new(self.id as u32, 0)
    }

    fn uuid(&self) -> Uuid {
        self.uuid
    }

    fn entity_type(&self) -> &Key {
        &self.kind
    }

    fn is_valid(&self) -> bool {
        !self.link.is_closed() && self.host.player(self.id).is_some()
    }

    fn is_embryo(&self) -> bool {
        false
    }

    fn location(&self) -> Result<Location> {
        // A teleport that is not applied yet wins over the published place.
        let pending = self.mirror.moves.read().get(&self.id).copied();
        let (dim, p) = match pending {
            Some(m) => m,
            None => (
                self.dim(),
                self.host
                    .player_location(self.id)
                    .map_or_else(|| self.gone(), Ok)?,
            ),
        };
        Ok(crate::native_entity::location(
            dim,
            [p[0], p[1], p[2]],
            p[3] as f32,
            p[4] as f32,
        ))
    }

    fn velocity(&self) -> Result<Vec3> {
        // The client moves the player.
        if !self.is_valid() {
            return self.gone();
        }
        self.mirror.queried.store(true, Ordering::Relaxed);
        let v = self.mirror.player_vel.read().get(&self.id).copied();
        Ok(v.map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2])))
    }

    fn health(&self) -> Result<Option<f32>> {
        match self.state(field::HEALTH) {
            Some(h) => Ok(Some(float(h) as f32)),
            None => self.gone(),
        }
    }

    fn custom_name(&self) -> Result<Option<ApiComponent>> {
        // For players the custom name is the tab list name.
        match self.host.player(self.id) {
            Some(p) => Ok(p.list_name.lock().as_ref().map(from_text)),
            None => self.gone(),
        }
    }

    fn teleport(&self, to: Location) -> Result<WriteOutcome> {
        let dim = crate::native_entity::target_dim(&to)?;
        if !self.is_valid() {
            return self.gone();
        }
        let p = to.position;
        // Applied in the main window.
        self.mirror.push(crate::native_entity::Op::Travel {
            id: self.id,
            dim,
            pos: [p.x, p.y, p.z],
            rot: [to.yaw, to.pitch],
        });
        Ok(WriteOutcome::Deferred)
    }

    fn set_velocity(&self, velocity: Vec3) -> Result<WriteOutcome> {
        use magnetite_protocol::packets::play::SetEntityMotion;
        use magnetite_protocol::types::LpVec3;
        let v = crate::native_entity::check_velocity(velocity)?;
        if !self.is_valid() {
            return self.gone();
        }
        // The motion packet makes the client apply the velocity to itself.
        self.link.send(&SetEntityMotion {
            id: self.id,
            movement: LpVec3 {
                x: v[0],
                y: v[1],
                z: v[2],
            },
        });
        self.mirror.push(crate::native_entity::Op::Mob(
            self.id,
            crate::host_mobs::MobWrite::Velocity(v),
        ));
        Ok(WriteOutcome::Deferred)
    }

    fn set_health(&self, health: f32) -> Result<WriteOutcome> {
        let bits = f64::from(health).to_bits() as i64;
        if self
            .host
            .set_player_state(self.id, field::HEALTH as i32, bits)
            == 0
        {
            Ok(WriteOutcome::Deferred)
        } else {
            self.gone()
        }
    }

    fn set_custom_name(&self, name: Option<ApiComponent>) -> Result<WriteOutcome> {
        // The Java bridge sets the tab list name through the same host call.
        if self.host.player(self.id).is_none() {
            return self.gone();
        }
        let json = name.map_or_else(String::new, |n| to_text(&n).to_json().to_string());
        self.host
            .send_ui(self.id, crate::ui::kind::LIST_NAME, json.as_bytes());
        Ok(WriteOutcome::Deferred)
    }

    fn remove(&self) -> Result<WriteOutcome> {
        Err(Error::Unsupported("removing players, use kick"))
    }

    fn snapshot(&self) -> Result<EntitySnapshot> {
        Ok(EntitySnapshot {
            id: self.id(),
            uuid: self.uuid,
            entity_type: self.kind.clone(),
            location: self.location()?,
            velocity: self.velocity()?,
            health: self.health()?,
            tick: self.host.current_tick() as u64,
        })
    }
}

impl Player for NativePlayer {
    fn name(&self) -> &str {
        &self.name
    }

    fn connection(&self) -> ConnectionId {
        ConnectionId::from_raw(self.id as u64)
    }

    fn game_mode(&self) -> Result<GameMode> {
        match self.state(field::GAME_MODE) {
            Some(m) => Ok(GameMode::from_id(m as u8).unwrap_or_default()),
            None => self.gone(),
        }
    }

    fn set_game_mode(&self, mode: GameMode) -> Result<WriteOutcome> {
        let r = self
            .host
            .set_player_state(self.id, field::GAME_MODE as i32, i64::from(mode.id()));
        if r == 0 {
            Ok(WriteOutcome::Deferred)
        } else {
            self.gone()
        }
    }

    fn send_message(&self, message: ApiComponent) -> Result<()> {
        let json = to_text(&message).to_json().to_string();
        if self.host.send_message(self.id, &json) {
            Ok(())
        } else {
            self.gone()
        }
    }

    fn send_action_bar(&self, message: ApiComponent) -> Result<()> {
        self.link
            .send(&magnetite_protocol::packets::play::SetActionBarText {
                text: to_text(&message),
            });
        Ok(())
    }

    fn kick(&self, reason: ApiComponent) -> Result<()> {
        // Plugins may change or stop a kick on the server thread.
        let (id, link, reason) = (self.id, self.link.clone(), to_text(&reason));
        self.host.errands.push(Box::new(move |_| {
            crate::logins::kick(id, &link, reason, "PLUGIN");
        }));
        Ok(())
    }

    fn has_permission(&self, permission: &str) -> bool {
        crate::plugin_events::has_permission(self.id, permission).unwrap_or_else(|| self.is_op())
    }

    fn is_op(&self) -> bool {
        self.host.op_level(self.id).is_some_and(|l| l > 0)
    }

    fn ping(&self) -> Duration {
        let ms = self.link.latency.load(Ordering::Relaxed).max(0);
        Duration::from_millis(ms as u64)
    }

    fn locale(&self) -> String {
        self.host
            .player(self.id)
            .map_or_else(String::new, |p| p.locale.lock().clone())
    }

    fn view_distance(&self) -> u8 {
        self.state(field::VIEW_DISTANCE).unwrap_or(10) as u8
    }

    fn send_raw_packet(&self, packet: RawPacket) -> Result<()> {
        let mut bytes = Vec::with_capacity(packet.payload.len() + 5);
        magnetite_protocol::write_varint(&mut bytes, packet.id);
        bytes.extend_from_slice(&packet.payload);
        self.link.send_raw(Arc::new(bytes));
        Ok(())
    }

    fn player_snapshot(&self) -> Result<PlayerSnapshot> {
        Ok(PlayerSnapshot {
            entity: self.snapshot()?,
            name: self.name.clone(),
            game_mode: self.game_mode()?,
            ping: self.ping(),
        })
    }
}

// Server facade.

struct Tiles {
    geometry: TileGeometry,
    // Stage time of each tile this tick.
    spent: Mutex<std::collections::HashMap<TileId, f32>>,
    stats: parking_lot::RwLock<std::collections::HashMap<TileId, TileStats>>,
    queried: AtomicBool,
}

impl TileInfo for Tiles {
    fn geometry(&self) -> TileGeometry {
        self.geometry
    }

    fn tile_of_entity(&self, entity: &EntityHandle) -> Option<TileId> {
        let l = entity.location().ok()?;
        Some(TileId::new(
            l.world,
            self.geometry.tile_of_block(l.block_pos()),
        ))
    }

    fn stats(&self, tile: TileId) -> Option<TileStats> {
        self.queried.store(true, Ordering::Relaxed);
        self.stats.read().get(&tile).copied()
    }

    fn active_tiles(&self, world: WorldId) -> Vec<TileStats> {
        self.queried.store(true, Ordering::Relaxed);
        let mut out: Vec<TileStats> = self
            .stats
            .read()
            .values()
            .filter(|t| t.tile.world == world)
            .copied()
            .collect();
        out.sort_by_key(|t| t.tile);
        out
    }

    fn current_tile(&self) -> Option<TileId> {
        match current_exec() {
            ExecutionContext::Tile { tile, .. } => Some(tile),
            _ => None,
        }
    }

    fn in_current_lease(&self, world: WorldId, pos: BlockPos) -> bool {
        u8::try_from(world.raw()).is_ok_and(|d| task_covers(d, [pos.x, pos.y, pos.z]))
    }
}

struct PacketListenerEntry {
    id: u64,
    filter: PacketFilter,
    listener: Box<dyn PacketListener>,
}

/// Raw packet listeners of plugins.
struct Packets {
    host: Arc<GameHost>,
    next: std::sync::atomic::AtomicU64,
    listeners: Arc<parking_lot::RwLock<Vec<PacketListenerEntry>>>,
    count: Arc<std::sync::atomic::AtomicUsize>,
    server: std::sync::OnceLock<std::sync::Weak<NativeServer>>,
}

impl Packets {
    fn run(
        &self,
        link: &magnetite_net::Link,
        outbound: bool,
        id: i32,
        body: &[u8],
    ) -> magnetite_net::TapVerdict {
        use magnetite_api::packet::PacketEvent;
        use magnetite_net::TapVerdict;
        let direction = if outbound {
            PacketDirection::Clientbound
        } else {
            PacketDirection::Serverbound
        };
        let entity = link.entity_id();
        let player = self
            .server
            .get()
            .and_then(std::sync::Weak::upgrade)
            .and_then(|s| s.player_handle(entity));
        let mut event = PacketEvent::new(
            ConnectionId::from_raw(entity.max(0) as u64),
            player.as_ref(),
            direction,
            ConnectionState::Play,
            id,
            body,
        );
        for l in self.listeners.read().iter() {
            if !l.filter.matches(direction, ConnectionState::Play, id) {
                continue;
            }
            let run = std::panic::AssertUnwindSafe(|| l.listener.on_packet(&mut event));
            if std::panic::catch_unwind(run).is_err() {
                tracing::error!("a plugin packet listener panicked");
            }
        }
        if let Some(r) = event.take_replacement() {
            let mut bytes = Vec::with_capacity(r.payload.len() + 5);
            magnetite_protocol::write_varint(&mut bytes, r.id);
            bytes.extend_from_slice(&r.payload);
            return TapVerdict::Replace(bytes);
        }
        if event.is_cancelled() {
            TapVerdict::Cancel
        } else {
            TapVerdict::Pass
        }
    }
}

impl magnetite_net::PacketTap for Packets {
    fn active(&self, _outbound: bool) -> bool {
        self.count.load(Ordering::Relaxed) > 0
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        let direction = if outbound {
            PacketDirection::Clientbound
        } else {
            PacketDirection::Serverbound
        };
        self.listeners
            .read()
            .iter()
            .any(|l| l.filter.matches(direction, ConnectionState::Play, id))
    }

    fn inbound(
        &self,
        link: &magnetite_net::Link,
        id: i32,
        body: &[u8],
    ) -> magnetite_net::TapVerdict {
        self.run(link, false, id, body)
    }

    fn outbound(
        &self,
        link: &magnetite_net::Link,
        id: i32,
        body: &[u8],
    ) -> magnetite_net::TapVerdict {
        self.run(link, true, id, body)
    }
}

impl PacketHooks for Packets {
    fn register(
        &self,
        _plugin: PluginId,
        filter: PacketFilter,
        listener: Box<dyn PacketListener>,
    ) -> Result<magnetite_api::event::ListenerRegistration> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.listeners.write().push(PacketListenerEntry {
            id,
            filter,
            listener,
        });
        self.count.fetch_add(1, Ordering::Relaxed);
        let listeners = self.listeners.clone();
        let count = self.count.clone();
        Ok(magnetite_api::event::ListenerRegistration::new(
            id,
            move || {
                let mut list = listeners.write();
                let before = list.len();
                list.retain(|l| l.id != id);
                count.fetch_sub(before - list.len(), Ordering::Relaxed);
            },
        ))
    }

    fn packet_id(
        &self,
        state: ConnectionState,
        direction: PacketDirection,
        name: &Key,
    ) -> Option<i32> {
        let state = match state {
            ConnectionState::Handshake => "handshake",
            ConnectionState::Status => "status",
            ConnectionState::Login => "login",
            ConnectionState::Configuration => "configuration",
            ConnectionState::Play => "play",
        };
        let flow = match direction {
            PacketDirection::Serverbound => "serverbound",
            PacketDirection::Clientbound => "clientbound",
        };
        if name.namespace() != "minecraft" {
            return None;
        }
        magnetite_data::packets::id_of(state, flow, name.path())
    }

    fn send(&self, connection: ConnectionId, packet: RawPacket) -> Result<()> {
        let id = connection.raw() as i32;
        let Some(p) = self.host.player(id) else {
            return Err(Error::InvalidArgument("unknown connection".into()));
        };
        let mut bytes = Vec::new();
        magnetite_protocol::write_varint(&mut bytes, packet.id);
        bytes.extend_from_slice(&packet.payload);
        p.link.send_raw(Arc::new(bytes));
        Ok(())
    }
}

pub(crate) struct NativeServer {
    rt: Arc<Runtime>,
    host: Arc<GameHost>,
    settings: ServerSettings,
    tiles: Tiles,
    blocks: crate::native_world::NativeBlocks,
    packets: Arc<Packets>,
    stop: AtomicBool,
    kind: Key,
    mirror: Arc<crate::native_entity::Mirror>,
    me: std::sync::Weak<NativeServer>,
    // The world the game is ticking or running code in.
    dim: AtomicU8,
}

impl NativeServer {
    /// Handle of a mob or thing from what is known about it.
    pub(crate) fn mob_handle(&self, rec: crate::native_entity::Rec) -> EntityHandle {
        let key = crate::native_entity::key_of(rec.kind);
        EntityHandle::new(Arc::new(crate::native_entity::NativeEntity {
            seed: rec,
            key,
            mirror: self.mirror.clone(),
        }))
    }

    /// Builds an entity.
    pub(crate) fn queue_spawn(&self, dim: u8, kind: &str, at: Location) -> Result<EntityHandle> {
        let p = at.position;
        let id = magnetite_entity::take_id(&self.host.entity_ids, kind);
        let base = magnetite_entity::nbt::entity_from_nbt(
            kind,
            magnetite_entity::Vec3::new(p.x, p.y, p.z),
            &Default::default(),
            id,
        )
        .ok_or_else(|| Error::InvalidArgument(format!("{kind} cannot be spawned")))?;
        let mut e: crate::game::GameEntity = magnetite_entity::spawned(base);
        e.dim = dim;
        e.yaw = at.yaw;
        e.head_yaw = at.yaw;
        e.pitch = at.pitch;
        let rec = crate::native_entity::Rec::of(&e, true);
        self.mirror
            .push(crate::native_entity::Op::Spawn(dim, Box::new(e)));
        Ok(self.mob_handle(rec))
    }

    /// The world the game runs code in right now.
    pub(crate) fn active_dim(&self) -> u8 {
        self.dim.load(Ordering::Relaxed)
    }

    /// Resolves an entity argument with the vanilla selector parser.
    fn resolve_selector(
        &self,
        text: &str,
        source: &dyn CommandSource,
        players_only: bool,
        single: bool,
    ) -> magnetite_native::Resolved {
        use magnetite_command::selector::{Selector, Source as CmdSource};
        use magnetite_native::Resolved;
        let Ok(sel) = Selector::parse(text) else {
            return Resolved::Failed;
        };
        let player = source.player();
        let level = match source.kind() {
            SourceKind::Player => player
                .as_ref()
                .and_then(|p| self.host.op_level(p.id().index() as i32))
                .unwrap_or(0),
            SourceKind::CommandBlock => 2,
            _ => 4,
        };
        let allowed = magnetite_command::argument::entity(&sel, single, players_only);
        let by = player.as_ref().map(|p| p.id().index() as i32);
        let by = by.and_then(|id| self.host.player(id));
        let selectors = level >= 2 || by.is_some_and(|p| p.may(right::SELECTORS, false));
        if allowed.is_err() || text.starts_with('@') && !selectors {
            return Resolved::Failed;
        }
        let at = source
            .location()
            .or_else(|| self.world(WorldId::from_raw(0)).map(|w| w.spawn_location()));
        let src = CmdSource {
            player: player.as_ref().map(|p| p.id().index() as i32),
            name: source.name().to_owned(),
            uuid: player.as_ref().map(|p| p.uuid()),
            level,
            selectors,
            pos: at.map_or([0.0; 3], |l| [l.position.x, l.position.y, l.position.z]),
            rot: at.map_or([0.0; 2], |l| [l.yaw, l.pitch]),
        };
        let dim = at.map_or(0, |l| l.world.raw() as u8);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let found = crate::world_access::game(|g| {
            let world = crate::dimension::name(dim);
            let all = g.command_look(sel.players_only(), &|b| sel.may_match(b, &src, world));
            let mut hits = sel.resolve(&src, &all, seed, g);
            hits.retain(|t| t.is_player() || !players_only);
            hits.into_iter()
                .filter_map(|t| self.handle_in(g, t.id))
                .collect::<Vec<EntityHandle>>()
        });
        match found {
            None => Resolved::Unavailable,
            Some(list) if list.is_empty() => Resolved::Failed,
            Some(list) => Resolved::Found(list),
        }
    }

    // A handle for an entity of the game.
    fn handle_in(&self, g: &Game, id: i32) -> Option<EntityHandle> {
        if let Some(p) = self.player_handle(id) {
            return Some(p.entity());
        }
        let rec = crate::native_entity::Rec::of(g.ent(id)?, false);
        // The mirror knows the entity from now on.
        self.mirror
            .recs
            .write()
            .entry(id)
            .or_insert_with(|| rec.clone());
        Some(self.mob_handle(rec))
    }

    fn world_handle(&self, dim: u8) -> WorldHandle {
        WorldHandle::new(Arc::new(crate::native_world::NativeWorld::new(
            dim,
            self.host.clone(),
            self.me.clone(),
            self.mirror.clone(),
        )))
    }

    fn player_handle(&self, id: i32) -> Option<PlayerHandle> {
        let p = self.host.player(id)?;
        Some(PlayerHandle::new(Arc::new(NativePlayer {
            id,
            host: self.host.clone(),
            uuid: p.link.uuid(),
            name: p.link.profile.name.clone(),
            link: p.link.clone(),
            kind: self.kind.clone(),
            mirror: self.mirror.clone(),
        })))
    }
}

impl Server for NativeServer {
    fn version(&self) -> ServerVersion {
        ServerVersion::magnetite(env!("CARGO_PKG_VERSION"))
    }

    fn settings(&self) -> ServerSettings {
        self.settings.clone()
    }

    fn current_tick(&self) -> u64 {
        self.host.current_tick() as u64
    }

    fn execution_context(&self) -> ExecutionContext {
        current_exec()
    }

    fn online_players(&self) -> Vec<PlayerHandle> {
        let ids: Vec<i32> = self.host.players.read().keys().copied().collect();
        ids.into_iter()
            .filter_map(|i| self.player_handle(i))
            .collect()
    }

    fn player(&self, uuid: Uuid) -> Option<PlayerHandle> {
        let id = self
            .host
            .players
            .read()
            .iter()
            .find(|(_, p)| p.link.uuid() == uuid)
            .map(|(id, _)| *id)?;
        self.player_handle(id)
    }

    fn player_by_name(&self, name: &str) -> Option<PlayerHandle> {
        let id = self
            .host
            .players
            .read()
            .iter()
            .find(|(_, p)| p.link.profile.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id)?;
        self.player_handle(id)
    }

    fn entity(&self, id: EntityId) -> Option<EntityHandle> {
        let id = id.index() as i32;
        match self.player_handle(id) {
            Some(p) => Some(p.entity()),
            None => self.mirror.rec(id).map(|r| self.mob_handle(r)),
        }
    }

    fn worlds(&self) -> Vec<WorldHandle> {
        self.host
            .worlds_loaded
            .list()
            .into_iter()
            .filter(|&d| self.host.world_dim(i32::from(d)).is_some())
            .map(|d| self.world_handle(d))
            .collect()
    }

    fn world(&self, id: WorldId) -> Option<WorldHandle> {
        let d = self.host.world_dim(i32::try_from(id.raw()).ok()?)?;
        self.host
            .worlds_loaded
            .contains(d)
            .then(|| self.world_handle(d))
    }

    fn world_by_key(&self, key: &Key) -> Option<WorldHandle> {
        let d = crate::dimension::from_name(&key.to_string())?;
        self.world(WorldId::from_raw(u32::from(d)))
    }

    fn broadcast(&self, message: &ApiComponent) {
        tracing::info!(target: "plugin", "{}", message.plain_text());
        self.host.broadcast(&to_text(message).to_json().to_string());
    }

    fn tiles(&self) -> &dyn TileInfo {
        &self.tiles
    }

    fn blocks(&self) -> &dyn BlockRegistry {
        &self.blocks
    }

    fn events(&self) -> Arc<dyn EventBus> {
        self.rt.bus.clone()
    }

    fn scheduler(&self) -> Arc<dyn SchedulerBackend> {
        self.rt.sched.clone()
    }

    fn commands(&self) -> Arc<dyn magnetite_api::command::CommandRegistry> {
        self.rt.cmds.clone()
    }

    fn packets(&self) -> Arc<dyn PacketHooks> {
        self.packets.clone()
    }

    fn plugin_stats(&self, plugin: PluginId) -> Option<PluginStats> {
        let (listeners, tasks) = self.rt.counts(plugin);
        let t = self.rt.timing.times(plugin);
        Some(PluginStats {
            plugin,
            server_thread_last_tick: t.server_last,
            server_thread_avg: t.server_avg,
            inline_last_tick: t.inline_last,
            listeners,
            tasks,
        })
    }

    fn shutdown(&self, reason: &ApiComponent) {
        // Players are kicked with the reason when the main window ends.
        *self.host.shutdown.lock() = Some(to_text(reason).to_json().to_string());
        self.stop.store(true, Ordering::Relaxed);
    }
}

// The lease a tile task may write while it runs.
#[derive(Clone, Copy)]
struct TaskLevel {
    lease: *mut magnetite_lattice::TileLease<'static>,
    info: crate::blocks::WorldInfo,
    tick: u64,
    out: *mut crate::blocks::BlockOut,
}

thread_local! {
    static TASK_LEVEL: std::cell::Cell<Option<TaskLevel>> = const { std::cell::Cell::new(None) };
}

/// True when the running tile task holds the lease of this block in this world.
pub(crate) fn task_covers(dim: u8, pos: [i32; 3]) -> bool {
    TASK_LEVEL.with(std::cell::Cell::get).is_some_and(|t| {
        // Safe because the pointer stays valid while the task runs.
        let lease = unsafe { &*t.lease };
        t.info.dim == dim && lease.covers(magnetite_world::ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
    })
}

/// Sets a block of the lease the running tile task holds.
pub(crate) fn set_block_in_task(dim: u8, pos: [i32; 3], state: u32) -> Result<()> {
    let Some(t) = TASK_LEVEL.with(std::cell::Cell::get) else {
        return Err(Error::WrongContext {
            required: "a tile or entity task",
            actual: current_exec(),
        });
    };
    if !task_covers(dim, pos) {
        return Err(Error::OutOfLease(magnetite_api::tile::OutOfLease {
            world: WorldId::from_raw(u32::from(dim)),
            chunk: magnetite_api::world::ChunkPos::new(pos[0] >> 4, pos[2] >> 4),
        }));
    }
    if !crate::dimension::in_build_height(dim, pos[1]) {
        return Err(Error::InvalidArgument(
            "the block is outside the build height".into(),
        ));
    }
    // Safe because the pointers stay valid while the task runs.
    let (lease, out) = unsafe { (&mut *t.lease, &mut *t.out) };
    let seed = t.tick.wrapping_mul(0x9e37_79b9);
    let mut level = crate::blocks::GameLevel::new(lease, t.info, seed, out);
    if magnetite_block::set_block(
        &mut level,
        pos,
        state,
        magnetite_block::flags::ALL_IMMEDIATE,
    ) {
        Ok(())
    } else {
        Err(Error::InvalidArgument(
            "the block cannot be set there".into(),
        ))
    }
}

// Where the current thread runs.

thread_local! {
    static CURRENT: RefCell<Option<(Arc<NativeHost>, ExecutionContext)>> = const { RefCell::new(None) };
}

/// Where the current thread runs.
pub(crate) fn current_exec() -> ExecutionContext {
    CURRENT.with(|c| {
        c.borrow()
            .as_ref()
            .map_or(ExecutionContext::Foreign, |(_, e)| *e)
    })
}

thread_local! {
    // The lease a tile worker holds while plugin code runs on it.
    static LEASE: std::cell::Cell<Option<magnetite_lattice::LeaseChunks<'static>>> =
        const { std::cell::Cell::new(None) };
}

/// Runs a closure with the lease of this thread readable.
fn with_view<R>(f: impl FnOnce() -> R) -> R {
    match LEASE.with(std::cell::Cell::get) {
        Some(view) => crate::world_access::with_lease(view, f),
        None => f(),
    }
}

/// Restores the previous context when dropped.
pub(crate) struct Guard(
    Option<(Arc<NativeHost>, ExecutionContext)>,
    Option<magnetite_lattice::LeaseChunks<'static>>,
    Option<(Arc<NativeHost>, TileId, std::time::Instant)>,
);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some((host, tile, start)) = self.2.take() {
            let ms = start.elapsed().as_secs_f32() * 1000.0;
            *host.server.tiles.spent.lock().entry(tile).or_default() += ms;
        }
        let prev = self.0.take();
        CURRENT.with(|c| *c.borrow_mut() = prev);
        LEASE.with(|l| l.set(self.1.take()));
    }
}

/// The host of the thread.
pub(crate) fn current() -> Option<Arc<NativeHost>> {
    CURRENT.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(h, _)| h.active.load(Ordering::Relaxed))
            .map(|(h, _)| h.clone())
    })
}

/// Result of a cancellable event.
pub(crate) struct Fired {
    /// A listener cancelled the event.
    pub cancelled: bool,
}

/// Everything the game needs from native plugins.
pub(crate) struct NativeHost {
    rt: Arc<Runtime>,
    server: Arc<NativeServer>,
    dyn_server: Arc<dyn Server>,
    active: AtomicBool,
    last_tick: Mutex<Duration>,
    // The command set the clients know.
    listed: std::sync::atomic::AtomicU64,
}

fn key(ns: &str, path: &str) -> Key {
    Key::new(ns, path).expect("valid key")
}

impl NativeHost {
    pub(crate) fn new(host: Arc<GameHost>, config: &crate::config::Config) -> Arc<Self> {
        let geometry = TileGeometry::DEFAULT;
        let rt = Runtime::new(geometry);
        let server = Arc::new_cyclic(|me| NativeServer {
            rt: rt.clone(),
            host: host.clone(),
            settings: ServerSettings {
                max_players: config.max_players as u32,
                online_mode: config.online_mode,
                view_distance: config.view_distance.clamp(2, 32) as u8,
                simulation_distance: config.simulation_distance.clamp(2, 32) as u8,
                motd: config.motd.clone(),
                tile_geometry: geometry,
            },
            tiles: Tiles {
                geometry,
                spent: Mutex::default(),
                stats: Default::default(),
                queried: AtomicBool::new(false),
            },
            blocks: crate::native_world::NativeBlocks,
            packets: Arc::new(Packets {
                host,
                next: std::sync::atomic::AtomicU64::new(1),
                listeners: Arc::new(parking_lot::RwLock::new(Vec::new())),
                count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                server: std::sync::OnceLock::new(),
            }),
            stop: AtomicBool::new(false),
            kind: key("minecraft", "player"),
            mirror: Arc::new(crate::native_entity::Mirror::default()),
            me: me.clone(),
            dim: AtomicU8::new(0),
        });
        crate::plugin_events::hook_hurts();
        let _ = server.packets.server.set(Arc::downgrade(&server));
        let weak = Arc::downgrade(&server);
        rt.cmds
            .set_resolver(Box::new(move |text, source, players_only, single| {
                weak.upgrade()
                    .map_or(magnetite_native::Resolved::Unavailable, |s| {
                        s.resolve_selector(text, source, players_only, single)
                    })
            }));
        let dyn_server: Arc<dyn Server> = server.clone();
        rt.attach(&dyn_server);
        let _ = server.host.native_commands.set(rt.cmds.clone());
        Arc::new(Self {
            rt,
            server,
            dyn_server,
            active: AtomicBool::new(false),
            last_tick: Mutex::new(Duration::ZERO),
            listed: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Loads the plugin libraries of a folder. Plugin hooks stay off when there are none.
    pub(crate) fn load(&self, dir: &std::path::Path, data: &std::path::Path) {
        let reports = self.rt.load_dir(&self.dyn_server, dir, data);
        if reports.iter().any(|r| r.result.is_ok()) {
            self.active.store(true, Ordering::Relaxed);
        }
    }

    /// The tap that gives plugin packet listeners their packets.
    pub(crate) fn packet_tap(&self) -> Arc<dyn magnetite_net::PacketTap> {
        self.server.packets.clone()
    }

    pub(crate) fn shutdown(&self) {
        self.active.store(false, Ordering::Relaxed);
        self.rt.disable_all();
    }

    /// Turns the hooks on without a library and gives what a plugin registers with.
    #[cfg(test)]
    pub(crate) fn as_loaded(&self) -> Arc<Runtime> {
        self.active.store(true, Ordering::Relaxed);
        self.rt.clone()
    }

    pub(crate) fn stop_requested(&self) -> bool {
        self.server.stop.load(Ordering::Relaxed)
    }

    /// Marks the thread as running in a context until the guard drops.
    pub(crate) fn enter(self: &Arc<Self>, exec: ExecutionContext) -> Guard {
        let prev = CURRENT.with(|c| c.borrow_mut().replace((self.clone(), exec)));
        Guard(prev, LEASE.with(std::cell::Cell::get), None)
    }

    /// Notes the world the game runs code in.
    pub(crate) fn set_dim(&self, dim: u8) {
        self.server.dim.store(dim, Ordering::Relaxed);
    }

    /// The context of a tile worker of a world in a phase.
    pub(crate) fn tile_exec(dim: u8, tile: [i32; 2], phase: Phase) -> ExecutionContext {
        ExecutionContext::Tile {
            tile: TileId::new(
                WorldId::from_raw(u32::from(dim)),
                TilePos::new(tile[0], tile[1]),
            ),
            phase,
            lent: false,
        }
    }

    /// Marks a tile worker as running in a phase of the active world.
    pub(crate) fn stage_guard(
        self: &Arc<Self>,
        tile: magnetite_lattice::TilePos,
        phase: Phase,
        lease: &magnetite_lattice::TileLease<'_>,
    ) -> Option<Guard> {
        self.is_active().then(|| {
            let exec = Self::tile_exec(self.server.active_dim(), [tile.x, tile.z], phase);
            let mut g = self.enter(exec);
            if let ExecutionContext::Tile { tile, .. } = exec
                && self.server.tiles.queried.load(Ordering::Relaxed)
            {
                g.2 = Some((self.clone(), tile, std::time::Instant::now()));
            }
            // Safe because the guard is dropped before the lease borrow ends.
            let view: magnetite_lattice::LeaseChunks<'static> =
                unsafe { std::mem::transmute(lease.view()) };
            LEASE.with(|l| l.set(Some(view)));
            g
        })
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    fn fire<E: Event>(&self, event: &mut E, band: Band) {
        with_view(|| self.rt.bus.fire(EventKey::of::<E>(), event, band));
    }

    fn listens<E: Event>(&self, band: Band) -> bool {
        self.rt.bus.has(EventKey::of::<E>(), band)
    }

    fn handle(&self, id: i32) -> Option<PlayerHandle> {
        self.server.player_handle(id)
    }

    fn entity_handle(&self, id: i32) -> Option<EntityHandle> {
        match self.handle(id) {
            Some(p) => Some(p.entity()),
            None => self
                .server
                .mirror
                .rec(id)
                .map(|r| self.server.mob_handle(r)),
        }
    }

    pub(crate) fn mirror(&self) -> &Arc<crate::native_entity::Mirror> {
        &self.server.mirror
    }

    // World of the code that fires an event.
    fn here(&self) -> u8 {
        match current_exec() {
            ExecutionContext::Tile { tile, .. } => tile.world.raw() as u8,
            _ => self.server.active_dim(),
        }
    }

    fn world_here(&self) -> WorldId {
        WorldId::from_raw(u32::from(self.here()))
    }

    fn loc(&self, p: [f64; 3], yaw: f32, pitch: f32) -> Location {
        crate::native_entity::location(self.here(), p, yaw, pitch)
    }

    // Schedulers and ticks.

    pub(crate) fn begin_tick(&self, tick: u64) {
        self.rt.tick.store(tick, Ordering::Relaxed);
        self.rt.timing.roll();
    }

    /// Runs the tile and entity tasks of the leased tile. Block writes go to the commit phase.
    pub(crate) fn lease_tasks(
        &self,
        stage: Stage,
        lease: &mut magnetite_lattice::TileLease<'_>,
        shared: &crate::game::Shared<'_>,
    ) {
        if !self.is_active() || !self.rt.sched.has_local_tasks() {
            return;
        }
        let mut out = crate::blocks::BlockOut::default();
        let world = WorldId::from_raw(u32::from(shared.world.dim));
        let level = TaskLevel {
            // Safe because the pointers are cleared before this function returns.
            lease: std::ptr::from_mut(lease).cast(),
            info: shared.world,
            tick: shared.tick,
            out: &mut out as *mut crate::blocks::BlockOut,
        };
        let before = TASK_LEVEL.with(|c| c.replace(Some(level)));
        self.run_lease_tasks(stage, world, lease);
        TASK_LEVEL.with(|c| c.set(before));
        if !out.is_empty() {
            let order = if stage == Stage::World { 3 } else { 4 };
            let mut work = crate::entities::TileOut::new(order, lease.tile());
            work.blocks = out;
            shared.out.lock().push(work);
        }
    }

    fn run_lease_tasks(
        &self,
        stage: Stage,
        world: WorldId,
        lease: &mut magnetite_lattice::TileLease<'_>,
    ) {
        let t = lease.tile();
        let mut ids: Vec<u32> = Vec::new();
        if stage == Stage::Entities {
            for cpos in lease.own_chunks() {
                if let Ok(Some(c)) = lease.chunk(cpos) {
                    ids.extend(c.entities.iter().map(|&e| e as u32));
                }
            }
        }
        with_view(|| {
            self.rt.sched.run_lease_stage(
                stage,
                TileId::new(world, TilePos::new(t.x, t.z)),
                &|id| ids.contains(&id),
                &*self.dyn_server,
            )
        });
    }

    pub(crate) fn run_stage(&self, stage: Stage) {
        self.rt.sched.run_stage(stage, &*self.dyn_server);
    }

    pub(crate) fn server_tick(&self, tick: u64, stage: TickStage) {
        if !self.listens::<ServerTickEvent>(Band::All) {
            return;
        }
        let mut e = ServerTickEvent::new(tick, stage, *self.last_tick.lock());
        self.fire(&mut e, Band::All);
    }

    pub(crate) fn note_tick_time(&self, d: Duration) {
        *self.last_tick.lock() = d;
    }

    // Commands.

    /// True when a line starts with a native command.
    pub(crate) fn runs(&self, line: &str) -> bool {
        self.is_active() && self.rt.cmds.handles(line)
    }

    // A player or the console.
    fn sender(&self, player: Option<i32>) -> Source {
        let name = player
            .and_then(|id| self.server.host.player(id))
            .map_or_else(|| "Server".to_owned(), |p| p.link.profile.name.clone());
        Source {
            server: self.server.clone(),
            player,
            name,
            kind: match player {
                Some(_) => SourceKind::Player,
                None => SourceKind::Console,
            },
            at: None,
            said: None,
        }
    }

    // Runs a native command line and tells the sender what went wrong.
    fn dispatch(self: &Arc<Self>, source: &Source, line: &str) -> bool {
        use magnetite_api::command::CommandRegistry;
        let _guard = self.enter(ExecutionContext::MainWindow);
        match self.rt.cmds.dispatch(source, line) {
            Ok(_) => true,
            Err(e) => {
                source.send_message(e.message().clone());
                false
            }
        }
    }

    /// Runs a native command line for a command block or minecart. None when not native.
    pub(crate) fn run_block_command(
        self: &Arc<Self>,
        name: &str,
        at: Location,
        line: &str,
    ) -> Option<(i32, Vec<Component>)> {
        if !self.runs(line) {
            return None;
        }
        let said = Said::default();
        let source = Source {
            server: self.server.clone(),
            player: None,
            name: name.to_owned(),
            kind: SourceKind::CommandBlock,
            at: Some(at),
            said: Some(said.clone()),
        };
        let ok = i32::from(self.dispatch(&source, line));
        let said = said.lock().iter().map(to_text).collect();
        Some((ok, said))
    }

    /// Command roots native plugins registered.
    pub(crate) fn command_roots(&self) -> Vec<magnetite_native::RegisteredCommand> {
        self.rt.cmds.roots()
    }

    /// Help lines of the native commands a sender may use.
    pub(crate) fn help(&self, player: Option<i32>, label: Option<&str>) -> Vec<String> {
        if !self.is_active() {
            return Vec::new();
        }
        let sender = self.sender(player);
        let asked = |r: &magnetite_native::RegisteredCommand| {
            label.is_none_or(|l| r.labels.iter().any(|x| x.eq_ignore_ascii_case(l)))
        };
        let line = |r: magnetite_native::RegisteredCommand| match r.node.help() {
            Some(text) => format!("/{} {text}", r.node.usage()),
            None => format!("/{}", r.node.usage()),
        };
        self.command_roots()
            .into_iter()
            .filter(|r| asked(r) && r.node.can_use(&sender))
            .map(line)
            .collect()
    }

    /// The labels of the native commands the console may use.
    pub(crate) fn console_labels(&self) -> Vec<String> {
        if !self.is_active() {
            return Vec::new();
        }
        let console = self.sender(None);
        self.command_roots()
            .into_iter()
            .filter(|r| r.node.can_use(&console))
            .flat_map(|r| r.labels)
            .collect()
    }

    // Events the Java bridge also hears: pre runs before the Java call.

    /// The join event before Java. True when listeners changed the message.
    pub(crate) fn join_pre(&self, id: i32, message: &mut Option<Component>) -> bool {
        let first = self.active_listener::<PlayerJoinEvent>(Band::Changing, id);
        first.is_some_and(|p| {
            changed(message, |m| {
                let mut e = PlayerJoinEvent::new(p, m);
                self.fire(&mut e, Band::Changing);
                e.join_message
            })
        })
    }

    /// The join event with the message everyone gets.
    pub(crate) fn join_post(&self, id: i32, message: Option<&Component>) {
        if let Some(p) = self.active_listener::<PlayerJoinEvent>(Band::Monitor, id) {
            let mut e = PlayerJoinEvent::new(p, message.map(from_text));
            self.fire(&mut e, Band::Monitor);
        }
    }

    /// The quit event before Java. True when listeners changed the message.
    pub(crate) fn quit_pre(&self, id: i32, reason: u8, message: &mut Option<Component>) -> bool {
        let first = self.active_listener::<PlayerQuitEvent>(Band::Changing, id);
        first.is_some_and(|p| {
            changed(message, |m| {
                let mut e = PlayerQuitEvent::new(p, quit_reason(reason), m);
                self.fire(&mut e, Band::Changing);
                e.quit_message
            })
        })
    }

    /// The quit event with the message everyone gets.
    pub(crate) fn quit_post(&self, id: i32, reason: u8, message: Option<&Component>) {
        if let Some(p) = self.active_listener::<PlayerQuitEvent>(Band::Monitor, id) {
            let mut e = PlayerQuitEvent::new(p, quit_reason(reason), message.map(from_text));
            self.fire(&mut e, Band::Monitor);
        }
    }

    /// True when listeners wait for the end of an event.
    pub(crate) fn watches<E: Event>(&self) -> bool {
        self.is_active() && self.listens::<E>(Band::Monitor)
    }

    // The player of an event that somebody listens to.
    fn active_listener<E: Event>(&self, band: Band, id: i32) -> Option<PlayerHandle> {
        (self.is_active() && self.listens::<E>(band)).then(|| self.handle(id))?
    }

    /// Chat before Java. Returns the cancelled flag and may rewrite the text.
    pub(crate) fn chat_pre(&self, id: i32, text: &mut String) -> bool {
        let Some(p) = self.handle(id) else {
            return false;
        };
        let mut e = PlayerChatEvent::new(p, text.clone());
        self.fire(&mut e, Band::Changing);
        text.clone_from(&e.message);
        e.is_cancelled()
    }

    pub(crate) fn chat_post(&self, id: i32, text: &str, cancelled: bool) {
        let Some(p) = self.handle(id) else {
            return;
        };
        let mut e = PlayerChatEvent::new(p, text.to_owned());
        e.set_cancelled(cancelled);
        self.fire(&mut e, Band::Monitor);
    }

    pub(crate) fn command_pre(&self, id: i32, line: &mut String) -> bool {
        let Some(p) = self.handle(id) else {
            return false;
        };
        let mut e = PlayerCommandEvent::new(p, line.clone());
        self.fire(&mut e, Band::Changing);
        line.clone_from(&e.command);
        e.is_cancelled()
    }

    pub(crate) fn command_post(&self, id: i32, line: &str, cancelled: bool) {
        let Some(p) = self.handle(id) else {
            return;
        };
        let mut e = PlayerCommandEvent::new(p, line.to_owned());
        e.set_cancelled(cancelled);
        self.fire(&mut e, Band::Monitor);
    }

    /// A move before the Java call. May change the destination and returns the cancelled flag.
    pub(crate) fn move_pre(
        &self,
        id: i32,
        from: [f64; 3],
        to: &mut [f64; 3],
        rot: [f32; 2],
    ) -> bool {
        if !self.listens::<PlayerMoveEvent>(Band::All) {
            return false;
        }
        let Some(p) = self.handle(id) else {
            return false;
        };
        let mut e = PlayerMoveEvent::new(
            p,
            self.loc(from, rot[0], rot[1]),
            self.loc(*to, rot[0], rot[1]),
        );
        self.fire(&mut e, Band::Changing);
        let t = e.to.position;
        *to = [t.x, t.y, t.z];
        e.is_cancelled()
    }

    /// The move after the Java call. The flag tells it was cancelled.
    pub(crate) fn move_post(
        &self,
        id: i32,
        from: [f64; 3],
        to: [f64; 3],
        rot: [f32; 2],
        cancelled: bool,
    ) {
        if !self.listens::<PlayerMoveEvent>(Band::Monitor) {
            return;
        }
        let Some(p) = self.handle(id) else {
            return;
        };
        let mut e = PlayerMoveEvent::new(
            p,
            self.loc(from, rot[0], rot[1]),
            self.loc(to, rot[0], rot[1]),
        );
        e.set_cancelled(cancelled);
        self.fire(&mut e, Band::Monitor);
    }

    // Events fired in full to native plugins.

    pub(crate) fn block_break(&self, id: i32, pos: [i32; 3], state: u32) -> Fired {
        if !self.listens::<BlockBreakEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let Some(p) = self.handle(id) else {
            return Fired { cancelled: false };
        };
        let mut e = BlockBreakEvent::new(
            p,
            self.world_here(),
            BlockPos::new(pos[0], pos[1], pos[2]),
            BlockState::from_id(state),
            0,
        );
        self.fire(&mut e, Band::All);
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    pub(crate) fn block_place(
        &self,
        id: i32,
        pos: [i32; 3],
        placed: u32,
        replaced: u32,
        against: [i32; 3],
        hand: u8,
    ) -> Fired {
        if !self.listens::<BlockPlaceEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let Some(p) = self.handle(id) else {
            return Fired { cancelled: false };
        };
        let mut e = BlockPlaceEvent::new(
            p,
            self.world_here(),
            BlockPos::new(pos[0], pos[1], pos[2]),
            BlockState::from_id(placed),
            BlockState::from_id(replaced),
            BlockPos::new(against[0], against[1], against[2]),
            if hand == 0 { Hand::Main } else { Hand::Off },
        );
        self.fire(&mut e, Band::All);
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    pub(crate) fn interact_listening(&self) -> bool {
        self.listens::<PlayerInteractEvent>(Band::All)
    }

    /// A click of a player.
    pub(crate) fn interact(
        &self,
        id: i32,
        action: InteractAction,
        block: Option<[i32; 3]>,
        hand: u8,
    ) -> Fired {
        if !self.listens::<PlayerInteractEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let Some(p) = self.handle(id) else {
            return Fired { cancelled: false };
        };
        let mut e = PlayerInteractEvent::new(
            p,
            action,
            block.map(|b| BlockPos::new(b[0], b[1], b[2])),
            if hand == 0 { Hand::Main } else { Hand::Off },
        );
        self.fire(&mut e, Band::All);
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    /// Damage to a player. Listeners may change the amount or cancel it.
    pub(crate) fn damage(
        &self,
        victim: i32,
        damage_type: &str,
        attacker: Option<i32>,
        amount: &mut f32,
    ) -> Fired {
        if !self.listens::<EntityDamageEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let Some(v) = self.entity_handle(victim) else {
            return Fired { cancelled: false };
        };
        self.damage_handle(v, damage_type, attacker, amount)
    }

    fn damage_handle(
        &self,
        v: EntityHandle,
        damage_type: &str,
        attacker: Option<i32>,
        amount: &mut f32,
    ) -> Fired {
        let kind =
            Key::new("minecraft", damage_type).unwrap_or_else(|_| key("minecraft", "generic"));
        let mut e = EntityDamageEvent::new(
            v,
            kind,
            attacker.and_then(|a| self.entity_handle(a)),
            f64::from(*amount),
        );
        self.fire(&mut e, Band::All);
        *amount = e.amount as f32;
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    pub(crate) fn interact_entity(&self, id: i32, target: i32, hand: u8) -> Fired {
        if !self.listens::<PlayerInteractEntityEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let (Some(p), Some(t)) = (self.handle(id), self.entity_handle(target)) else {
            return Fired { cancelled: false };
        };
        let mut e =
            PlayerInteractEntityEvent::new(p, t, if hand == 0 { Hand::Main } else { Hand::Off });
        self.fire(&mut e, Band::All);
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    /// An explosion before it happens. Listeners may shrink the block list.
    pub(crate) fn explosion(&self, pos: [f64; 3], power: f32, blocks: &mut Vec<[i32; 3]>) -> Fired {
        if !self.listens::<ExplosionEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let list = blocks
            .iter()
            .map(|b| BlockPos::new(b[0], b[1], b[2]))
            .collect();
        let at = Vec3::new(pos[0], pos[1], pos[2]);
        let mut e = ExplosionEvent::new(self.world_here(), at, power, list);
        self.fire(&mut e, Band::All);
        if !e.is_cancelled() {
            *blocks = e.blocks.iter().map(|b| [b.x, b.y, b.z]).collect();
        }
        Fired {
            cancelled: e.is_cancelled(),
        }
    }

    pub(crate) fn death(&self, victim: i32, damage_type: &str, killer: Option<i32>) {
        if !self.listens::<EntityDeathEvent>(Band::All) {
            return;
        }
        let Some(v) = self.entity_handle(victim) else {
            return;
        };
        let kind =
            Key::new("minecraft", damage_type).unwrap_or_else(|_| key("minecraft", "generic"));
        let mut e = EntityDeathEvent::new(v, kind, killer.and_then(|k| self.entity_handle(k)));
        self.fire(&mut e, Band::All);
    }

    pub(crate) fn inventory_click(
        &self,
        id: i32,
        window: i32,
        slot: i32,
        button: i32,
        mode: i32,
    ) -> Fired {
        if !self.listens::<InventoryClickEvent>(Band::All) {
            return Fired { cancelled: false };
        }
        let Some(p) = self.handle(id) else {
            return Fired { cancelled: false };
        };
        let mut e = InventoryClickEvent::new(p, window, slot, button, mode);
        self.fire(&mut e, Band::All);
        Fired {
            cancelled: e.is_cancelled(),
        }
    }
}

/// Messages a source keeps for its output.
type Said = Arc<Mutex<Vec<ApiComponent>>>;

/// Source of a native command.
struct Source {
    server: Arc<NativeServer>,
    player: Option<i32>,
    name: String,
    kind: SourceKind,
    // Where a command block or minecart is.
    at: Option<Location>,
    // What a source without a screen was told.
    said: Option<Said>,
}

impl CommandSource for Source {
    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> SourceKind {
        self.kind
    }

    fn player(&self) -> Option<PlayerHandle> {
        self.server.player_handle(self.player?)
    }

    fn location(&self) -> Option<Location> {
        self.at
            .or_else(|| self.player().and_then(|p| p.location().ok()))
    }

    fn has_permission(&self, permission: &str) -> bool {
        match self.player {
            Some(_) => self.player().is_some_and(|p| p.has_permission(permission)),
            None => true,
        }
    }

    fn send_message(&self, message: ApiComponent) {
        if let Some(said) = &self.said {
            said.lock().push(message);
        } else if let Some(p) = self.player() {
            let _ = p.send_message(message);
        } else if self.player.is_none() {
            for line in shown(&message).lines() {
                tracing::info!(target: "plugin", "{line}");
            }
        }
    }
}

fn quit_reason(reason: u8) -> QuitReason {
    match reason {
        magnetite_net::Link::QUIT_KICKED => QuitReason::Kicked,
        magnetite_net::Link::QUIT_TIMED_OUT => QuitReason::TimedOut,
        magnetite_net::Link::QUIT_ERROR => QuitReason::Error,
        _ => QuitReason::Disconnected,
    }
}

// Lets listeners change a message. Empty text hides it.
fn changed(
    message: &mut Option<Component>,
    ask: impl FnOnce(Option<ApiComponent>) -> Option<ApiComponent>,
) -> bool {
    let before = message.as_ref().map(from_text);
    let after = ask(before.clone()).filter(|m| *m != ApiComponent::text(""));
    let differs = after != before;
    if differs {
        *message = after.as_ref().map(to_text);
    }
    differs
}

// A message as the console prints it.
fn shown(message: &ApiComponent) -> String {
    magnetite_command::lang::render(&to_text(message))
}

// Merging native commands into the command tree of a client.

use magnetite_protocol::packets::play::Commands;
use magnetite_protocol::types::command::{
    ArgumentParser, CommandNode as WireNode, CommandNodeKind, CoordKind, CustomSuggestion,
    PlainParser, StringKind,
};

fn parser_of(ty: magnetite_api::command::ArgumentType) -> ArgumentParser {
    use magnetite_api::command::ArgumentType as T;
    match ty {
        T::Bool => ArgumentParser::Plain(PlainParser::Bool),
        T::Integer { min, max } => ArgumentParser::Integer { min, max },
        T::Long => ArgumentParser::Long {
            min: None,
            max: None,
        },
        T::Float => ArgumentParser::Float {
            min: None,
            max: None,
        },
        T::Double { min, max } => ArgumentParser::Double { min, max },
        T::Word => ArgumentParser::String(StringKind::SingleWord),
        T::QuotableString => ArgumentParser::String(StringKind::QuotablePhrase),
        T::GreedyString => ArgumentParser::String(StringKind::GreedyPhrase),
        T::Player | T::Players | T::Entity | T::Entities => ArgumentParser::Entity {
            single: matches!(ty, T::Player | T::Entity),
            players_only: matches!(ty, T::Player | T::Players),
        },
        T::BlockPos => ArgumentParser::Plain(PlainParser::BlockPos),
        T::Vec3 => ArgumentParser::Coords {
            kind: CoordKind::Vec3,
            auto_center: true,
        },
        T::World => ArgumentParser::Plain(PlainParser::Dimension),
        T::Message => ArgumentParser::Plain(PlainParser::Message),
    }
}

// Adds a node under one of its words with everything the source may use below it.
fn add_node(
    nodes: &mut Vec<WireNode>,
    node: &magnetite_api::command::CommandNode,
    word: &str,
    source: &dyn CommandSource,
) -> i32 {
    use magnetite_api::command::NodeKind;
    let kind = match node.kind() {
        NodeKind::Literal(_) => CommandNodeKind::Literal(word.to_owned()),
        NodeKind::Argument { name, ty } => CommandNodeKind::Argument {
            name: name.clone(),
            parser: parser_of(*ty),
            suggestions: node
                .suggestion_provider()
                .map(|_| CustomSuggestion::AskServer),
        },
    };
    let index = nodes.len();
    nodes.push(WireNode {
        executable: node.is_executable(),
        restricted: node.permission().is_some(),
        children: Vec::new(),
        redirect: None,
        kind,
    });
    let mut children = Vec::new();
    for c in node.children().iter().filter(|c| c.can_use(source)) {
        children.push(add_node(nodes, c, c.name(), source));
        if matches!(c.kind(), NodeKind::Literal(_)) {
            for alias in c.aliases() {
                children.push(add_node(nodes, c, alias, source));
            }
        }
    }
    nodes[index].children = children;
    index as i32
}

/// Adds native commands to a commands packet.
pub(crate) fn merge_commands(
    packet: &mut Commands,
    roots: &[magnetite_native::RegisteredCommand],
    source: &dyn CommandSource,
) {
    let root = packet.root as usize;
    for r in roots.iter().filter(|r| r.node.can_use(source)) {
        for label in &r.labels {
            // A label can only appear once at the top of the tree.
            let taken = packet.nodes[root].children.iter().position(|&c| {
                matches!(&packet.nodes[c as usize].kind, CommandNodeKind::Literal(n) if n == label)
            });
            if let Some(i) = taken {
                packet.nodes[root].children.remove(i);
            }
            let at = add_node(&mut packet.nodes, &r.node, label, source);
            packet.nodes[root].children.push(at);
        }
    }
}

// Game hooks.

impl Game {
    /// Loads native plugins from the plugins folder.
    pub(crate) fn start_native(&mut self) {
        if !self.config.native_plugins {
            return;
        }
        let dir = std::path::PathBuf::from(&self.config.plugins_dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!("could not create {}: {e}", dir.display());
        }
        // Plugins may read worlds while they enable.
        self.publish_for_plugins();
        self.publish_worlds();
        self.native.set_dim(self.dims.active);
        self.native.load(&dir, &dir);
    }

    /// Runs a native command line for a player or the console. False when it is not native.
    pub(crate) fn native_line(&mut self, player: Option<i32>, line: &str) -> bool {
        if !self.native.runs(line) {
            return false;
        }
        let mut source = self.native.sender(player);
        let said = Said::default();
        if player.is_none() && self.admin.capture.is_some() {
            source.kind = SourceKind::Remote;
            source.name = "Rcon".to_owned();
            source.said = Some(said.clone());
        }
        self.native.dispatch(&source, line);
        if let Some(out) = &mut self.admin.capture {
            for message in said.lock().iter() {
                out.push_str(&shown(message));
                out.push('\n');
            }
        }
        true
    }

    /// Completes the arguments of a native command. None when the line is not one.
    pub(crate) fn native_suggest(
        &mut self,
        player: Option<i32>,
        line: &str,
    ) -> Option<magnetite_command::complete::Found> {
        let begin = usize::from(line.starts_with('/'));
        if !line.contains(' ') || !self.native.runs(&line[begin..]) {
            return None;
        }
        let native = self.native.clone();
        let _guard = native.enter(ExecutionContext::MainWindow);
        let source = native.sender(player);
        let mut packet = Commands {
            nodes: vec![WireNode::new(CommandNodeKind::Root)],
            root: 0,
        };
        merge_commands(&mut packet, &native.command_roots(), &source);
        let tree = magnetite_command::Tree {
            nodes: packet.nodes,
            root: 0,
        };
        let mut ask = |line: &str, _: usize| {
            let found = native.rt.cmds.suggest(&source, &line[begin..]);
            let entry = |(start, text)| magnetite_command::complete::Suggestion {
                start: start + begin,
                end: line.len(),
                text,
                tooltip: None,
            };
            Some(found.into_iter().map(entry).collect())
        };
        self.complete_in(player, &tree, line, &mut ask)
    }

    /// Sends the command lists again after native commands changed.
    pub(crate) fn native_commands_changed(&self) {
        let now = self.native.rt.cmds.generation();
        if self.native.listed.swap(now, Ordering::Relaxed) != now {
            for (&id, v) in &self.views {
                self.send_permissions(id, &v.link);
            }
        }
    }

    /// Command tree with native commands merged in.
    pub(crate) fn native_command_tree(
        &self,
        id: i32,
        tree: &magnetite_command::Tree,
        labels: &[String],
        graft: Option<&crate::plugin_commands::Graft>,
        marks: &[String],
    ) -> Option<Arc<Vec<u8>>> {
        if !self.native.is_active() {
            return None;
        }
        let mut roots = self.native.command_roots();
        if roots.is_empty() {
            return None;
        }
        for r in &mut roots {
            r.labels.retain(|l| !crate::plugins::hidden(marks, l));
        }
        let mut packet =
            self.dispatcher
                .packet_in(tree, labels, graft.map(|g| (&g.nodes[..], &g.roots[..])));
        merge_commands(&mut packet, &roots, &self.native.sender(Some(id)));
        Some(Arc::new(magnetite_protocol::Packet::to_bytes(&packet)))
    }

    /// Native plugin hook points of the tick.
    pub(crate) fn native_stage(&self, stage: Stage) {
        if self.native.is_active() {
            let phase = match stage {
                Stage::Global => Phase::Global,
                Stage::World => Phase::World,
                Stage::Entities => Phase::Entities,
                Stage::MainWindow => Phase::MainWindow,
            };
            let exec = match stage {
                Stage::Global => ExecutionContext::Global,
                Stage::MainWindow => ExecutionContext::MainWindow,
                _ => NativeHost::tile_exec(self.dims.active, [0, 0], phase),
            };
            let _g = self.native.enter(exec);
            self.native.run_stage(stage);
        }
    }
}

impl Game {
    /// Folds the stage time of this tick into the tile metrics plugins read.
    pub(crate) fn native_tile_stats(&self) {
        let tiles = &self.native.server.tiles;
        if !tiles.queried.load(Ordering::Relaxed) {
            return;
        }
        let spent = std::mem::take(&mut *tiles.spent.lock());
        let recount = self.tick.is_multiple_of(20);
        let mut stats = tiles.stats.write();
        // Tiles that did not tick this time are not active.
        stats.retain(|t, _| spent.contains_key(t));
        for (tile, ms) in spent {
            let fresh = !stats.contains_key(&tile);
            let s = stats.entry(tile).or_insert(TileStats {
                tile,
                color: tile.pos.color(),
                last_mspt: ms,
                avg_mspt: ms,
                chunks: 0,
                entities: 0,
                players: 0,
            });
            s.last_mspt = ms;
            s.avg_mspt = s.avg_mspt * 0.95 + ms * 0.05;
            if fresh || recount {
                self.count_tile(s);
            }
        }
    }

    // Counts the loaded chunks, entities and players a tile owns.
    fn count_tile(&self, s: &mut TileStats) {
        let TilePos { x, z } = s.tile.pos;
        let held = self.tile_counts(
            s.tile.world.raw() as u8,
            magnetite_lattice::TilePos { x, z },
        );
        s.chunks = held.chunks;
        s.entities = held.entities;
        s.players = held.players;
    }
}

// Hooks of the entity crate. They run on the thread of the stage that hurts.

fn rec_of(n: &NativeHost, f: &magnetite_entity::HurtFacts) -> crate::native_entity::Rec {
    crate::native_entity::Rec {
        id: f.id,
        uuid: f.uuid,
        kind: f.kind,
        dim: n.here(),
        pos: [f.pos.x, f.pos.y, f.pos.z],
        vel: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        health: Some(f.health),
        max_health: f.health,
        name: None,
        alive: true,
        embryo: false,
    }
}

fn damage_name(src: &magnetite_entity::DamageSource) -> String {
    crate::survival::info::damage_info(src.kind).name
}

pub(crate) fn hurt_damage(
    f: &magnetite_entity::HurtFacts,
    src: &magnetite_entity::DamageSource,
    amount: f32,
) -> Option<f32> {
    let Some(n) = current() else {
        return Some(amount);
    };
    if !n.listens::<EntityDamageEvent>(Band::All) {
        return Some(amount);
    }
    let handle = n.server.mob_handle(rec_of(&n, f));
    let mut amount = amount;
    let fired = n.damage_handle(handle, &damage_name(src), src.attacker, &mut amount);
    (!fired.cancelled).then_some(amount)
}

pub(crate) fn hurt_death(f: &magnetite_entity::HurtFacts, src: &magnetite_entity::DamageSource) {
    let Some(n) = current() else {
        return;
    };
    if !n.listens::<EntityDeathEvent>(Band::All) {
        return;
    }
    let handle = n.server.mob_handle(rec_of(&n, f));
    let kind =
        Key::new("minecraft", damage_name(src)).unwrap_or_else(|_| key("minecraft", "generic"));
    let mut e = EntityDeathEvent::new(handle, kind, src.attacker.and_then(|a| n.entity_handle(a)));
    n.fire(&mut e, Band::All);
}

#[cfg(test)]
#[path = "native_plugins_tests.rs"]
mod tests;
