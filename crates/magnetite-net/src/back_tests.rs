// Checks of players who go back to configuration and join again.

use super::tests::{Pass, configure_halves, listen, listen_compressed, next_join};
use super::*;
use crate::configure::ConnectionHook;
use magnetite_data::packets::configuration::clientbound as ccb;
use magnetite_data::packets::play::{clientbound as pcb, serverbound as psb};
use magnetite_protocol::packets::ServerLinkEntry;
use magnetite_protocol::packets::config::FinishConfigurationIn;
use std::sync::atomic::AtomicUsize;

const HOME: Place = Place {
    world: 1,
    pos: [1.0, 70.0, 2.0],
    turn: [90.0, 0.0],
};

// A plugin that greets players who came back and lets them go.
struct Porter {
    net: std::sync::Weak<Net>,
    came: AtomicUsize,
}

impl ConnectionHook for Porter {
    fn reads_handshakes(&self) -> bool {
        false
    }

    fn handshake(&self, _: &Shake) -> Option<Result<Shaken, Component>> {
        None
    }

    fn begin(&self, connection: &Configuring) {
        let net = self.net.upgrade().unwrap();
        // A first configuration ignores this order.
        assert!(net.order(connection.caller.id, Order::Return));
    }

    fn links(&self, _: &Configuring, links: Vec<ServerLinkEntry>) -> Vec<ServerLinkEntry> {
        links
    }

    fn conduct(&self, _: &Configuring, text: Option<String>) -> Option<String> {
        text
    }

    fn holds(&self) -> bool {
        false
    }

    fn hold(&self, _: &Configuring) -> Option<Place> {
        None
    }

    fn came_back(&self, connection: &Configuring) {
        assert_eq!(connection.caller.profile.name, "Tester");
        assert_eq!(connection.info.language, "he_il");
        self.came.fetch_add(1, Ordering::Relaxed);
        let hello = CustomPayloadOut {
            channel: "shop:hello".into(),
            data: vec![1],
        };
        let net = self.net.upgrade().unwrap();
        assert!(net.order(connection.caller.id, Order::Send(hello.to_bytes())));
        assert!(net.order(connection.caller.id, Order::Return));
        assert!(net.order(connection.caller.id, Order::Return));
    }

    fn places(&self) -> bool {
        true
    }

    fn place(&self, _: &Configuring) -> Option<Place> {
        Some(HOME)
    }

    fn answer(&self, _: i32, _: Answer) {}
}

async fn push(w: &mut Writer, id: i32) {
    w.push_raw(&[id as u8]);
    w.flush().await.unwrap();
}

#[tokio::test]
async fn players_go_back_to_configuration_and_join_again() {
    for hooked in [false, true] {
        let (net, addr) = listen_compressed(Some(8)).await;
        let porter = Arc::new(Porter {
            net: Arc::downgrade(&net),
            came: AtomicUsize::new(0),
        });
        net.set_connection_hook(porter.clone());
        if hooked {
            net.set_pipelines(Arc::new(Pass));
        }
        let (seen, mut r, mut w) = configure_halves(addr, "he_il", &[]).await;
        assert!(seen.finished, "hooked {hooked} {seen:?}");
        let first = next_join(&net).await;
        assert_eq!(first.place, None);
        for round in 1..=2 {
            let link = match round {
                1 => first.link.clone(),
                _ => next_join(&net).await.link,
            };
            link.send_raw(Arc::new(vec![50, round]));
            assert_eq!(r.next().await.unwrap(), (50, vec![round]));
            assert!(link.reconfigure(|| {}));
            assert!(!link.reconfigure(|| {}));
            assert!(link.is_closed());
            // Nothing follows the switch.
            link.send_raw(Arc::new(vec![50, 9]));
            assert_eq!(r.next().await.unwrap(), (pcb::START_CONFIGURATION, vec![]));
            push(&mut w, psb::CLIENT_TICK_END).await;
            push(&mut w, psb::CONFIGURATION_ACKNOWLEDGED).await;
            tokio::time::sleep(Duration::from_millis(30)).await;
            let before = usize::from(round) - 1;
            assert_eq!(porter.came.load(Ordering::Relaxed), before, "still playing");
            link.let_go();
            assert_eq!(r.next().await.unwrap().0, ccb::CUSTOM_PAYLOAD);
            assert_eq!(r.next().await.unwrap().0, ccb::FINISH_CONFIGURATION);
            w.send(&FinishConfigurationIn).await.unwrap();
        }
        let last = next_join(&net).await;
        assert_eq!(last.place, Some(HOME));
        assert_eq!(last.info.language, "he_il");
        assert_eq!(last.link.profile.name, "Tester");
        assert_eq!(last.link.pipe_id() != 0, hooked);
        assert!(net.joins.is_empty() && net.lost.is_empty());
    }
}

#[tokio::test]
async fn a_player_who_drops_out_on_the_way_back_counts_as_lost() {
    let (net, addr) = listen().await;
    let (_, mut r, w) = configure_halves(addr, "he_il", &[]).await;
    let link = next_join(&net).await.link;
    assert!(link.reconfigure(|| {}));
    assert_eq!(r.next().await.unwrap().0, pcb::START_CONFIGURATION);
    link.let_go();
    drop((r, w));
    for _ in 0..500 {
        if let Some(caller) = net.lost.pop() {
            assert_eq!(caller.profile.name, "Tester");
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody was lost");
}

#[tokio::test]
async fn clients_cannot_leave_the_game_on_their_own() {
    let (net, addr) = listen().await;
    let (_, mut r, mut w) = configure_halves(addr, "he_il", &[]).await;
    let link = next_join(&net).await.link;
    push(&mut w, psb::CONFIGURATION_ACKNOWLEDGED).await;
    assert_eq!(r.next().await.unwrap().0, pcb::DISCONNECT);
    assert!(link.is_closed() && !link.is_leaving());
}
