// In process checks of plugin changes that land at once.

use super::*;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use crate::host::field;
use crate::host_ops::op;
use crate::plugin_server::sub;
use magnetite_data::blocks::default_state;
use magnetite_inventory::stack::item_id;
use magnetite_jvm::Host as _;
use magnetite_jvm::wire::WireWriter;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Encode;
use magnetite_world::ChunkPos;

// A server with one player and the block two steps beside them.
fn server(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    let at = s.game.spawn.map(|v| v.floor() as i32);
    s.game
        .ensure_chunk(ChunkPos::new((at[0] + 2) >> 4, at[2] >> 4));
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    (s, id, [at[0] + 2, at[1] + 3, at[2]])
}

// Runs plugin code that no game code waits for.
fn plugin<R>(s: &mut TestServer, f: impl FnOnce(&GameHost) -> R) -> R {
    let host = s.game.host.clone();
    world_access::open(&s.game.chunks);
    let r = world_access::plugin_code(&s.game, || f(&host));
    s.game.send_gathered();
    r
}

fn state(name: &str) -> i32 {
    default_state(name).expect("block") as i32
}

fn block(h: &GameHost, at: [i32; 3]) -> i32 {
    let mut out = [-1];
    h.block_states(0, &at, &mut out);
    out[0]
}

fn look<R>(id: i32, f: impl FnOnce(&GameEntity) -> R) -> R {
    world_access::entity(id, |_, e| f(e))
        .flatten()
        .expect("entity")
}

fn slot(id: i32, i: usize) -> ItemStack {
    look(id, |e| {
        e.player().expect("player").inventory.slots[i].clone()
    })
}

fn bytes(stack: &ItemStack) -> Vec<u8> {
    let mut out = Vec::new();
    stack.encode(&mut out);
    out
}

fn stones() -> ItemStack {
    ItemStack::new(item_id("minecraft:stone"), 5)
}

fn run(h: &GameHost, who: i32, line: &str) {
    let mut w = WireWriter::new();
    w.int(who).str(line);
    h.call(op::VANILLA_COMMAND, 0, &w.finish())
        .expect("command");
}

fn hold(h: &GameHost, on: i32) {
    let mut w = WireWriter::new();
    w.int(sub::HOLD).int(on).int(-1);
    h.call(op::SERVER, 0, &w.finish()).expect("hold");
}

#[test]
fn blocks_change_with_their_neighbors_before_the_call_ends() {
    let (mut s, _, at) = server("settle-blocks");
    let above = [at[0], at[1] + 1, at[2]];
    let (stone, torch) = (state("stone"), state("torch"));
    plugin(&mut s, |h| {
        let both = [
            at[0], at[1], at[2], stone, above[0], above[1], above[2], torch,
        ];
        assert_eq!(h.set_blocks(0, &both, 1), 0);
        assert_eq!((block(h, at), block(h, above)), (stone, torch));
        h.set_blocks(0, &[at[0], at[1], at[2], 0], 1);
        assert_eq!((block(h, at), block(h, above)), (0, 0));
    });
}

#[test]
fn a_replaced_container_drops_what_it_holds() {
    let (mut s, _, at) = server("settle-chest");
    run_setup(&mut s, at);
    plugin(&mut s, |h| {
        h.set_blocks(0, &[at[0], at[1], at[2], state("stone")], 1);
    });
    let dropped: Vec<ItemStack> = s
        .game
        .entities
        .ids()
        .into_iter()
        .filter_map(|id| Some(s.game.entities.get(id)?.item()?.stack.clone()))
        .collect();
    assert_eq!(dropped, [stones()]);
}

// Places a chest that holds some stones.
fn run_setup(s: &mut TestServer, at: [i32; 3]) {
    let [x, y, z] = at;
    let line = format!("setblock {x} {y} {z} chest{{Items:[{{Slot:0b,id:stone,count:5}}]}}");
    plugin(s, |h| run(h, -1, &line));
}

#[test]
fn items_health_and_mode_change_before_the_call_ends() {
    let (mut s, id, _) = server("settle-player");
    plugin(&mut s, |h| {
        assert_eq!(h.inventory_write(id, 0, 3, &bytes(&stones())), 0);
        assert_eq!(slot(id, 3), stones());
        assert_eq!(h.inventory_write(id, 3, 0, &bytes(&stones())), 0);
        assert_eq!(h.live_cursor(id), Some(stones()));
        h.set_player_state(id, field::GAME_MODE as i32, 1);
        assert!(look(id, |e| e.player().expect("player").creative));
        h.set_player_state(id, field::GAME_MODE as i32, 0);
        let health = |v: f64| h.set_player_state(id, field::HEALTH as i32, v.to_bits() as i64);
        health(5.0);
        assert!(!look(id, crate::survival::is_dead));
        health(0.0);
        assert!(look(id, crate::survival::is_dead));
    });
}

