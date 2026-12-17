// Checks of mob values and brain memories plugins set.

use super::{Val, apply, read};
use crate::game::test_server::TestServer;
use crate::host_mobs::MobWrite;
use magnetite_nbt::Tag;

fn world(name: &str) -> (TestServer, f64) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    let y = s.game.spawn[1].floor();
    (s, y)
}

fn spawn(s: &mut TestServer, kind: &str, y: f64) -> i32 {
    s.game
        .summon(&format!("minecraft:{kind}"), [2.5, y, 0.5])
        .expect("spawn")
}

fn get(s: &TestServer, id: i32, key: &str) -> Option<Val> {
    // Safe because the test runs alone with no stage running.
    let e = unsafe { s.game.entities.get_shared(id) }?;
    read(&s.game, e, key)
}

fn keeps(s: &mut TestServer, id: i32, key: &str, v: Val) {
    assert!(apply(&mut s.game, id, key, &v).is_some(), "{key} is taken");
    assert_eq!(get(s, id, key), Some(v), "{key} reads back");
}

fn text(t: &str) -> Val {
    Val::Text(t.into())
}

#[test]
fn mobs_keep_what_plugins_chose() {
    let (mut s, y) = world("values-keep");
    let bee = spawn(&mut s, "bee", y);
    keeps(&mut s, bee, "time_since_sting", Val::Long(40));
    keeps(&mut s, bee, "cannot_enter_hive_ticks", Val::Long(300));
    keeps(&mut s, bee, "crops_grown", Val::Long(6));
    keeps(&mut s, bee, "hive", text("4,70,-3"));
    assert_eq!(get(&s, bee, "crops_grown"), Some(Val::Long(6)));
    assert_eq!(get(&s, bee, "rolling_override"), Some(Val::Long(-1)));
    keeps(&mut s, bee, "rolling_override", Val::Long(1));
    let bat = spawn(&mut s, "bat", y + 3.0);
    keeps(&mut s, bat, "fly_target", text("4,70,-3"));
    keeps(&mut s, bat, "fly_target", text(""));
    let wither = spawn(&mut s, "wither", y + 8.0);
    assert_eq!(get(&s, wither, "portals"), Some(Val::Long(0)));
    keeps(&mut s, wither, "portals", Val::Long(1));
    let trader = spawn(&mut s, "wandering_trader", y);
    for drink in ["drinks_potion", "drinks_milk"] {
        assert_eq!(get(&s, trader, drink), Some(Val::Long(1)));
        keeps(&mut s, trader, drink, Val::Long(0));
    }
    let creeper = spawn(&mut s, "creeper", y);
    assert_eq!(get(&s, creeper, "igniter"), Some(Val::Long(-1)));
    keeps(&mut s, creeper, "igniter", Val::Long(i64::from(bee)));
    assert_eq!(get(&s, creeper, "portals"), None, "only withers have it");
}

#[test]
fn a_bee_saves_how_long_it_stays_out_of_hives() {
    let (mut s, y) = world("values-bee");
    let bee = spawn(&mut s, "bee", y);
    keeps(&mut s, bee, "cannot_enter_hive_ticks", Val::Long(250));
    let saved = s.game.entity_save_nbt(bee).expect("saved bee");
    assert_eq!(saved.get("CannotEnterHiveTicks"), Some(&Tag::Int(250)));
    let at = s.game.spawn;
    let again = s.game.cmd_summon_with("minecraft:bee", at, &saved);
    let left = get(&s, again.expect("bee"), "cannot_enter_hive_ticks");
    assert_eq!(left, Some(Val::Long(250)));
}

#[test]
fn villagers_remember_what_plugins_tell_them() {
    let (mut s, y) = world("values-memory");
    let v = spawn(&mut s, "villager", y);
    for place in ["home", "job_site", "potential_job_site", "meeting_point"] {
        let key = format!("memory:{place}");
        assert_eq!(get(&s, v, &key), Some(Val::None));
        keeps(&mut s, v, &key, text("1,10,64,-20"));
        keeps(&mut s, v, &key, Val::None);
    }
    keeps(&mut s, v, "memory:last_slept", Val::Long(1234));
    keeps(&mut s, v, "memory:golem_detected_recently", Val::Long(1));
    keeps(&mut s, v, "memory:last_slept", Val::None);
    assert!(apply(&mut s.game, v, "memory:home", &text("nowhere")).is_none());
    let cow = spawn(&mut s, "cow", y);
    assert_eq!(get(&s, cow, "memory:home"), None, "a cow has no bed");
    let axolotl = spawn(&mut s, "axolotl", y);
    keeps(&mut s, axolotl, "memory:play_dead_ticks", Val::Long(90));
}

#[test]
fn no_health_ends_an_armor_stand() {
    let (mut s, y) = world("values-stand");
    let stand = spawn(&mut s, "armor_stand", y);
    s.game.apply_mob_write(stand, MobWrite::Health(0.0));
    s.tick();
    let left = s.game.entities.get(stand).is_some_and(|e| !e.removed);
    assert!(!left, "the stand is gone");
}

