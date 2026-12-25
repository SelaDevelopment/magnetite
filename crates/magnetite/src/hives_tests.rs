// Bees that leave and enter their hives.

use super::*;
use crate::game::test_server::TestServer;
use crate::plugin_events;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_jvm::events as ev;

const HIVE: [i32; 3] = [4, 70, 4];
// A world with a hive that looks north with some bees.
fn hive(name: &str, dim: u8, bees: &[&str]) -> TestServer {
    let mut s = TestServer::new(name);
    s.tick();
    let world = crate::dimension::name(dim);
    let cmd = |s: &mut TestServer, c: &str| {
        s.game
            .run_console_capture(&format!("execute in {world} run {c}"));
    };
    cmd(&mut s, "forceload add 0 0");
    s.game
        .with_dim(dim, |g| crate::cmd_host::bounds_tests::load_square(g, 1));
    cmd(&mut s, "fill 2 69 1 6 74 6 air");
    let list: Vec<String> = bees
        .iter()
        .map(|b| {
            format!(
                "{{entity_data:{{id:\"minecraft:bee\",{b}}},ticks_in_hive:0,min_ticks_in_hive:20}}"
            )
        })
        .collect();
    let list = list.join(",");
    cmd(
        &mut s,
        &format!("setblock 4 70 4 beehive[facing=north]{{bees:[{list}]}}"),
    );
    s.game.with_dim(dim, |g| {
        g.dims.cur.spawners.hives.insert(HIVE);
    });
    s
}

fn outside(s: &TestServer) -> Vec<i32> {
    let mut ids = s.game.entities.ids();
    ids.retain(|id| {
        let e = s.game.ent(*id);
        e.is_some_and(|e| e.kind.name == "minecraft:bee" && !e.removed)
    });
    ids
}

fn inside(s: &TestServer) -> usize {
    s.game.hive_data(HIVE).map_or(0, |d| residents(d).len())
}

fn honey(s: &TestServer) -> i32 {
    magnetite_block::state::int(s.game.bs(HIVE), "honey_level")
}

// Looks at the hive as if its bees had waited long enough.
fn wait(s: &mut TestServer) {
    s.game.hive_tick(HIVE);
    s.game.hive_tick(HIVE);
}

#[test]
fn nectar_turns_into_honey_unless_a_plugin_refuses() {
    let mut s = hive("hives-honey", 0, &["HasNectar:1b"]);
    wait(&mut s);
    assert_eq!(outside(&s).len(), 1);
    assert!((1..=2).contains(&honey(&s)));
    let id = outside(&s)[0];
    let bee = s.game.ent(id).expect("the bee");
    let nectar = bee.mob().and_then(|m| m.x.bee.as_ref()).map(|b| b.nectar());
    assert_eq!(nectar, Some(false));
    let mut s = hive("hives-honey-refused", 0, &["HasNectar:1b"]);
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    wait(&mut s);
    fake::clear_answers();
    assert_eq!((outside(&s).len(), honey(&s)), (1, 0));
}

#[test]
fn a_plugin_can_keep_a_bee_in_its_hive() {
    let mut s = hive("hives-refused", 0, &["Age:0"]);
    plugin_events::fake::answer(ev::ENTITY_SPAWN, |payload| {
        assert!(String::from_utf8_lossy(payload).contains("BEEHIVE"));
        vec![1]
    });
    wait(&mut s);
    plugin_events::fake::forget();
    assert_eq!((outside(&s).len(), inside(&s)), (0, 1));
}
