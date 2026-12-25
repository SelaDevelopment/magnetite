// A single chest on a jukebox opens the jukebox menu and its data slot follows the playlist.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::types::BlockPos;

// Right clicks the top face of a block with an empty hand.
pub(super) fn click(s: &mut TestServer, pid: i32, at: [i32; 3]) {
    let p = UseItemOn {
        hand: 0,
        pos: BlockPos {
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
        .push(Inbound::Other(id, r.to_vec()));
    s.tick();
}

pub(super) fn put(s: &mut TestServer, at: [i32; 3], name: &str) {
    let st = magnetite_data::blocks::default_state(name).expect("block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, st, flags::ALL);
    });
}
