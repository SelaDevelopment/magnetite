// Runs the MagnetiteTest plugin in the embedded JVM and checks its effects through bots.

use magnetite::Config;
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
        // Gradle may also leave sources and javadoc jars, which hold no classes.
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jar")
                && !name.ends_with("-sources.jar")
                && !name.ends_with("-javadoc.jar")
        })?;
    bundle.is_dir().then_some((bundle, plugin))
}

fn said(bot: &Bot, needle: &str) -> bool {
    bot.chat.iter().any(|l| l.contains(needle))
}

async fn settle(a: &mut Bot, b: &mut Bot, ms: u64) {
    let d = Duration::from_millis(ms);
    let (ra, rb) = tokio::join!(a.poll_for(d), b.poll_for(d));
    ra.unwrap();
    rb.unwrap();
}

#[test]
fn bukkit_plugin_runs_on_the_server_thread() {
    let Some((bundle, plugin)) = artifacts() else {
        eprintln!("bridge bundle or test plugin missing, run cargo xtask java");
        return;
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-server");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    std::fs::copy(
        &plugin,
        dir.join("plugins").join(plugin.file_name().unwrap()),
    )
    .unwrap();
    // Alice starts as an operator through ops.json, which plugins read through Rust.
    let alice = magnetite_net::offline_uuid("Alice");
    std::fs::write(
        dir.join("ops.json"),
        format!(r#"[{{"uuid":"{alice}","name":"Alice","level":4,"bypassesPlayerLimit":false}}]"#),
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
    let stats = handle.stats.clone();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let mut a = Bot::connect(addr, "Alice").await.unwrap();
            let mut b = Bot::connect(addr, "Bob").await.unwrap();
            settle(&mut a, &mut b, 1500).await;
            assert!(stats.lock().plugins, "bridge is running");
            assert!(
                said(&a, "Hello Alice from MagnetiteTest"),
                "join handler ran {:?}",
                a.chat
            );

            a.command("mt ping").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert!(
                said(&a, "thread=Server thread primary=true"),
                "ping reply {:?}",
                a.chat
            );

            // Plugin commands are in the client tree and complete through the plugin.
            assert!(
                a.commands.iter().any(|c| c == "mt"),
                "tree {:?}",
                a.commands
            );
            assert!(
                a.commands.iter().any(|c| c == "magnetitetest:mt"),
                "namespaced label {:?}",
                a.commands
            );
            assert!(
                a.commands.iter().any(|c| c == "mtadmin")
                    && !b.commands.iter().any(|c| c == "mtadmin"),
                "operator only plugin command {:?} {:?}",
                a.commands,
                b.commands
            );
            a.suggest("/mt ti").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert_eq!(a.suggestions, ["timer", "title"], "plugin completions");

            // A console line reaches the plugin before the vanilla dispatcher.
            handle.command("mt announce hello");
            settle(&mut a, &mut b, 500).await;
            assert!(
                said(&b, "announce hello from CONSOLE"),
                "console command {:?}",
                b.chat
            );

            // isOp follows ops.json, and console op and deop reach the plugin at once.
            a.command("mt op").await.unwrap();
            b.command("mt op").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert!(said(&a, "op true"), "Alice op {:?}", a.chat);
            assert!(said(&b, "op false"), "Bob op {:?}", b.chat);
            handle.command("op Bob");
            settle(&mut a, &mut b, 500).await;
            b.command("mt op").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert!(said(&b, "op true"), "Bob op after op {:?}", b.chat);
            assert!(
                b.commands.iter().any(|c| c == "mtadmin"),
                "Bob tree after op {:?}",
                b.commands
            );
            handle.command("deop Bob");
            settle(&mut a, &mut b, 500).await;

            // Titles and action bars from the plugin reach the client.
            a.command("mt title").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            for t in [
                "title MT title",
                "subtitle MT subtitle",
                "actionbar MT action bar",
            ] {
                assert!(a.titles.iter().any(|l| l == t), "{t} in {:?}", a.titles);
            }

            // The plugin reads blocks on the Server thread and reads its own write back.
            a.command("mt block").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            let reply = a
                .chat
                .iter()
                .find(|l| l.starts_with("block "))
                .cloned()
                .unwrap_or_default();
            println!("block reply: {reply}");
            let words: Vec<&str> = reply.split(' ').collect();
            assert!(
                words.len() == 11 && words[1] != "AIR" && words[3] == "GOLD_BLOCK",
                "block reply {reply}"
            );
            assert!(reply.ends_with("on Server thread"), "block reply {reply}");
            let at: Vec<i32> = words[5..8].iter().map(|v| v.parse().unwrap()).collect();
            let gold = magnetite_data::blocks::default_state("gold_block").unwrap() as i32;
            assert_eq!(
                a.blocks.get(&[at[0], at[1], at[2]]),
                Some(&gold),
                "block update for the plugin write"
            );

            // Teleport Bob across tiles and check the plugin reads its own write.
            a.command("mt tp Bob 100 -60 100").await.unwrap();
            settle(&mut a, &mut b, 1000).await;
            assert!(said(&a, "moved Bob to 100.0"), "tp reply {:?}", a.chat);
            assert!(
                (b.pos[0] - 100.0).abs() < 0.01 && (b.pos[2] - 100.0).abs() < 0.01,
                "Bob at {:?}",
                b.pos
            );

            // The move listener cancels moves past x 200, fired from a tile worker through lease lending.
            let y = b.pos[1];
            let (ra, rb) = tokio::join!(
                a.poll_for(Duration::from_secs(4)),
                b.walk_for([230.0, y, 100.0], 2.0, 70)
            );
            ra.unwrap();
            rb.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert!(b.pos[0] <= 200.5, "Bob passed the barrier at {:?}", b.pos);
            assert!(b.pos[0] > 190.0, "Bob reached the barrier, at {:?}", b.pos);

            a.say("hi").await.unwrap();
            a.say("blocked").await.unwrap();
            settle(&mut a, &mut b, 800).await;
            assert!(said(&b, "[MT] Alice: hi"), "formatted chat {:?}", b.chat);
            assert!(!said(&b, "blocked"), "cancelled chat leaked {:?}", b.chat);

            a.command("mt timer").await.unwrap();
            a.command("mt async").await.unwrap();
            a.command("mt count").await.unwrap();
            a.command("mt bench").await.unwrap();
            a.command("jvmbench").await.unwrap();
            settle(&mut a, &mut b, 1500).await;
            assert!(
                said(&a, "async ok 2 Server thread"),
                "async reply {:?}",
                a.chat
            );
            let timer = a
                .chat
                .iter()
                .find(|l| l.contains("timer"))
                .cloned()
                .unwrap_or_default();
            let bench = a
                .chat
                .iter()
                .find(|l| l.starts_with("bench"))
                .cloned()
                .unwrap_or_default();
            let jvmbench = a
                .chat
                .iter()
                .find(|l| l.starts_with("jvmbench"))
                .cloned()
                .unwrap_or_default();
            println!("plugin replies: {timer} | {bench} | {jvmbench}");
            assert!(
                !bench.is_empty() && !jvmbench.is_empty(),
                "bench replies {:?}",
                a.chat
            );
        });
    let s = handle.stats.lock().clone();
    println!("stats {s:?}");
    assert_eq!(
        s.plugin_errors, 0,
        "plugin logged errors, look for THREAD VIOLATION"
    );
    handle.shutdown();
}
