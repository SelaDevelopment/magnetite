// In process checks of the container ops of plugins.

use super::{op, reach};
use crate::game::test_server::TestServer;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;

const CHEST: &str = "minecraft:chests/simple_dungeon";

// A server with the chunks around the spawn loaded.
fn server(name: &str) -> (TestServer, [i32; 3]) {
    let mut s = TestServer::new(name);
    let sp = s.game.spawn.map(|v| v.floor() as i32);
    for x in -1..=1 {
        for z in -1..=1 {
            let at = ChunkPos::new((sp[0] >> 4) + x, (sp[2] >> 4) + z);
            s.game.ensure_chunk(at);
        }
    }
    (s, [sp[0] + 2, sp[1], sp[2]])
}

// One host call in the main window.
fn call(s: &TestServer, op: i32, w: WireWriter) -> Result<Vec<u8>, i32> {
    crate::world_access::open(&s.game.chunks);
    crate::world_access::bind(&s.game);
    let r = s.game.host.host_call(op, 0, &w.finish());
    crate::world_access::unbind();
    r
}

fn items(r: &mut WireReader) -> Vec<ItemStack> {
    let n = r.int().expect("count");
    (0..n)
        .map(|_| crate::plugin_events::parse_item(r.bytes().expect("item")))
        .collect()
}

// Reads a container block.
fn read(s: &TestServer, at: [i32; 3], how: Option<(i32, i32)>) -> Vec<ItemStack> {
    let mut w = WireWriter::new();
    w.int(at[0]).int(at[1]).int(at[2]);
    if let Some((how, slot)) = how {
        w.int(how).int(slot);
    }
    let out = call(s, op::BLOCK_ITEMS, w).expect("a container");
    let mut r = WireReader::new(&out);
    assert_eq!(r.str(), Some("minecraft:chest"));
    items(&mut r)
}

fn put(s: &TestServer, at: [i32; 3], slot: i32, item: &ItemStack) {
    let mut w = WireWriter::new();
    w.int(at[0]).int(at[1]).int(at[2]).int(slot);
    crate::plugin_events::item(&mut w, item);
    call(s, op::BLOCK_SLOT_SET, w).expect("queued");
}

// Rolls the drops of a block with an empty hand.
fn drops(s: &TestServer, at: [i32; 3], entity: Option<i32>) -> i32 {
    let mut w = WireWriter::new();
    w.int(at[0]).int(at[1]).int(at[2]);
    crate::plugin_events::item(&mut w, &ItemStack::empty());
    if let Some(e) = entity {
        w.int(e);
    }
    let out = call(s, op::BLOCK_DROPS, w).expect("drops");
    items(&mut WireReader::new(&out))
        .iter()
        .map(|i| i.count)
        .sum()
}

#[test]
fn drops_know_the_entity_a_plugin_gave() {
    let (mut s, at) = server("host-drops");
    let place = format!(
        "setblock {} {} {} minecraft:snow[layers=2]",
        at[0], at[1], at[2]
    );
    s.game.run_command(None, &place);
    // Snow only drops when somebody breaks it.
    assert_eq!(drops(&s, at, None), 0);
    assert_eq!(drops(&s, at, Some(-1)), 0);
    let cow = s
        .game
        .summon("minecraft:cow", at.map(f64::from))
        .expect("cow");
    assert_eq!(drops(&s, at, Some(cow)), 2);
    // A tile worker reads no entities.
    crate::world_access::open(&s.game.chunks);
    let empty = ItemStack::empty();
    let read = |who| crate::world_access::drops(0, at, &empty, who, None).map(|d| d.len());
    assert_eq!((read(None), read(Some(cow))), (Some(0), Some(1)));
}

fn sealed(s: &mut TestServer, at: [i32; 3]) -> bool {
    s.game.with_level(|l| {
        let be = magnetite_block::Level::block_entity(l, at);
        be.is_some_and(|b| b.data.contains_key("LootTable"))
    })
}

fn filled(items: &[ItemStack]) -> usize {
    items.iter().filter(|i| !i.is_empty()).count()
}

// Puts a double chest that faces north with loot in both halves and names them in slot order.
fn double(s: &mut TestServer, at: [i32; 3], table: &str) -> [[i32; 3]; 2] {
    let halves = [at, [at[0] - 1, at[1], at[2]]];
    for (p, side) in halves.iter().zip(["right", "left"]) {
        let line = format!("setblock {} {} {} minecraft:air", p[0], p[1], p[2]);
        s.game.run_command(None, &line);
        let line = format!(
            "setblock {} {} {} minecraft:chest[facing=north,type={side}]{{LootTable:\"{table}\",LootTableSeed:7L}}",
            p[0], p[1], p[2]
        );
        s.game.run_command(None, &line);
    }
    assert!(sealed(s, halves[0]) && sealed(s, halves[1]));
    halves
}

#[test]
fn a_single_chest_rolls_on_slots_and_empty_checks() {
    let (mut s, at) = server("reads-single");
    let line = format!(
        "setblock {} {} {} minecraft:chest{{LootTable:\"{CHEST}\",LootTableSeed:7L}}",
        at[0], at[1], at[2]
    );
    let place = |s: &mut TestServer| {
        let air = format!("setblock {} {} {} minecraft:air", at[0], at[1], at[2]);
        s.game.run_command(None, &air);
        s.game.run_command(None, &line);
        assert!(sealed(s, at));
    };
    place(&mut s);
    for how in [None, Some((reach::CONTENTS, 0))] {
        assert_eq!(filled(&read(&s, at, how)), 0);
        assert!(sealed(&mut s, at), "{how:?}");
    }
    for how in [reach::EMPTY, reach::SLOT, reach::EVERY] {
        place(&mut s);
        assert!(filled(&read(&s, at, Some((how, 3)))) > 0);
        assert!(!sealed(&mut s, at), "{how}");
    }
}

