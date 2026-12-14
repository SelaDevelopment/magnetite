// The Paper data component API through the Java bridge. Needs cargo xtask java and one JVM.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_inventory::stack;
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::types::ComponentValue;
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn chat(s: &mut TestServer) -> Vec<String> {
    let mut out = Vec::new();
    for b in s.packets(0) {
        let mut r = b.as_slice();
        if magnetite_protocol::read_varint(&mut r).ok() == Some(SystemChat::ID)
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            // The item a message shows on hover keeps its components.
            if let Some(magnetite_text::HoverEvent::Other(item)) = c.message.style.hover.as_deref()
            {
                out.push(format!(
                    "dc shows {}",
                    magnetite_nbt::Tag::Compound(item.clone())
                ));
            }
            out.push(magnetite_command::lang::render(&c.message));
        }
    }
    out
}

#[test]
fn plugins_read_and_write_item_data_components() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_read_and_write_item_data_components",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    let alive = watchdog("data component");
    let mut s = TestServer::with_config("data-components", |c| {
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
    s.join(0, 1, false);
    for _ in 0..5 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(play::Inbound::ChatCommand("mt components".into()));
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !lines.iter().any(|l: &String| l == "dc done")
    {
        s.tick();
        lines.extend(chat(&mut s).into_iter().filter(|l| l.starts_with("dc ")));
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    let want = [
        "dc default 1561 true false",
        "dc repair true false",
        "dc set 10 Edge true false true",
        "dc meta Edge true",
        "dc reset true false",
        "dc copy Edge false",
        "dc matches true false",
        "dc default again false",
        "dc food 4 9 16",
        "dc type 4 true true",
        "dc stick HEAD 4.0 magnetite:wand",
        "dc bundle Edge 10",
        "dc bytes true Edge",
        "dc many 3 true true true",
        "dc yaml true true true true",
        "dc saved 10",
        "dc empty refused",
        "dc hover",
        "dc hovered true",
        "dc names Edge block.minecraft.stone",
        "dc use 72000 32 140 0",
        "dc similar true true true true false true",
        "dc player false true",
        "dc held 10 Edge true",
        "dc done",
    ];
    for w in want {
        assert!(lines.iter().any(|l| l == w), "missing {w:?} in {lines:#?}");
    }
    let shows = lines.iter().find(|l| l.starts_with("dc shows "));
    let shows = shows.expect("the hover reached the player");
    for part in [
        "show_item",
        "minecraft:paper",
        "gold",
        "minecraft:unbreaking",
        "magnetite:seat",
    ] {
        assert!(shows.contains(part), "missing {part} in {shows}");
    }
    // The stack in the hotbar is a real Rust item with the components the plugin set.
    let e = s.game.entities.get(id).expect("player");
    let p = e.player().expect("player");
    let held = &p.inventory.slots[0];
    assert!(stack::is(held, "minecraft:diamond_sword"), "{held:?}");
    assert_eq!(stack::damage(held), 10);
    assert!(stack::component(held, "unbreakable").is_some());
    assert!(matches!(
        stack::component(held, "custom_name"),
        Some(ComponentValue::Text(_))
    ));
    assert!(matches!(
        stack::component(held, "lore"),
        Some(ComponentValue::Lore(l)) if l.len() == 1
    ));
}
