// Player channels on the bridge. Needs cargo xtask java.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{cached_authlib, watchdog};
use magnetite_net::{Join, Link, Out};
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::types::GameProfile;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedReceiver;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn bundle() -> Option<PathBuf> {
    let bundle = root().join("java/magnetite-bridge/build/bundle");
    bundle.is_dir().then_some(bundle)
}

// Starts the bridge with these plugin jars and authlib on the class path.
fn start(name: &str, jars: &[PathBuf], libs: &Path) -> TestServer {
    crate::init_logging();
    let mut s = TestServer::with_config(name, |c| {
        c.plugins = true;
        c.libraries_dir = libs.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    for j in jars {
        std::fs::copy(j, plugins.join(j.file_name().unwrap())).unwrap();
    }
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge started");
    s
}

// Joins a player on a link a plugin can hook like a real connection.
fn join(s: &mut TestServer, i: usize) -> (Arc<Link>, UnboundedReceiver<Out>) {
    let name = format!("p{i}");
    let profile = GameProfile {
        id: magnetite_net::offline_uuid(&name),
        name,
        properties: Vec::new(),
    };
    s.game.store.prefetch.start(&s.game.store.root, profile.id);
    let (link, rx) = Link::detached_hookable(profile, "127.0.0.1:1".parse().unwrap());
    s.game.net.joins.push(Join {
        link: link.clone(),
        info: ClientInformation {
            language: "en_us".into(),
            view_distance: 4,
            chat_visibility: 0,
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 2,
        },
        place: None,
    });
    (link, rx)
}

#[test]
fn unhooked_players_route_no_frames_through_java() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "unhooked_players_route_no_frames_through_java",
    ) {
        return;
    }
    let (Some(bundle), Some(authlib)) = (bundle(), cached_authlib()) else {
        magnetite_data::skip_test("the bridge bundle or authlib is missing, run cargo xtask java");
        return;
    };
    let alive = watchdog("passive channel");
    let libs =
        std::env::temp_dir().join(format!("magnetite-nms-passive-libs-{}", std::process::id()));
    let libs = crate::vanilla::jvm_test_libs::with_authlib(&bundle, &libs, &authlib);
    let mut s = start("nms-passive", &[], &libs);
    let mut players = Vec::new();
    for i in 0..20 {
        players.push(join(&mut s, i));
    }
    let mut got = 0usize;
    for _ in 0..100 {
        s.tick();
        for (_, rx) in &mut players {
            while rx.try_recv().is_ok() {
                got += 1;
            }
        }
    }
    assert!(got > 1000, "the players got their world, {got} messages");
    for (link, _) in &players {
        assert!(
            link.passive_pipe() != 0,
            "each player got a passive channel"
        );
        assert_eq!(link.pipe_id(), 0, "nothing hooked");
    }
    assert_eq!(
        magnetite_net::routed_batches(),
        0,
        "no frame of an unhooked player passed Java"
    );

    if let Some(bridge) = s.game.bridge {
        bridge.shutdown();
    }
    let _ = std::fs::remove_dir_all(&libs);
    drop(alive);
}
