use crate::game::test_server::TestServer;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{self};
use magnetite_protocol::types::BlockPos;

// Clicks a side of a block with the held item.
fn click(s: &mut TestServer, pid: i32, [x, y, z]: [i32; 3], face: i32) {
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let packet = play::UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face,
        click_x: 0.5,
        click_y: 0.5,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = packet.to_bytes();
    let mut rest = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut rest).expect("packet id");
    let link = &s.game.views[&pid].link;
    link.inbound.push(play::Inbound::Other(id, rest.to_vec()));
    s.tick();
    s.tick();
}

fn run(s: &mut TestServer, line: &str) {
    let (_, said) = s.game.run_console_capture(line);
    assert!(!said.contains("<--"), "{line}: {said}");
}

#[test]
fn nobody_unseen_keeps_a_block_from_its_place() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-unseen");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    let at = format!("{x}.5 {y} {z}.5");
    run(
        &mut s,
        "item replace entity @a weapon.mainhand with stone 64",
    );
    for (stand, fits) in [("", false), ("{Marker:1b}", true)] {
        run(&mut s, &format!("setblock {x} {y} {z} air"));
        run(&mut s, format!("summon armor_stand {at} {stand}").trim());
        click(&mut s, pid, [x, y - 1, z], 1);
        assert_eq!(s.game.bs([x, y, z]) != 0, fits, "{stand}");
        run(&mut s, "kill @e[type=armor_stand]");
        (0..25).for_each(|_| s.tick());
    }
    // Another player is in the way until it only watches.
    s.join(1, 1, false);
    (0..3).for_each(|_| s.tick());
    let ids: Vec<i32> = s.game.views.keys().copied().collect();
    let other = ids
        .into_iter()
        .find(|i| *i != pid)
        .expect("a second player");
    for (mode, fits) in [("survival", false), ("spectator", true)] {
        run(&mut s, &format!("setblock {x} {y} {z} air"));
        run(&mut s, &format!("gamemode {mode} p1"));
        if let Some(e) = s.game.entities.get_mut(other) {
            crate::game::teleport(e, [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]);
        }
        s.tick();
        click(&mut s, pid, [x, y - 1, z], 1);
        assert_eq!(s.game.bs([x, y, z]) != 0, fits, "{mode}");
    }
}
