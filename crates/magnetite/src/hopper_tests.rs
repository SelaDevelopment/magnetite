// Several hoppers at the same item entity or container entity.

use crate::game::test_server::TestServer;
use magnetite_block::Level;
use magnetite_block::redstone::tick_hopper;
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_nbt::Tag;

fn run(s: &mut TestServer, line: &str) {
    let (_, said) = s.game.run_console_capture(line);
    assert!(!said.contains("<--"), "{line}: {said}");
}

// A world whose chunks around the spawn tick.
fn world(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    run(&mut s, "gamerule spawn_mobs false");
    s.join(0, 1, false);
    (0..3).for_each(|_| s.tick());
    s
}

fn in_blocks(s: &mut TestServer, all: &[[i32; 3]]) -> i64 {
    let count = |t: &Tag| t.as_compound()?.get("count")?.as_i64();
    s.game.with_level(|l| {
        let lists = all.iter().filter_map(|&at| {
            let Tag::List(items) = l.block_entity(at)?.data.get("Items")? else {
                return None;
            };
            Some(items.iter().filter_map(count).sum::<i64>())
        });
        lists.sum()
    })
}

fn in_items(s: &TestServer) -> i64 {
    let ids = s.game.entities.ids();
    let of = |id| Some(s.game.ent(id).filter(|e| !e.removed)?.item()?.stack.count);
    ids.into_iter().filter_map(of).map(i64::from).sum()
}

fn in_entity(s: &TestServer, id: i32) -> i64 {
    let e = s.game.ent(id).expect("the container");
    let items = e.chest_items().expect("its slots");
    items.iter().map(|i| i64::from(i.count.max(0))).sum()
}

// The corner where four tiles meet and one inside a tile.
const CORNERS: [[i32; 2]; 2] = [[0, 0], [8, 8]];

fn square([x, z]: [i32; 2]) -> [[i32; 3]; 4] {
    [
        [x, 80, z],
        [x - 1, 80, z],
        [x, 80, z - 1],
        [x - 1, 80, z - 1],
    ]
}

#[test]
fn hoppers_that_share_an_item_take_it_once() {
    for (n, at) in CORNERS.into_iter().enumerate() {
        let mut s = world(&format!("hopper-item-{n}"));
        let hoppers = square(at);
        for [x, y, z] in hoppers {
            run(&mut s, &format!("setblock {x} {y} {z} hopper"));
        }
        let [x, z] = at;
        run(
            &mut s,
            &format!("summon item {x}.0 80.7 {z}.0 {{Item:{{id:dirt,count:64}},NoGravity:1b}}"),
        );
        for _ in 0..12 {
            s.tick();
            assert_eq!(in_blocks(&mut s, &hoppers) + in_items(&s), 64);
        }
        assert_eq!(in_items(&s), 0);
    }
}

#[test]
fn hoppers_that_share_a_container_entity_copy_nothing() {
    for (n, at) in CORNERS.into_iter().enumerate() {
        let mut s = world(&format!("hopper-boat-{n}"));
        let hoppers = square(at);
        let place = [f64::from(at[0]), 81.0, f64::from(at[1])];
        let boat = s.game.summon("minecraft:oak_chest_boat", place);
        let boat = boat.expect("a boat");
        let e = s.game.entities.get_mut(boat).expect("a boat");
        e.no_gravity = true;
        let items = e.chest_items_mut().expect("its slots");
        items[0] = magnetite_inventory::stack::make("minecraft:dirt", 40);
        for [x, y, z] in hoppers {
            run(&mut s, &format!("setblock {x} {y} {z} hopper"));
        }
        for _ in 0..40 {
            s.tick();
            assert_eq!(in_blocks(&mut s, &hoppers) + in_entity(&s, boat), 40);
        }
        assert!(in_blocks(&mut s, &hoppers) >= 16);
    }
}

#[test]
fn hoppers_that_push_into_one_container_entity_lose_nothing() {
    let mut s = world("hopper-push");
    let cart = s
        .game
        .summon("minecraft:chest_minecart", [8.5, 80.0, 8.5])
        .expect("a cart");
    s.game.entities.get_mut(cart).expect("a cart").no_gravity = true;
    let hoppers = [[7, 80, 8], [9, 80, 8]];
    for ([x, y, z], facing) in hoppers.into_iter().zip(["east", "west"]) {
        let held = "{Items:[{Slot:0b,id:dirt,count:6}]}";
        let line = format!("setblock {x} {y} {z} hopper[facing={facing}]{held}");
        run(&mut s, &line);
    }
    for _ in 0..70 {
        s.tick();
        assert_eq!(in_blocks(&mut s, &hoppers) + in_entity(&s, cart), 12);
    }
    assert_eq!(in_entity(&s, cart), 12);
}

#[test]
fn plugins_hear_of_a_shared_item_once() {
    let mut s = world("hopper-event");
    let hoppers = square([8, 8]);
    for [x, y, z] in hoppers {
        run(&mut s, &format!("setblock {x} {y} {z} hopper"));
    }
    let summon = "summon item 8.0 80.7 8.0 {Item:{id:dirt,count:64},NoGravity:1b}";
    run(&mut s, summon);
    fake::listen();
    fake::fired();
    s.game
        .with_level(|l| hoppers.iter().for_each(|&at| tick_hopper(l, at)));
    let fired = fake::fired();
    let pickups = fired.iter().filter(|f| f.0 == ids::HOPPER_PICKUP);
    assert_eq!(pickups.count(), 1);
    assert_eq!(in_blocks(&mut s, &hoppers) + in_items(&s), 64);
}

