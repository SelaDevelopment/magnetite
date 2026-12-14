// Packets plugins build with Mojang classes. Java registries must match the Rust ones.

use crate::host::GameHost;
use magnetite_data::packets::play::clientbound as cb;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::SetEntityData;
use magnetite_protocol::{Packet, read_varint};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Host call that sends frames plugins built to one player.
pub(crate) const PACKET_SEND: i32 = 160;

/// Host call that returns the registry generation and, when asked, the registry frames.
pub(crate) const REGISTRY_DATA: i32 = 162;

/// Host call that returns the synched entity data of a player as its packet.
pub(crate) const ENTITY_DATA: i32 = 164;

/// Host call that says packets wait for the Server thread.
pub(crate) const PACKETS_WAIT: i32 = 165;

// Set by the first packet that waits, so servers without such plugins sleep through the idle time.
static WATCHED: AtomicBool = AtomicBool::new(false);
static WAITING: AtomicBool = AtomicBool::new(false);

/// Notes that packets wait for the Server thread.
pub(crate) fn note_waiting() {
    WAITING.store(true, Ordering::Release);
    WATCHED.store(true, Ordering::Relaxed);
}

/// True once a plugin made packets wait for the Server thread.
pub(crate) fn watched() -> bool {
    WATCHED.load(Ordering::Relaxed)
}

/// True when packets wait, at most once per note.
pub(crate) fn take_waiting() -> bool {
    WAITING.swap(false, Ordering::Acquire)
}

/// The most frames one call carries, the vanilla bundle limit and its two delimiters.
const MAX_FRAMES: i32 = 4098;

/// True for a frame Rust lets a plugin send in play, a known clientbound id.
pub(crate) fn sendable(frame: &[u8]) -> bool {
    let mut r = frame;
    match read_varint(&mut r) {
        Ok(id) => (0..cb::COUNT).contains(&id) && id != cb::START_CONFIGURATION,
        Err(_) => false,
    }
}

impl GameHost {
    /// Sends frames to a player. Minus one and nothing sent when a frame is not sendable.
    pub(crate) fn plugin_packet_send(&self, r: &mut WireReader<'_>) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let n = r.int().ok_or(-1)?;
        if !(0..=MAX_FRAMES).contains(&n) {
            return Err(-1);
        }
        let mut out: Vec<Arc<Vec<u8>>> = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let frame = r.bytes().ok_or(-1)?;
            if !sendable(frame) {
                return Err(-1);
            }
            out.push(Arc::new(frame.to_vec()));
        }
        // A player who left gets nothing.
        let Some(player) = self.player(id) else {
            return Ok(());
        };
        match out.len() {
            0 => {}
            1 => player.link.send_raw(out.swap_remove(0)),
            _ => player.link.send_batch(&Arc::from(out)),
        }
        Ok(())
    }

    /// Writes the data a client that starts to see the player gets, live on the main thread.
    pub(crate) fn plugin_entity_data(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let player = self.player(id).ok_or(-1)?;
        let live = crate::world_access::game_mut(|g| {
            let e = g.entities.get(id)?;
            Some(e.meta.values().to_vec())
        });
        let values = live
            .flatten()
            .unwrap_or_else(|| player.meta.lock().as_ref().clone());
        w.bytes(&SetEntityData { id, values }.to_bytes());
        Ok(())
    }

    /// Writes the registry generation, then with sub op one the registry frames and tags.
    pub(crate) fn plugin_registry_data(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let frames = r.int().ok_or(-1)? != 0;
        w.long(magnetite_net::registry_generation() as i64);
        if frames {
            let (registries, tags) = magnetite_net::registry_payloads();
            w.int(registries.len() as i32 + 1);
            for frame in registries.iter() {
                w.bytes(frame);
            }
            w.bytes(tags);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::packets::play::{BundleDelimiter, StartConfiguration, TabList};
    use magnetite_text::Component;

    #[test]
    fn only_play_frames_that_stay_in_play_are_sendable() {
        assert!(sendable(&BundleDelimiter.to_bytes()));
        assert!(sendable(
            &TabList {
                header: Component::text("h"),
                footer: Component::text("f"),
            }
            .to_bytes()
        ));
        assert!(!sendable(&StartConfiguration.to_bytes()));
        assert!(!sendable(&[]));
        assert!(!sendable(&[0x80]));
        let mut past = Vec::new();
        magnetite_protocol::write_varint(&mut past, cb::COUNT);
        assert!(!sendable(&past));
        assert_eq!(cb::COUNT, cb::SHOW_DIALOG + 1);
    }
}

#[cfg(test)]
#[path = "player_channel_jvm_tests.rs"]
mod player_channel_jvm_tests;
