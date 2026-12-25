// Packets gathered for one connection during a tick and sent as one message.

use crate::flight::Ticket;
use magnetite_protocol::{Packet, write_varint};
use std::sync::Arc;

/// Packets for one connection in sending order. Small ones are copied.
#[derive(Default)]
pub struct Burst {
    // Packets as a length in four little endian bytes.
    packed: Vec<u8>,
    // Shared packets with the length of packed bytes that go before each.
    shared: Vec<(usize, Arc<Vec<u8>>)>,
    count: usize,
    pub(crate) ticket: Option<Ticket>,
}

// Shared packets at least this long are kept shared.
const SHARE_FROM: usize = 256;

impl Burst {
    /// An empty burst.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty burst with room for this many packed bytes.
    pub fn with_room(bytes: usize) -> Self {
        Self {
            packed: Vec::with_capacity(bytes),
            ..Self::default()
        }
    }

    /// Bytes of the packets that were copied.
    pub fn packed_len(&self) -> usize {
        self.packed.len()
    }

    /// Packets in the burst.
    pub fn len(&self) -> usize {
        self.count
    }

    /// True when nothing was added.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Adds a typed packet.
    pub fn push<P: Packet>(&mut self, p: &P) {
        let start = self.packed.len();
        self.packed.extend_from_slice(&[0; 4]);
        write_varint(&mut self.packed, P::ID);
        p.encode(&mut self.packed);
        let n = (self.packed.len() - start - 4) as u32;
        self.packed[start..start + 4].copy_from_slice(&n.to_le_bytes());
        self.count += 1;
    }

    /// Adds shared packet bytes.
    pub fn push_shared(&mut self, packet: &Arc<Vec<u8>>) {
        if packet.len() < SHARE_FROM {
            crate::pipe::pack(&mut self.packed, packet);
        } else {
            self.shared.push((self.packed.len(), packet.clone()));
        }
        self.count += 1;
    }

    /// Adds every packet of another burst after the ones already here.
    pub fn append(&mut self, other: &Burst) {
        let base = self.packed.len();
        self.packed.extend_from_slice(&other.packed);
        self.shared
            .extend(other.shared.iter().map(|(at, p)| (base + at, p.clone())));
        self.count += other.count;
    }

    /// The packed bytes when every packet was copied.
    pub fn packed(&self) -> Option<&[u8]> {
        self.shared.is_empty().then_some(&self.packed[..])
    }

    /// Adds packets given as packed bytes of other bursts.
    pub fn push_packed(&mut self, packed: &[u8], count: usize) {
        self.packed.extend_from_slice(packed);
        self.count += count;
    }

    /// Calls f with every packet in order.
    pub fn for_each(&self, mut f: impl FnMut(&[u8], Option<&Arc<Vec<u8>>>)) {
        let mut at = 0;
        for (end, p) in &self.shared {
            for frame in crate::pipe::frames(&self.packed[at..*end]) {
                f(frame, None);
            }
            f(p, Some(p));
            at = *end;
        }
        for frame in crate::pipe::frames(&self.packed[at..]) {
            f(frame, None);
        }
    }

    /// Every packet as its own bytes.
    pub fn to_packets(&self) -> Vec<Arc<Vec<u8>>> {
        let mut out = Vec::with_capacity(self.count);
        self.for_each(|frame, shared| {
            out.push(shared.cloned().unwrap_or_else(|| Arc::new(frame.to_vec())));
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::packets::play::{KeepAlivePlay, SetChunkCacheCenter};

    #[test]
    fn packets_come_out_in_order() {
        let mut b = Burst::new();
        let big = Arc::new(vec![7u8; 3000]);
        let small = Arc::new(vec![1u8, 2, 3]);
        b.push(&KeepAlivePlay { id: 5 });
        b.push_shared(&big);
        b.push_shared(&small);
        b.push(&SetChunkCacheCenter { x: 1, z: -2 });
        b.push_shared(&big);
        assert_eq!(b.len(), 5);
        let want = vec![
            KeepAlivePlay { id: 5 }.to_bytes(),
            big.to_vec(),
            small.to_vec(),
            SetChunkCacheCenter { x: 1, z: -2 }.to_bytes(),
            big.to_vec(),
        ];
        let got: Vec<Vec<u8>> = b.to_packets().iter().map(|p| p.to_vec()).collect();
        assert_eq!(got, want);
        // Appended bursts keep their order after what was there.
        let mut c = Burst::new();
        c.push_shared(&big);
        c.push(&KeepAlivePlay { id: 9 });
        c.append(&b);
        c.push_shared(&small);
        let got: Vec<Vec<u8>> = c.to_packets().iter().map(|p| p.to_vec()).collect();
        let mut all = vec![big.to_vec(), KeepAlivePlay { id: 9 }.to_bytes()];
        all.extend(want.iter().cloned());
        all.push(small.to_vec());
        assert_eq!(got, all);
        assert_eq!(c.len(), 8);
        // Packed bytes of a burst without shared packets carry over whole.
        let mut d = Burst::new();
        d.push(&KeepAlivePlay { id: 1 });
        d.push_shared(&small);
        assert!(b.packed().is_none());
        let mut e = Burst::new();
        e.push_packed(d.packed().expect("all copied"), d.len());
        e.push_packed(d.packed().expect("all copied"), d.len());
        let got: Vec<Vec<u8>> = e.to_packets().iter().map(|p| p.to_vec()).collect();
        let one = vec![KeepAlivePlay { id: 1 }.to_bytes(), small.to_vec()];
        assert_eq!(got, [one.clone(), one].concat());
        // Large packets stay shared and small ones are copied.
        let mut shared = 0;
        b.for_each(|_, s| shared += usize::from(s.is_some_and(|s| Arc::ptr_eq(s, &big))));
        assert_eq!(shared, 2);
        assert_eq!(Arc::strong_count(&small), 1);
    }
}
