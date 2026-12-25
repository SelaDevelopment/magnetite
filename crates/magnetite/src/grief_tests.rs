// In process game checks of mobs changing blocks.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::GameOp;
use magnetite_entity::mob::grief::{Grief, carried_block};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

fn with(name: &str, props: &[(&str, &str)]) -> u32 {
    magnetite_data::blocks::by_name(name)
        .and_then(|b| b.state_with(props))
        .expect("state")
}

// A flat world with one player at spawn.
fn world(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    let sp = s.game.spawn;
    let at = [
        sp[0].floor() as i32,
        sp[1].floor() as i32,
        sp[2].floor() as i32,
    ];
    (s, id, at)
}

fn put(s: &mut TestServer, p: [i32; 3], block: u32) {
    s.game.with_level(|l| {
        magnetite_block::set_block(l, p, block, 2);
    });
}

fn items(s: &mut TestServer, item: &str) -> i32 {
    let want = magnetite_data::registries::ITEM.id(item).expect("item") as i32;
    let ents = &mut s.game.entities;
    ents.ids()
        .into_iter()
        .filter_map(|id| {
            let e = ents.get(id)?;
            let i = e.item()?;
            (!e.removed && i.stack.item == want).then_some(i.stack.count)
        })
        .sum()
}

fn grief(s: &mut TestServer, g: Grief) {
    s.game.game_op(GameOp::Grief(g));
}

fn center(p: [i32; 3]) -> [f64; 3] {
    [
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    ]
}

#[test]
fn an_enderman_picks_up_a_block_next_to_it() {
    let (mut s, _, sp) = world("grief-take");
    let c = [sp[0] + 12, sp[1], sp[2]];
    let dirt = state("dirt");
    let stone = state("stone");
    // A dirt pocket two high under a stone roof.
    for x in -2..=2 {
        for z in -2..=2 {
            for y in 0..2 {
                if (x, z) != (0, 0) {
                    put(&mut s, [c[0] + x, c[1] + y, c[2] + z], dirt);
                }
            }
            put(&mut s, [c[0] + x, c[1] + 3, c[2] + z], stone);
        }
    }
    let man = s
        .game
        .summon("minecraft:enderman", center(c))
        .expect("enderman");
    let mut took = None;
    for t in 0..4000 {
        s.tick();
        s.drain();
        let held = s.game.entities.get(man).map_or(0, carried_block);
        if held != 0 {
            took = Some((t, held));
            break;
        }
    }
    let (_, held) = took.expect("the enderman took a block");
    assert_eq!(held, dirt);
    let mut gone = Vec::new();
    for x in -2..=2 {
        for z in -2..=2 {
            for y in 0..2 {
                let p = [c[0] + x, c[1] + y, c[2] + z];
                if (x, z) != (0, 0) && s.game.bs(p) != dirt {
                    gone.push(p);
                }
            }
        }
    }
    assert_eq!(gone.len(), 1, "one block went, {gone:?}");
    let g = gone[0];
    assert!(
        (g[0] - c[0]).abs() <= 1 && (g[2] - c[2]).abs() <= 1,
        "within reach"
    );
}

#[test]
fn a_cancelled_change_block_event_leaves_the_block() {
    let (mut s, _, sp) = world("grief-cancel");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let man = s
        .game
        .summon("minecraft:enderman", center(c))
        .expect("enderman");
    let melon = state("melon");
    let spot = [c[0] + 1, c[1], c[2]];
    put(&mut s, spot, melon);
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(
        &mut s,
        Grief::Take {
            enderman: man,
            pos: spot,
            state: melon,
        },
    );
    fake::clear_answers();
    assert_eq!(s.game.bs(spot), melon, "the melon stays");
    assert_eq!(s.game.entities.get(man).map_or(1, carried_block), 0);
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(man));
    assert_eq!(r.str().as_deref(), Some("minecraft:enderman"));
    r.double();
    r.double();
    r.double();
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(spot[0]), Some(spot[1]), Some(spot[2]))
    );
    assert_eq!(r.int(), Some(0), "the melon would turn to air");
    // The melon goes into the hands of the enderman.
    grief(
        &mut s,
        Grief::Take {
            enderman: man,
            pos: spot,
            state: melon,
        },
    );
    assert_eq!(s.game.bs(spot), 0);
    assert_eq!(s.game.entities.get(man).map_or(0, carried_block), melon);
}

#[test]
fn a_fox_takes_glow_berries_and_plugins_may_stop_it() {
    let (mut s, _, sp) = world("grief-vines");
    let c = [sp[0] + 10, sp[1], sp[2]];
    let fox = s.game.summon("minecraft:fox", center(c)).expect("fox");
    let vine = [c[0] + 1, c[1] + 2, c[2]];
    put(&mut s, [vine[0], vine[1] + 1, vine[2]], state("stone"));
    let full = with("cave_vines", &[("berries", "true")]);
    put(&mut s, vine, full);
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(&mut s, Grief::Berries { fox, pos: vine });
    fake::clear_answers();
    assert_eq!(s.game.bs(vine), full, "the plugin kept the berries");
    grief(&mut s, Grief::Berries { fox, pos: vine });
    assert!(!magnetite_block::state::flag(s.game.bs(vine), "berries"));
    assert_eq!(items(&mut s, "glow_berries"), 1);
    // A bush asks with its picked state and keeps its age when refused.
    let bush = [c[0] - 1, c[1], c[2]];
    let ripe = with("sweet_berry_bush", &[("age", "3")]);
    put(&mut s, bush, ripe);
    let _ = fake::fired();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    grief(&mut s, Grief::Berries { fox, pos: bush });
    fake::clear_answers();
    assert_eq!(s.game.bs(bush), ripe);
    assert_eq!(items(&mut s, "sweet_berries"), 0, "nothing dropped");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!(r.int(), Some(fox));
    assert_eq!(r.str().as_deref(), Some("minecraft:fox"));
    r.double();
    r.double();
    r.double();
    assert_eq!(
        (r.int(), r.int(), r.int()),
        (Some(bush[0]), Some(bush[1]), Some(bush[2]))
    );
    let picked = with("sweet_berry_bush", &[("age", "1")]);
    assert_eq!(r.int(), Some(picked as i32), "the bush would be picked");
}
