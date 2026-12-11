use magnetite_protocol::Packet;
use uuid::Uuid;

/// Packets waiting to be sent by the game, to everyone or to one player.
#[derive(Debug, Default, Clone)]
pub struct Outbox {
    /// Encoded packets for every player.
    pub all: Vec<Vec<u8>>,
    /// Encoded packets for single players by UUID.
    pub to: Vec<(Uuid, Vec<u8>)>,
}

impl Outbox {
    /// Queues a packet for every player.
    pub fn broadcast<P: Packet>(&mut self, p: &P) {
        self.all.push(p.to_bytes());
    }

    /// Queues a packet for one player.
    pub fn send<P: Packet>(&mut self, who: Uuid, p: &P) {
        self.to.push((who, p.to_bytes()));
    }

    /// Whether nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.to.is_empty()
    }

    /// Moves everything out of another outbox into this one.
    pub fn absorb(&mut self, other: &mut Outbox) {
        self.all.append(&mut other.all);
        self.to.append(&mut other.to);
    }
}
