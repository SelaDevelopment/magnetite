// Worlds plugins create, use and unload through the Bukkit WorldCreator. Needs cargo xtask java.

use magnetite::Config;
use magnetite_testbot::Bot;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn java_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../java")
}

fn artifacts() -> Option<(PathBuf, PathBuf)> {
    let bundle = java_dir().join("magnetite-bridge/build/bundle");
    let plugin = std::fs::read_dir(java_dir().join("magnetite-testplugin/build/libs"))
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jar")
                && !name.ends_with("-sources.jar")
                && !name.ends_with("-javadoc.jar")
        })?;
    bundle.is_dir().then_some((bundle, plugin))
}

// Runs a plugin check and returns its answer line.
async fn check(a: &mut Bot, sub: &str, key: &str) -> String {
    a.chat.clear();
    a.command(&format!("mt {sub}")).await.unwrap();
    for _ in 0..80 {
        a.poll_for(Duration::from_millis(250)).await.unwrap();
        if let Some(l) = a.chat.iter().find(|l| l.contains(key)) {
            return l.clone();
        }
    }
    panic!("no answer to {sub}: {:?}", a.chat);
}

async fn until(bot: &mut Bot, secs: u64, f: impl Fn(&Bot) -> bool) -> bool {
    let start = Instant::now();
    while !f(bot) && start.elapsed() < Duration::from_secs(secs) {
        bot.poll_for(Duration::from_millis(50)).await.unwrap();
    }
    f(bot)
}

#[test]
fn plugins_create_use_and_unload_worlds() {
    let Some((bundle, plugin)) = artifacts() else {
        eprintln!("bridge bundle or test plugin missing, run cargo xtask java");
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-worlds-server");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    std::fs::copy(
        &plugin,
        dir.join("plugins").join(plugin.file_name().unwrap()),
    )
    .unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 3,
        simulation_distance: 3,
        workers: 4,
        libraries_dir: bundle.display().to_string(),
        plugins_dir: dir.join("plugins").display().to_string(),
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .unwrap();
    let addr = handle.addr;
    let folder = dir.join("world/dimensions/minecraft/pflat");
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut a = Bot::connect(addr, "Alice").await.unwrap();
            handle.command("op Alice");
            a.poll_for(Duration::from_millis(1500)).await.unwrap();

            // A flat overworld kind world with its own seed, folder and spawn.
            let line = check(&mut a, "wcreate pflat NORMAL FLAT", "wcreate").await;
            assert!(
                line.contains("wcreate ok name=pflat key=minecraft:pflat env=NORMAL type=FLAT")
                    && line.contains("seed=12345 min=-64 max=320 spawn=0,-60,0 same=true")
                    && line.contains("world/dimensions/minecraft/pflat worlds=4"),
                "{line}"
            );
            assert!(line.contains("init=1 load=1"), "{line}");
            // Asking again returns the same world without events.
            let again = check(&mut a, "wcreate pflat NORMAL FLAT", "wcreate").await;
            assert!(again.contains("worlds=4 init=1 load=1"), "{again}");

            // A nether kind world gets the nether shape.
            let line = check(&mut a, "wcreate pnether NETHER NORMAL", "wcreate").await;
            assert!(
                line.contains("key=minecraft:pnether env=NETHER") && line.contains("min=0 max=256"),
                "{line}"
            );

            // A player goes there and gets its chunks.
            let line = check(&mut a, "wtp pflat", "wtp").await;
            assert!(line.contains("wtp true"), "{line}");
            assert!(
                until(&mut a, 20, |b| b.dimension == "minecraft:pflat").await,
                "in {}",
                a.dimension
            );
            assert!(
                until(&mut a, 20, |b| b.chunks.len() > 10).await,
                "chunks {}",
                a.chunks.len()
            );
            assert!((a.pos[1] - -60.0).abs() < 1.5, "{:?}", a.pos);
            // Blocks read and write in the plugin world.
            let line = check(&mut a, "wblock pflat", "wblock").await;
            assert!(
                line.contains("before=AIR set=GOLD_BLOCK ground=GRASS_BLOCK"),
                "{line}"
            );
            a.poll_for(Duration::from_millis(500)).await.unwrap();

            // A world with a player stays loaded.
            let line = check(&mut a, "wunload pflat", "wunload").await;
            assert!(line.contains("wunload false gone=false"), "{line}");
            // Back in the overworld the world unloads with its saved data.
            let line = check(&mut a, "wtp world", "wtp").await;
            assert!(line.contains("wtp true"), "{line}");
            assert!(until(&mut a, 20, |b| b.dimension == "minecraft:overworld").await);
            a.poll_for(Duration::from_millis(500)).await.unwrap();
            let line = check(&mut a, "wunload pflat", "wunload").await;
            assert!(
                line.contains("wunload true gone=true worlds=4") && line.contains("unload=1"),
                "{line}"
            );
            assert!(
                folder
                    .join("data/minecraft/world_gen_settings.dat")
                    .is_file()
            );
            assert!(folder.join("data/paper/level_overrides.dat").is_file());
            let regions = std::fs::read_dir(folder.join("region"))
                .map(|d| d.count())
                .unwrap_or(0);
            assert!(regions > 0, "no region files in {}", folder.display());

            // Loading it again keeps the saved generator, spawn and blocks.
            let line = check(&mut a, "wcreate pflat NORMAL NORMAL", "wcreate").await;
            assert!(
                line.contains("type=FLAT seed=12345") && line.contains("spawn=0,-60,0"),
                "{line}"
            );
            let line = check(&mut a, "wblock pflat", "wblock").await;
            assert!(line.contains("before=GOLD_BLOCK"), "{line}");
            // Vanilla commands see the plugin world too.
            a.chat.clear();
            a.command("execute in minecraft:pflat run tp Alice 4 -60 4")
                .await
                .unwrap();
            assert!(until(&mut a, 20, |b| b.dimension == "minecraft:pflat").await);
        });
    println!("plugin errors {}", handle.stats.lock().plugin_errors);
    handle.shutdown();
}
