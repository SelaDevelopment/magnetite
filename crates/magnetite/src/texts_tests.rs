use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, got, held, put, run, send, server};
use crate::stats::{Kind, value_id};
use magnetite_command::lang::render;
use magnetite_protocol::packets::play::{EditBook, EntityHand, UseItem};
use magnetite_protocol::{Packet, read_varint};
use std::sync::Arc;

const PAGES: &str = "[{selector:'@s'},{score:{name:'@s',objective:'k'}},\
                     {nbt:'a',storage:'t:s'},'plain']";

fn console(s: &mut TestServer, line: &str) -> String {
    s.game.run_console_capture(line).1
}

fn scene(name: &str) -> (TestServer, i32) {
    let (mut s, id) = server(name);
    console(&mut s, "scoreboard objectives add k dummy");
    console(&mut s, "scoreboard players set @a k 6");
    console(&mut s, "data merge storage t:s {a:5}");
    (s, id)
}

fn book(s: &mut TestServer, pages: &str) {
    let line = format!(
        "item replace entity @a weapon.mainhand with minecraft:written_book\
         [written_book_content={{title:'t',author:'a',pages:{pages}}},item_name='b']"
    );
    let said = console(s, &line);
    assert!(said.contains("Replaced"), "{said}");
}

fn read(s: &mut TestServer, id: i32) {
    let packet = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 0.0,
    };
    let (_, out) = run(s, id, &|| (), &|ctx| send(ctx, &packet));
    s.game.apply_effects(out.effects);
}

fn pages(item: &ItemStack) -> (Vec<String>, bool) {
    let Some(ComponentValue::WrittenBook(c)) = stack::component(item, "written_book_content")
    else {
        panic!("no book");
    };
    let pages = c.pages.iter().map(|p| render(&p.raw));
    (pages.collect(), c.resolved)
}

fn player_name(s: &TestServer, id: i32) -> String {
    s.game.command_target(id).expect("a player").name
}

#[test]
fn a_book_fills_in_its_pages_when_it_is_first_read() {
    let (mut s, id) = scene("texts-book");
    let name = player_name(&s, id);
    console(&mut s, &format!("op {name}"));
    book(&mut s, PAGES);
    s.packets(0);
    read(&mut s, id);
    let all = [name.as_str(), "6", "5", "plain"].map(str::to_owned);
    assert_eq!(pages(&held(&mut s, id)), (all.to_vec(), true));
    let sent: Vec<Arc<Vec<u8>>> = s.packets(0);
    let at = |id: i32| {
        let is = |p: &Arc<Vec<u8>>| read_varint(&mut p.as_slice()).is_ok_and(|n| n == id);
        sent.iter().position(is)
    };
    let (item, open) = (at(SetPlayerInventory::ID), at(OpenBook::ID));
    assert!(item.is_some() && item < open, "{item:?} {open:?}");
    console(&mut s, "scoreboard players set @a k 7");
    read(&mut s, id);
    assert_eq!(pages(&held(&mut s, id)).0[1], "6");
    assert_eq!(got::<OpenBook>(&mut s).len(), 1);
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    let item = value_id(Kind::Used, "minecraft:written_book").expect("an item");
    assert_eq!(p.stats.get(Kind::Used, item), 2);
}

#[test]
fn pages_a_reader_may_not_fill_in_stay_as_they_are() {
    let (mut s, id) = scene("texts-rights");
    book(&mut s, PAGES);
    read(&mut s, id);
    let book = held(&mut s, id);
    assert_eq!((pages(&book).0[2].as_str(), pages(&book).1), ("5", true));
    let Some(ComponentValue::WrittenBook(c)) = stack::component(&book, "written_book_content")
    else {
        panic!("no book");
    };
    let open = c.pages.iter().map(|p| unfilled(&p.raw));
    assert_eq!(open.collect::<Vec<_>>(), [true, true, false, false]);
}

#[test]
fn a_page_that_grows_too_long_keeps_the_whole_book() {
    let (mut s, id) = scene("texts-long");
    console(&mut s, "op @a");
    let long = "x".repeat(2000);
    let list = vec![format!("'{long}'"); 20].join(",");
    console(&mut s, &format!("data merge storage t:s {{l:[{list}]}}"));
    book(
        &mut s,
        "[{nbt:'a',storage:'t:s'},{nbt:'l[]',storage:'t:s'}]",
    );
    read(&mut s, id);
    let book = held(&mut s, id);
    let Some(ComponentValue::WrittenBook(c)) = stack::component(&book, "written_book_content")
    else {
        panic!("no book");
    };
    assert!(c.resolved && c.pages.iter().all(|p| unfilled(&p.raw)));
}

#[test]
fn a_signed_book_keeps_the_rest_of_the_stack() {
    let (mut s, id) = scene("texts-sign-book");
    console(
        &mut s,
        "item replace entity @a hotbar.0 with minecraft:writable_book[custom_data={k:1}]",
    );
    let packet = EditBook {
        slot: 0,
        pages: vec!["one".into()],
        title: Some("mine".into()),
    };
    s.game.tick += 100;
    run(&mut s, id, &|| (), &|ctx| send(ctx, &packet));
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    let book = p.inventory.slots[0].clone();
    assert!(stack::is(&book, "minecraft:written_book"));
    assert_eq!(pages(&book), (vec!["one".to_owned()], true));
    assert!(stack::component(&book, "custom_data").is_some());
    assert!(stack::component(&book, "writable_book_content").is_none());
}

