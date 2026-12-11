// Checks entity, player, recipe and signed message calls from a real plugin.

use magnetite::Config;
use magnetite_protocol::packets::play::Commands;
use magnetite_protocol::types::command::{ArgumentParser, CommandNodeKind, PlainParser};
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

// Runs a command as Alice and returns the first reply line that starts with the key.
async fn check(a: &mut Bot, b: &mut Bot, cmd: &str, key: &str) -> String {
    a.chat.clear();
    a.command(cmd).await.unwrap();
    for _ in 0..40 {
        settle(a, b, 250).await;
        if let Some(l) = a.chat.iter().find(|l| l.starts_with(key)) {
            return l.clone();
        }
    }
    panic!("no answer to {cmd}: {:?}", a.chat);
}

// Follows node names from the root through redirects and returns the node index.
fn path(tree: &Commands, names: &[&str]) -> usize {
    let mut at = tree.root as usize;
    for name in names {
        if let Some(r) = tree.nodes[at].redirect {
            at = r as usize;
        }
        at = tree.nodes[at]
            .children
            .iter()
            .map(|&c| c as usize)
            .find(|&c| match &tree.nodes[c].kind {
                CommandNodeKind::Literal(l) => l == name,
                CommandNodeKind::Argument { name: n, .. } => n == name,
                CommandNodeKind::Root => false,
            })
            .unwrap_or_else(|| panic!("no {name} in the command tree"));
    }
    at
}

fn parser(tree: &Commands, at: usize) -> ArgumentParser {
    match &tree.nodes[at].kind {
        CommandNodeKind::Argument { parser, .. } => parser.clone(),
        other => panic!("not an argument {other:?}"),
    }
}

