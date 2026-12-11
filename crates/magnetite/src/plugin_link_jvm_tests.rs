// Profile, simulation distance, merchant trades and block updates through the Java bridge.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{self, BlockEntityData, OpenScreen, SystemChat};
use magnetite_protocol::types::HashedStack;
use magnetite_protocol::{Decode, Encode, Packet};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What player zero was sent that the test looks at.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
    windows: Vec<i32>,
    block_texts: Vec<String>,
}

fn look(s: &mut TestServer, seen: &mut Seen) {
    for b in s.packets(0) {
        let mut r = b.as_slice();
        let Ok(id) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if id == SystemChat::ID {
            if let Ok(c) = SystemChat::decode(&mut r) {
                let line = magnetite_command::lang::render(&c.message);
                if line.starts_with("link ") {
                    seen.lines.push(line);
                }
            }
        } else if id == OpenScreen::ID {
            if let Ok(o) = OpenScreen::decode(&mut r) {
                seen.windows.push(o.container_id);
            }
        } else if id == BlockEntityData::ID
            && let Ok(p) = BlockEntityData::decode(&mut r)
        {
            seen.block_texts.push(format!("{:?}", p.tag));
        }
    }
}

fn run_until(s: &mut TestServer, seen: &mut Seen, until: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) && !seen.lines.iter().any(|l| l == until) {
        s.tick();
        look(s, seen);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn plugins_change_profiles_distances_merchants_and_block_updates_through_the_bridge() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_change_profiles_distances_merchants_and_block_updates_through_the_bridge",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("link");
    let mut s = TestServer::with_config("player-link", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    let plugins = PathBuf::from(&s.game.config.plugins_dir);
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(&plugin, plugins.join(plugin.file_name().unwrap())).unwrap();
    crate::world_access::open(&s.game.chunks);
    crate::plugin_events::mark_main();
    s.game.start_bridge();
    assert!(s.game.bridge.is_some(), "the bridge did not start");
    s.join(0, 1, true);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    let link = s.game.views[&id].link.clone();
    link.inbound
        .push(play::Inbound::ChatCommand("mt link".into()));
    let mut seen = Seen::default();
    run_until(&mut s, &mut seen, "link done");
    for want in [
        "link profile true true",
        "link proxy null",
        "link merchant true",
        "link sim 5",
        "link snapshot true",
        "link done",
    ] {
        assert!(
            seen.lines.iter().any(|l| l == want),
            "missing {want:?} in {:#?}",
            seen.lines
        );
    }
    // The client got the plugin snapshot of the sign, not the live block entity.
    assert!(
        seen.block_texts.iter().any(|t| t.contains("Snap")),
        "{:?}",
        seen.block_texts
    );
    // The profile, the distance and the open menu are real Rust state.
    let e = s.game.entities.get(id).expect("player");
    let p = e.player().expect("player");
    assert_eq!(p.plugin.sim_distance, Some(5));
    let entry = s.game.info_entry(id, &link);
    assert!(entry.properties.iter().any(|x| x.value == "mt-skin"));
    // Trading once in the plugin merchant counts a use on the Java recipe.
    let window = *seen.windows.last().expect("the trading menu opened");
    let mut b = Vec::new();
    play::SelectTrade { item: 0 }.encode(&mut b);
    link.inbound
        .push(play::Inbound::Other(play::SelectTrade::ID, b));
    s.tick();
    let mut b = Vec::new();
    play::ContainerClick {
        container_id: window,
        state_id: 0,
        slot: 2,
        button: 0,
        input: 0,
        changed_slots: Vec::new(),
        carried: HashedStack::Empty,
    }
    .encode(&mut b);
    link.inbound
        .push(play::Inbound::Other(play::ContainerClick::ID, b));
    for _ in 0..3 {
        s.tick();
    }
    look(&mut s, &mut seen);
    link.inbound
        .push(play::Inbound::ChatCommand("mt link uses".into()));
    run_until(&mut s, &mut seen, "link uses 1");
    drop(alive);
    assert!(
        seen.lines.iter().any(|l| l == "link uses 1"),
        "{:#?}",
        seen.lines
    );
}