#[test]
fn an_item_a_hopper_took_is_gone_for_everybody_else() {
    let mut s = world("hopper-gone");
    let pid = *s.game.views.keys().next().expect("a player");
    run(&mut s, "setblock 8 80 8 hopper");
    // The hopper has room for one of the two items.
    let full = (1..5).map(|i| format!("{{Slot:{i}b,id:stone,count:64}}"));
    let slots: Vec<String> = std::iter::once("{Slot:0b,id:dirt,count:63}".to_owned())
        .chain(full)
        .collect();
    run(
        &mut s,
        &format!("data merge block 8 80 8 {{Items:[{}]}}", slots.join(",")),
    );
    run(&mut s, "tp p0 8.5 81 8.5");
    s.tick();
    let e = s.game.entities.get_mut(pid).expect("a player");
    e.player_mut().expect("a player").awaiting_teleport = None;
    run(
        &mut s,
        "summon item 8.5 80.8 8.5 {Item:{id:dirt,count:2},NoGravity:1b,PickupDelay:0}",
    );
    s.tick();
    let p = s.game.ent(pid).and_then(|e| e.player()).expect("a player");
    let mine: i64 = p
        .inventory
        .slots
        .iter()
        .map(|i| i64::from(i.count.max(0)))
        .sum();
    let left = in_items(&s);
    let taken = in_blocks(&mut s, &[[8, 80, 8]]) - 64 * 4 - 63;
    assert_eq!((mine + left + taken, taken), (2, 1));
}

// Two blocks at a corner that face what stands between them.
fn facing([x, z]: [i32; 2]) -> [([i32; 3], &'static str); 2] {
    [([x + 1, 80, z], "west"), ([x - 2, 80, z], "east")]
}

fn hold_still(s: &mut TestServer, kind: &str, [x, z]: [i32; 2]) -> i32 {
    let at = [f64::from(x), 80.0, f64::from(z) + 0.5];
    let id = s.game.summon(kind, at).expect("an entity");
    let e = s.game.entities.get_mut(id).expect("an entity");
    e.no_gravity = true;
    id
}

// Gives both blocks a pulse in the same tick.
fn pulse(s: &mut TestServer, blocks: &[[i32; 3]]) {
    for block in ["redstone_block", "air"] {
        for [x, y, z] in blocks {
            run(s, &format!("setblock {x} {} {z} {block}", y + 1));
        }
        (0..8).for_each(|_| s.tick());
    }
}

#[test]
fn droppers_and_crafters_that_push_into_one_container_entity_lose_nothing() {
    crate::containers::init();
    for kind in ["dropper", "crafter"] {
        for into in ["chest_minecart", "oak_chest_boat"] {
            let mut s = world(&format!("push-{kind}-{into}"));
            let target = hold_still(&mut s, &format!("minecraft:{into}"), CORNERS[0]);
            let blocks = facing(CORNERS[0]).map(|(at, _)| at);
            for ([x, y, z], facing) in facing(CORNERS[0]) {
                let (state, item) = match kind {
                    "dropper" => (format!("facing={facing}"), "dirt"),
                    // One flower makes one dye.
                    _ => (format!("orientation={facing}_up"), "dandelion"),
                };
                let held = format!("{{Items:[{{Slot:0b,id:{item},count:6}}]}}");
                run(
                    &mut s,
                    &format!("setblock {x} {y} {z} {kind}[{state}]{held}"),
                );
            }
            for _ in 0..6 {
                pulse(&mut s, &blocks);
                let all = in_blocks(&mut s, &blocks) + in_entity(&s, target) + in_items(&s);
                assert_eq!(all, 12, "{kind} {into}");
            }
            assert_eq!(in_entity(&s, target), 12, "{kind} {into}");
        }
    }
}

#[test]
fn dispensers_that_serve_one_entity_lose_nothing() {
    use magnetite_entity::mob::equip::{BODY, HEAD};
    use magnetite_protocol::types::MetaValue;
    const CHEST: u8 = magnetite_data::entity_data::abstract_chested_horse::DATA_ID_CHEST.index;
    let kinds = [
        ("armor_stand", "iron_helmet"),
        ("donkey", "chest"),
        ("sulfur_cube", "dirt"),
    ];
    for (kind, item, at) in kinds.iter().flat_map(|k| CORNERS.map(|at| (k.0, k.1, at))) {
        let mut s = world(&format!("serve-{kind}-{}", at[0]));
        let target = hold_still(&mut s, &format!("minecraft:{kind}"), at);
        run(
            &mut s,
            &format!(
                "data merge entity @e[type={kind},limit=1] {{NoAI:1b,Tame:1b,PersistenceRequired:1b}}"
            ),
        );
        let blocks = facing(at).map(|(at, _)| at);
        for ([x, y, z], facing) in facing(at) {
            let held = format!("{{Items:[{{Slot:0b,id:{item},count:1}}]}}");
            run(
                &mut s,
                &format!("setblock {x} {y} {z} dispenser[facing={facing}]{held}"),
            );
        }
        pulse(&mut s, &blocks);
        let e = s.game.ent(target).expect("an entity");
        let worn = match kind {
            "armor_stand" => !e.equipment(HEAD).is_empty(),
            "donkey" => e.meta.get(CHEST) == Some(&MetaValue::Boolean(true)),
            _ => !e.equipment(BODY).is_empty(),
        };
        assert!(worn, "{kind}");
        let left = in_blocks(&mut s, &blocks) + in_items(&s);
        assert_eq!(left, 1, "{kind}");
    }
}
