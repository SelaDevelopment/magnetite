// Player action events through the Java bridge. Needs cargo xtask java and starts one JVM.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::config::ClientInformation;
use magnetite_protocol::packets::play::{self, PlayerAbilitiesIn, RecipeBookAdd, SystemChat};
use magnetite_protocol::types::ItemStack;
use magnetite_protocol::{Decode, Encode, Packet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// Chat lines and recipe book flags player zero got so far.
#[derive(Default)]
struct Seen {
    chat: Vec<String>,
    recipe_flags: Vec<u8>,
}

fn gather(s: &mut TestServer, all: &mut Seen) {
    for b in s.packets(0) {
        let mut r = b.as_slice();
        let Ok(pid) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if pid == SystemChat::ID
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            all.chat.push(magnetite_command::lang::render(&c.message));
        } else if pid == RecipeBookAdd::ID
            && let Ok(a) = RecipeBookAdd::decode(&mut r)
        {
            all.recipe_flags.extend(a.entries.iter().map(|e| e.flags));
        }
    }
}

// Ticks until a chat line starts with each prefix, returning everything seen meanwhile.
fn until_all(s: &mut TestServer, prefixes: &[&str]) -> Seen {
    let mut all = Seen::default();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        s.tick();
        gather(s, &mut all);
        if prefixes
            .iter()
            .all(|p| all.chat.iter().any(|l| l.starts_with(p)))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    all
}

fn until(s: &mut TestServer, prefix: &str) -> Seen {
    until_all(s, &[prefix])
}

fn has(seen: &Seen, line: &str) -> bool {
    seen.chat.iter().any(|l| l == line)
}

fn console(s: &mut TestServer, line: &str) {
    s.game.console.push(line.to_owned());
}

fn send(s: &mut TestServer, id: i32, packet: play::Inbound) {
    s.game.views[&id].link.inbound.push(packet);
}

#[test]
fn player_action_events_reach_plugin_listeners() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "player_action_events_reach_plugin_listeners",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("player event");
    let mut s = TestServer::with_config("player-events", |c| {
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
    // With plugins the join finishes over the next ticks.
    let start = Instant::now();
    while s.game.views.is_empty() && start.elapsed() < Duration::from_secs(20) {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    until(&mut s, "Hello ");
    console(&mut s, "mt flag pevents on");
    for _ in 0..5 {
        s.tick();
    }
    s.drain();

    // A cancelled flight toggle leaves the player on the ground.
    console(&mut s, "gamemode creative p0");
    for _ in 0..5 {
        s.tick();
    }
    send(
        &mut s,
        id,
        play::Inbound::PlayerAbilities(PlayerAbilitiesIn { flying: true }),
    );
    let seen = until(&mut s, "pe flight");
    assert!(has(&seen, "pe flight true"), "{:?}", seen.chat);
    let host = &s
        .game
        .entities
        .get(id)
        .and_then(|e| e.player())
        .unwrap()
        .host;
    let flags = host.flags.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        flags & crate::host::flag::FLYING,
        0,
        "the toggle was cancelled"
    );

    // The arm swing event comes first and its cancel stops the swing.
    send(&mut s, id, play::Inbound::Punch);
    let seen = until(&mut s, "pe swing");
    assert!(has(&seen, "pe swing HAND"), "{:?}", seen.chat);

    // A changed swap puts the listener item in the main hand.
    console(&mut s, "gamemode survival p0");
    for _ in 0..3 {
        s.tick();
    }
    let stone = ItemStack::new(magnetite_inventory::stack::item_id("minecraft:stone"), 3);
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        let sel = p.inventory.selected;
        p.inventory.slots[sel] = stone.clone();
        p.inventory.slots[40] = ItemStack::empty();
    }
    let mut body = Vec::new();
    play::PlayerAction {
        action: play::player_action_kind::SWAP_ITEM_WITH_OFFHAND,
        pos: Default::default(),
        face: 0,
        sequence: 0,
    }
    .encode(&mut body);
    send(
        &mut s,
        id,
        play::Inbound::Other(
            magnetite_data::packets::play::serverbound::PLAYER_ACTION,
            body,
        ),
    );
    let seen = until(&mut s, "pe swap");
    assert!(has(&seen, "pe swap AIR STONE"), "{:?}", seen.chat);
    let (main, off) = {
        let p = s.game.entities.get(id).and_then(|e| e.player()).unwrap();
        let sel = p.inventory.selected;
        (
            p.inventory.slots[sel].clone(),
            p.inventory.slots[40].clone(),
        )
    };
    assert_eq!(
        main.item,
        magnetite_inventory::stack::item_id("minecraft:diamond")
    );
    assert_eq!(off, stone, "the off hand gets the main hand item");

    // A hidden recipe toast keeps only the highlight bit.
    console(&mut s, "recipe give p0 minecraft:netherite_block");
    let seen = until(&mut s, "pe recipe");
    assert!(
        has(&seen, "pe recipe minecraft:netherite_block"),
        "{:?}",
        seen.chat
    );
    assert!(seen.recipe_flags.contains(&2), "{:?}", seen.recipe_flags);
    assert!(!seen.recipe_flags.contains(&3), "{:?}", seen.recipe_flags);

    // The advancement event replaces the announcement everyone gets.
    console(
        &mut s,
        "advancement grant p0 only minecraft:story/mine_stone",
    );
    let seen = until(&mut s, "pe advancement");
    assert!(
        has(&seen, "pe advancement minecraft:story/mine_stone"),
        "{:?}",
        seen.chat
    );

    // A level change is seen with the new level in place.
    console(&mut s, "xp add p0 5 levels");
    let seen = until(&mut s, "pe level");
    assert!(has(&seen, "pe level 0 5 now 5"), "{:?}", seen.chat);

    // Client settings fire before they apply.
    send(
        &mut s,
        id,
        play::Inbound::ClientInformation(ClientInformation {
            language: "fr_fr".into(),
            view_distance: 8,
            chat_visibility: 0,
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: 0,
            text_filtering: false,
            allows_listing: true,
            particle_status: 0,
        }),
    );
    let seen = until_all(&mut s, &["pe locale", "pe hand"]);
    assert!(
        seen.chat
            .iter()
            .any(|l| l.starts_with("pe locale fr_fr was ")),
        "{:?}",
        seen.chat
    );
    assert!(has(&seen, "pe hand LEFT"), "{:?}", seen.chat);

    bridge.shutdown();
    drop(alive);
}
