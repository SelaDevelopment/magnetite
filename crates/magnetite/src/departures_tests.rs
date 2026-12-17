// Tests of the reasons plugins hear when an entity leaves.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::Gone;
use magnetite_entity::mob::convert::Conversion;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::ItemStack;

// A flat world with the id and place of its player.
fn world(name: &str) -> (TestServer, i32, [f64; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    for id in [rule::SPAWN_MOBS, rule::MOB_DROPS] {
        s.game.world.cmd.rules.set(id, Value::Bool(false));
    }
    let id = *s.game.views.keys().next().expect("player");
    let at = s.game.entities.get(id).expect("player").pos.to_array();
    fake::listen();
    fake::fired();
    (s, id, at)
}

// The reasons plugins heard for an entity since the last look.
fn heard(id: i32) -> Vec<String> {
    let mut out = Vec::new();
    for (kind, payload) in fake::fired() {
        if kind != ids::ENTITY_REMOVE {
            continue;
        }
        let mut r = fake::read(&payload);
        let who = r.int();
        r.str();
        for _ in 0..3 {
            r.double();
        }
        if who == Some(id) {
            out.push(r.str().expect("cause"));
        }
    }
    out
}

// Ticks until the entity is gone and returns the reasons plugins heard.
fn wait(s: &mut TestServer, id: i32) -> Vec<String> {
    for _ in 0..80 {
        if s.game.entities.get(id).is_none() {
            break;
        }
        s.tick();
    }
    assert!(s.game.entities.get(id).is_none(), "{id} is still there");
    heard(id)
}

fn item(s: &mut TestServer, at: [f64; 3], count: i32) -> i32 {
    let id = s.game.summon("minecraft:item", at).expect("item");
    let stone = magnetite_data::registries::ITEM.id("stone").expect("stone");
    let e = s.game.entities.get_mut(id).expect("item");
    e.set_item_stack(ItemStack::new(stone as i32, count));
    e.item_mut().expect("item data").pickup_delay = 200;
    id
}

#[test]
fn plugins_hear_once_why_an_entity_leaves() {
    let (mut s, player, at) = world("departures");
    let near = |d: f64| [at[0] + d, at[1], at[2] + 4.0];

    let cow = s.game.summon("minecraft:cow", near(6.0)).expect("cow");
    s.game.die(cow);
    assert_eq!(heard(cow), [""; 0], "it still lies there");
    assert_eq!(wait(&mut s, cow), ["DEATH"]);

    let old = item(&mut s, near(3.0), 1);
    s.game
        .entities
        .get_mut(old)
        .unwrap()
        .item_mut()
        .unwrap()
        .age = 5999;
    assert_eq!(wait(&mut s, old), ["DESPAWN"]);

    let deep = item(&mut s, [at[0], -200.0, at[2]], 1);
    assert_eq!(wait(&mut s, deep), ["OUT_OF_WORLD"]);

    let one = item(&mut s, near(9.0), 1);
    let two = item(&mut s, near(9.0), 2);
    for _ in 0..60 {
        s.tick();
    }
    let left = [one, two].map(|id| s.game.entities.get(id).is_some());
    let gone = match left {
        [true, false] => two,
        [false, true] => one,
        _ => panic!("the items did not merge"),
    };
    assert_eq!(heard(gone), ["MERGE"]);

    let taken = item(&mut s, at, 1);
    s.game
        .entities
        .get_mut(taken)
        .unwrap()
        .item_mut()
        .unwrap()
        .pickup_delay = 0;
    assert_eq!(wait(&mut s, taken), ["PICKUP"]);

    let ball = [at[0] + 5.0, at[1] + 3.0, at[2]];
    let ball = s.game.summon("minecraft:snowball", ball).expect("snowball");
    assert_eq!(wait(&mut s, ball), ["HIT"]);

    let tnt = [at[0] + 40.0, at[1] + 30.0, at[2]];
    let tnt = s.game.summon("minecraft:tnt", tnt).expect("tnt");
    assert_eq!(wait(&mut s, tnt), ["EXPLODE"]);

    let zombie = s
        .game
        .summon("minecraft:zombie", near(12.0))
        .expect("zombie");
    s.game.convert_mob(zombie, Conversion::Drowned);
    assert_eq!(heard(zombie), ["TRANSFORMATION"]);

    let stand = s
        .game
        .summon("minecraft:armor_stand", near(15.0))
        .expect("stand");
    s.game.remove_entity(stand, Gone::Unload);
    assert_eq!(heard(stand), ["UNLOAD"]);
    let stand = s
        .game
        .summon("minecraft:armor_stand", near(15.0))
        .expect("stand");
    s.game.remove_entity(stand, Gone::Death);
    assert_eq!(heard(stand), [""; 0], "Paper stays silent here");
    s.game.remove_entity(player, Gone::Discard);
    assert!(s.game.entities.get(player).is_some(), "players stay");
    assert_eq!(heard(player), [""; 0]);
}

#[test]
fn an_entity_removed_before_it_joins_does_not_stay() {
    let (mut s, _, at) = world("departures-queued");
    let mut w = WireWriter::new();
    w.str("minecraft:cow")
        .double(at[0] + 3.0)
        .double(at[1])
        .double(at[2]);
    w.bytes(&[]).str("CUSTOM").int(0).double(0.0).double(0.0);
    let mut out = WireWriter::new();
    let host = s.game.host.clone();
    host.mob_spawn(0, &mut WireReader::new(&w.finish()), &mut out)
        .expect("spawns");
    let id = WireReader::new(&out.finish()).int().expect("id");
    let mut w = WireWriter::new();
    w.int(id).int(crate::host_mobs::write::REMOVE);
    host.mob_write(0, &mut WireReader::new(&w.finish()))
        .expect("removes");
    s.game.apply_host_ops();
    assert!(s.game.entities.get(id).is_none());
    assert_eq!(heard(id), ["PLUGIN"]);
    let left = host.departures.lock().of(id);
    assert_eq!(left, Some((Gone::Plugin, 1)));
}