#[test]
fn a_double_chest_rolls_the_halves_a_read_reaches() {
    let (mut s, at) = server("reads-double");
    let [first, second] = double(&mut s, at, CHEST);
    // Opening the inventory of either half rolls nothing.
    assert_eq!(read(&s, second, None).len(), 54);
    assert!(sealed(&mut s, first) && sealed(&mut s, second));
    // One slot rolls the half that holds it.
    let seen = read(&s, first, Some((reach::SLOT, 30)));
    assert!(sealed(&mut s, first) && !sealed(&mut s, second));
    assert_eq!(filled(&seen[..27]), 0);
    assert!(filled(&seen[27..]) > 0);
    // An empty check stops at the first half that holds something.
    let [first, second] = double(&mut s, at, CHEST);
    read(&s, second, Some((reach::EMPTY, 0)));
    assert!(!sealed(&mut s, first) && sealed(&mut s, second));
    let [first, second] = double(&mut s, at, "minecraft:empty");
    read(&s, second, Some((reach::EMPTY, 0)));
    assert!(!sealed(&mut s, first) && !sealed(&mut s, second));
    // The whole contents of a double chest come slot by slot.
    let [first, second] = double(&mut s, at, CHEST);
    let seen = read(&s, first, Some((reach::CONTENTS, 0)));
    assert!(!sealed(&mut s, first) && !sealed(&mut s, second));
    assert!(filled(&seen[..27]) > 0 && filled(&seen[27..]) > 0);
}

#[test]
fn queued_writes_keep_their_slot_in_a_double_chest() {
    let (mut s, at) = server("reads-queued");
    let [first, second] = double(&mut s, at, CHEST);
    let stone = magnetite_data::registries::ITEM.id("stone").expect("stone") as i32;
    // Slot numbers count through both halves.
    put(&s, second, 2, &ItemStack::new(stone, 5));
    let seen = read(&s, first, None);
    assert_eq!((seen[2].item, seen[2].count), (stone, 5));
    assert!(seen[29].is_empty());
    s.game.apply_host_ops();
    assert!(!sealed(&mut s, first) && sealed(&mut s, second));
    let seen = read(&s, second, None);
    assert_eq!((seen[2].item, seen[2].count), (stone, 5));
    assert!(filled(&seen[..27]) > 1, "the loot stays beside the write");
}

#[test]
fn a_chest_minecart_rolls_on_slots_only() {
    let (mut s, at) = server("reads-cart");
    let line = format!(
        "summon minecraft:chest_minecart {} {} {} {{LootTable:\"{CHEST}\",LootTableSeed:7L}}",
        at[0], at[1], at[2]
    );
    s.game.run_command(None, &line);
    let id = s
        .game
        .entities
        .ids()
        .into_iter()
        .find(|id| {
            let e = s.game.ent(*id);
            e.is_some_and(|e| e.kind.name == "minecraft:chest_minecart")
        })
        .expect("minecart");
    let ask = |s: &TestServer, sub: i32| {
        let mut w = WireWriter::new();
        w.int(id).int(sub);
        let out = call(s, op::THING_ITEMS, w).expect("slots");
        filled(&items(&mut WireReader::new(&out)))
    };
    assert_eq!(ask(&s, 0), 0);
    let held = |s: &TestServer| s.game.ent(id).is_some_and(crate::plugin_entity_ext::sealed);
    assert!(held(&s));
    let rolled = ask(&s, 2);
    assert!(rolled > 0 && !held(&s));
    assert_eq!(ask(&s, 0), rolled);
}

// The data of an entity as a plugin reads it.
fn data(s: &TestServer, id: i32, any: bool) -> Option<(String, Compound)> {
    let mut w = WireWriter::new();
    w.int(id);
    if any {
        w.int(1);
    }
    let out = call(s, op::MOB_DATA, w).ok()?;
    let mut r = WireReader::new(&out);
    let kind = r.str()?.to_owned();
    let mut saved = r.bytes()?;
    let tag = magnetite_nbt::read_network(&mut saved).ok()??;
    Some((kind, tag.as_compound()?.clone()))
}

#[test]
fn every_entity_has_data_a_plugin_can_read() {
    let (mut s, at) = server("host-data");
    s.join(0, 1, false);
    s.tick();
    let player = *s.game.views.keys().next().expect("player");
    let there = at.map(f64::from);
    let bolt = s
        .game
        .summon("minecraft:lightning_bolt", there)
        .expect("bolt");
    let cow = s.game.summon("minecraft:cow", there).expect("cow");
    assert!(
        data(&s, player, false).is_none(),
        "players are never copied"
    );
    assert!(data(&s, bolt, false).is_none());
    let (kind, tag) = data(&s, player, true).expect("player data");
    assert_eq!(kind, "minecraft:player");
    assert!(tag.contains_key("Inventory") || tag.contains_key("foodLevel"));
    let (kind, tag) = data(&s, bolt, true).expect("bolt data");
    assert_eq!(kind, "minecraft:lightning_bolt");
    assert!(tag.contains_key("Motion"));
    assert_eq!(data(&s, cow, true), data(&s, cow, false));
}
