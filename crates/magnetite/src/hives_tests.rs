// Bees that leave and enter their hives.

use super::*;
use crate::game::test_server::TestServer;
use crate::plugin_events;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_jvm::events as ev;

const HIVE: [i32; 3] = [4, 70, 4];
const NIGHT: i64 = 18000;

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
fn bees_come_out_in_other_worlds_too() {
    let mut s = hive("hives-nether", 1, &["Age:0"]);
    assert_eq!(outside(&s).len(), 0);
    for _ in 0..45 {
        s.tick();
    }
    assert_eq!(outside(&s).len(), 1);
}

#[test]
fn bees_leave_at_the_front_and_stay_behind_a_wall() {
    let mut s = hive("hives-front", 0, &["Age:-100"]);
    s.game.run_console_capture("setblock 4 70 3 stone");
    wait(&mut s);
    assert_eq!((outside(&s).len(), inside(&s)), (0, 1));
    s.game.run_console_capture("setblock 4 70 3 air");
    wait(&mut s);
    assert_eq!(inside(&s), 0);
    let id = outside(&s)[0];
    let bee = s.game.ent(id).expect("the bee");
    assert!(bee.pos.z < 4.0 && bee.pos.z > 3.0, "at {:?}", bee.pos);
    assert!((bee.pos.x - 4.5).abs() < 1e-6);
    let home = bee
        .mob()
        .and_then(|m| m.x.bee.as_ref())
        .map(|b| b.places().0);
    assert_eq!(home, Some(Some(HIVE)));
}

#[test]
fn bees_sleep_at_night_but_flee_when_the_honey_is_taken() {
    let mut s = hive("hives-night", 0, &["Age:0", "Age:0"]);
    s.game.run_console_capture(&format!("time set {NIGHT}"));
    s.tick();
    wait(&mut s);
    assert_eq!((outside(&s).len(), inside(&s)), (0, 2));
    s.game.release_hive(HIVE, &BeesOut::Dispensed);
    assert_eq!(inside(&s), 2, "a dispenser does not wake them");
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("a player");
    s.game.release_hive(HIVE, &BeesOut::Harvest(id));
    assert_eq!((outside(&s).len(), inside(&s)), (2, 0));
}

#[test]
fn smoke_keeps_bees_inside_when_the_honey_is_taken() {
    let mut s = hive("hives-smoke", 0, &["Age:0"]);
    s.game.run_console_capture("setblock 4 69 4 campfire");
    s.game.release_hive(HIVE, &BeesOut::Harvest(-1));
    assert_eq!((outside(&s).len(), inside(&s)), (0, 1));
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

#[test]
fn fire_and_a_broken_hive_drive_the_bees_out() {
    let mut s = hive("hives-fire", 0, &["Age:0"]);
    s.game.run_console_capture("setblock 4 69 4 netherrack");
    s.game.run_console_capture("setblock 5 69 4 netherrack");
    s.game.run_console_capture("setblock 5 70 4 fire");
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!((outside(&s).len(), inside(&s)), (1, 0));
    let mut s = hive("hives-broken", 0, &["Age:0", "Age:0"]);
    let broken = BeesOut::Broken {
        player: None,
        state: s.game.bs(HIVE),
        data: s.game.hive_data(HIVE).cloned().expect("its data"),
    };
    s.game.run_console_capture("setblock 4 70 4 air");
    s.game.release_hive(HIVE, &broken);
    assert_eq!(outside(&s).len(), 2);
}

#[test]
fn a_bee_that_flies_in_tells_the_hive_about_its_flower() {
    let mut s = hive("hives-flower", 0, &[]);
    let id = s
        .game
        .summon("minecraft:bee", [4.5, 70.5, 2.5])
        .expect("a bee");
    let bee = s.game.entities.get(id).expect("the bee");
    let mut data = magnetite_entity::nbt::entity_to_nbt(bee).expect("a save");
    data.insert("flower_pos".into(), Tag::IntArray(vec![1, 2, 3]));
    s.game.hive_enter(HIVE, true, data.clone());
    let saved = s.game.hive_data(HIVE).expect("its data");
    assert_eq!(place(saved, "flower_pos"), Some([1, 2, 3]));
    let first = &residents(saved)[0];
    assert_eq!(number(first, "min_ticks_in_hive"), Some(2400));
    let Some(Tag::Compound(kept)) = first.get("entity_data") else {
        panic!("a bee inside");
    };
    assert!(FORGOTTEN.iter().all(|k| kept.get(*k).is_none()));
    let before = outside(&s).len();
    for _ in 0..3 {
        s.game.hive_enter(HIVE, false, data.clone());
    }
    assert_eq!(inside(&s), 3);
    assert_eq!(outside(&s).len(), before + 1, "a full hive sends it back");
}