fn block_text(s: &TestServer, at: [i32; 3]) -> Compound {
    s.game.saved_block_entity(at).expect("a block entity")
}

#[test]
fn signs_with_trust_fill_in_their_lines() {
    let (mut s, id) = scene("texts-sign");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    for (trust, want) in [(0, ""), (1, "5")] {
        put(&mut s, at, "minecraft:oak_sign", &[]);
        let line = format!(
            "data merge block {x} {y} {z} {{allow_op_features:{trust}b,\
             front_text:{{messages:[{{nbt:'a',storage:'t:s'}},'','','']}}}}"
        );
        console(&mut s, &line);
        let data = block_text(&s, at);
        let side = data.get("front_text").and_then(Tag::as_compound);
        let Some(Tag::List(lines)) = side.and_then(|c| c.get("messages")) else {
            panic!("no lines");
        };
        let first = Component::from_nbt(&lines[0]);
        assert_eq!(unfilled(&first), trust == 0);
        if trust == 1 {
            assert_eq!(render(&first), want);
        }
    }
}

#[test]
fn a_lectern_fills_in_the_book_it_gets() {
    let (mut s, id) = scene("texts-lectern");
    let at = beside(&mut s, id);
    put(&mut s, at, "minecraft:lectern", &[]);
    book(&mut s, "[{selector:'@s'},{nbt:'a',storage:'t:s'}]");
    let item = magnetite_entity::item_to_nbt(&held(&mut s, id));
    s.game.change_block_entity(at, |data| {
        data.insert("Book".into(), Tag::Compound(item));
    });
    s.game.fill_block_texts(at, Some(id));
    let data = block_text(&s, at);
    let book = data.get("Book").and_then(Tag::as_compound);
    let book = book
        .and_then(magnetite_entity::item_from_nbt)
        .expect("a book");
    let name = player_name(&s, id);
    assert_eq!(pages(&book), (vec![name, "5".to_owned()], true));
}

fn display_text(s: &TestServer, id: i32) -> Component {
    match s.game.ent(id).map(|e| e.meta.get(td::DATA_TEXT_ID.index)) {
        Some(Some(MetaValue::Component(text))) => text.clone(),
        _ => panic!("no text"),
    }
}

#[test]
fn text_displays_fill_in_their_text() {
    let (mut s, _) = scene("texts-display");
    let made = |s: &TestServer| {
        let mut all = s.game.entities.ids().into_iter();
        all.find(|id| {
            s.game
                .ent(*id)
                .is_some_and(|e| e.kind.name == "minecraft:text_display")
        })
        .expect("a display")
    };
    console(
        &mut s,
        "summon text_display ~ ~ ~ {text:[{selector:'@s'},{nbt:'a',storage:'t:s'}]}",
    );
    let id = made(&s);
    assert_eq!(render(&display_text(&s, id)), "Text Display5");
    let target = "data merge entity @e[type=text_display,limit=1]";
    console(
        &mut s,
        &format!("{target} {{text:{{nbt:'a[',storage:'t:s'}}}}"),
    );
    assert_eq!(render(&display_text(&s, id)), "Text Display5");
    console(
        &mut s,
        "data modify entity @e[type=text_display,limit=1] text set value {score:{name:'#none',objective:'k'}}",
    );
    assert_eq!(render(&display_text(&s, id)), "");
}

#[test]
fn item_functions_name_items_after_their_entity() {
    let (mut s, id) = scene("texts-name");
    console(&mut s, "item replace entity @a weapon.mainhand with stone");
    let line = "execute as @a run item modify entity @s weapon.mainhand \
                [{function:'set_name',entity:'this',name:{selector:'@s'}},\
                {function:'set_lore',entity:'this',mode:'append',lore:[{score:{name:'@s',objective:'k'}}]}]";
    console(&mut s, line);
    let item = held(&mut s, id);
    let name = player_name(&s, id);
    let Some(ComponentValue::Text(shown)) = stack::component(&item, "custom_name") else {
        panic!("{:?}", item.components);
    };
    assert_eq!(render(shown), name);
    let saved = magnetite_entity::item_to_nbt(&item);
    let lore = saved.get("components").and_then(Tag::as_compound);
    let Some(Some(Tag::List(lore))) = lore.map(|c| c.get("minecraft:lore")) else {
        panic!("no lore");
    };
    assert_eq!(render(&Component::from_nbt(&lore[0])), "6");
}

#[test]
fn loot_names_items_after_their_entity() {
    let (mut s, id) = scene("texts-loot");
    let line = "execute as @a at @s run loot give @s loot \
                {pools:[{rolls:1,entries:[{type:'item',name:'stone',functions:[\
                {function:'set_name',entity:'this',name:{selector:'@s'}}]}]}]}";
    let said = console(&mut s, line);
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    let named = p
        .inventory
        .slots
        .iter()
        .find_map(|i| stack::component(i, "custom_name"));
    let Some(ComponentValue::Text(shown)) = named else {
        panic!("{said}");
    };
    assert_eq!(render(shown), player_name(&s, id));
}
