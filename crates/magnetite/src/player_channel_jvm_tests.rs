// Player channels on the bridge. Needs cargo xtask java, and cargo xtask extract for Minecraft classes.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::watchdog;
use magnetite_net::{Join, Link, Out};
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::types::GameProfile;
use magnetite_protocol::{Decode, Packet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn bundle() -> Option<PathBuf> {
    let bundle = root().join("java/magnetite-bridge/build/bundle");
    bundle.is_dir().then_some(bundle)
}

// The authlib jar cached for tests, the plugin cache copy or the one the vanilla extract unpacked.
fn cached_authlib() -> Option<PathBuf> {
    let generated = root().join("generated");
    let v = crate::authlib::VERSION;
    [
        generated.join(format!("plugin-cache/authlib-{v}.jar")),
        generated.join(format!(
            "bundler/libraries/com/mojang/authlib/{v}/authlib-{v}.jar"
        )),
    ]
    .into_iter()
    .find(|p| p.is_file())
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

// Runs a command as the first player and collects its nms lines until the last one.
fn nms(s: &mut TestServer, rx: &mut UnboundedReceiver<Out>, line: &str) -> Vec<String> {
    let id = *s.game.views.keys().next().expect("p0 joined");
    let link = s.game.views[&id].link.clone();
    link.inbound.push(play::Inbound::ChatCommand(line.into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) && !lines.iter().any(|l| l == "nms done") {
        s.tick();
        while let Ok(m) = rx.try_recv() {
            let packets = match m {
                Out::Packet(p) | Out::Close(p) => vec![p],
                Out::Batch(b) => b.to_vec(),
                Out::Burst(b) => b.to_packets(),
            };
            for b in packets {
                let mut r = b.as_slice();
                if magnetite_protocol::read_varint(&mut r).ok() != Some(SystemChat::ID) {
                    continue;
                }
                if let Ok(c) = SystemChat::decode(&mut r) {
                    let text = magnetite_command::lang::render(&c.message);
                    if text.starts_with("nms ") {
                        lines.push(text);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    lines
}

#[test]
fn test_plugin_walks_from_the_player_to_its_connection_with_minecraft_classes() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "test_plugin_walks_from_the_player_to_its_connection_with_minecraft_classes",
    ) {
        return;
    }
    let (Some((bundle, test_plugin)), Some(authlib)) =
        (crate::vanilla::jvm_test_libs::artifacts(), cached_authlib())
    else {
        magnetite_data::skip_test(
            "the bridge bundle, test plugin or authlib is missing, run cargo xtask java",
        );
        return;
    };
    let alive = watchdog("minecraft classes");
    let libs = std::env::temp_dir().join(format!("magnetite-nms-mc-libs-{}", std::process::id()));
    let libs = crate::vanilla::jvm_test_libs::with_authlib(&bundle, &libs, &authlib);
    if !crate::vanilla::jvm_test_libs::add_vanilla(&libs) {
        magnetite_data::skip_test("the server jar is missing, run cargo xtask extract");
        let _ = std::fs::remove_dir_all(&libs);
        return;
    }
    let mut s = start("nms-minecraft", &[test_plugin], &libs);
    let (_link, mut rx) = join(&mut s, 0);
    for _ in 0..10 {
        s.tick();
    }
    let lines = nms(&mut s, &mut rx, "mt nms");
    for want in [
        "nms handle net.minecraft.server.level.ServerPlayer",
        "nms connection net.minecraft.network.Connection",
        "nms listed true",
    ] {
        assert!(
            lines.iter().any(|l| l == want),
            "missing {want:?} in {lines:#?}"
        );
    }
    let lines = nms(&mut s, &mut rx, "mt nmsitems");
    for want in [
        "nms copy net.minecraft.world.item.ItemStack 2 Ticket one true",
        "nms back true true true",
        "nms mirror 5 Changed false true",
        "nms shared 3 2 false",
        "nms slot true true",
        "nms type STONE 3",
        "nms none true true",
        "nms tooltip Ticket one true",
        "nms data 20.0 127 true",
        "nms set 5",
        "nms later 9.0 5",
    ] {
        assert!(
            lines.iter().any(|l| l == want),
            "missing {want:?} in {lines:#?}"
        );
    }

    if let Some(bridge) = s.game.bridge {
        bridge.shutdown();
    }
    let _ = std::fs::remove_dir_all(&libs);
    drop(alive);
}
