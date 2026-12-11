// Runs the paper-plugin.yml plugin beside MagnetiteTest. Needs cargo xtask java, one test only.

use magnetite::Config;
use magnetite_testbot::Bot;
use magnetite_testbot::signed::{SignedClient, public_der};
use rsa::RsaPrivateKey;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn java_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../java")
}

fn plugin_jar(module: &str) -> Option<PathBuf> {
    std::fs::read_dir(java_dir().join(module).join("build/libs"))
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jar")
                && !name.ends_with("-sources.jar")
                && !name.ends_with("-javadoc.jar")
        })
}

async fn settle(a: &mut Bot, b: &mut Bot, ms: u64) {
    let d = Duration::from_millis(ms);
    let (ra, rb) = tokio::join!(a.poll_for(d), b.poll_for(d));
    ra.unwrap();
    rb.unwrap();
}

// Runs a command as Alice and returns the first reply line that holds the key.
async fn check(a: &mut Bot, b: &mut Bot, cmd: &str, key: &str) -> String {
    a.chat.clear();
    a.command(cmd).await.unwrap();
    for _ in 0..40 {
        settle(a, b, 250).await;
        if let Some(l) = a.chat.iter().find(|l| l.contains(key)) {
            return l.clone();
        }
    }
    panic!("no answer to {cmd}: {:?}", a.chat);
}

// Alice's signed chat chain.
struct Chain<'a> {
    client: &'a mut SignedClient,
    seen: usize,
    ts: i64,
}

impl Chain<'_> {
    async fn say(&mut self, a: &mut Bot, b: &mut Bot, text: &str) {
        self.ts += 1000;
        let pkt = self.client.chat(text, self.ts, false);
        a.send_packet(&pkt).await.unwrap();
        settle(a, b, 800).await;
        for p in &a.player_chats[self.seen..] {
            self.client.received(p);
        }
        self.seen = a.player_chats.len();
    }
}

