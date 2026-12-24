// Tests of where and in which mode items change the world.

use crate::game::test_server::TestServer;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play;
use magnetite_protocol::types::BlockPos;

fn send(s: &mut TestServer, pid: i32, packet: &[u8]) {
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let mut rest = packet;
    let id = magnetite_protocol::read_varint(&mut rest).expect("packet id");
    let link = &s.game.views[&pid].link;
    link.inbound.push(play::Inbound::Other(id, rest.to_vec()));
    s.tick();
    s.tick();
}

fn click(s: &mut TestServer, pid: i32, [x, y, z]: [i32; 3], face: i32) {
    let packet = play::UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face,
        click_x: if face == 4 { 0.0 } else { 0.5 },
        click_y: if face == 1 { 1.0 } else { 0.5 },
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    send(s, pid, &packet.to_bytes());
}

fn run(s: &mut TestServer, line: &str) {
    let (_, said) = s.game.run_console_capture(line);
    assert!(!said.contains("<--"), "{line}: {said}");
}

fn hold(s: &mut TestServer, item: &str) {
    run(
        s,
        &format!("item replace entity @a weapon.mainhand with {item}"),
    );
}

#[test]
fn adventure_players_place_entities_only_on_blocks_the_item_lists() {
    let (mut s, pid, y) = crate::mob_world::tests::world("rights-adventure-entity");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(&mut s, "gamemode adventure @a");
    let things = |s: &TestServer| s.game.entities.ids().len();
    let (top, west) = (1, 4);
    for (item, block, face) in [
        ("end_crystal", "obsidian", top),
        ("tnt_minecart", "rail", top),
        ("minecart", "rail", top),
        ("armor_stand", "stone", top),
        ("item_frame", "stone", west),
        ("glow_item_frame", "stone", west),
        ("painting", "stone", west),
        ("pig_spawn_egg", "stone", top),
        ("firework_rocket", "stone", top),
        ("red_cushion", "stone", top),
    ] {
        for (listed, works) in [("dirt", false), (block, true)] {
            run(&mut s, "kill @e[type=!player]");
            (0..25).for_each(|_| s.tick());
            run(&mut s, &format!("setblock {x} {y} {z} {block}"));
            let on = format!("can_place_on={{blocks:\"minecraft:{listed}\"}}");
            hold(&mut s, &format!("{item}[{on}]"));
            let before = things(&s);
            click(&mut s, pid, [x, y, z], face);
            assert_eq!(things(&s) > before, works, "{item} for {listed}");
        }
        run(&mut s, &format!("setblock {x} {y} {z} air"));
    }
}
