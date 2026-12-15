// Hopper minecarts that pull items in.

use crate::game::test_server::TestServer;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::plugin_hooks::{fake, ids};

fn run(s: &mut TestServer, line: &str) {
    s.game.run_console_capture(line);
}

fn cart(s: &mut TestServer) -> i32 {
    let at = [4.5, 70.1, 4.5];
    let id = s
        .game
        .spawn_kind("minecraft:hopper_minecart", at, SpawnReason::Command);
    id.expect("a hopper minecart")
}

fn held(s: &mut TestServer, id: i32) -> i32 {
    let e = s.game.entities.get(id).expect("the cart");
    let items = e.chest_items().expect("its slots");
    items.iter().map(|i| i.count.max(0)).sum()
}

#[test]
fn a_cart_takes_one_item_at_a_time_from_the_chest_above() {
    let mut s = TestServer::new("cart-chest");
    let id = cart(&mut s);
    run(
        &mut s,
        "setblock 4 71 4 chest{Items:[{Slot:0b,id:dirt,count:5}]}",
    );
    super::suck(&mut s.game, id);
    assert_eq!(held(&mut s, id), 1);
    super::suck(&mut s.game, id);
    assert_eq!(held(&mut s, id), 2);
}

#[test]
fn plugins_keep_an_item_out_of_a_cart() {
    let mut s = TestServer::new("cart-item");
    let id = cart(&mut s);
    run(&mut s, "summon item 4.5 70.9 4.5 {Item:{id:dirt,count:3}}");
    fake::listen();
    fake::answer_with(ids::HOPPER_PICKUP, 1, |_| {});
    super::suck(&mut s.game, id);
    assert_eq!(held(&mut s, id), 0);
    let asked = fake::fired();
    let mut pickup = asked.iter().filter(|(k, _)| *k == ids::HOPPER_PICKUP);
    let mut a = fake::read(&pickup.next().expect("the cart asked").1);
    assert_eq!((a.int(), a.int()), (Some(0), Some(id)));
    fake::clear_answers();
    super::suck(&mut s.game, id);
    assert_eq!(held(&mut s, id), 3);
}
