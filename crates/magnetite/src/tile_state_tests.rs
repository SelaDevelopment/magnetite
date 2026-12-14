// The lock of a container without its item in hand.

use crate::game::test_server::TestServer;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{Inbound, OpenScreen, UseItemOn};
use magnetite_protocol::types::BlockPos;
use magnetite_world::ChunkPos;

type Pos = [i32; 3];

fn spot(p: Pos) -> String {
    format!("{} {} {}", p[0], p[1], p[2])
}

// Right clicks the top face of a block with the main hand, then runs a tick.
fn click(s: &mut TestServer, pid: i32, at: Pos) {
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

// Whether a click on a block opens a menu.
fn opens(s: &mut TestServer, id: i32, at: Pos) -> bool {
    s.drain();
    click(s, id, at);
    s.packets(0).iter().any(|p| {
        let mut r = p.as_slice();
        magnetite_protocol::read_varint(&mut r).is_ok_and(|id| id == OpenScreen::ID)
    })
}

#[test]
fn a_lock_keeps_players_out_without_the_item() {
    let mut s = TestServer::new("tile-lock");
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let id = *s.game.views.keys().next().expect("p0 joined");
    let player = s.game.entities.get_mut(id).expect("p0");
    let at = player.pos;
    player.player_mut().expect("a player").awaiting_teleport = None;
    let [x, y, z] = [at.x, at.y, at.z].map(|v| v.floor() as i32);
    let (open, shut) = ([x + 2, y, z], [x - 2, y, z]);
    s.game
        .run_command(None, &format!("setblock {} chest", spot(open)));
    let lock = r#"{lock:{items:"minecraft:stick"}}"#;
    s.game
        .run_command(None, &format!("setblock {} chest{lock}", spot(shut)));
    s.tick();
    assert!(opens(&mut s, id, open));
    assert!(!opens(&mut s, id, shut));
    s.game.run_command(None, "give @a stick");
    s.tick();
    assert!(opens(&mut s, id, shut), "the held stick is the key");
}
