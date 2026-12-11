// Mannequins, the wither bar, ranged attacks and the real end dragon fight through the bridge.

use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_protocol::packets::play::{BossEvent, BossEventOp, SystemChat};
use magnetite_protocol::{Decode, Packet};
use magnetite_world::ChunkPos;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What player zero got while the checks ran.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
    bars: Vec<BossEventOp>,
}

fn look(s: &mut TestServer, seen: &mut Seen) {
    for b in s.packets(0) {
        let mut r = b.as_slice();
        let Ok(id) = magnetite_protocol::read_varint(&mut r) else {
            continue;
        };
        if id == SystemChat::ID
            && let Ok(c) = SystemChat::decode(&mut r)
        {
            let line = magnetite_command::lang::render(&c.message);
            if line.starts_with("md ") {
                seen.lines.push(line);
            }
        } else if id == BossEvent::ID
            && let Ok(p) = BossEvent::decode(&mut r)
        {
            seen.bars.push(p.op);
        }
    }
}

// Right clicks the top of a block with the main hand, like a client.
fn use_on_ground(s: &mut TestServer, pid: i32, at: [i32; 3]) {
    let p = magnetite_protocol::packets::play::UseItemOn {
        hand: 0,
        pos: magnetite_protocol::types::BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = p.to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).expect("packet id");
    s.game.views[&pid]
        .link
        .inbound
        .push(magnetite_protocol::packets::play::Inbound::Other(
            id,
            r.to_vec(),
        ));
}

#[test]
fn plugins_use_mannequins_boss_bars_goals_and_the_dragon_fight() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "plugins_use_mannequins_boss_bars_goals_and_the_dragon_fight",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let alive = watchdog("mannequin and dragon");
    let mut s = TestServer::with_config("mannequin-dragon-jvm", |c| {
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
    let y = s.game.spawn[1].floor() as i32;
    for l in [
        "gamerule spawn_mobs false".to_owned(),
        "gamemode creative p0".to_owned(),
        format!("tp p0 0.5 {y} 0.5"),
        format!("fill 20 {y} 0 22 {} 2 minecraft:water", y + 4),
    ] {
        s.game.console.push(l);
    }
    for _ in 0..4 {
        s.tick();
    }
    let id = *s.game.views.keys().next().expect("p0 joined");
    // The detached client never confirms the teleport, so the server stops waiting for it.
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    s.game.views[&id]
        .link
        .inbound
        .push(magnetite_protocol::packets::play::Inbound::ChatCommand(
            "mt mannequindragon".into(),
        ));
    let mut seen = Seen::default();
    let start = Instant::now();
    let mut used = false;
    while start.elapsed() < Duration::from_secs(150) && !seen.lines.iter().any(|l| l == "md done") {
        s.tick();
        look(&mut s, &mut seen);
        // Once the plugin handed over the egg the player uses it on the ground, like a client.
        if !used && seen.lines.iter().any(|l| l.starts_with("md egg")) {
            used = true;
            use_on_ground(&mut s, id, [-3, y - 1, 3]);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(alive);
    let lines = &seen.lines;
    println!("{lines:#?}");
    for want in [
        "md mannequin true entity.minecraft.mannequin.label RIGHT 127 false Steve true Shop LEFT 126 true \
         SNEAKING rejected true 5 true entity.minecraft.mannequin.label",
        "md wither bar PURPLE SOLID true false true BLUE SEGMENTED_10 true 0.5 rejected true",
        "md ranged sent",
        "md switches true false false",
        "md cows COW COW",
        "md goal true false true true",
        "md later ranged true true",
        "md later bar true true true true Boss Bar",
        "md later switches true true true",
        "md later goal true true",
        "md stand life 40 false",
        "md egg PIG_SPAWN_EGG",
        "md later life true false true",
        "md dragon early NONE PINK true true 0",
        "md dragon true true true RED false true true true true true true rejected false NONE true",
        "md done",
    ] {
        assert!(
            lines.iter().any(|l| l == want),
            "missing {want} in {lines:#?}"
        );
    }
    // The stand the plugin set on fire burned twice, and the egg made a mannequin with its profile.
    let mut burnt = None;
    let mut egg = None;
    for i in s.game.entities.ids() {
        let Some(e) = s.game.ent(i) else {
            continue;
        };
        let named = format!(
            "{:?}",
            e.meta
                .get(magnetite_data::entity_data::entity::DATA_CUSTOM_NAME.index)
        );
        if e.kind.name == "minecraft:armor_stand" && named.contains("Burning") {
            burnt = e.stand_health();
        }
        if e.kind.name == "minecraft:mannequin"
            && let magnetite_protocol::types::ProfileData::Partial(p) =
                e.mannequin_profile().profile
            && p.name.as_deref() == Some("Plugin")
        {
            egg = Some(i);
        }
    }
    assert_eq!(burnt, Some(12.0), "two burns of four points");
    assert!(egg.is_some(), "the egg made the mannequin of the plugin");
    // The wither bar reached the player blue with fog as set by the plugin, the dragon bar pink.
    let adds: Vec<(i32, i32, u8)> = seen
        .bars
        .iter()
        .filter_map(|o| match o {
            BossEventOp::Add {
                color,
                overlay,
                flags,
                ..
            } => Some((*color, *overlay, *flags)),
            _ => None,
        })
        .collect();
    assert!(adds.contains(&(1, 2, 1 | 4)), "{:?}", seen.bars);
    assert!(adds.contains(&(0, 0, 2 | 4)), "{:?}", seen.bars);
    assert!(
        seen.bars
            .contains(&BossEventOp::UpdateName(magnetite_text::Component::text(
                "Boss Bar"
            ))),
        "{:?}",
        seen.bars
    );
    assert!(
        seen.bars.contains(&BossEventOp::UpdateStyle {
            color: 2,
            overlay: 0
        }),
        "{:?}",
        seen.bars
    );
}
