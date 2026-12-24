// Packet listeners of the Java API. Only packets somebody listens for reach Java.

use crate::host::GameHost;
use magnetite_jvm::Bridge;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::{Early, Link, PacketTap, TapVerdict};
use magnetite_protocol::State;
use std::net::SocketAddr;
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
    /// Sets the packets of one state and direction that listeners want.
    pub const WANT: i32 = 1;
    /// Sends one packet past the listeners.
    pub const SEND: i32 = 2;
}

// What listeners answer.
const CANCEL: u8 = 1;
const REPLACE: u8 = 2;

const WORDS: usize = 4;
const STATES: usize = 5;

/// The packets listeners want as one bit each by state and direction.
#[derive(Default)]
pub(crate) struct Wanted([[[AtomicU64; WORDS]; 2]; STATES]);

impl Wanted {
    fn of(&self, state: State, outbound: bool) -> &[AtomicU64; WORDS] {
        &self.0[state as usize][usize::from(outbound)]
    }

    fn any(&self, state: State, outbound: bool) -> bool {
        let words = self.of(state, outbound);
        words.iter().any(|w| w.load(Ordering::Relaxed) != 0)
    }

    fn has(&self, state: State, outbound: bool, id: i32) -> bool {
        usize::try_from(id).is_ok_and(|id| {
            let word = self.of(state, outbound).get(id / 64);
            word.is_some_and(|w| w.load(Ordering::Relaxed) >> (id % 64) & 1 == 1)
        })
    }

    fn set(&self, state: usize, outbound: bool, ids: &[usize]) {
        let mut words = [0u64; WORDS];
        for id in ids {
            words[id / 64] |= 1 << (id % 64);
        }
        for (to, from) in self.0[state][usize::from(outbound)].iter().zip(words) {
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

/// Who a packet belongs to.
struct Whose {
    entity: i32,
    connection: i32,
    addr: SocketAddr,
    state: State,
}

impl JavaEars {
    fn ask(&self, whose: &Whose, outbound: bool, id: i32, body: &[u8]) -> TapVerdict {
        let mut w = WireWriter::new();
        w.int(whose.entity)
            .long(i64::from(whose.connection))
            .int(whose.state as i32)
            .int(i32::from(outbound))
            .int(id)
            .bytes(&crate::pipelines::address(whose.addr))
            .bytes(body);
        let answer = self.bridge.event(PACKET, &w.finish());
        verdict(&answer.unwrap_or_default())
    }
}

fn player(link: &Link) -> Whose {
    Whose {
        entity: link.entity_id(),
        connection: link.connection,
        addr: link.addr,
        state: State::Play,
    }
}

impl PacketTap for JavaEars {
    fn active(&self, outbound: bool) -> bool {
        self.wanted.any(State::Play, outbound)
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        self.wanted.has(State::Play, outbound, id)
    }

    fn inbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.ask(&player(link), false, id, body)
    }

    fn outbound(&self, link: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.ask(&player(link), true, id, body)
    }

    fn wants_early(&self, state: State, outbound: bool, id: i32) -> bool {
        self.wanted.has(state, outbound, id)
    }

    fn early(&self, from: &Early, outbound: bool, id: i32, body: &[u8]) -> TapVerdict {
        let whose = Whose {
            entity: -1,
            connection: from.connection,
            addr: from.addr,
            state: from.state,
        };
        self.ask(&whose, outbound, id, body)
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
                let state = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                if state >= STATES {
                    return Err(-1);
                }
                let outbound = r.int().ok_or(-1)? != 0;
                let mut ids = Vec::new();
                for _ in 0..r.int().ok_or(-1)? {
                    let id = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                    if id >= WORDS * 64 {
                        return Err(-1);
                    }
                    ids.push(id);
                }
                self.ears.set(state, outbound, &ids);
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
        let (play, login) = (State::Play, State::Login);
        assert!(!wanted.any(play, true) && !wanted.any(play, false));
        wanted.set(play as usize, true, &[3, 64, 200]);
        assert!(wanted.any(play, true) && !wanted.any(play, false));
        assert!(!wanted.any(login, true));
        for id in [3, 64, 200] {
            assert!(wanted.has(play, true, id) && !wanted.has(play, false, id));
            assert!(!wanted.has(login, true, id));
        }
        for id in [-1, 0, 2, 65, 256, i32::MAX] {
            assert!(!wanted.has(play, true, id), "{id}");
        }
        wanted.set(play as usize, true, &[]);
        assert!(!wanted.any(play, true));
    }

    #[test]
    fn states_have_the_numbers_java_uses() {
        let order = [
            State::Handshake,
            State::Status,
            State::Login,
            State::Configuration,
            State::Play,
        ];
        assert_eq!(order.map(|s| s as usize), [0, 1, 2, 3, 4]);
        assert_eq!(order.len(), STATES);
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
