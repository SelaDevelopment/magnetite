// Builds the example plugin and loads it into an in process server.

use magnetite::Config;
use magnetite_protocol::types::MetaValue;
use magnetite_testbot::{Bot, temp_server_dir};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn library_name() -> &'static str {
    if cfg!(windows) {
        "hello_plugin.dll"
    } else if cfg!(target_os = "macos") {
        "libhello_plugin.dylib"
    } else {
        "libhello_plugin.so"
    }
}

// Builds the example with the toolchain and profile of this test, so the ABI stamp matches.
fn plugin_library() -> &'static PathBuf {
    static LIB: OnceLock<PathBuf> = OnceLock::new();
    LIB.get_or_init(|| {
        let exe = std::env::current_exe().unwrap();
        let profile_dir = exe.parent().unwrap().parent().unwrap();
        let target = profile_dir.parent().unwrap();
        let release = profile_dir.file_name().is_some_and(|n| n == "release");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = Command::new(cargo);
        cmd.args(["build", "-p", "hello-plugin", "--target-dir"])
            .arg(target);
        if release {
            cmd.arg("--release");
        }
        let status = cmd.status().expect("cargo runs");
        assert!(status.success(), "the example plugin builds");
        let lib = profile_dir.join(library_name());
        assert!(lib.exists(), "{} exists", lib.display());
        lib
    })
}

fn server(plugins: &Path) -> magnetite::Handle {
    let config = Config {
        bind: "127.0.0.1:0".into(),
        online_mode: false,
        view_distance: 2,
        workers: 2,
        plugins: false,
        native_plugins: true,
        plugins_dir: plugins.to_string_lossy().into_owned(),
        server_dir: plugins.parent().unwrap_or(plugins).to_owned(),
        level_type: "minecraft:flat".into(),
        // The tests send commands faster than the spam limit allows.
        chat_spam_threshold_seconds: 0,
        command_spam_threshold_seconds: 0,
        ..Config::default()
    };
    magnetite::start(config).expect("server starts")
}

async fn pump(a: &mut Bot, b: &mut Bot, ms: u64) {
    let (ra, rb) = tokio::join!(
        a.poll_for(Duration::from_millis(ms)),
        b.poll_for(Duration::from_millis(ms))
    );
    ra.unwrap();
    rb.unwrap();
}

#[test]
fn example_plugin_events_commands_and_tasks() {
    let dir = temp_server_dir("native-plugins");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(plugin_library(), plugins.join(library_name())).unwrap();
    let handle = server(&plugins);
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        let mut b = Bot::connect(addr, "Bob").await.unwrap();
        pump(&mut a, &mut b, 500).await;
        // The join listener greeted both.
        assert!(
            a.chat.iter().any(|l| l.contains("Rust plugin is running")),
            "{:?}",
            a.chat
        );

        // Chat: one line is cancelled by the Lowest listener, another is rewritten.
        a.say("this has a badword").await.unwrap();
        a.say("what the heck").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        assert!(
            !b.chat.iter().any(|l| l.contains("badword")),
            "{:?}",
            b.chat
        );
        assert!(
            b.chat.iter().any(|l| l == "<Alice> what the h***"),
            "{:?}",
            b.chat
        );

        // The command with an argument and the one that reads a counter the monitor kept.
        a.command("hello Bob").await.unwrap();
        a.command("hello count").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        assert!(a.chat.iter().any(|l| l == "Hello, Bob!"), "{:?}", a.chat);
        // Only the rewritten line reached the monitor, because the other was cancelled.
        assert!(
            a.chat.iter().any(|l| l == "1 chat lines so far"),
            "{:?}",
            a.chat
        );

        // Ask once so the entity mirror starts, then spawn a pig and look again.
        a.command("hello near").await.unwrap();
        pump(&mut a, &mut b, 400).await;
        a.command("hello spawn").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        a.command("hello near").await.unwrap();
        a.command("hello packetid").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        assert!(
            a.chat
                .iter()
                .any(|l| l.contains("pigs 1") && l.contains("players 2")),
            "{:?}",
            a.chat
        );
        assert!(
            a.chat
                .iter()
                .any(|l| l == "chat packet id Some(7)" || l.starts_with("chat packet id Some(")),
            "{:?}",
            a.chat
        );

        // Hitting the pig fires the damage event for a mob.
        if let Some(pig) = a.entity_of_type("pig") {
            a.attack(pig, 0.5).await.unwrap();
        }
        pump(&mut a, &mut b, 600).await;
        a.command("hello damage").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        assert!(
            a.chat
                .iter()
                .any(|l| l.starts_with("damage events ") && l != "damage events 0"),
            "{:?}",
            a.chat
        );

        // The block table, the world list and the packet listener.
        a.command("hello state oak_stairs[facing=north]")
            .await
            .unwrap();
        a.command("hello world").await.unwrap();
        a.command("hello packets").await.unwrap();
        pump(&mut a, &mut b, 600).await;
        assert!(
            a.chat
                .iter()
                .any(|l| l.starts_with("minecraft:oak_stairs[") && l.contains("facing=north")),
            "{:?}",
            a.chat
        );
        assert!(
            a.chat
                .iter()
                .any(|l| l.contains("1 world, first is minecraft:overworld")),
            "{:?}",
            a.chat
        );
        assert!(
            a.chat.iter().any(|l| l == "packets are seen"),
            "{:?}",
            a.chat
        );

        // The tile task runs inside its tile, the global task in P1.
        pump(&mut a, &mut b, 2500).await;
        assert!(
            a.chat.iter().any(|l| l.contains("task ran")),
            "{:?}",
            a.chat
        );
    });
}

