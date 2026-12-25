// A flat world game with detached player links for the in process tests.

/// The test binary takes the server binary allocator when the mimalloc feature is on.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use super::{Game, Shared};
use crate::Config;
use magnetite_command::rules::{Value, id};
use magnetite_lattice::{TileLease, TilePos};
use magnetite_net::{Join, Link, Out};
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::Inbound;
use magnetite_protocol::types::{GameProfile, Property};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::mpsc::UnboundedReceiver;

/// A fresh RSA public key in DER form.
pub(crate) fn service_key_der() -> Vec<u8> {
    use rsa::pkcs8::EncodePublicKey;
    let key = rsa::PrivateKey::new(&mut rand::rng(), 1024).expect("key");
    rsa::PublicKey::from(&key)
        .to_public_key_der()
        .expect("der")
        .as_bytes()
        .to_vec()
}

/// Runs a JVM test in its own child process.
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
    // Last.
    _dir: TempDir,
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// The default superflat layers without structures.
const BARE: &str = r#"{"biome": "plains", "structure_overrides": [], "layers": [
    {"block": "bedrock", "height": 1},
    {"block": "dirt", "height": 2},
    {"block": "grass_block", "height": 1}
]}"#;

impl TestServer {
    /// A fresh flat world in a temp folder.
    pub fn new(name: &str) -> Self {
        Self::with_config(name, |_| {})
    }

    /// A fresh flat world in a temp folder.
    pub fn with_config(name: &str, edit: impl FnOnce(&mut Config)) -> Self {
        // Tests with the same name run side by side.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("magnetite-test-{name}-{pid}-{n}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp folder");
        let mut config = Config {
            bind: "127.0.0.1:0".into(),
            online_mode: false,
            plugins: false,
            native_plugins: false,
            level_seed: "1".into(),
            level_type: "minecraft:flat".into(),
            generator_settings: BARE.into(),
            max_players: 10_000,
            view_distance: 8,
            server_dir: dir.clone(),
            ..Default::default()
        };
        edit(&mut config);
        // Every run gets the same random numbers.
        magnetite_entity::fix_entity_rng(1);
        let mut p = crate::prepare(config).expect("game");
        // Tests start at noon.
        p.game.world.set_day_time(6000);
        // Players appear on the spawn block itself.
        p.game
            .world
            .cmd
            .rules
            .set(id::RESPAWN_RADIUS, Value::Int(0));
        Self {
            game: p.game,
            rx: Vec::new(),
            _runtime: p.runtime,
            _dir: TempDir(dir),
        }
    }

    /// Queues joins of players.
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
            link.inbound.push(Inbound::PlayerLoaded);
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
                place: None,
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }

    /// Packets player number i was sent since the last look.
    pub fn packets(&mut self, i: usize) -> Vec<std::sync::Arc<Vec<u8>>> {
        let mut out = Vec::new();
        while let Ok(m) = self.rx[i].try_recv() {
            match m {
                Out::Packet(p) | Out::Unheard(p) | Out::Close(p) | Out::Leave(p) => out.push(p),
                Out::Batch(b) => out.extend(b.iter().cloned()),
                Out::Burst(b) => out.extend(b.to_packets()),
                Out::Hooked => {}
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
        self.game.world.cmd.tick.begin_tick();
        self.game.tick_once();
    }

    /// Lets blocks act on every entity as if each had just ticked.
    pub fn feel(&mut self) {
        let now = self.game.tick;
        for id in self.game.entities.ids() {
            if let Some(e) = self.game.entities.get_mut(id) {
                e.last_tick = now;
            }
        }
        self.game.block_effects();
    }

    /// Drops what the players were sent.
    pub fn drain(&mut self) {
        for rx in &mut self.rx {
            while rx.try_recv().is_ok() {}
        }
    }
}

/// Runs work on the tile of a player with a lease.
pub(crate) fn on_tile(
    s: &mut TestServer,
    pid: i32,
    f: &(dyn Fn(&mut TileLease<'_>, &Shared<'_>) + Sync),
) {
    let world = s.game.world_info();
    let g = &mut s.game;
    let at = g.entities.get(pid).expect("player").pos;
    let tile = TilePos::of_chunk(ChunkPos::new(
        at.x.floor() as i32 >> 4,
        at.z.floor() as i32 >> 4,
    ));
    let shared = Shared {
        entities: &g.entities,
        tick: g.tick,
        chat_in: &g.chat_in,
        commands: &g.commands,
        suggestions: &g.suggestions,
        bridge: g.bridge.as_ref(),
        lending: &g.lending,
        out: &g.tile_out,
        world,
        spawn: &g.mob_spawn,
        maps: &g.maps,
        lists: &g.lists,
        sim: &g.sim_set,
        pois: &g.dims.cur.pois,
        lids: &g.dims.cur.lids,
        scoreboard: &g.world.cmd.scoreboard,
        host: &g.host,
        dragons: &g.dragons,
    };
    let tiles = g.lattice.colorize([tile]);
    g.lattice
        .run_stage(&mut g.chunks, &tiles, |lease| f(lease, &shared));
}

impl Drop for TestServer {
    fn drop(&mut self) {
        // A late save would bring the folder back.
        self.game.store.flush();
        self.game.store.chunks.close();
    }
}