#[test]
fn paper_plugin_bootstraps_and_registers_brigadier_commands() {
    // Plugin warnings and errors show in the test output.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
        .try_init();
    let bundle = java_dir().join("magnetite-bridge/build/bundle");
    let (Some(bukkit), Some(paper)) = (
        plugin_jar("magnetite-testplugin"),
        plugin_jar("magnetite-papertest"),
    ) else {
        eprintln!("test plugins missing, run cargo xtask java");
        return;
    };
    if !bundle.is_dir() {
        eprintln!("bridge bundle missing, run cargo xtask java");
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("paper-plugin-server");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    for jar in [&bukkit, &paper] {
        std::fs::copy(jar, dir.join("plugins").join(jar.file_name().unwrap())).unwrap();
    }
    let services = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let handle = magnetite::start(Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 4,
        workers: 4,
        libraries_dir: bundle.display().to_string(),
        plugins_dir: dir.join("plugins").display().to_string(),
        server_dir: dir.clone(),
        level_type: "minecraft:flat".into(),
        chat_service_keys: vec![public_der(&services)],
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
            let mut b = Bot::connect(addr, "Bob").await.unwrap();
            let mut ca = SignedClient::new(&services, magnetite_net::offline_uuid("Alice"));
            a.send_packet(&ca.session_packet()).await.unwrap();
            settle(&mut a, &mut b, 1500).await;

            // Brigadier labels, the namespaced form, an alias and the bootstrap command are in the tree.
            for label in ["ptest", "magnetitepapertest:ptest", "pt", "pbasic", "pboot"] {
                assert!(
                    a.commands.iter().any(|c| c == label),
                    "{label} in {:?}",
                    a.commands
                );
            }

            let sum = check(&mut a, &mut b, "ptest add 2 3", "sum").await;
            assert_eq!(sum, "sum 5");
            let alias = check(&mut a, &mut b, "pt add 4 5", "sum").await;
            assert_eq!(alias, "sum 9");
            let greet = check(&mut a, &mut b, "ptest greet Bob", "greet").await;
            assert_eq!(greet, "greet Bob");
            let pos = check(&mut a, &mut b, "ptest pos 1 2 3", "pos").await;
            assert_eq!(pos, "pos 1 2 3");
            // Parse errors come back like vanilla, the message and then the context.
            let error = check(&mut a, &mut b, "ptest add x", "integer").await;
            assert!(error.contains("Expected integer"), "{error}");
            assert!(
                a.chat.iter().any(|l| l.contains("<--[HERE]")),
                "context line {:?}",
                a.chat
            );

            let info = check(&mut a, &mut b, "ptest info", "info").await;
            println!("paper plugin info: {info}");
            for part in [
                "bootstrap=true",
                "lib=hello_paper_from_lib",
                "sees=true",
                "perm=true",
                "legacy=false",
            ] {
                assert!(info.contains(part), "{part} in {info}");
            }
            // A plugin.yml plugin cannot reach the classes of a Paper plugin it does not depend on.
            let isolated = check(&mut a, &mut b, "mt seepaper", "seepaper").await;
            assert_eq!(isolated, "seepaper false");

            let basic = check(&mut a, &mut b, "pbasic a b", "pbasic").await;
            assert_eq!(basic, "pbasic a,b");
            let boot = check(&mut a, &mut b, "pboot", "pboot ok").await;
            assert_eq!(boot, "pboot ok MagnetitePaperTest primary=true");
            let workers = check(&mut a, &mut b, "ptest workers", "workers").await;
            assert_eq!(workers, "workers 1");

            a.suggest("/ptest mode a").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert_eq!(a.suggestions, ["alpha"], "brigadier suggestions");
            a.suggest("/pbasic o").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert_eq!(a.suggestions, ["one"], "basic command suggestions");
            a.suggest("/ptest greet B").await.unwrap();
            settle(&mut a, &mut b, 500).await;
            assert!(
                a.suggestions.iter().any(|s| s == "Bob"),
                "player argument suggestions {:?}",
                a.suggestions
            );

            // Signed chat through the async pipeline, with Alice tracking what she saw.
            let mut chain = Chain {
                client: &mut ca,
                seen: 0,
                ts: 1_700_000_000_000,
            };
            for text in [
                "paper signed hello",
                "paper render hi",
                "paper cancel",
                "hello legacy",
            ] {
                chain.say(&mut a, &mut b, text).await;
            }

            let find = |text: &str| {
                b.player_chats
                    .iter()
                    .find(|p| p.body.content == text)
                    .cloned()
            };
            let plain = find("paper signed hello").expect("unmodified chat reached Bob");
            assert!(plain.signature.is_some(), "unmodified chat stays signed");
            assert!(plain.unsigned_content.is_none(), "no unsigned content");
            let rendered = find("paper render hi").expect("rendered chat reached Bob");
            assert!(
                rendered.signature.is_some(),
                "rendered chat keeps its signature"
            );
            let shown = rendered
                .unsigned_content
                .as_ref()
                .map(magnetite_command::lang::render)
                .unwrap_or_default();
            assert_eq!(shown, "[P] Alice: paper render hi");
            assert!(find("paper cancel").is_none(), "cancelled chat leaked");
            let legacy = find("hello legacy").expect("legacy formatted chat reached Bob");
            let shown = legacy
                .unsigned_content
                .as_ref()
                .map(magnetite_command::lang::render)
                .unwrap_or_default();
            assert_eq!(shown, "[MT] Alice: hello legacy");

            let info = check(&mut a, &mut b, "ptest info", "info").await;
            assert!(
                info.contains("chat=Async_Chat_Thread"),
                "chat thread in {info}"
            );

            // Cookies round trip through the client, and the connection reports no transfer.
            let cookie = check(&mut a, &mut b, "ptest cookie", "cookie").await;
            assert_eq!(cookie, "cookie [1,2,3]");
            let transferred = check(&mut a, &mut b, "ptest transferred", "transferred").await;
            assert_eq!(transferred, "transferred false");
            // A fake block reaches only the client it was sent to.
            let fake = check(&mut a, &mut b, "ptest fake", "fake").await;
            let at: Vec<i32> = fake
                .split(' ')
                .skip(1)
                .map(|v| v.parse().unwrap())
                .collect();
            let gold = magnetite_data::blocks::default_state("gold_block").unwrap() as i32;
            assert_eq!(
                a.blocks.get(&[at[0], at[1], at[2]]),
                Some(&gold),
                "fake block"
            );
            assert_ne!(
                b.blocks.get(&[at[0], at[1], at[2]]),
                Some(&gold),
                "fake block leaked"
            );
            let select = check(&mut a, &mut b, "ptest select", "select").await;
            assert_eq!(select, "select 2");
            let ray = check(&mut a, &mut b, "ptest ray", "ray").await;
            assert!(ray.ends_with(" UP") && !ray.contains("none"), "ray {ray}");
            // Plugins reach vanilla commands through dispatchCommand.
            let vanilla = check(&mut a, &mut b, "ptest vanilla", "vanilla").await;
            assert_eq!(vanilla, "vanilla true");
            settle(&mut a, &mut b, 500).await;
            assert!(
                a.day_time
                    .is_some_and(|t| (1000..1200).contains(&t.rem_euclid(24000))),
                "time set by the vanilla command {:?}",
                a.day_time
            );

            // A plugin kick fires PlayerKickEvent and the quit event reports it.
            a.command("ptest kick Bob").await.unwrap();
            let _ = b.poll_for(Duration::from_millis(1500)).await;
            a.poll_for(Duration::from_millis(500)).await.unwrap();
            a.chat.clear();
            a.command("ptest lastquit").await.unwrap();
            for _ in 0..20 {
                a.poll_for(Duration::from_millis(250)).await.unwrap();
                if a.chat.iter().any(|l| l.starts_with("lastquit")) {
                    break;
                }
            }
            assert!(
                a.chat.iter().any(|l| l == "lastquit Bob KICKED"),
                "quit reason {:?}",
                a.chat
            );
        });
    let s = handle.stats.lock().clone();
    assert_eq!(
        s.plugin_errors, 0,
        "plugin logged errors, look for THREAD VIOLATION"
    );
    handle.shutdown();
}
