// Tests of where and in which mode items change the world.

use crate::game::test_server::TestServer;
use magnetite_block::state::{default_of, is};
use magnetite_command::lists::Profile;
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

// Uses the held item with the look straight down.
fn use_below(s: &mut TestServer, pid: i32) {
    use_towards(s, pid, [0.0, 90.0]);
}

fn use_towards(s: &mut TestServer, pid: i32, [yaw, pitch]: [f32; 2]) {
    let packet = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 1,
        yaw,
        pitch,
    };
    send(s, pid, &packet.to_bytes());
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

// Whether a full bucket empties and an empty one fills at the feet of the player.
fn buckets_work(s: &mut TestServer, pid: i32, listed: &str) -> [bool; 2] {
    let p = s.game.ent(pid).expect("a player").pos;
    let feet = [p.x, p.y, p.z].map(|c| c.floor() as i32);
    let [x, y, z] = feet;
    let stone = default_of("minecraft:stone");
    let walls = [[x - 1, y, z], [x + 1, y, z], [x, y, z - 1], [x, y, z + 1]];
    s.game.set_blocks_with_light(&walls.map(|at| (at, stone)));
    let put = |s: &mut TestServer, name: &str| {
        s.game.set_blocks_with_light(&[(feet, default_of(name))]);
    };
    put(s, "minecraft:air");
    hold(s, &format!("water_bucket{listed}"));
    use_below(s, pid);
    let emptied = is(s.game.bs(feet), "minecraft:water");
    put(s, "minecraft:water");
    hold(s, &format!("bucket{listed}"));
    use_below(s, pid);
    let filled = s.game.bs(feet) == 0;
    put(s, "minecraft:air");
    [emptied, filled]
}

#[test]
fn buckets_work_only_where_a_player_may_build() {
    let (mut s, pid, y) = crate::mob_world::tests::world("rights-bucket");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
    run(&mut s, &format!("setblock {x} {} {z} stone", y - 1));
    assert_eq!(buckets_work(&mut s, pid, ""), [true; 2]);
    // The spawn is closed once there is an operator.
    s.game.config.spawn_protection = 16;
    assert_eq!(buckets_work(&mut s, pid, ""), [true; 2]);
    s.game.lists.lock().op(Profile {
        uuid: magnetite_net::offline_uuid("somebody"),
        name: "somebody".into(),
    });
    assert_eq!(buckets_work(&mut s, pid, ""), [false; 2]);
    s.game.config.spawn_protection = 0;
    assert_eq!(buckets_work(&mut s, pid, ""), [true; 2]);
    run(&mut s, "worldborder set 20");
    run(&mut s, &format!("worldborder center {} {z}", x + 12));
    assert_eq!(buckets_work(&mut s, pid, ""), [false; 2]);
    run(&mut s, &format!("worldborder center {x} {z}"));
    assert_eq!(buckets_work(&mut s, pid, ""), [true; 2]);
}

#[test]
fn adventure_players_use_buckets_only_on_blocks_the_item_lists() {
    let (mut s, pid, y) = crate::mob_world::tests::world("rights-adventure-bucket");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
    run(&mut s, &format!("setblock {x} {} {z} stone", y - 1));
    run(&mut s, "gamemode adventure @a");
    let on = |block: &str| format!("[can_place_on={{blocks:\"minecraft:{block}\"}}]");
    assert_eq!(buckets_work(&mut s, pid, ""), [false; 2]);
    assert_eq!(buckets_work(&mut s, pid, &on("dirt")), [false; 2]);
    assert_eq!(buckets_work(&mut s, pid, &on("stone")), [true, false]);
    assert_eq!(buckets_work(&mut s, pid, &on("water")), [false, true]);
}

#[test]
fn adventure_players_place_lily_pads_on_any_water() {
    let (mut s, pid, y) = crate::mob_world::tests::world("rights-adventure-lily");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(&mut s, "gamemode adventure @a");
    let water = default_of("minecraft:water");
    s.game.set_blocks_with_light(&[([x, y - 1, z], water)]);
    hold(&mut s, "lily_pad");
    use_towards(&mut s, pid, [-90.0, 41.0]);
    assert!(is(s.game.bs([x, y, z]), "minecraft:lily_pad"));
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