#[test]
fn bridge_entity_player_data_recipes_and_signed_arguments() {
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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bridge-data-server");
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

            // Brigadier commands arrive as real nodes with their vanilla parsers.
            let tree = a.command_tree.clone().expect("command tree");
            let first = path(&tree, &["ptest", "add", "a"]);
            assert_eq!(
                parser(&tree, first),
                ArgumentParser::Integer {
                    min: None,
                    max: None
                }
            );
            let target = path(&tree, &["ptest", "greet", "target"]);
            assert_eq!(
                parser(&tree, target),
                ArgumentParser::Entity {
                    single: true,
                    players_only: true
                }
            );
            let pos = path(&tree, &["ptest", "pos", "at"]);
            assert_eq!(
                parser(&tree, pos),
                ArgumentParser::Plain(PlainParser::BlockPos)
            );
            let message = path(&tree, &["pmsg", "message"]);
            assert_eq!(
                parser(&tree, message),
                ArgumentParser::Plain(PlainParser::Message)
            );
            assert!(tree.nodes[message].executable, "message node runs");
            let mode = path(&tree, &["ptest", "mode", "mode"]);
            assert!(
                matches!(&tree.nodes[mode].kind, CommandNodeKind::Argument { suggestions: Some(s), .. } if s == "minecraft:ask_server"),
                "custom suggestions ask the server"
            );
            // The alias redirects to the namespaced command and the basic command stays greedy.
            let alias = path(&tree, &["pt"]);
            let main = path(&tree, &["magnetitepapertest:ptest"]);
            assert_eq!(tree.nodes[alias].redirect, Some(main as i32));
            let basic = path(&tree, &["pbasic", "args"]);
            assert!(matches!(
                parser(&tree, basic),
                ArgumentParser::String(magnetite_protocol::types::command::StringKind::GreedyPhrase)
            ));
            // Plain Bukkit commands keep the greedy form.
            path(&tree, &["mt", "args"]);
            // Completion still works through the real nodes.
            a.suggest("/ptest mode a").await.unwrap();
            for _ in 0..20 {
                settle(&mut a, &mut b, 250).await;
                if !a.suggestions.is_empty() {
                    break;
                }
            }
            assert_eq!(a.suggestions, ["alpha"], "brigadier suggestions");

            // Effects, a read in the same command sees the queued write.
            let effect = check(&mut a, &mut b, "pdata effect", "effect").await;
            assert_eq!(effect, "effect now=true amp=1");
            let effects = check(&mut a, &mut b, "pdata effects", "effects").await;
            assert!(effects.contains("speed:1"), "{effects}");
            assert!(effects.ends_with("after=false"), "{effects}");

            // Attributes with a base value and a modifier.
            let attr = check(&mut a, &mut b, "pdata attr", "attr ").await;
            assert_eq!(attr, "attr base=30.0 value=45.0 mods=1");
            let attrs = check(&mut a, &mut b, "pdata attrs", "attrs").await;
            assert_eq!(attrs, "attrs base=30.0 value=45.0 mods=1 has=true");

            let tag = check(&mut a, &mut b, "pdata tag", "tag ").await;
            assert_eq!(tag, "tag added=true has=true again=false");
            let tags = check(&mut a, &mut b, "pdata tags", "tags").await;
            assert!(tags.contains("bridge_tag"), "{tags}");
            let vel = check(&mut a, &mut b, "pdata vel", "vel").await;
            assert_eq!(vel, "vel y=0.75");

            // Mobs share the effects, attributes, damage and tags.
            let mob = check(&mut a, &mut b, "pdata mob", "mob ").await;
            assert_eq!(mob, "mob spawned zombie");
            let mobcheck = check(&mut a, &mut b, "pdata mobcheck", "mobcheck").await;
            assert_eq!(
                mobcheck,
                "mobcheck slow=true max=40.0 hurt=true speed=true tag=true"
            );

            // Damage goes through the vanilla hurt path, long after the spawn invulnerability.
            check(&mut a, &mut b, "pdata hurt", "hurt").await;
            let health = check(&mut a, &mut b, "pdata health", "health").await;
            let hp: f64 = health[7..].parse().unwrap();
            assert!(hp < 20.0 && hp > 0.0, "{health}");

            // Recipes added by a plugin, found, discovered and removed.
            let recipe = check(&mut a, &mut b, "pdata recipe", "recipe ").await;
            assert_eq!(
                recipe,
                "recipe added=true again=false get=true discover=true"
            );
            let recipes = check(&mut a, &mut b, "pdata recipes", "recipes").await;
            assert_eq!(recipes, "recipes known=true many=true planks=true");
            let removed = check(&mut a, &mut b, "pdata unrecipe", "unrecipe").await;
            assert_eq!(removed, "unrecipe removed=true get=false");

            // Advancements awarded through the progress object.
            let adv = check(&mut a, &mut b, "pdata adv", "adv ").await;
            assert_eq!(
                adv,
                "adv award=true done=true left=0 title=advancements.story.mine_stone.title"
            );
            let advcheck = check(&mut a, &mut b, "pdata advcheck", "advcheck").await;
            assert_eq!(
                advcheck,
                "advcheck done=true date=true parent=minecraft:story/root root=minecraft:story/root"
            );

            // A signed message argument stays signed when the plugin sends it on.
            let pkt = ca.command(
                "pmsg hello signed",
                &[("message", "hello signed")],
                1_700_000_001_000,
                false,
            );
            a.chat.clear();
            a.send_packet(&pkt).await.unwrap();
            for _ in 0..20 {
                settle(&mut a, &mut b, 250).await;
                if b.player_chats.iter().any(|p| p.body.content == "hello signed") {
                    break;
                }
            }
            let got = b
                .player_chats
                .iter()
                .find(|p| p.body.content == "hello signed")
                .cloned()
                .expect("signed argument reached Bob");
            assert!(got.signature.is_some(), "the argument keeps its signature");
            assert!(
                a.chat.iter().any(|l| l == "pmsg signed=true text=hello_signed"),
                "resolver reply {:?}",
                a.chat
            );

            // Persistent data is saved with the player and comes back on the next join.
            let set = check(&mut a, &mut b, "pdata pdcset", "pdcset").await;
            assert_eq!(set, "pdcset 42");
            drop(a);
            b.poll_for(Duration::from_millis(1500)).await.unwrap();
            let mut a = Bot::connect(addr, "Alice").await.unwrap();
            settle(&mut a, &mut b, 1000).await;
            let get = check(&mut a, &mut b, "pdata pdcget", "pdcget").await;
            assert_eq!(get, "pdcget visits=42 tags=[a, b]");
        });
    let s = handle.stats.lock().clone();
    assert_eq!(s.plugin_errors, 0, "plugin logged errors");
    handle.shutdown();
}
