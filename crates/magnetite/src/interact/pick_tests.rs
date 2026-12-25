// Picking blocks and entities, placing entities from items and the sounds of a click.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{beside, held, hold, put, run, send, server};
use magnetite_block::items::stack::patched;
use magnetite_inventory::stack::make;
use magnetite_protocol::packets::play::PickItemFromBlock;
use magnetite_protocol::types::{BlockPos, ItemStack};

fn pick(s: &mut TestServer, id: i32, [x, y, z]: [i32; 3], include_data: bool) -> ItemStack {
    hold(s, id, ItemStack::empty());
    let pos = BlockPos { x, y, z };
    let packet = PickItemFromBlock { pos, include_data };
    run(s, id, &|| {}, &|ctx| send(ctx, &packet));
    held(s, id)
}

fn creative(name: &str) -> (TestServer, i32) {
    let (mut s, id) = server(name);
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    s.drain();
    (s, id)
}

#[test]
fn a_picked_hive_keeps_its_honey_only_with_data() {
    let (mut s, id) = creative("pick-hive");
    let at = beside(&mut s, id);
    let [x, y, z] = at;
    let line = format!("setblock {x} {y} {z} minecraft:beehive[honey_level=5]");
    s.game.run_console_capture(&line);
    let honey = |item: &ItemStack| patched(item, "minecraft:block_state").is_some();
    assert!(!honey(&pick(&mut s, id, at, false)));
    assert!(honey(&pick(&mut s, id, at, true)));
    put(&mut s, at, "minecraft:candle_cake", &[]);
    let cake = pick(&mut s, id, at, false);
    assert_eq!(cake.item, make("minecraft:cake", 1).item);
}
