use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::{self, SystemChat};
use magnetite_protocol::types::BlockPos;
use magnetite_protocol::{Decode, Packet};

// Translation keys of the overlay messages player zero got.
fn overlay_keys(s: &mut TestServer) -> Vec<String> {
    s.packets(0)
        .iter()
        .filter_map(|p| {
            let mut r = p.as_slice();
            let id = magnetite_protocol::read_varint(&mut r).ok()?;
            (id == SystemChat::ID).then_some(())?;
            let c = SystemChat::decode(&mut r).ok()?;
            match (c.overlay, c.message.content) {
                (true, magnetite_text::Content::Translate { key, .. }) => Some(key),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn a_lily_pad_on_water_at_the_top_of_the_world_says_it_is_too_high() {
    let mut s = TestServer::new("lily-pad-limit");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let sp = s.game.spawn;
    let water = [sp[0].floor() as i32, 319, sp[2].floor() as i32];
    let state = magnetite_data::blocks::default_state("minecraft:water").unwrap();
    s.game.set_blocks_with_light(&[(water, state)]);
    s.game.run_console_capture("gamemode creative @a");
    s.game
        .run_console_capture("item replace entity @a weapon.mainhand with minecraft:lily_pad");
    if let Some(e) = s.game.entities.get_mut(pid) {
        crate::game::teleport(
            e,
            [f64::from(water[0]) + 0.5, 320.0, f64::from(water[2]) + 0.5],
        );
        if let Some(p) = e.player_mut() {
            p.awaiting_teleport = None;
        }
        e.pitch = 90.0;
    }
    s.tick();
    s.packets(0);
    let bytes = play::UseItem {
        hand: play::EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch: 90.0,
    }
    .to_bytes();
    let mut r = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut r).unwrap();
    s.game.views[&pid]
        .link
        .inbound
        .push(play::Inbound::Other(id, r.to_vec()));
    s.tick();
    s.tick();
    assert!(overlay_keys(&mut s).contains(&"build.tooHigh".to_owned()));
}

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
fn scaffolding_builds_on_from_any_side() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-scaffolding");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(
        &mut s,
        &format!("fill {x} {y} {z} {} {} {z} air", x + 9, y + 9),
    );
    run(&mut s, &format!("setblock {x} {y} {z} scaffolding"));
    run(
        &mut s,
        "item replace entity @a weapon.mainhand with scaffolding 64",
    );
    let scaffold = |s: &TestServer, at: [i32; 3]| {
        magnetite_block::state::is(s.game.bs(at), "minecraft:scaffolding")
    };
    let west = 4;
    for up in 1..=3 {
        click(&mut s, pid, [x, y, z], west);
        assert!(scaffold(&s, [x, y + up, z]), "{up} up");
    }
    // A click on the top goes where the player looks.
    if let Some(e) = s.game.entities.get_mut(pid) {
        e.yaw = -90.0;
    }
    for out in 1..=3 {
        click(&mut s, pid, [x, y, z], 1);
        assert!(scaffold(&s, [x + out, y, z]), "{out} out");
    }
    // No scaffolding hangs in the air.
    run(&mut s, &format!("setblock {x} {} {z} stone", y + 6));
    click(&mut s, pid, [x, y + 6, z], west);
    assert_eq!(s.game.bs([x - 1, y + 6, z]), 0);
}

#[test]
fn lily_pads_wait_for_the_look_at_water() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-lily-pad");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(&mut s, &format!("setblock {x} {} {z} ice", y - 1));
    run(
        &mut s,
        "item replace entity @a weapon.mainhand with lily_pad 4",
    );
    click(&mut s, pid, [x, y - 1, z], 1);
    assert_eq!(s.game.bs([x, y, z]), 0);
}

#[test]
fn operators_place_lecterns_with_their_book() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-lectern");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    let book = "Book:{id:\"minecraft:written_book\",count:1}";
    let data = format!("block_entity_data={{id:\"minecraft:lectern\",{book}}}");
    for (mode, has) in [("survival", "false"), ("creative", "true")] {
        run(&mut s, &format!("setblock {x} {y} {z} air"));
        run(&mut s, &format!("gamemode {mode} @a"));
        s.game.run_console_capture("op p0");
        let item = format!("item replace entity @a weapon.mainhand with lectern[{data}]");
        run(&mut s, &item);
        click(&mut s, pid, [x, y - 1, z], 1);
        let lectern = s.game.bs([x, y, z]);
        assert!(
            magnetite_block::state::is(lectern, "minecraft:lectern"),
            "{mode}"
        );
        assert_eq!(
            magnetite_block::state::prop(lectern, "has_book"),
            Some(has),
            "{mode}"
        );
    }
}

