// Checks of the mobs that summons and spawn eggs and dispensers bring into a world.

use super::tests::{of_kind, world};
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::{horse, llama};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{Inbound, UseItemOn};
use magnetite_protocol::types::{BlockPos, MetaValue};
use std::collections::HashSet;

const HORSE: &str = "minecraft:horse";

fn looks(s: &mut TestServer, kind: &str, index: u8) -> HashSet<i32> {
    of_kind(s, kind)
        .into_iter()
        .filter_map(|id| s.game.ent(id))
        .map(|e| match e.meta.get(index) {
            Some(MetaValue::Int(v)) => *v,
            _ => 0,
        })
        .collect()
}

fn run(s: &mut TestServer, line: &str) {
    s.game.run_command(None, line);
}

// The player clicks the top of a block with what it holds.
fn click_top(s: &mut TestServer, pid: i32, at: [i32; 3], height: f32) {
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.awaiting_teleport = None;
    }
    let [x, y, z] = at;
    let packet = UseItemOn {
        hand: 0,
        pos: BlockPos { x, y, z },
        face: 1,
        click_x: 0.5,
        click_y: height,
        click_z: 0.5,
        inside: false,
        world_border: false,
        sequence: 1,
    };
    let bytes = packet.to_bytes();
    let mut rest = bytes.as_slice();
    let id = magnetite_protocol::read_varint(&mut rest).expect("packet id");
    let link = &s.game.views[&pid].link;
    link.inbound.push(Inbound::Other(id, rest.to_vec()));
    for _ in 0..3 {
        s.tick();
    }
}

#[test]
fn summoned_mobs_differ_unless_their_data_is_given() {
    let (mut s, _, y) = world("hatch-summon");
    for _ in 0..20 {
        run(&mut s, &format!("summon horse 2 {y} 2"));
        run(&mut s, &format!("summon trader_llama 2 {y} 2"));
    }
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert!(coats.len() > 2, "{coats:?}");
    let wool = looks(
        &mut s,
        "minecraft:trader_llama",
        llama::DATA_VARIANT_ID.index,
    );
    assert!(wool.len() > 1, "{wool:?}");

    let (mut s, _, y) = world("hatch-summon-data");
    for _ in 0..20 {
        run(&mut s, &format!("summon horse 2 {y} 2 {{Tame:1b}}"));
    }
    assert_eq!(of_kind(&mut s, HORSE).len(), 20);
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert_eq!(coats, HashSet::from([0]));
}

#[test]
fn horses_from_eggs_differ_unless_the_egg_says_how() {
    let (mut s, pid, y) = world("hatch-egg");
    let hold = "item replace entity p0 weapon.mainhand with";
    run(&mut s, &format!("{hold} horse_spawn_egg 64"));
    for _ in 0..15 {
        click_top(&mut s, pid, [3, y - 1, 3], 1.0);
    }
    assert_eq!(of_kind(&mut s, HORSE).len(), 15);
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert!(coats.len() > 2, "{coats:?}");
    run(&mut s, "kill @e[type=horse]");
    s.tick();
    let data = "entity_data={id:\"minecraft:horse\",Variant:3}";
    run(&mut s, &format!("{hold} horse_spawn_egg[{data}] 64"));
    for _ in 0..6 {
        click_top(&mut s, pid, [3, y - 1, 3], 1.0);
    }
    assert_eq!(of_kind(&mut s, HORSE).len(), 6);
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert_eq!(coats, HashSet::from([3]));
}

#[test]
fn eggs_and_armor_stands_stand_on_slabs() {
    let (mut s, pid, y) = world("hatch-slab");
    run(&mut s, &format!("setblock 3 {y} 3 oak_slab"));
    let hold = "item replace entity p0 weapon.mainhand with";
    let data = "entity_data={id:\"minecraft:pig\",NoAI:1b,NoGravity:1b}";
    run(&mut s, &format!("{hold} pig_spawn_egg[{data}]"));
    click_top(&mut s, pid, [3, y, 3], 0.5);
    let data = "entity_data={id:\"minecraft:armor_stand\",NoGravity:1b}";
    run(&mut s, &format!("{hold} armor_stand[{data}]"));
    run(&mut s, &format!("setblock -3 {y} 3 oak_slab"));
    click_top(&mut s, pid, [-3, y, 3], 0.5);
    for kind in ["minecraft:pig", "minecraft:armor_stand"] {
        let all = of_kind(&mut s, kind);
        assert_eq!(all.len(), 1, "{kind}");
        let at = s.game.ent(all[0]).expect("the entity").pos;
        assert_eq!(at.y, f64::from(y) + 0.5, "{kind}");
    }
}

#[test]
fn dispensed_eggs_bring_different_mobs_that_stand_on_the_block_below() {
    let (mut s, _, y) = world("hatch-dispenser");
    let item = "id:\"minecraft:horse_spawn_egg\",count:32";
    run(&mut s, &format!("setblock 4 {y} 3 oak_slab"));
    let items = format!("{{Items:[{{Slot:0b,{item}}}]}}");
    run(
        &mut s,
        &format!("setblock 3 {y} 3 dispenser[facing=east]{items}"),
    );
    for _ in 0..15 {
        let at = [3, y, 3];
        let done = s
            .game
            .with_level(|l| magnetite_block::redstone::dispense_now(l, at, false));
        assert!(done);
    }
    let horses = of_kind(&mut s, HORSE);
    assert_eq!(horses.len(), 15);
    for id in horses {
        let at = s.game.ent(id).expect("a horse").pos;
        assert_eq!([at.x, at.y, at.z], [4.5, f64::from(y) + 0.5, 3.5]);
    }
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert!(coats.len() > 2, "{coats:?}");
}

#[test]
fn monster_eggs_do_nothing_in_peaceful_worlds() {
    let (mut s, _, y) = world("hatch-peaceful");
    let item = |kind: &str| format!("id:\"minecraft:{kind}_spawn_egg\",count:2");
    for (x, kind) in [(3, "zombie"), (-3, "cow")] {
        let items = format!("{{Items:[{{Slot:0b,{}}}]}}", item(kind));
        run(
            &mut s,
            &format!("setblock {x} {y} 3 dispenser[facing=up]{items}"),
        );
    }
    let born = |s: &mut TestServer| {
        for x in [3, -3] {
            s.game
                .with_level(|l| magnetite_block::redstone::dispense_now(l, [x, y, 3], false));
        }
        let zombies = of_kind(s, "minecraft:zombie").len();
        (zombies, of_kind(s, "minecraft:cow").len())
    };
    run(&mut s, "difficulty peaceful");
    assert_eq!(born(&mut s), (0, 1));
    run(&mut s, "difficulty easy");
    assert_eq!(born(&mut s), (1, 2));
}