async fn until(bot: &mut Bot, secs: u64, f: impl Fn(&Bot) -> bool) -> bool {
    let start = Instant::now();
    while !f(bot) && start.elapsed() < Duration::from_secs(secs) {
        bot.poll_for(Duration::from_millis(50)).await.unwrap();
    }
    f(bot)
}

fn said(bot: &Bot, f: impl Fn(&str) -> bool) -> bool {
    bot.chat.iter().any(|l| f(l))
}

// The custom name the client was told about for an entity.
fn name_of(bot: &Bot, id: i32) -> Option<String> {
    bot.meta.get(&id)?.iter().find_map(|v| match &v.value {
        MetaValue::OptionalComponent(Some(c)) if v.index == 2 => Some(c.plain_text()),
        _ => None,
    })
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

// Pig counts the plugin sees in the overworld, the nether and the end.
async fn pigs(bot: &mut Bot) -> Vec<usize> {
    bot.chat.retain(|l| !l.starts_with("pigs per world"));
    bot.command("hello pigs").await.unwrap();
    until(bot, 5, |b| said(b, |l| l.starts_with("pigs per world"))).await;
    let line = bot
        .chat
        .iter()
        .find(|l| l.starts_with("pigs per world"))
        .cloned()
        .unwrap_or_default();
    line.split(' ')
        .skip(3)
        .filter_map(|n| n.parse().ok())
        .collect()
}

#[test]
fn example_plugin_moves_names_and_pushes_mobs_in_every_world() {
    let dir = temp_server_dir("native-worlds");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(plugin_library(), plugins.join(library_name())).unwrap();
    let handle = server(&plugins);
    let addr = handle.addr;
    let console = &handle;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        // Operators may use selectors and are not kicked for sending many commands.
        console.command("op Alice");
        a.poll_for(Duration::from_millis(500)).await.unwrap();

        // A name set on the embryo is there when the pig first appears.
        a.command("hello mob spawn Rusty").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "spawned embryo true in world 0"))
            .await,
            "{:?}",
            a.chat
        );
        assert!(until(&mut a, 5, |b| b.entity_of_type("minecraft:pig").is_some()).await);
        let pig = a.entity_of_type("minecraft:pig").unwrap();
        assert!(
            until(&mut a, 5, |b| name_of(b, pig).as_deref() == Some("Rusty")).await,
            "{:?}",
            a.meta.get(&pig)
        );
        a.command("hello mob info").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                .starts_with("mob minecraft:pig world 0")
                && l.ends_with("name Rusty")))
            .await,
            "{:?}",
            a.chat
        );

        // Renaming and teleporting reach the client.
        a.command("hello mob name Dusty").await.unwrap();
        assert!(
            until(&mut a, 5, |b| name_of(b, pig).as_deref() == Some("Dusty")).await,
            "{:?}",
            a.meta.get(&pig)
        );
        let to = [a.pos[0] + 6.5, a.pos[1], a.pos[2] + 3.5];
        a.command(&format!("hello mob tp {} {} {}", to[0], to[1], to[2]))
            .await
            .unwrap();
        assert!(
            until(&mut a, 5, |b| b
                .others
                .get(&pig)
                .is_some_and(|p| dist2(*p, to) < 1.0))
            .await,
            "{:?} {:?}",
            a.others.get(&pig),
            a.chat
        );

        // An upward push lifts the pig, and reads see the new velocity at once.
        let base = a.others[&pig][1];
        a.command("hello mob vel 0 0.9 0").await.unwrap();
        let mut top = base;
        for _ in 0..30 {
            a.poll_for(Duration::from_millis(50)).await.unwrap();
            if let Some(p) = a.others.get(&pig) {
                top = top.max(p[1]);
            }
        }
        assert!(top > base + 1.0, "rose from {base} to {top}");
        assert!(said(&a, |l| l == "pushed, vy 0.90"), "{:?}", a.chat);

        // The player travels to the nether through the plugin.
        a.command("hello travel").await.unwrap();
        assert!(
            until(&mut a, 90, |b| b.dimension == "minecraft:the_nether").await,
            "{:?}",
            a.chat
        );
        a.poll_for(Duration::from_millis(500)).await.unwrap();
        a.command("hello where").await.unwrap();
        a.command("hello below").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "in minecraft:the_nether at 0.5 128.0 0.5, players here 1"))
            .await,
            "{:?}",
            a.chat
        );
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "below is minecraft:bedrock"))
            .await,
            "{:?}",
            a.chat
        );

        // Nether mobs are first class, with names and their own world.
        a.command("hello mob spawn Nethery").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "spawned embryo true in world 1"))
            .await,
            "{:?}",
            a.chat
        );
        assert!(until(&mut a, 10, |b| b.entity_of_type("minecraft:pig").is_some()).await);
        let np = a.entity_of_type("minecraft:pig").unwrap();
        assert!(
            until(&mut a, 5, |b| name_of(b, np).as_deref() == Some("Nethery")).await,
            "{:?}",
            a.meta.get(&np)
        );
        a.command("hello mob info").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                .starts_with("mob minecraft:pig world 1")
                && l.ends_with("name Nethery")))
            .await,
            "{:?}",
            a.chat
        );
        assert_eq!(pigs(&mut a).await.get(1), Some(&1), "{:?}", a.chat);

        // Hitting the nether pig fires the damage event with the entity in the nether.
        a.attack(np, 0.5).await.unwrap();
        a.poll_for(Duration::from_millis(300)).await.unwrap();
        a.command("hello damage").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l.starts_with("damage events ")
                && l.ends_with("last in world 1")))
            .await,
            "{:?}",
            a.chat
        );

        // A pending nether write reads back at once and then reaches the client.
        a.command("hello mark").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "mark Deferred reads minecraft:obsidian"))
            .await,
            "{:?}",
            a.chat
        );
        let obsidian = magnetite_data::blocks::default_state("minecraft:obsidian").unwrap() as i32;
        assert!(
            until(&mut a, 5, |b| b.blocks.get(&[0, 131, 0]) == Some(&obsidian)).await,
            "{:?}",
            a.blocks.get(&[0, 131, 0])
        );

        // Selectors with arguments go through the vanilla parser.
        a.command("hello pick @e[type=pig,limit=1,sort=nearest]")
            .await
            .unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l == "picked 1: minecraft:pig")).await,
            "{:?}",
            a.chat
        );
        // Tags come from the command state, and a distance keeps the search in this world.
        a.command("tag @e[type=pig,limit=1,sort=nearest] add marked")
            .await
            .unwrap();
        a.poll_for(Duration::from_millis(300)).await.unwrap();
        a.command("hello pick @e[tag=marked, type=!player]")
            .await
            .unwrap();
        a.command("hello pick @e[distance=..1000,sort=nearest]")
            .await
            .unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "picked 2: minecraft:player minecraft:pig"))
            .await,
            "{:?}",
            a.chat
        );
        assert!(
            until(&mut a, 5, |b| b
                .chat
                .iter()
                .filter(|l| *l == "picked 1: minecraft:pig")
                .count()
                == 2)
            .await,
            "{:?}",
            a.chat
        );
        // Like vanilla, players below level two may not use selectors.
        console.command("deop Alice");
        a.poll_for(Duration::from_millis(300)).await.unwrap();
        let picks = a.chat.iter().filter(|l| l.starts_with("picked")).count();
        a.command("hello pick @e[type=pig]").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                .starts_with("Incomplete or unknown command")))
            .await,
            "{:?}",
            a.chat
        );
        let after = a.chat.iter().filter(|l| l.starts_with("picked")).count();
        assert_eq!(picks, after, "{:?}", a.chat);
        console.command("op Alice");
        a.poll_for(Duration::from_millis(300)).await.unwrap();

        // A tile task of the nether writes a block of its lease.
        a.command("hello lease").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l
                == "lease task in world 1 wrote true"))
            .await,
            "{:?}",
            a.chat
        );

        // A mob teleported across worlds leaves the nether.
        a.command("hello mob home").await.unwrap();
        assert!(
            until(&mut a, 5, |b| said(b, |l| l == "sent home")).await,
            "{:?}",
            a.chat
        );
        a.poll_for(Duration::from_millis(300)).await.unwrap();
        assert_eq!(pigs(&mut a).await.get(1), Some(&0), "{:?}", a.chat);
    });
    handle.shutdown();
}

#[test]
fn plugin_built_for_another_compiler_is_refused() {
    let dir = temp_server_dir("native-refused");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    // Changes the rustc version in the ABI stamp, like a plugin from another toolchain.
    let mut bytes = std::fs::read(plugin_library()).unwrap();
    let needle = b"rustc 1.";
    let mut patched = 0;
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            bytes[i + needle.len() - 2] = b'9';
            patched += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    assert!(patched > 0, "the stamp holds the compiler version");
    std::fs::write(plugins.join(library_name()), bytes).unwrap();
    let handle = server(&plugins);
    let addr = handle.addr;
    rt().block_on(async move {
        let mut a = Bot::connect(addr, "Alice").await.unwrap();
        a.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(
            !a.chat.iter().any(|l| l.contains("Rust plugin")),
            "{:?}",
            a.chat
        );
        a.command("hello Bob").await.unwrap();
        a.poll_for(Duration::from_millis(500)).await.unwrap();
        assert!(!a.chat.iter().any(|l| l == "Hello, Bob!"), "{:?}", a.chat);
    });
}
