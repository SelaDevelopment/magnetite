// A single chest on a jukebox opens the jukebox menu and its data slot follows the playlist, no bots.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::types::BlockPos;
use magnetite_world::ChunkPos;
use std::sync::Arc;

// Packets of one type among those a player was sent.
fn of<P: Packet + Decode>(list: &[Arc<Vec<u8>>]) -> Vec<P> {
    list.iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == P::ID).then_some(())?;
            P::decode(&mut r).ok()
        })
        .collect()
}

// Right clicks the top face of a block with an empty hand, like a client, then runs a tick.
fn click(s: &mut TestServer, pid: i32, at: [i32; 3]) {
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

fn put(s: &mut TestServer, at: [i32; 3], name: &str) {
    let st = magnetite_data::blocks::default_state(name).expect("block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, st, flags::ALL);
    });
}

// Opens the block menu and returns the window and the data the player got.
fn open(s: &mut TestServer, pid: i32, at: [i32; 3]) -> (OpenScreen, Vec<(i16, i16)>) {
    s.drain();
    click(s, pid, at);
    let sent = s.packets(0);
    let window = of::<OpenScreen>(&sent).pop().expect("a menu opened");
    let data = of::<ContainerSetData>(&sent)
        .into_iter()
        .filter(|d| d.container_id == window.container_id)
        .map(|d| (d.id, d.value))
        .collect();
    (window, data)
}

#[test]
fn a_chest_on_a_jukebox_opens_the_jukebox_menu_with_the_playlist_slot() {
    let mut s = TestServer::new("jukebox-menu");
    for x in -2..=2 {
        for z in -2..=2 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    // The client confirmed the join teleport, so its clicks count.
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let f = s.game.entities.get(pid).map(|e| e.pos).expect("player");
    let f = [f.x.floor() as i32, f.y.floor() as i32, f.z.floor() as i32];
    let jukebox = [f[0] + 2, f[1], f[2]];
    let chest = [jukebox[0], jukebox[1] + 1, jukebox[2]];
    put(&mut s, jukebox, "minecraft:jukebox");
    put(&mut s, chest, "minecraft:chest");
    let (window, data) = open(&mut s, pid, chest);
    assert_eq!(window.menu, Kind::Jukebox.menu_id());
    assert_eq!(
        window.menu,
        magnetite_data::registries::MENU
            .id("minecraft:jukebox")
            .unwrap() as i32
    );
    assert_eq!(data, vec![(0, -1)], "no playlist position yet");
    // A disc in the chest goes into the jukebox and the menu shows where it came from.
    let mut items = vec![ItemStack::empty(); 27];
    items[3] = stack::make("minecraft:music_disc_cat", 1);
    s.game.with_level(|l| {
        if let Some(be) = l.block_entity_mut(chest) {
            write_items(&mut be.data, &items);
        }
    });
    s.drain();
    s.tick();
    s.tick();
    let sent = s.packets(0);
    let updates: Vec<(i16, i16)> = of::<ContainerSetData>(&sent)
        .into_iter()
        .filter(|d| d.container_id == window.container_id)
        .map(|d| (d.id, d.value))
        .collect();
    assert_eq!(updates, vec![(0, 3)]);
    let slots = of::<ContainerSetSlot>(&sent);
    assert!(
        slots
            .iter()
            .any(|p| p.container_id == window.container_id && p.slot == 3 && p.item.is_empty()),
        "the disc left the chest slot"
    );
    s.game.with_level(|l| {
        assert!(bs::flag(l.block(jukebox), "has_record"));
        assert!(bs::flag(l.block(jukebox), "playlist_mode"));
    });
    // A chest that stands on anything else is a plain three row chest.
    let plain = [f[0] - 2, f[1], f[2]];
    put(&mut s, plain, "minecraft:chest");
    let (window, data) = open(&mut s, pid, plain);
    assert_eq!(window.menu, Kind::Generic(3).menu_id());
    assert!(data.is_empty());
}