#[test]
fn a_teleport_takes_a_rider_out_of_the_seat() {
    let (mut s, id, at) = server("settle-teleport");
    let spot = at.map(f64::from);
    let boat = s
        .game
        .cmd_summon_with("minecraft:oak_boat", spot, &Compound::new())
        .expect("boat");
    s.game.cmd_mount(id, boat).expect("a free seat");
    let to = [spot[0] + 1.5, spot[1], spot[2] + 1.5];
    plugin(&mut s, |h| {
        assert!(h.teleport(id, [to[0], to[1], to[2], 30.0, 0.0]));
        let now = look(id, |e| (e.vehicle, e.pos.to_array(), e.yaw));
        assert_eq!(now, (None, to, 30.0));
        assert!(look(boat, |e| e.passengers.is_empty()));
    });
}

#[test]
fn commands_run_at_once_with_the_level_just_given() {
    let (mut s, id, at) = server("settle-commands");
    let [x, y, z] = at;
    let line = format!("setblock {x} {y} {z} stone");
    plugin(&mut s, |h| {
        h.set_op_level(id, 0);
        run(h, id, &line);
        assert_eq!(block(h, at), 0, "no permission");
        h.set_op_level(id, 4);
        run(h, id, &line);
        assert_eq!(block(h, at), state("stone"));
    });
}

#[test]
fn changes_of_an_event_handler_wait_for_the_game() {
    let (mut s, id, _) = server("settle-event");
    plugin(&mut s, |h| {
        world_access::game_mut(|g| {
            g.host.inventory_write(id, 0, 3, &bytes(&stones()));
            assert!(g.host.waits());
            let p = g.entities.get(id).and_then(GameEntity::player);
            assert!(p.expect("player").inventory.slots[3].is_empty());
            // The handler itself already sees its change.
            assert_eq!(g.host.live_slots(id).expect("slots")[3], stones());
        });
        h.settle();
        assert_eq!(slot(id, 3), stones());
    });
}

#[test]
fn changes_that_belong_together_land_together() {
    let (mut s, _, at) = server("settle-hold");
    let write = [at[0], at[1], at[2], state("stone")];
    plugin(&mut s, |h| {
        hold(h, 1);
        h.set_blocks(0, &write, 1);
        assert!(h.loose_blocks(), "nothing lands while plugins hold");
        hold(h, 0);
        h.settle();
        assert!(!h.loose_blocks());
        // Writes without updates wait until something else looks.
        h.set_blocks(0, &write, 0);
        assert!(h.loose_blocks());
        h.settle_blocks();
        assert!(!h.loose_blocks());
        // So do writes that reach no other block.
        h.set_blocks(0, &write, 2 | (18 << 8));
        assert!(h.loose_blocks());
        h.settle_blocks();
        h.set_blocks(0, &write, 2 | (3 << 8));
        assert!(!h.loose_blocks());
    });
}

#[test]
fn a_mob_spawned_by_a_plugin_is_in_the_world_at_once() {
    let (mut s, _, at) = server("settle-spawn");
    plugin(&mut s, |h| {
        let mut w = WireWriter::new();
        w.str("minecraft:cow");
        for v in at {
            w.double(f64::from(v));
        }
        w.bytes(&[]).str("CUSTOM").int(0).double(0.0).double(0.0);
        h.call(op::MOB_SPAWN, 0, &w.finish()).expect("spawned");
        let cows = world_access::game_mut(|g| {
            let all = g.entities.ids().into_iter();
            all.filter(|&i| {
                g.entities
                    .get(i)
                    .is_some_and(|e| e.kind.name == "minecraft:cow")
            })
            .count()
        });
        assert_eq!(cows, Some(1));
    });
}

#[test]
fn given_items_show_a_pickup_and_the_rest_waits_for_the_player() {
    let (mut s, id, _) = server("settle-give");
    let items = |s: &mut TestServer| -> Vec<(i32, i32, bool)> {
        let all = s.game.entities.ids().into_iter();
        all.filter_map(|i| {
            let d = s.game.entities.get(i)?.item()?.clone();
            Some((d.stack.count, d.pickup_delay, d.owner.is_some()))
        })
        .collect()
    };
    s.game.hand_over(id, stones(), true);
    assert_eq!(items(&mut s), [(1, 32767, false)], "only for the animation");
    s.tick();
    s.tick();
    assert!(items(&mut s).is_empty());
    let p = s.game.entities.get_mut(id).and_then(|e| e.player_mut());
    let p = p.expect("player");
    assert_eq!(p.inventory.slots[0], stones());
    for slot in &mut p.inventory.slots[..36] {
        *slot = ItemStack::new(item_id("minecraft:dirt"), 64);
    }
    p.inventory.slots[0].count = 62;
    s.game
        .hand_over(id, ItemStack::new(item_id("minecraft:dirt"), 5), true);
    assert_eq!(items(&mut s), [(3, 0, true)], "what did not fit");

    // A loot command loses what does not fit.
    let mut one = Compound::new();
    one.insert("id".into(), Tag::String("minecraft:stone".into()));
    one.insert("count".into(), Tag::Int(1));
    assert!(!s.game.cmd_give_stack(id, &one));
    assert_eq!(items(&mut s).len(), 1);
}
