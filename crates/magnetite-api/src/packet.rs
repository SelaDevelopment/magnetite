use std::fmt;

use crate::entity::PlayerHandle;
use crate::error::{Ran, Result};
use crate::event::ListenerRegistration;
use crate::guard::{Held, guard};
use crate::key::Key;
use crate::plugin::PluginId;

/// Direction of a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PacketDirection {
    /// Client to server.
    Serverbound,
    /// Server to client.
    Clientbound,
}

/// Protocol state of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    /// The first packet.
    Handshake,
    /// Server list ping.
    Status,
    /// Login and encryption.
    Login,
    /// Registries, known packs and features.
    Configuration,
    /// In game.
    Play,
}

/// Runtime id of a network connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(u64);

impl ConnectionId {
    /// Wraps a raw id. Used by the server.
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw id.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "connection {}", self.0)
    }
}

/// A packet id with its payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPacket {
    /// Packet id in the current state and direction.
    pub id: i32,
    /// Encoded fields.
    pub payload: Vec<u8>,
}

impl RawPacket {
    /// Creates a packet.
    pub fn new(id: i32, payload: Vec<u8>) -> Self {
        Self { id, payload }
    }
}

/// Which play packets a listener receives. Unmatched packets never reach the plugin.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PacketFilter {
    direction: Option<PacketDirection>,
    state: Option<ConnectionState>,
    ids: Option<Vec<i32>>,
}

impl PacketFilter {
    /// Every packet.
    pub fn all() -> Self {
        Self::default()
    }

    /// Serverbound packets in one state.
    pub fn serverbound(state: ConnectionState) -> Self {
        Self {
            direction: Some(PacketDirection::Serverbound),
            state: Some(state),
            ids: None,
        }
    }

    /// Clientbound packets in one state.
    pub fn clientbound(state: ConnectionState) -> Self {
        Self {
            direction: Some(PacketDirection::Clientbound),
            state: Some(state),
            ids: None,
        }
    }

    /// Restricts to the given packet ids.
    pub fn ids(mut self, ids: impl IntoIterator<Item = i32>) -> Self {
        self.ids = Some(ids.into_iter().collect());
        self
    }

    /// The state the filter asks for.
    pub fn state(&self) -> Option<ConnectionState> {
        self.state
    }

    /// True if the filter lets packets of a direction through.
    pub fn hears(&self, direction: PacketDirection) -> bool {
        self.direction.is_none_or(|d| d == direction)
    }

    /// True if a packet passes the filter.
    pub fn matches(&self, direction: PacketDirection, state: ConnectionState, id: i32) -> bool {
        self.direction.is_none_or(|d| d == direction)
            && self.state.is_none_or(|s| s == state)
            && self.ids.as_ref().is_none_or(|ids| ids.contains(&id))
    }
}

/// A packet seen by a listener.
pub struct PacketEvent<'a> {
    connection: ConnectionId,
    player: Option<&'a PlayerHandle>,
    direction: PacketDirection,
    state: ConnectionState,
    id: i32,
    payload: &'a [u8],
    cancelled: bool,
    replacement: Option<RawPacket>,
}

impl<'a> PacketEvent<'a> {
    /// Creates an event. Used by the server.
    pub fn new(
        connection: ConnectionId,
        player: Option<&'a PlayerHandle>,
        direction: PacketDirection,
        state: ConnectionState,
        id: i32,
        payload: &'a [u8],
    ) -> Self {
        Self {
            connection,
            player,
            direction,
            state,
            id,
            payload,
            cancelled: false,
            replacement: None,
        }
    }

    /// The connection.
    pub fn connection(&self) -> ConnectionId {
        self.connection
    }

    /// The player.
    pub fn player(&self) -> Option<&'a PlayerHandle> {
        self.player
    }

    /// Whether the packet goes to the client or to the server.
    pub fn direction(&self) -> PacketDirection {
        self.direction
    }

    /// Protocol state.
    pub fn state(&self) -> ConnectionState {
        self.state
    }

    /// Packet id.
    pub fn id(&self) -> i32 {
        self.id
    }

    /// Encoded fields after the id.
    pub fn payload(&self) -> &'a [u8] {
        self.payload
    }

    /// Drops the packet.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// Sets or clears the cancelled flag.
    pub fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }

    /// True if the packet will be dropped.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Sends a different packet in place of this one.
    pub fn replace(&mut self, packet: RawPacket) {
        self.replacement = Some(packet);
    }

    /// The replacement.
    pub fn replacement(&self) -> Option<&RawPacket> {
        self.replacement.as_ref()
    }

    /// Takes the replacement. Used by the server.
    pub fn take_replacement(&mut self) -> Option<RawPacket> {
        self.replacement.take()
    }
}

