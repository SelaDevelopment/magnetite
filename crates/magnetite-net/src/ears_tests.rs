// Packet listeners on the network threads over a real connection.

use super::tests::{configure_halves, listen, next_join};
use super::*;
use crate::TapVerdict;
use magnetite_data::packets::play::serverbound as sb;
use std::sync::atomic::AtomicUsize;

const DROPPED: i32 = 50;
const SWAPPED: i32 = 51;
const OTHER: i32 = 52;

// Drops one packet of each direction and swaps another one.
#[derive(Default)]
struct Rules {
    asked: AtomicUsize,
}

impl PacketTap for Rules {
    fn active(&self, _: bool) -> bool {
        true
    }

    fn wants(&self, outbound: bool, id: i32) -> bool {
        if outbound {
            id == DROPPED || id == SWAPPED
        } else {
            id == sb::ATTACK
        }
    }

    fn inbound(&self, _: &Link, _: i32, _: &[u8]) -> TapVerdict {
        self.asked.fetch_add(1, Ordering::Relaxed);
        TapVerdict::Cancel
    }

    fn outbound(&self, _: &Link, id: i32, body: &[u8]) -> TapVerdict {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if id == DROPPED {
            return TapVerdict::Cancel;
        }
        TapVerdict::Replace(vec![OTHER as u8, body[0] + 1])
    }
}

fn packet(id: i32, body: u8) -> Arc<Vec<u8>> {
    Arc::new(vec![id as u8, body])
}

#[tokio::test]
async fn listeners_drop_and_swap_only_the_packets_they_want() {
    let (net, addr) = listen().await;
    let rules = Arc::new(Rules::default());
    net.set_packet_ears(rules.clone());
    let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let link = next_join(&net).await.link;

    link.send_raw(packet(DROPPED, 1));
    link.send_raw(packet(SWAPPED, 2));
    link.send_raw(packet(OTHER, 7));
    assert_eq!(r.next().await.unwrap(), (OTHER, vec![3]));
    assert_eq!(r.next().await.unwrap(), (OTHER, vec![7]));
    assert_eq!(rules.asked.load(Ordering::Relaxed), 2);

    // A batch keeps its order.
    let batch: Arc<[Arc<Vec<u8>>]> = [
        packet(OTHER, 1),
        packet(DROPPED, 2),
        packet(SWAPPED, 3),
        packet(OTHER, 5),
    ]
    .into();
    link.send_batch(&batch);
    for body in [1, 4, 5] {
        assert_eq!(r.next().await.unwrap(), (OTHER, vec![body]));
    }

    // Packets of a plugin skip the listeners.
    link.send_unheard(packet(DROPPED, 9));
    assert_eq!(r.next().await.unwrap(), (DROPPED, vec![9]));
    assert_eq!(rules.asked.load(Ordering::Relaxed), 4);

    // The client attacks and ends its tick. Only the end arrives.
    w.push_raw(&[sb::ATTACK as u8, 0]);
    w.push_raw(&[sb::CLIENT_TICK_END as u8]);
    w.flush().await.unwrap();
    for _ in 0..500 {
        if let Some(p) = link.inbound.pop() {
            assert!(matches!(p, play::Inbound::ClientTickEnd));
            assert_eq!(rules.asked.load(Ordering::Relaxed), 5);
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the tick end never arrived");
}
