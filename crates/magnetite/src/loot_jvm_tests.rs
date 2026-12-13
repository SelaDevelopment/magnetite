// Loot tables and their events through a real plugin, with a chest, minecarts, a hopper and plugin rolls.

use super::hook_event_tests::{alive, click, command, spot, ticks};
use crate::game::test_server::TestServer;
use crate::vanilla::jvm_test_libs::{artifacts, watchdog};
use magnetite_entity::loot::{place_in_slots, roll_loot_seeded};
use magnetite_entity::{LootContext, Rng};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{Inbound, Interact};
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;
use std::path::PathBuf;

const CHEST: &str = "minecraft:chests/simple_dungeon";

fn bedrock() -> i32 {
    magnetite_data::registries::ITEM.id("bedrock").unwrap() as i32
}

// Saved data of the block entity at a position.
fn saved(s: &TestServer, at: [i32; 3]) -> Compound {
    let cell = s.game.chunks.get(&ChunkPos::new(at[0] >> 4, at[2] >> 4));
    // Safe because this runs on the tick thread outside the stages.
    let c = unsafe { cell.expect("chunk").get() };
    let key = magnetite_world::local_key(at[0], at[1], at[2]);
    c.block_entities
        .get(&key)
        .expect("block entity")
        .data
        .clone()
}

fn stored(data: &Compound) -> Vec<ItemStack> {
    let Some(Tag::List(list)) = data.get("Items") else {
        return Vec::new();
    };
    let each = list.iter().filter_map(Tag::as_compound);
    each.filter_map(magnetite_entity::item_from_nbt).collect()
}

fn total(items: &[ItemStack]) -> i32 {
    items.iter().map(|s| s.count).sum()
}

// What the roll of the test plugin answers, from the same random without Java.
fn expected() -> String {
    let mut r = Rng::new(5);
    let ctx = LootContext {
        origin: Some([0.5, 64.0, 0.5]),
        ..Default::default()
    };
    let roll = |r: &mut Rng| roll_loot_seeded(CHEST, &ctx, r);
    let first = total(&roll(&mut r));
    let second = total(&roll(&mut r));
    let mut filled = roll(&mut r);
    // The listener draws once from the context random and adds a block.
    r.next_int(10);
    filled.push(ItemStack::new(bedrock(), 1));
    let placed = place_in_slots(filled, (0..27).collect(), &mut r);
    let third: i32 = placed.iter().map(|(_, s)| s.count).sum();
    format!(
        "loot {first} {second} {third} {} tool COBBLESTONE 1 true false",
        r.next_long()
    )
}

