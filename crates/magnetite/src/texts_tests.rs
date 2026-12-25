use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{got, held, run, send, server};
use crate::stats::{Kind, value_id};
use magnetite_command::lang::render;
use magnetite_protocol::packets::play::{EntityHand, UseItem};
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
