// Java plugin events on survival gameplay with a real jar. Needs cargo xtask java, one JVM.

use magnetite::Config;
use magnetite_data::blocks::default_state;
use magnetite_testbot::Bot;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn java_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../java")
}

fn artifacts() -> Option<(PathBuf, PathBuf)> {
    let bundle = java_dir().join("magnetite-bridge/build/bundle");
    let libs = java_dir().join("magnetite-testplugin/build/libs");
    let plugin = std::fs::read_dir(&libs)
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

fn state(name: &str) -> i32 {
    default_state(name).unwrap() as i32
}

#[test]
fn plugin_cancels_break_and_menu_clicks() {
    let Some((bundle, plugin)) = artifacts() else {
        eprintln!("bridge bundle or test plugin missing, run cargo xtask java");
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-events-server");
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
        view_distance: 4,
        workers: 4,
        libraries_dir: bundle.display().to_string(),
        plugins_dir: dir.join("plugins").display().to_string(),
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        ..Config::default()
    })
    .unwrap();
    let addr = handle.addr;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut a = Bot::connect(addr, "Alice").await.unwrap();
            handle.command("op Alice");
            a.poll_for(Duration::from_millis(1500)).await.unwrap();
            a.command("gamemode creative").await.unwrap();
            a.poll_for(Duration::from_millis(300)).await.unwrap();
            let at = [
                a.pos[0].floor() as i32 + 1,
                a.pos[1].floor() as i32 - 1,
                a.pos[2].floor() as i32,
            ];
            let gold = state("minecraft:gold_block");
            a.command(&format!(
                "setblock {} {} {} minecraft:gold_block",
                at[0], at[1], at[2]
            ))
            .await
            .unwrap();
            assert!(
                a.wait_block(at, |s| s == gold, Duration::from_secs(3))
                    .await
                    .unwrap(),
                "gold placed"
            );
            // The plugin cancels breaking gold, so the block stays.
            a.start_dig(at, 1).await.unwrap();
            a.ticks(10).await.unwrap();
            assert_eq!(a.blocks.get(&at).copied(), Some(gold), "gold stays");
            assert!(
                a.chat.iter().any(|l| l.contains("break cancelled")),
                "plugin saw the event {:?}",
                a.chat
            );
            // Other blocks break as usual.
            a.command(&format!(
                "setblock {} {} {} minecraft:stone",
                at[0], at[1], at[2]
            ))
            .await
            .unwrap();
            assert!(
                a.wait_block(
                    at,
                    |s| s == state("minecraft:stone"),
                    Duration::from_secs(3)
                )
                .await
                .unwrap()
            );
            a.start_dig(at, 1).await.unwrap();
            assert!(
                a.wait_block(at, |s| s == 0, Duration::from_secs(3))
                    .await
                    .unwrap(),
                "stone breaks"
            );

            // A plugin menu opens, shows its item and cancels clicks.
            a.command("mt ping").await.unwrap();
            a.ticks(4).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("pong")),
                "plugin commands work {:?}",
                a.chat
            );
            a.command("mt gui").await.unwrap();
            a.ticks(30).await.unwrap();
            a.command("mt ping").await.unwrap();
            a.ticks(10).await.unwrap();
            let Some((window, _)) = a.containers.open else {
                panic!("plugin menu did not open {:?}", a.chat);
            };
            assert_eq!(a.slot(window, 4).count, 3, "menu item shows");
            a.click(window, 4, 0, 0).await.unwrap();
            a.ticks(4).await.unwrap();
            assert!(
                a.chat.iter().any(|l| l.contains("gui click slot 4")),
                "plugin saw the click {:?}",
                a.chat
            );
            assert_eq!(
                a.slot(window, 4).count,
                3,
                "cancelled click leaves the item"
            );
            assert!(a.containers.carried.is_empty(), "nothing on the cursor");
            a.close_window(window).await.unwrap();
        });
    handle.shutdown();
}