#[test]
fn loot_events_and_plugin_rolls_reach_plugins() {
    if !crate::game::test_server::own_jvm_process(
        module_path!(),
        "loot_events_and_plugin_rolls_reach_plugins",
    ) {
        return;
    }
    let Some((bundle, plugin)) = artifacts() else {
        return;
    };
    // A deadlock would hang the whole test binary, so a watchdog ends it instead.
    let dog = watchdog("loot event");
    let mut s = TestServer::with_config("loot-events", |c| {
        c.plugins = true;
        c.libraries_dir = bundle.display().to_string();
        c.plugins_dir = c.server_dir.join("plugins").display().to_string();
    });
    for x in -3..=3 {
        for z in -3..=3 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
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
    ticks(&mut s, 5);
    let id = *s.game.views.keys().next().expect("p0 joined");
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    s.drain();
    // No mob may shoot the player meanwhile.
    s.game.run_command(None, "difficulty peaceful");
    command(&mut s, id, "mt loot on", "loot on");
    let feet = s.game.entities.get(id).map(|e| e.pos).expect("player");
    let f = [
        feet.x.floor() as i32,
        feet.y.floor() as i32,
        feet.z.floor() as i32,
    ];

    // A plugin random draws exactly like the same random in Rust, through rolls, the event and the placement.
    assert_eq!(command(&mut s, id, "mt loot roll", "loot "), expected());

    // A player opens a sealed chest on a tile worker, and the listener adds a block to its loot.
    let table = format!("LootTable:\"{CHEST}\",LootTableSeed:5L");
    let chest = [f[0] + 2, f[1], f[2]];
    let placed = format!("setblock {} minecraft:chest{{{table}}}", spot(chest));
    s.game.run_command(None, &placed);
    click(&mut s, id, chest);
    let data = saved(&s, chest);
    assert!(!data.contains_key("LootTable"));
    let items = stored(&data);
    assert!(items.iter().any(|i| i.item == bedrock()), "{items:?}");
    let alone = roll_loot_seeded(CHEST, &LootContext::default(), &mut Rng::new(5));
    assert_eq!(total(&items), total(&alone) + 1);

    // A plugin that reads a sealed chest whole leaves the loot alone, and one slot rolls it with the event.
    let shut = [f[0], f[1], f[2] - 2];
    let placed = format!("setblock {} minecraft:chest{{{table}}}", spot(shut));
    s.game.run_command(None, &placed);
    let line = format!("mt loot peek {}", spot(shut));
    let seen = command(&mut s, id, &line, "loot ");
    assert_eq!(seen, format!("loot 0 {}", total(&alone) + 1));
    assert!(!saved(&s, shut).contains_key("LootTable"));

    // Drops know the entity a plugin gives, and snow only falls apart for somebody.
    let snow = [f[0], f[1], f[2] - 4];
    let placed = format!("setblock {} minecraft:snow[layers=2]", spot(snow));
    s.game.run_command(None, &placed);
    let line = format!("mt loot drops {}", spot(snow));
    assert_eq!(command(&mut s, id, &line, "loot "), "loot 0 2");

    // A sealed chest minecart fills the same way when the player opens it.
    let minecart = |s: &mut TestServer, at: [f64; 3]| {
        let line = format!(
            "summon minecraft:chest_minecart {} {} {} {{{table}}}",
            at[0], at[1], at[2]
        );
        s.game.run_command(None, &line);
        ticks(s, 1);
        alive(s, "minecraft:chest_minecart")
    };
    let carts = minecart(&mut s, [feet.x, feet.y, feet.z + 2.0]);
    let open = Interact {
        entity_id: carts[0],
        hand: magnetite_protocol::packets::play::EntityHand::Main,
        location: magnetite_protocol::types::LpVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        secondary_action: false,
    };
    let inbound = &s.game.views[&id].link.inbound;
    inbound.push(Inbound::Interact(open));
    ticks(&mut s, 2);
    let cart = s.game.entities.get(carts[0]).expect("minecart");
    let held = cart.chest_items().expect("chest minecart");
    assert!(held.iter().any(|i| i.item == bedrock()), "{held:?}");
    s.game
        .run_command(None, "kill @e[type=minecraft:chest_minecart]");
    ticks(&mut s, 1);

    // A hopper below a sealed chest minecart rolls the loot without a player, then pulls it.
    let hopper = [f[0] - 2, f[1], f[2]];
    s.game
        .run_command(None, &format!("setblock {} minecraft:hopper", spot(hopper)));
    let top = [
        f64::from(hopper[0]) + 0.5,
        f64::from(hopper[1]) + 1.0,
        f64::from(hopper[2]) + 0.5,
    ];
    let carts = minecart(&mut s, top);
    ticks(&mut s, 30);
    assert_eq!(carts.len(), 1);
    assert!(
        total(&stored(&saved(&s, hopper))) > 0,
        "the hopper pulls loot"
    );

    // One refused criterion stays undone, another one is granted.
    s.game
        .run_command(None, "advancement grant p0 only minecraft:story/mine_stone");
    s.game
        .run_command(None, "advancement grant p0 only minecraft:story/smelt_iron");
    let dump = command(&mut s, id, "mt loot", "loot ");
    let seen: Vec<&str> = dump.trim_start_matches("loot ").split(" | ").collect();
    for want in [
        "chests/simple_dungeon true nobody none true",
        "chests/simple_dungeon false p0 CHEST true",
        "chests/simple_dungeon false nobody CHEST true",
        "chests/simple_dungeon false p0 CHEST_MINECART true",
        "chests/simple_dungeon false nobody CHEST_MINECART true",
        "grant story/mine_stone get_stone",
        "grant story/smelt_iron iron",
    ] {
        assert!(seen.contains(&want), "{want} in {seen:?}");
    }
    assert_eq!(
        command(&mut s, id, "mt loot done", "loot "),
        "loot false true"
    );

    bridge.shutdown();
    drop(dog);
}
