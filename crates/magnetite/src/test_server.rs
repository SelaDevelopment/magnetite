// A flat world game with detached player links for the in process tests.

/// The test binary takes the server binary allocator when the mimalloc feature is on.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use super::Game;
use crate::Config;
use magnetite_net::{Join, Link, Out};
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::types::{GameProfile, Property};
use std::path::PathBuf;
use tokio::sync::mpsc::UnboundedReceiver;

/// A fresh RSA public key in DER form, to trust as a chat service key so no test asks Mojang.
pub(crate) fn service_key_der() -> Vec<u8> {
    use rsa::pkcs8::EncodePublicKey;
    let key = rsa::PrivateKey::new(&mut rand::rng(), 1024).expect("key");
    rsa::PublicKey::from(&key)
        .to_public_key_der()
        .expect("der")
        .as_bytes()
        .to_vec()
}

/// Runs a JVM test in its own child process, since one process can start one JVM.
pub(crate) fn own_jvm_process(module: &str, test: &str) -> bool {
    const CHILD: &str = "MAGNETITE_JVM_TEST";
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let module = module.split_once("::").map_or(module, |(_, rest)| rest);
    let name = format!("{module}::{test}");
    if std::env::var(CHILD).is_ok_and(|v| v == name) {
        return true;
    }
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let exe = std::env::current_exe().expect("the test binary");
    let status = std::process::Command::new(exe)
        .args([name.as_str(), "--exact", "--test-threads=1", "--nocapture"])
        .env(CHILD, &name)
        .status()
        .expect("the JVM test process starts");
    assert!(status.success(), "{name} failed in its own process");
    false
}

/// A flat world game with players on detached links.
pub(crate) struct TestServer {
    pub game: Game,
    rx: Vec<UnboundedReceiver<Out>>,
    _runtime: tokio::runtime::Runtime,
    // Last, so the folder goes once the game let go of its files.
    _dir: TempDir,
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TestServer {
    /// A fresh flat world in a temp folder.
    pub fn new(name: &str) -> Self {
        Self::with_config(name, |_| {})
    }

    /// A fresh flat world in a temp folder, with the config changed before the game is built.
    pub fn with_config(name: &str, edit: impl FnOnce(&mut Config)) -> Self {
        let dir =
            std::env::temp_dir().join(format!("magnetite-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp folder");
        let mut config = Config {
            bind: "127.0.0.1:0".into(),
            online_mode: false,
            plugins: false,
            native_plugins: false,
            level_type: "minecraft:flat".into(),
            max_players: 10_000,
            view_distance: 8,
            server_dir: dir.clone(),
            ..Default::default()
        };
        edit(&mut config);
        let p = crate::prepare(config).expect("game");
        Self {
            game: p.game,
            rx: Vec::new(),
            _runtime: p.runtime,
            _dir: TempDir(dir),
        }
    }

    /// Queues joins of players, with a skin property like online mode when asked.
    pub fn join(&mut self, from: usize, n: usize, skins: bool) {
        for i in from..from + n {
            let name = format!("p{i}");
            let properties = if skins {
                vec![Property {
                    name: "textures".into(),
                    value: "e".repeat(400),
                    signature: Some("s".repeat(684)),
                }]
            } else {
                Vec::new()
            };
            let profile = GameProfile {
                id: magnetite_net::offline_uuid(&name),
                name,
                properties,
            };
            // The login gate reads the player files ahead like this.
            self.game
                .store
                .prefetch
                .start(&self.game.store.root, profile.id);
            let addr = "127.0.0.1:1".parse().expect("address");
            let (link, rx) = Link::detached(profile, addr);
            self.rx.push(rx);
            self.game.net.joins.push(Join {
                link,
                info: ClientInformation {
                    language: "en_us".into(),
                    view_distance: 8,
                    chat_visibility: 0,
                    chat_colors: true,
                    skin_parts: 0x7f,
                    main_hand: 1,
                    text_filtering: false,
                    allows_listing: true,
                    particle_status: 2,
                },
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    /// Packets player number i was sent since the last look.
    pub fn packets(&mut self, i: usize) -> Vec<std::sync::Arc<Vec<u8>>> {
        let mut out = Vec::new();
        while let Ok(m) = self.rx[i].try_recv() {
            match m {
                Out::Packet(p) | Out::Close(p) => out.push(p),
                Out::Batch(b) => out.extend(b.iter().cloned()),
                Out::Burst(b) => out.extend(b.to_packets()),
            }
        }
        out
    }

    /// Starts a tick and takes in the queued joins and packets.
    pub fn ingest(&mut self) {
        self.game.tick += 1;
        let _ = self.game.ingest();
        // One round lets in only part of a crowd when the PC is busy.
        while !self.game.net.joins.is_empty() {
            let _ = self.game.ingest();
        }
    }

    /// Runs one whole game tick.
    pub fn tick(&mut self) {
        self.game.tick_once();
    }

    /// Drops what the players were sent.
    pub fn drain(&mut self) {
        for rx in &mut self.rx {
            while rx.try_recv().is_ok() {}
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.game.store.chunks.close();
    }
}
