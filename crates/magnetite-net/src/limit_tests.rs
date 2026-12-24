// Checks of the limits for connections whose player has not joined.

use super::tests::{configure_halves, listen_with, next_join};
use super::*;
use crate::Limits;
use magnetite_protocol::packets::handshake::Intention;
use tokio::io::AsyncWriteExt;

const PAUSE: Duration = Duration::from_secs(3600);

async fn listen(limits: Limits, haproxy: bool) -> (Arc<Net>, SocketAddr) {
    listen_with(|config| {
        config.limits = limits;
        config.proxy.haproxy = haproxy;
    })
    .await
}

fn one_per_address() -> Limits {
    Limits {
        waiting_per_address: 1,
        ..Limits::default()
    }
}

async fn waiting(net: &Net, want: usize) {
    for _ in 0..500 {
        if net.entrance.waiting() == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{} connections wait and not {want}", net.entrance.waiting());
}

// True when the server closes the connection at once.
async fn is_closed(stream: &mut TcpStream) -> bool {
    let read = timeout(Duration::from_secs(5), stream.read_u8()).await;
    read.is_ok_and(|r| r.is_err())
}

#[tokio::test]
async fn only_connections_without_a_player_count() {
    let (net, addr) = listen(one_per_address(), false).await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let _player = next_join(&net).await;
    waiting(&net, 0).await;
    let first = TcpStream::connect(addr).await.unwrap();
    waiting(&net, 1).await;
    let mut second = TcpStream::connect(addr).await.unwrap();
    assert!(is_closed(&mut second).await);
    drop(first);
    waiting(&net, 0).await;
    let (seen, _r, _w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished, "the place is free again");
}

#[tokio::test]
async fn a_thousand_clients_of_this_computer_may_wait_when_the_limit_allows_it() {
    let limits = Limits {
        waiting: 1024,
        waiting_per_address: 1000,
        login_pause: PAUSE,
    };
    let (net, addr) = listen(limits, false).await;
    let mut clients = Vec::new();
    for _ in 0..1000 {
        clients.push(TcpStream::connect(addr).await.unwrap());
    }
    waiting(&net, 1000).await;
}

// Connects like a proxy that tells this address of the player.
async fn through_proxy(addr: SocketAddr, header: &str) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(header.as_bytes()).await.unwrap();
    stream
}

#[test]
fn waiting_packets_count_even_without_a_body() {
    let inbox = crate::Inbox::default();
    let entry = size_of::<(play::Inbound, usize)>();
    for body in [0, 1, 5000] {
        let mut added = 0;
        while !inbox.is_full() {
            inbox.add(play::Inbound::ClientTickEnd, body);
            added += 1;
        }
        assert_eq!(added, crate::MAX_WAITING / (entry + body) + 1);
        assert!(inbox.pop().is_some());
        assert!(!inbox.is_full(), "one packet less has room again");
        while inbox.pop().is_some() {}
        assert_eq!(inbox.waiting.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn answers_a_client_does_not_read_stop_the_reader() {
    let profile = GameProfile {
        id: Uuid::nil(),
        name: "Tester".into(),
        properties: Vec::new(),
    };
    let (link, mut sent) = Link::detached(profile, "127.0.0.1:1".parse().unwrap());
    let mut asked = 0;
    while !link.holds_reader() {
        link.answer(&play::PongResponsePlay { time: 5 });
        asked += 1;
    }
    assert!((100..10_000).contains(&asked), "{asked}");
    // The next packets are read once some answers left.
    let first = sent.try_recv().unwrap();
    assert!(link.holds_reader(), "it did not leave yet");
    drop(first);
    assert!(!link.holds_reader());
    while sent.try_recv().is_ok() {}
    // Packets nobody asked for do not count.
    for _ in 0..asked * 2 {
        link.send(&play::PongResponsePlay { time: 5 });
    }
    assert!(!link.holds_reader());
}

#[tokio::test]
async fn every_ping_gets_its_answer() {
    use magnetite_data::packets::play::clientbound as cb;
    let (net, addr) = listen(Limits::default(), false).await;
    let (seen, mut r, mut w) = configure_halves(addr, "en_us", &[]).await;
    assert!(seen.finished);
    let link = next_join(&net).await.link;
    let asks = tokio::spawn(async move {
        for time in 0..20_000 {
            w.push(&play::PingRequestPlay { time });
        }
        w.flush().await.unwrap();
        w
    });
    for time in 0..20_000i64 {
        let (id, body) = r.next().await.unwrap();
        assert_eq!((id, body), (cb::PONG_RESPONSE, time.to_be_bytes().to_vec()));
    }
    asks.await.unwrap();
    assert!(!link.is_closed());
}

const PLAYER: &str = "PROXY TCP4 10.0.0.1 10.0.0.9 5000 25565\r\n";
const OTHER: &str = "PROXY TCP4 10.0.0.2 10.0.0.9 5000 25565\r\n";
const MAPPED: &str = "PROXY TCP6 ::ffff:10.0.0.1 ::ffff:10.0.0.9 5000 25565\r\n";
const UNKNOWN: &str = "PROXY UNKNOWN\r\n";

#[tokio::test]
async fn players_behind_a_trusted_proxy_count_on_their_own() {
    let (net, addr) = listen(one_per_address(), true).await;
    let _player = through_proxy(addr, PLAYER).await;
    waiting(&net, 1).await;
    let _other = through_proxy(addr, OTHER).await;
    waiting(&net, 2).await;
    let mut again = through_proxy(addr, MAPPED).await;
    assert!(is_closed(&mut again).await);
    // The proxy itself has no limit.
    for _ in 0..3 {
        let mut checks = through_proxy(addr, UNKNOWN).await;
        assert!(!is_closed_soon(&mut checks).await);
    }
    waiting(&net, 2).await;
}

async fn is_closed_soon(stream: &mut TcpStream) -> bool {
    let read = timeout(Duration::from_millis(200), stream.read_u8()).await;
    read.is_ok()
}

// Starts a login and returns the reason of a kick.
async fn log_in(addr: SocketAddr, header: &str) -> Option<String> {
    let (mut r, mut w) = split(through_proxy(addr, header).await);
    w.push(&Intention {
        protocol: PROTOCOL_VERSION,
        host: "localhost".into(),
        port: addr.port(),
        intent: 2,
    });
    w.send(&LoginHello {
        name: "Tester".into(),
        uuid: Uuid::nil(),
    })
    .await
    .unwrap();
    let (id, body) = r.next().await.unwrap();
    if id != login::clientbound::LOGIN_DISCONNECT {
        return None;
    }
    let kick: LoginDisconnect = decode_exact(&body).unwrap();
    Some(kick.reason_json)
}

#[tokio::test]
async fn a_player_who_comes_back_at_once_has_to_wait() {
    let limits = Limits {
        login_pause: PAUSE,
        ..Limits::default()
    };
    let (_net, addr) = listen(limits, true).await;
    assert_eq!(log_in(addr, PLAYER).await, None);
    let reason = log_in(addr, PLAYER).await.unwrap();
    assert!(reason.contains(TOO_SOON), "{reason}");
    assert!(log_in(addr, MAPPED).await.is_some());
    assert_eq!(log_in(addr, OTHER).await, None);
    // Logins without a player address come from the proxy.
    for _ in 0..3 {
        assert_eq!(log_in(addr, UNKNOWN).await, None);
    }
}
