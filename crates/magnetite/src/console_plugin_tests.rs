// Console slash labels, plugin command completion, RCON output and the Paper debug subcommands.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{self, Commands, SystemChat};
use magnetite_protocol::types::command::CommandNodeKind;
use magnetite_protocol::{Decode, Packet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Seen {
    trees: Vec<Commands>,
    chat: Vec<String>,
}

fn seen(s: &mut TestServer) -> Seen {
    let mut out = Seen::default();
    for b in s.packets(0) {
        let mut r = b.as_slice();
        let Ok(pid) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if pid == Commands::ID {
            out.trees.extend(Commands::decode(&mut r).ok());
        } else if pid == SystemChat::ID
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            out.chat.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

// Ticks until the player got something that passes, gathering what it got.
fn tick_until(s: &mut TestServer, done: impl Fn(&Seen) -> bool) -> Seen {
    let mut all = Seen::default();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        s.tick();
        let got = seen(s);
        all.trees.extend(got.trees);
        all.chat.extend(got.chat);
        if done(&all) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    all
}

fn command(s: &mut TestServer, id: i32, line: &str) -> Vec<String> {
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand(line.into()));
    tick_until(s, |g| !g.chat.is_empty()).chat
}

// The literal children of a node.
fn literals(tree: &Commands, node: usize) -> Vec<String> {
    tree.nodes[node]
        .children
        .iter()
        .filter_map(|&c| match &tree.nodes[c as usize].kind {
            CommandNodeKind::Literal(l) => Some(l.clone()),
            _ => None,
        })
        .collect()
}

fn child(tree: &Commands, node: usize, name: &str) -> Option<usize> {
    tree.nodes[node]
        .children
        .iter()
        .map(|&c| c as usize)
        .find(|&c| matches!(&tree.nodes[c].kind, CommandNodeKind::Literal(l) if l == name))
}

// Runs an RCON line through the main window and returns the reply.
fn rcon(s: &mut TestServer, line: &str) -> String {
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    s.game.admin.rcon.push(crate::remote::RconCommand {
        line: line.into(),
        peer: ([127, 0, 0, 1], 40000).into(),
        reply,
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        s.tick();
        if let Ok(out) = rx.try_recv() {
            return out;
        }
    }
    panic!("no reply for {line}");
}

#[test]
fn console_rcon_command_tree_and_paper_debug_commands() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "console_rcon_command_tree_and_paper_debug_commands",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("console plugin");
    let mut s = TestServer::with_config("console-plugins", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    let Some(bridge) = s.game.bridge else {
        panic!("the bridge did not start");
    };
    s.join(0, 1, false);
    let first = tick_until(&mut s, |g| !g.trees.is_empty());
    let id = *s.game.views.keys().next().expect("p0 joined");
    for _ in 0..5 {
        s.tick();
    }
    s.drain();

    // AsyncPlayerSendCommandsEvent added a client only node and hid a vanilla command.
    let tree = first.trees.last().expect("a command tree");
    let root = tree.root as usize;
    let labels = literals(tree, root);
    assert!(labels.iter().any(|l| l == "mtsent"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "trigger"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "/mtwand"), "{labels:?}");
    let sent = child(tree, root, "mtsent").expect("mtsent");
    assert_eq!(literals(tree, sent), ["alpha"]);
    // The Bukkit and Brigadier commands kept their usual form.
    assert!(labels.iter().any(|l| l == "mt") && labels.iter().any(|l| l == "mtbrig"));

    // The console drops one slash, so two reach the plugin label that starts with one.
    s.game.console_line("//mtwand");
    let chat = tick_until(&mut s, |g| g.chat.iter().any(|l| l.starts_with("wand"))).chat;
    assert!(chat.iter().any(|l| l == "wand /mtwand CONSOLE"), "{chat:?}");

    // Console completion merges Java plugin commands with the vanilla ones.
    let (start, list) = s.game.console_suggest("mtr");
    assert_eq!(
        (start, list.as_slice()),
        (0, ["mtrcon".to_owned()].as_slice())
    );
    let (start, list) = s.game.console_suggest("mt pi");
    assert_eq!(start, 3);
    assert_eq!(list, ["ping"]);
    let (_, list) = s.game.console_suggest("tim");
    assert!(list.iter().any(|l| l == "time"), "{list:?}");
    let (_, list) = s.game.console_suggest("mtbrig say hel");
    assert_eq!(list, ["say hello"]);

    // RCON runs plugin commands as the remote console, with the vanilla command replying between.
    let out = rcon(&mut s, "mtrcon");
    assert!(
        out.starts_with("rcon true\ncomponentThe difficulty is "),
        "{out:?}"
    );
    assert!(out.ends_with("after\n"), "{out:?}");
    let out = rcon(&mut s, "//mtwand");
    assert_eq!(out, "wand /mtwand\n");
    s.drain();

    // The Paper debug subcommands, for an operator.
    s.game.console_line("op p0");
    for _ in 0..5 {
        s.tick();
    }
    s.drain();
    let chat = command(&mut s, id, "paper mobcaps");
    assert!(
        chat.iter()
            .any(|l| l.starts_with("Mobcaps for world: ") && l.ends_with(" spawnable chunks)")),
        "{chat:?}"
    );
    assert!(
        chat.iter()
            .any(|l| l.contains("  monster: ") && l.contains("  misc: n/a")),
        "{chat:?}"
    );
    let chat = command(&mut s, id, "paper chunkinfo");
    assert!(
        chat.iter()
            .any(|l| l.starts_with("Chunks in ") && l.ends_with(':')),
        "{chat:?}"
    );
    assert!(
        chat.iter().any(|l| l.starts_with("Total: ")
            && l.contains(" Inactive: 0 Full: ")
            && l.contains(" Block Ticking: 0 Entity Ticking: ")),
        "{chat:?}"
    );
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("paper fixlight 1".into()));
    let chat = tick_until(&mut s, |g| {
        g.chat
            .iter()
            .any(|l| l.starts_with("Relit ") && l.contains(" chunks. Took "))
    })
    .chat;
    assert_eq!(
        chat.first().map(String::as_str),
        Some("Relighting 9 chunks"),
        "{chat:?}"
    );
    assert_eq!(
        chat.iter()
            .filter(|l| l.starts_with("Relit chunk ["))
            .count(),
        9,
        "{chat:?}"
    );
    assert!(
        chat.iter()
            .any(|l| l.starts_with("Relit 9 chunks. Took ") && l.ends_with("ms")),
        "{chat:?}"
    );
    let chat = command(&mut s, id, "paper fixlight -1");
    assert_eq!(chat, ["Radius cannot be negative!"]);
    let chat = command(&mut s, id, "paper syncloadinfo");
    assert_eq!(
        chat,
        [
            "This command requires the server startup flag '-Dpaper.debug-sync-loads=true' to be set."
        ]
    );
    let chat = command(&mut s, id, "paper playermobcaps");
    assert_eq!(
        chat,
        ["Use '/paper mobcaps' for worlds where per-player mob spawning is disabled."]
    );

    bridge.shutdown();
    drop(alive);
}
