// End to end tests against an in process server in offline mode.

use magnetite::Config;
use magnetite_testbot::Bot;
use std::time::Duration;

fn server(view_distance: i32) -> magnetite::Handle {
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance,
        workers: 4,
        plugins: false,
        level_type: "minecraft:flat".into(),
        ..Config::default()
    };
    magnetite::start(config).expect("server starts")
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn two_players_see_each_other_across_tiles() {
    let handle = server(4);
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        let mut b = Bot::connect(addr, "Bob").await.unwrap();
        let (ra, rb) = tokio::join!(
            a.poll_for(Duration::from_secs(2)),
            b.poll_for(Duration::from_secs(2))
        );
        ra.unwrap();
        rb.unwrap();
        assert!(a.chunks.len() >= 81, "Alice got {} chunks", a.chunks.len());
        assert!(a.others.contains_key(&b.entity_id), "Alice sees Bob");
        assert!(b.others.contains_key(&a.entity_id), "Bob sees Alice");

        // Bob walks east past the tile edge at x 64.
        let y = b.pos[1];
        let target = [70.5, y, 0.5];
        let (ra, rb) = tokio::join!(a.poll_for(Duration::from_secs(6)), b.walk_to(target, 2.0));
        ra.unwrap();
        rb.unwrap();
        let (ra, rb) = tokio::join!(
            a.poll_for(Duration::from_secs(1)),
            b.poll_for(Duration::from_secs(1))
        );
        ra.unwrap();
        rb.unwrap();
        let seen = a.others[&b.entity_id];
        assert!(
            (seen[0] - 70.5).abs() < 0.01 && (seen[2] - 0.5).abs() < 0.01,
            "Alice sees Bob at {seen:?}"
        );

        a.say("hello from alice").await.unwrap();
        let (ra, rb) = tokio::join!(
            a.poll_for(Duration::from_millis(500)),
            b.poll_for(Duration::from_millis(500))
        );
        ra.unwrap();
        rb.unwrap();
        assert!(
            b.chat.iter().any(|l| l == "<Alice> hello from alice"),
            "chat {:?}",
            b.chat
        );
    });
    let stats = handle.stats.lock().clone();
    assert_eq!(stats.players, 2);
    assert!(stats.active_tiles >= 1);
    handle.shutdown();
}
