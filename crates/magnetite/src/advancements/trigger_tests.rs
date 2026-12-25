// Triggers of a running game seen through the vanilla advancements they earn.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{held, hold};
use crate::mob_world::tests::world as open;
use magnetite_inventory::stack::make;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::types::BlockPos;

// A world without natural spawns and the height of its ground.
fn world(name: &str) -> (TestServer, i32, f64) {
    let (mut s, id, y) = open(name);
    // The client confirmed the join teleport.
    if let Some(p) = s.game.entities.get_mut(id).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    (s, id, f64::from(y))
}

fn earned(s: &mut TestServer, name: &str) -> bool {
    let line = format!("execute if entity @a[advancements={{{name}}}]");
    s.game.run_console_capture(&line).1.contains("passed")
}

fn run(s: &mut TestServer, line: &str) -> String {
    s.game.run_console_capture(line).1
}

// Puts a packet of the player into its queue.
fn other(s: &TestServer, id: i32, packet: &impl Packet) {
    let bytes = packet.to_bytes();
    let mut r = bytes.as_slice();
    let kind = magnetite_protocol::read_varint(&mut r).expect("an id");
    let link = &s.game.views[&id].link;
    link.inbound.push(Inbound::Other(kind, r.to_vec()));
}

fn click(s: &mut TestServer, id: i32, [x, y, z]: [i32; 3]) {
    let packet = UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face: 1,
        click_x: 0.5,
        click_y: 1.0,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    other(s, id, &packet);
    s.tick();
    s.tick();
}

#[test]
fn new_items_count_once_they_are_in_the_inventory() {
    let (mut s, _, _) = world("trigger-inventory");
    s.tick();
    run(&mut s, "give @a cobblestone");
    s.tick();
    s.tick();
    assert!(earned(&mut s, "story/mine_stone=true"));
    assert!(!earned(&mut s, "story/lava_bucket=true"));
}

#[test]
fn clicks_count_with_the_block_they_hit() {
    let (mut s, id, y) = world("trigger-clicks");
    let p = s.game.ent(id).expect("a player").pos;
    let at = [p.x.floor() as i32 + 1, y as i32, p.z.floor() as i32];
    let [x, y, z] = at;
    run(&mut s, &format!("setblock {x} {y} {z} copper_block"));
    hold(&mut s, id, make("honeycomb", 1));
    click(&mut s, id, at);
    assert!(held(&mut s, id).is_empty(), "the wax is used");
    assert!(earned(&mut s, "husbandry/wax_on=true"));
    run(&mut s, &format!("setblock {x} {y} {z} farmland"));
    hold(&mut s, id, make("beetroot_seeds", 1));
    click(&mut s, id, at);
    assert!(earned(&mut s, "husbandry/plant_seed={beetroots=true}"));
    assert!(!earned(&mut s, "husbandry/plant_seed={wheat=true}"));
}