impl fmt::Debug for PacketEvent<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PacketEvent")
            .field("connection", &self.connection)
            .field("direction", &self.direction)
            .field("state", &self.state)
            .field("id", &self.id)
            .field("len", &self.payload.len())
            .field("cancelled", &self.cancelled)
            .finish()
    }
}

/// Receives raw packets on the thread that reads or sends them. Must not block.
pub trait PacketListener: Send + Sync {
    /// Called for each matching packet.
    fn on_packet(&self, event: &mut PacketEvent<'_>);
}

impl<F> PacketListener for F
where
    F: Fn(&mut PacketEvent<'_>) + Send + Sync,
{
    fn on_packet(&self, event: &mut PacketEvent<'_>) {
        self(event)
    }
}

/// A packet listener as the server holds it.
pub struct PacketHandler(Box<dyn Fn(&mut PacketEvent<'_>) -> Ran + Send + Sync>);

impl PacketHandler {
    /// Wraps a listener.
    pub fn new(listener: impl PacketListener + 'static) -> Self {
        let listener = Held::new(listener);
        Self(Box::new(move |event| {
            guard(|| listener.get().on_packet(event))
        }))
    }

    /// Runs the listener. Used by the server.
    pub fn run(&self, event: &mut PacketEvent<'_>) -> Ran {
        self.0(event)
    }
}

impl fmt::Debug for PacketHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PacketHandler")
    }
}

/// Packet hooks. Implemented by the server.
pub trait PacketHooks: Send + Sync {
    /// Adds a listener for play packets. Fails for filters of another state.
    fn register(
        &self,
        plugin: PluginId,
        filter: PacketFilter,
        listener: PacketHandler,
    ) -> Result<ListenerRegistration>;

    /// Looks up a packet id by its protocol name in the generated packet report.
    fn packet_id(
        &self,
        state: ConnectionState,
        direction: PacketDirection,
        name: &Key,
    ) -> Option<i32>;

    /// Sends a raw clientbound packet on a connection.
    fn send(&self, connection: ConnectionId, packet: RawPacket) -> Result<()>;
}

/// Reads a protocol VarInt. Returns the value and the number of bytes used.
pub fn read_varint(bytes: &[u8]) -> Option<(i32, usize)> {
    let mut value: u32 = 0;
    for (i, byte) in bytes.iter().take(5).enumerate() {
        value |= u32::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value as i32, i + 1));
        }
    }
    None
}

/// Appends a protocol VarInt.
pub fn write_varint(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        if v & !0x7F == 0 {
            out.push(v as u8);
            return;
        }
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_round_trips() {
        for v in [
            0,
            1,
            127,
            128,
            255,
            25565,
            2_097_151,
            i32::MAX,
            -1,
            i32::MIN,
        ] {
            let mut buf = Vec::new();
            write_varint(&mut buf, v);
            assert_eq!(read_varint(&buf), Some((v, buf.len())));
        }
        let mut buf = Vec::new();
        write_varint(&mut buf, 300);
        assert_eq!(buf, [0xAC, 0x02]);
        assert_eq!(read_varint(&[0x80, 0x80]), None);
        assert_eq!(read_varint(&[0xFF; 6]), None);
    }

    #[test]
    fn filter_matching() {
        let f = PacketFilter::serverbound(ConnectionState::Play).ids([5, 6]);
        assert!(f.matches(PacketDirection::Serverbound, ConnectionState::Play, 5));
        assert!(!f.matches(PacketDirection::Clientbound, ConnectionState::Play, 5));
        assert!(!f.matches(PacketDirection::Serverbound, ConnectionState::Play, 7));
        assert!(PacketFilter::all().matches(
            PacketDirection::Clientbound,
            ConnectionState::Login,
            0
        ));
    }

    #[test]
    fn closures_are_listeners() {
        let listener = |e: &mut PacketEvent<'_>| {
            if e.id() == 1 {
                e.cancel();
            }
        };
        let mut event = PacketEvent::new(
            ConnectionId::from_raw(1),
            None,
            PacketDirection::Serverbound,
            ConnectionState::Play,
            1,
            &[],
        );
        listener.on_packet(&mut event);
        assert!(event.is_cancelled());
    }

    #[test]
    fn a_panic_of_a_listener_is_handed_to_the_server() {
        let handler = PacketHandler::new(|e: &mut PacketEvent<'_>| {
            e.cancel();
            panic!("packet {}", e.id());
        });
        let (id, state) = (ConnectionId::from_raw(1), ConnectionState::Play);
        let direction = PacketDirection::Clientbound;
        let mut event = PacketEvent::new(id, None, direction, state, 4, &[]);
        assert_eq!(
            handler.run(&mut event),
            Err(crate::Panicked("packet 4".into()))
        );
        assert!(event.is_cancelled());
    }
}
