// Compressed frames of packets that many connections send, made once per packet.

use magnetite_protocol::frame::encode_frame;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

struct Entry {
    // The packet the frame belongs to, alive while anyone still sends it.
    raw: Weak<Vec<u8>>,
    frame: Arc<OnceLock<Vec<u8>>>,
}

#[derive(Default)]
struct Cache {
    map: HashMap<(usize, usize), Entry>,
    added: usize,
    // Raw size of the cached packets, an upper bound of the frames kept.
    bytes: usize,
}

// Frames kept at most, by raw packet size, so the cache never holds much memory.
const LIMIT: usize = 64 << 20;

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// Appends the compressed frame of a packet, compressing once while shared with other connections.
pub(crate) fn push_frame(packet: &Arc<Vec<u8>>, threshold: usize, shared: bool, out: &mut Vec<u8>) {
    // Packets below the threshold or held by one sender gain nothing from the cache.
    if packet.len() < threshold || (!shared && Arc::strong_count(packet) < 2) {
        encode_frame(packet, Some(threshold), out);
        return;
    }
    let key = (Arc::as_ptr(packet) as usize, threshold);
    let frame = {
        let mut c = cache().lock();
        let live = c
            .map
            .get(&key)
            .filter(|e| e.raw.upgrade().is_some_and(|r| Arc::ptr_eq(&r, packet)))
            .map(|e| e.frame.clone());
        match live {
            Some(f) => f,
            None => {
                let f = Arc::new(OnceLock::new());
                c.map.insert(
                    key,
                    Entry {
                        raw: Arc::downgrade(packet),
                        frame: f.clone(),
                    },
                );
                c.added += 1;
                c.bytes += packet.len();
                // Frames of packets nobody holds any more go now and then, all of them past the limit.
                if c.added >= 1024 || c.bytes > LIMIT {
                    c.added = 0;
                    c.map.retain(|_, e| e.raw.strong_count() > 0);
                    c.bytes = c
                        .map
                        .values()
                        .filter_map(|e| e.raw.upgrade())
                        .map(|r| r.len())
                        .sum();
                    if c.bytes > LIMIT {
                        c.map.clear();
                        c.bytes = 0;
                    }
                }
                f
            }
        }
    };
    // Other connections wait for the one compressing instead of doing it again.
    let bytes = frame.get_or_init(|| {
        let mut v = Vec::new();
        encode_frame(packet, Some(threshold), &mut v);
        v
    });
    out.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_frames_match_direct_encoding() {
        let packet = Arc::new((0..5000u32).map(|i| (i % 7) as u8).collect::<Vec<u8>>());
        let other = packet.clone();
        let mut direct = Vec::new();
        encode_frame(&packet, Some(256), &mut direct);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        push_frame(&packet, 256, false, &mut a);
        push_frame(&other, 256, false, &mut b);
        assert_eq!(a, direct);
        assert_eq!(b, direct);
        // A new packet at a reused address is not mistaken for the old one.
        drop((packet, other));
        let fresh = Arc::new(vec![9u8; 4000]);
        let keep = fresh.clone();
        let mut c = Vec::new();
        push_frame(&fresh, 256, false, &mut c);
        let mut want = Vec::new();
        encode_frame(&keep, Some(256), &mut want);
        assert_eq!(c, want);
        // A packet only a shared batch holds still goes through the cache.
        let lone = Arc::new(vec![3u8; 3000]);
        let (mut d, mut e) = (Vec::new(), Vec::new());
        push_frame(&lone, 256, true, &mut d);
        push_frame(&lone, 256, true, &mut e);
        let mut want = Vec::new();
        encode_frame(&lone, Some(256), &mut want);
        assert_eq!((d, e), (want.clone(), want));
    }
}