#[test]
fn commands_read_entities_no_save_keeps() {
    let (mut s, y) = world("values-data");
    let bolt = spawn(&mut s, "lightning_bolt", y);
    assert!(s.game.entity_save_nbt(bolt).is_none());
    let data = s.game.command_nbt(bolt).expect("data of the bolt");
    assert!(data.contains_key("Pos") && data.contains_key("UUID"));
}

#[test]
fn llamas_line_up_and_fish_swim_together() {
    let (mut s, y) = world("values-herds");
    let llama: Vec<i32> = (0..3).map(|_| spawn(&mut s, "llama", y)).collect();
    let no_one = Val::Long(-1);
    let who = |id: i32| Val::Long(i64::from(id));
    assert_eq!(get(&s, llama[0], "caravan_head"), Some(no_one.clone()));
    keeps(&mut s, llama[1], "caravan_head", who(llama[0]));
    assert_eq!(get(&s, llama[0], "caravan_tail"), Some(who(llama[1])));
    keeps(&mut s, llama[1], "caravan_head", who(llama[2]));
    assert_eq!(get(&s, llama[0], "caravan_tail"), Some(no_one.clone()));
    keeps(&mut s, llama[1], "caravan_head", no_one.clone());
    assert_eq!(get(&s, llama[2], "caravan_tail"), Some(no_one.clone()));
    let itself = apply(&mut s.game, llama[0], "caravan_head", &who(llama[0]));
    assert!(itself.is_none(), "nobody follows itself");

    let fish: Vec<i32> = (0..3).map(|_| spawn(&mut s, "cod", y)).collect();
    assert_eq!(get(&s, fish[0], "school_size"), Some(Val::Long(1)));
    for f in [fish[1], fish[2], fish[2]] {
        keeps(&mut s, f, "school_leader", who(fish[0]));
    }
    assert_eq!(get(&s, fish[0], "school_size"), Some(Val::Long(3)));
    keeps(&mut s, fish[1], "school_leader", no_one);
    assert_eq!(get(&s, fish[0], "school_size"), Some(Val::Long(2)));
    let llama_in_school = apply(&mut s.game, fish[1], "school_leader", &who(llama[0]));
    assert!(llama_in_school.is_none());
    assert_eq!(get(&s, llama[0], "school_size"), None);
}

#[test]
fn the_beam_of_a_guardian_charges_as_plugins_say() {
    let (mut s, y) = world("values-laser");
    for kind in ["guardian", "elder_guardian"] {
        let g = spawn(&mut s, kind, y);
        keeps(&mut s, g, "laser_ticks", Val::Long(45));
    }
    let cow = spawn(&mut s, "cow", y);
    assert_eq!(get(&s, cow, "laser_ticks"), None);
}

#[test]
fn raiders_count_how_often_they_stray() {
    let (mut s, y) = world("values-strays");
    let p = spawn(&mut s, "pillager", y);
    keeps(&mut s, p, "ticks_outside_raid", Val::Long(12));
    assert!(apply(&mut s.game, p, "ticks_outside_raid", &Val::Long(-1)).is_none());
    let cow = spawn(&mut s, "cow", y);
    assert_eq!(get(&s, cow, "ticks_outside_raid"), None);
}

#[test]
fn exempt_entities_go_through_one_another() {
    let (mut s, y) = world("values-exemptions");
    let (a, b) = (spawn(&mut s, "cow", y), spawn(&mut s, "cow", y));
    let friend = s.game.entities.get(b).expect("a cow").uuid.to_string();
    let none = || Some(Val::Text(String::new()));
    assert_eq!(get(&s, a, "exemptions"), none());
    let friend = Val::Text(friend);
    for _ in 0..2 {
        apply(&mut s.game, a, "exempt", &friend).expect("exempt");
        assert_eq!(get(&s, a, "exemptions"), Some(friend.clone()));
    }
    apply(&mut s.game, a, "unexempt", &friend).expect("back");
    assert_eq!(get(&s, a, "exemptions"), none());
    let wrong = Val::Text("nobody".into());
    assert!(apply(&mut s.game, a, "exempt", &wrong).is_none());
}

#[test]
fn plugins_keep_a_player_from_the_disk() {
    let (mut s, _) = world("values-persistent");
    let id = *s.game.views.keys().next().expect("a player");
    let uuid = s.game.entities.get(id).expect("a player").uuid;
    assert_eq!(get(&s, id, "saved"), Some(Val::Long(1)));
    keeps(&mut s, id, "saved", Val::Long(0));
    s.game.save_player(id);
    s.game.store.flush();
    assert!(s.game.store.read_player(uuid).is_none(), "nothing saved");
    keeps(&mut s, id, "saved", Val::Long(1));
    s.game.save_player(id);
    s.game.store.flush();
    assert!(s.game.store.read_player(uuid).is_some(), "saved again");
    keeps(&mut s, id, "hurt_direction", Val::Double(45.0));
}
