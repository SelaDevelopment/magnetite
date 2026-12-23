// Packet listeners of the Java API. Only packets somebody listens for reach Java.

use crate::host::GameHost;
use magnetite_jvm::Bridge;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::{Link, PacketTap, TapVerdict};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Host call of the packet service.
pub(crate) const PACKET_SERVICE: i32 = 169;

/// Event kind of a packet somebody listens for.
const PACKET: u16 = 350;

/// Sub operations of the packet service call.
pub(crate) mod sub {
    /// The names of all packets by state, direction and id.
    pub const NAMES: i32 = 0;
    /// Sets the packets of one direction that listeners want.
    pub const WANT: i32 = 1;
    /// Sends one packet past the listeners.
    pub const SEND: i32 = 2;
}

// What listeners answer.
const CANCEL: u8 = 1;
const REPLACE: u8 = 2;

const WORDS: usize = 4;

/// The play packets listeners want as one bit each for both directions.
#[derive(Default)]
pub(crate) struct Wanted([[AtomicU64; WORDS]; 2]);

impl Wanted {
    fn any(&self, outbound: bool) -> bool {
        self.0[usize::from(outbound)]
            .iter()
            .any(|w| w.load(Ordering::Relaxed) != 0)
    }

    fn has(&self, outbound: bool, id: i32) -> bool {
        usize::try_from(id).is_ok_and(|id| {
            self.0[usize::from(outbound)]
                .get(id / 64)
                .is_some_and(|w| w.load(Ordering::Relaxed) >> (id % 64) & 1 == 1)
        })
    }

    fn set(&self, outbound: bool, ids: &[usize]) {
        let mut words = [0u64; WORDS];
        for id in ids {
            words[id / 64] |= 1 << (id % 64);
        }
        for (to, from) in self.0[usize::from(outbound)].iter().zip(words) {
            to.store(from, Ordering::Relaxed);
        }
    }
}

/// Hands packets to the Java listeners.
struct JavaEars {
    bridge: Bridge,
    wanted: Arc<Wanted>,
}

fn verdict(answer: &[u8]) -> TapVerdict {
    match answer.split_first() {
        Some((&CANCEL, _)) => TapVerdict::Cancel,
        Some((&REPLACE, packet)) => TapVerdict::Replace(packet.to_vec()),
        _ => TapVerdict::Pass,
    }
}

impl JavaEars {
    fn ask(&self, link: &Link, outbound: bool, id: i32, body: &[u8]) -> TapVerdict {
        let mut w = WireWriter::new();
        w.int(link.entity_id())
            .long(i64::from(link.connection))
            .int(i32::from(outbound))
            .int(id)
            .bytes(&crate::pipelines::address(link.addr))
            .bytes(body);
        let answer = self.bridge.event(PACKET, &w.finish());
        verdict(&answer.unwrap_or_default())
    }
}

impl PacketTap for JavaEars {
    fn active(&self, outbound: bool) -> bool {
        self.wanted.any(outbound)
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        self.wanted.has(outbound, id)
    }

    fn inbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.ask(link, false, id, body)
    }

    fn outbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.ask(link, true, id, body)
    }
}

/// Lets Java listeners hear packets once the bridge runs.
pub(crate) fn install(net: &magnetite_net::Net, bridge: Bridge, wanted: Arc<Wanted>) {
    net.set_packet_ears(Arc::new(JavaEars { bridge, wanted }));
}

impl GameHost {
    /// Answers the packet service call.
    pub(crate) fn packet_service(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::NAMES => {
                let all = magnetite_data::packets::ALL;
                w.int(all.len() as i32);
                for (state, direction, names) in all {
                    w.str(state).str(direction).int(names.len() as i32);
                    for name in *names {
                        w.str(name);
                    }
                }
            }
            sub::WANT => {
                let outbound = r.int().ok_or(-1)? != 0;
                let mut ids = Vec::new();
                for _ in 0..r.int().ok_or(-1)? {
                    let id = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                    if id >= WORDS * 64 {
                        return Err(-1);
                    }
                    ids.push(id);
                }
                self.ears.set(outbound, &ids);
            }
            sub::SEND => {
                let player = r.int().ok_or(-1)?;
                let frame = r.bytes().ok_or(-1)?;
                if !crate::plugin_packets::sendable(frame) {
                    return Err(-1);
                }
                if let Some(p) = self.player(player) {
                    p.link.send_unheard(Arc::new(frame.to_vec()));
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wanted_packets_are_heard() {
        let wanted = Wanted::default();
        assert!(!wanted.any(true) && !wanted.any(false));
        wanted.set(true, &[3, 64, 200]);
        assert!(wanted.any(true) && !wanted.any(false));
        for id in [3, 64, 200] {
            assert!(wanted.has(true, id) && !wanted.has(false, id));
        }
        for id in [-1, 0, 2, 65, 256, i32::MAX] {
            assert!(!wanted.has(true, id), "{id}");
        }
        wanted.set(true, &[]);
        assert!(!wanted.any(true));
    }

    #[test]
    fn answers_become_verdicts() {
        assert!(matches!(verdict(&[]), TapVerdict::Pass));
        assert!(matches!(verdict(&[CANCEL]), TapVerdict::Cancel));
        let TapVerdict::Replace(packet) = verdict(&[REPLACE, 7, 1, 2]) else {
            panic!("a replacement");
        };
        assert_eq!(packet, [7, 1, 2]);
    }

    #[test]
    fn every_packet_has_a_bit() {
        for (state, direction, names) in magnetite_data::packets::ALL {
            assert!(names.len() <= WORDS * 64);
            for (id, name) in names.iter().enumerate() {
                let known = magnetite_data::packets::id_of(state, direction, name);
                assert_eq!(known, Some(id as i32));
            }
        }
    }
}