fn opened(s: &mut TestServer) -> usize {
    let all = s.packets(0);
    let ids = all
        .iter()
        .map(|p| magnetite_protocol::read_varint(&mut p.as_slice()).ok());
    ids.filter(|id| *id == Some(play::OpenScreen::ID)).count()
}

#[test]
fn spectators_look_into_chests_without_a_sound() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-spectator");
    let p = s.game.ent(pid).expect("a player").pos;
    // Other tests count viewers at the usual places.
    let (x, z) = (p.x.floor() as i32 - 2, p.z.floor() as i32 - 3);
    run(&mut s, "gamemode spectator @a");
    let full = "{LootTable:\"minecraft:chests/simple_dungeon\"}";
    for (data, opens) in [("", 1), (full, 0)] {
        run(&mut s, &format!("setblock {x} {y} {z} air"));
        run(&mut s, &format!("setblock {x} {y} {z} chest{data}"));
        s.packets(0);
        click(&mut s, pid, [x, y, z], 1);
        let sent = s.packets(0);
        let has = |id: i32| {
            let first = |p: &[u8]| magnetite_protocol::read_varint(&mut { p }).ok();
            sent.iter().filter(|p| first(p) == Some(id)).count()
        };
        assert_eq!(has(play::OpenScreen::ID), opens, "{data}");
        assert_eq!(has(play::BlockEvent::ID), 0, "the lid stays shut");
        let watched = crate::containers::viewer_count("minecraft:overworld", [x, y, z]);
        assert_eq!(watched, 0);
    }
    let left = s.game.block_entity_at([x, y, z]).expect("a chest");
    assert!(left.data.contains_key("LootTable"), "the loot waits");
    // A stone on the chest keeps it shut.
    run(&mut s, &format!("setblock {x} {y} {z} air"));
    run(&mut s, &format!("setblock {x} {y} {z} chest"));
    run(&mut s, &format!("setblock {x} {} {z} stone", y + 1));
    s.packets(0);
    click(&mut s, pid, [x, y, z], 4);
    assert_eq!(opened(&mut s), 0);
}

#[test]
fn spectators_go_through_portals_they_click() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-portal");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(&mut s, "gamemode spectator @a");
    run(&mut s, &format!("setblock {x} {y} {z} end_portal"));
    click(&mut s, pid, [x, y, z], 1);
    let dim = s.game.ent(pid).expect("a player").dim;
    assert_eq!(dim, magnetite_data::dims::END);
}

#[test]
fn map_markers_keep_the_name_of_their_banner() {
    let (mut s, pid, y) = crate::mob_world::tests::world("place-banner");
    let p = s.game.ent(pid).expect("a player").pos;
    let (x, z) = (p.x.floor() as i32 + 2, p.z.floor() as i32);
    run(
        &mut s,
        &format!("setblock {x} {y} {z} red_banner{{CustomName:\"Home\"}}"),
    );
    let id = {
        let mut maps = s.game.maps.lock();
        let at = (f64::from(x), f64::from(z));
        maps.add(crate::maps::MapData::fresh(
            at.0,
            at.1,
            0,
            true,
            false,
            "minecraft:overworld",
        ))
    };
    run(
        &mut s,
        &format!("item replace entity @a weapon.mainhand with filled_map[map_id={id}]"),
    );
    let marks = |s: &TestServer| {
        let mut maps = s.game.maps.lock();
        let map = maps.get(id).expect("a map");
        let all = map.decorations().into_iter();
        let banners = all.filter(|d| d.name.is_some());
        banners
            .map(|d| d.name.map(|n| n.plain_text()))
            .collect::<Vec<_>>()
    };
    click(&mut s, pid, [x, y, z], 1);
    assert_eq!(marks(&s), [Some("Home".to_owned())]);
    click(&mut s, pid, [x, y, z], 1);
    assert!(marks(&s).is_empty(), "a second click takes it off");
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
    s.join(1, 2, false);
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
