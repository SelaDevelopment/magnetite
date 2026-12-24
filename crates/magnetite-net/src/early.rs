// Packet listeners of connections that are not in the game yet.

use crate::conn::{Reader, Writer, split_id};
use crate::{Net, PacketTap, TapVerdict};
use magnetite_protocol::State;
use magnetite_protocol::read_varint;
use std::net::SocketAddr;
use std::sync::Arc;

/// Where a packet comes from before its player is in the game.
#[derive(Clone, Copy, Debug)]
pub struct Early {
    /// The number of the connection.
    pub connection: i32,
    /// The address of the client.
    pub addr: SocketAddr,
    /// The state the packets belong to.
    pub state: State,
}

/// The listeners of one side of a connection.
#[derive(Clone)]
pub(crate) struct Ears {
    tap: Arc<dyn PacketTap>,
    from: Early,
}

impl Ears {
    // What listeners make of a packet somebody wants.
    fn hear(&self, outbound: bool, id: i32, body: &[u8]) -> Option<TapVerdict> {
        self.wants(outbound, id)
            .then(|| self.tap.early(&self.from, outbound, id, body))
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        self.tap.wants_early(self.from.state, outbound, id)
    }
}

/// Lets listeners hear the packets of one state from now on.
pub(crate) fn listen(net: &Net, r: &mut Reader, w: &mut Writer, from: Early) {
    let ears = net.ears.get().map(|tap| Ears {
        tap: tap.clone(),
        from,
    });
    r.ears.clone_from(&ears);
    w.ears = ears;
}

/// Ends the listening once the player enters the game.
pub(crate) fn finish(r: &mut Reader, w: &mut Writer) {
    r.ears = None;
    w.ears = None;
}

impl Reader {
    /// What listeners leave of a packet.
    pub(crate) fn heard(&self, id: i32, body: Vec<u8>) -> Option<(i32, Vec<u8>)> {
        let ears = self.ears.as_ref();
        match ears.and_then(|e| e.hear(false, id, &body)) {
            None | Some(TapVerdict::Pass) => Some((id, body)),
            Some(TapVerdict::Cancel) => None,
            Some(TapVerdict::Replace(b)) => Some(split_id(b).unwrap_or((id, body))),
        }
    }
}

impl Writer {
    /// What listeners make of a packet somebody wants.
    pub(crate) fn heard(&self, packet: &[u8]) -> Option<TapVerdict> {
        let ears = self.ears.as_ref()?;
        let mut body = packet;
        let id = read_varint(&mut body).ok()?;
        ears.hear(true, id, body)
    }

    /// True when a listener wants a packet.
    pub(crate) fn is_wanted(&self, mut packet: &[u8]) -> bool {
        let ears = self.ears.as_ref();
        ears.is_some_and(|e| read_varint(&mut packet).is_ok_and(|id| e.wants(true, id)))
    }
}
