// Paper commands and plugin commands through the Java bridge. Needs cargo xtask java.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{
    self, CommandSuggestion, CommandSuggestions, Commands, SystemChat,
};
use magnetite_protocol::types::command::CommandNodeKind;
use magnetite_protocol::{Decode, Packet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// Packets of one kind player i got, decoded, with the texts of system chat kept apart.
struct Seen {
    trees: Vec<Commands>,
    suggestions: Vec<CommandSuggestions>,
    chat: Vec<String>,
}

fn seen(s: &mut TestServer, i: usize) -> Seen {
    let mut out = Seen {
        trees: Vec::new(),
        suggestions: Vec::new(),
        chat: Vec::new(),
    };
    for b in s.packets(i) {
        let mut r = b.as_slice();
        let Ok(pid) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if pid == Commands::ID {
            out.trees.extend(Commands::decode(&mut r).ok());
        } else if pid == CommandSuggestions::ID {
            out.suggestions
                .extend(CommandSuggestions::decode(&mut r).ok());
        } else if pid == SystemChat::ID
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            out.chat.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

// Labels at the root of a command tree.
fn roots(tree: &Commands) -> Vec<String> {
    tree.nodes[tree.root as usize]
        .children
        .iter()
        .filter_map(|&c| match &tree.nodes[c as usize].kind {
            CommandNodeKind::Literal(l) => Some(l.clone()),
            _ => None,
        })
        .collect()
}

// Ticks until player i got something that passes, gathering what it got.
fn tick_until(s: &mut TestServer, i: usize, done: impl Fn(&Seen) -> bool) -> Seen {
    let mut all = Seen {
        trees: Vec::new(),
        suggestions: Vec::new(),
        chat: Vec::new(),
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        s.tick();
        let got = seen(s, i);
        all.trees.extend(got.trees);
        all.suggestions.extend(got.suggestions);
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
    tick_until(s, 0, |g| !g.chat.is_empty()).chat
}

fn suggest(s: &mut TestServer, id: i32, txn: i32, text: &str) -> CommandSuggestions {
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::CommandSuggestion(CommandSuggestion {
            id: txn,
            command: text.into(),
        }));
    let got = tick_until(s, 0, |g| g.suggestions.iter().any(|c| c.id == txn));
    got.suggestions
        .into_iter()
        .find(|c| c.id == txn)
        .unwrap_or_else(|| panic!("no suggestions for {text}"))
}

fn texts(s: &CommandSuggestions) -> Vec<&str> {
    s.suggestions.iter().map(|e| e.text.as_str()).collect()
}

#[test]
fn paper_commands_and_plugin_commands_complete_and_run() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "paper_commands_and_plugin_commands_complete_and_run",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("plugin command");
    let mut s = TestServer::with_config("plugin-commands", |c| {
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
    let first = tick_until(&mut s, 0, |g| !g.trees.is_empty());
    let id = *s.game.views.keys().next().expect("p0 joined");
    // The join greetings arrive over the next ticks.
    for _ in 0..5 {
        s.tick();
    }
    s.drain();

    // A non operator sees Paper commands for everyone, plugin commands and level zero ones.
    let tree = first.trees.last().expect("a command tree");
    let labels = roots(tree);
    for want in [
        "pl",
        "plugins",
        "bukkit:plugins",
        "version",
        "ver",
        "about",
        "help",
        "icanhasbukkit",
        "mt",
        "mtbrig",
        "msg",
        "minecraft:msg",
    ] {
        assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
    }
    for hidden in ["gamemode", "mspt", "paper", "restart", "bukkit:reload"] {
        assert!(
            !labels.iter().any(|l| l == hidden),
            "{hidden} in {labels:?}"
        );
    }

    let chat = command(&mut s, id, "pl");
    assert!(
        chat.iter().any(|l| l == "\u{2139} Server Plugins (1):"),
        "{chat:?}"
    );
    assert!(chat.iter().any(|l| l == " - MagnetiteTest"), "{chat:?}");

    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("version".into()));
    let chat = tick_until(&mut s, 0, |g| {
        g.chat
            .iter()
            .any(|l| l.starts_with("This server is running Magnetite version"))
    })
    .chat;
    assert!(
        chat.iter()
            .any(|l| l.starts_with("This server is running Magnetite version")),
        "{chat:?}"
    );

    let chat = command(&mut s, id, "help");
    assert!(
        chat.first()
            .is_some_and(|l| l.starts_with("--------- Help: Index")),
        "{chat:?}"
    );
    let chat = command(&mut s, id, "mt ping");
    assert!(chat.iter().any(|l| l.starts_with("pong")), "{chat:?}");
    let chat = command(&mut s, id, "mtbrig say hi");
    assert!(chat.iter().any(|l| l == "mtbrig say hi"), "{chat:?}");

    // Labels complete in Rust and arguments in Java. Like Brigadier, a typed label is not repeated.
    let pl = suggest(&mut s, id, 1, "/pl");
    assert_eq!(texts(&pl), ["plugins"]);
    assert_eq!((pl.start, pl.length), (1, 2));
    let p = suggest(&mut s, id, 6, "/p");
    assert!(
        texts(&p).contains(&"pl") && texts(&p).contains(&"plugins"),
        "{p:?}"
    );
    assert!(!texts(&p).contains(&"paper"), "{p:?}");
    let version = suggest(&mut s, id, 2, "/version Magn");
    assert_eq!(texts(&version), ["MagnetiteTest"]);
    assert_eq!((version.start, version.length), (9, 4));
    let help = suggest(&mut s, id, 3, "/help plu");
    assert!(texts(&help).contains(&"plugins"), "{help:?}");
    let mt = suggest(&mut s, id, 4, "/mt pi");
    assert_eq!(texts(&mt), ["ping"]);
    assert_eq!(mt.start, 4);
    // A Brigadier command keeps its own range and tooltip.
    let brig = suggest(&mut s, id, 5, "/mtbrig say hel");
    assert_eq!(texts(&brig), ["say hello"]);
    assert_eq!((brig.start, brig.length), (8, 7));
    let tip = brig.suggestions[0].tooltip.as_ref().expect("a tooltip");
    assert_eq!(magnetite_command::lang::render(tip), "greeting");

    // A plugin grant shows a vanilla command to a non operator, who may then run it.
    s.game
        .console
        .push("mt grant p0 minecraft.command.gamemode".into());
    let got = tick_until(&mut s, 0, |g| {
        g.trees
            .last()
            .is_some_and(|t| roots(t).iter().any(|l| l == "gamemode"))
    });
    let tree = got.trees.last().expect("a new tree after the grant");
    assert!(roots(tree).iter().any(|l| l == "gamemode"));
    assert!(!roots(tree).iter().any(|l| l == "gamerule"));
    let chat = command(&mut s, id, "gamemode creative");
    assert!(
        chat.iter()
            .any(|l| l == "Set own game mode to Creative Mode"),
        "{chat:?}"
    );
    let mode = s.game.entities.get(id).unwrap().player().unwrap().game_mode;
    assert_eq!(mode, magnetite_command::GameMode::Creative);

    bridge.shutdown();
    drop(alive);
}
