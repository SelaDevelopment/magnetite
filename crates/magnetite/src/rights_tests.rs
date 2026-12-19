// What the permissions of a player allow beside the operator level.

use crate::command_blocks::{Work, apply};
use crate::game::test_server::TestServer;
use crate::host::right;
use crate::menu_asks::tests::{beside, held, hold, put, run, send, server};
use magnetite_inventory::stack::{has, make};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{
    PickItemFromBlock, SetCommandBlock, SystemChat, UseItemOn,
};
use magnetite_protocol::types::{BlockPos, ItemStack};
use std::sync::atomic::Ordering;

fn creative(name: &str) -> (TestServer, i32) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    s.drain();
    (s, id)
}

// What plugins told about the player.
fn give(s: &TestServer, id: i32, rights: u32) {
    let p = s.game.host.player(id).expect("the player");
    p.rights.store(right::TOLD | rights, Ordering::Relaxed);
}

fn at([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

#[test]
fn command_blocks_need_the_level_or_the_permission() {
    let (mut s, id) = creative("rights-command-block");
    let pos = beside(&mut s, id);
    let [x, y, z] = pos;
    let set = format!("setblock {x} {y} {z} minecraft:command_block");
    s.game.run_console_capture(&set);
    let edit = SetCommandBlock {
        pos: at(pos),
        command: "say hi".into(),
        mode: 2,
        flags: 1,
    };
    let saved = |s: &mut TestServer| {
        let read = format!("data get block {x} {y} {z} Command");
        s.game.run_console_capture(&read).1.contains("say hi")
    };
    give(&s, id, 0);
    apply(&mut s.game, Work::Edit(id, edit.clone()));
    assert!(!saved(&mut s));
    give(&s, id, right::COMMAND_BLOCKS);
    apply(&mut s.game, Work::Edit(id, edit));
    assert!(saved(&mut s));
}

#[test]
fn selectors_need_the_level_or_the_permission() {
    let (mut s, id) = creative("rights-selectors");
    s.drain();
    let answers = |rights: u32| {
        give(&s, id, rights);
        let src = s.game.source_for(id).expect("a source");
        let sel = magnetite_command::selector::Selector::parse("@a").expect("a selector");
        sel.allowed(&src).is_ok()
    };
    assert!(!answers(0));
    assert!(answers(right::SELECTORS));
}

#[test]
fn the_debug_stick_works_for_some_in_every_mode() {
    let (mut s, id) = creative("rights-debug-stick");
    let pos = beside(&mut s, id);
    let [x, y, z] = pos;
    let set = format!("setblock {x} {y} {z} minecraft:oak_log");
    for (rights, mode, works) in [
        (0, "creative", false),
        (right::DEBUG_STICK, "creative", true),
        (right::DEBUG_STICK, "survival", false),
        (right::DEBUG_STICK_ALWAYS, "survival", true),
    ] {
        s.game.run_console_capture(&format!("gamemode {mode} @a"));
        s.game.run_console_capture(&set);
        s.tick();
        give(&s, id, rights);
        hold(&mut s, id, make("debug_stick", 1));
        let before = s.game.bs(pos);
        let packet = UseItemOn {
            hand: 0,
            pos: at(pos),
            face: 1,
            click_x: 0.5,
            click_y: 1.0,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet));
        s.tick();
        assert_eq!(s.game.bs(pos) != before, works, "{rights} in {mode}");
    }
}

#[test]
fn block_data_is_copied_and_placed_by_permission() {
    let (mut s, id) = creative("rights-data");
    let pos = beside(&mut s, id);
    let page = ("Page", Tag::Int(3));
    put(&mut s, pos, "minecraft:lectern", &[page]);
    let mut pick = |rights: u32| {
        give(&s, id, rights);
        hold(&mut s, id, ItemStack::empty());
        let packet = PickItemFromBlock {
            pos: at(pos),
            include_data: true,
        };
        run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet));
        has(&held(&mut s, id), "block_entity_data")
    };
    assert!(!pick(0));
    assert!(pick(right::COPY_DATA));
    let mut data = Compound::new();
    data.insert("id".into(), Tag::from("minecraft:mob_spawner"));
    data.insert("Delay".into(), Tag::Short(77));
    let mut parts = Compound::new();
    parts.insert("minecraft:block_entity_data".into(), Tag::Compound(data));
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::from("minecraft:spawner"));
    saved.insert("components".into(), Tag::Compound(parts));
    let spawner = magnetite_entity::item_from_nbt(&saved).expect("a spawner");
    let [x, y, z] = pos;
    for (rights, kept) in [(0, false), (right::PLACE_DATA, true)] {
        put(&mut s, pos, "minecraft:stone", &[]);
        let clear = format!("setblock {x} {} {z} minecraft:air", y + 1);
        s.game.run_console_capture(&clear);
        give(&s, id, rights);
        hold(&mut s, id, spawner.clone());
        let packet = UseItemOn {
            hand: 0,
            pos: at(pos),
            face: 1,
            click_x: 0.5,
            click_y: 1.0,
            click_z: 0.5,
            inside: false,
            world_border: false,
            sequence: 1,
        };
        run(&mut s, id, &|| {}, &|ctx| send(ctx, &packet));
        let be = s.game.saved_block_entity([x, y + 1, z]).expect("a spawner");
        let delay = be.get("Delay").and_then(Tag::as_i64);
        assert_eq!(delay == Some(77), kept, "{rights}");
    }
}

#[test]
fn others_hear_commands_by_permission() {
    let mut s = TestServer::new("rights-feedback");
    s.join(0, 2, false);
    s.tick();
    for (id, v) in &s.game.views {
        let hears = v.link.profile.name == "p1";
        give(&s, *id, if hears { right::FEEDBACK } else { 0 });
    }
    s.drain();
    s.game.run_command(None, "time set 1000");
    let heard = |s: &mut TestServer, i: usize| {
        let all = s.packets(i);
        let chat = <SystemChat as magnetite_protocol::Packet>::ID;
        let id = |p: &Vec<u8>| magnetite_protocol::read_varint(&mut p.as_slice()).ok();
        all.iter().any(|p| id(p) == Some(chat))
    };
    assert!(!heard(&mut s, 0));
    assert!(heard(&mut s, 1));
}
