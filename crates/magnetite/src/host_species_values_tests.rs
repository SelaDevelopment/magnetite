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

// The same entity after a save and a load.
fn reloaded(s: &mut TestServer, id: i32) -> i32 {
    let kind = s.game.entities.get(id).expect("an entity").kind.name;
    let saved = s.game.entity_save_nbt(id).expect("a save");
    let at = s.game.spawn;
    let again = s.game.cmd_summon_with(kind, at, &saved);
    again.expect("the entity again")
}

#[test]
fn choices_of_plugins_survive_a_save() {
    let (mut s, y) = world("values-saved");
    let friend = "00000000-0000-0001-0000-000000000002";
    let fox = spawn(&mut s, "fox", y);
    keeps(&mut s, fox, "trusted_0", text(friend));
    let fox = reloaded(&mut s, fox);
    assert_eq!(get(&s, fox, "trusted_0"), Some(text(friend)));
    assert_eq!(get(&s, fox, "trusted_1"), Some(text("")));

    let pillager = spawn(&mut s, "pillager", y);
    keeps(&mut s, pillager, "patrolling", Val::Long(0));
    keeps(&mut s, pillager, "patrol_leader", Val::Long(1));
    assert_eq!(get(&s, pillager, "patrolling"), Some(Val::Long(1)));
    let pillager = reloaded(&mut s, pillager);
    assert_eq!(get(&s, pillager, "patrol_leader"), Some(Val::Long(1)));

    let vex = spawn(&mut s, "vex", y);
    keeps(&mut s, vex, "summoner", Val::Long(i64::from(fox)));
    let saved = s.game.entity_save_nbt(vex).expect("a saved vex");
    let who = s.game.ent(fox).expect("the fox").uuid;
    assert_eq!(saved.get("owner"), Some(&crate::storage::uuid_tag(&who)));

    let red = (Some(0xff_0000), Some("minecraft:bowtie".to_owned()));
    let uuid = s.game.ent(fox).expect("the fox").uuid;
    s.game.world.cmd.set_icon(uuid, red.clone());
    let fox = reloaded(&mut s, fox);
    let uuid = s.game.ent(fox).expect("the fox").uuid;
    assert_eq!(s.game.world.cmd.waypoint_icons.get(&uuid), Some(&red));
}

#[test]
fn a_cloud_keeps_the_options_of_its_particle() {
    use magnetite_protocol::types::{MetaValue, ParticleOptions};
    let (mut s, y) = world("values-cloud");
    let shown = |s: &TestServer, id: i32| {
        let e = s.game.ent(id).expect("a cloud");
        match e.meta.get(crate::plugin_things::CLOUD_PARTICLE) {
            Some(MetaValue::Particle(p)) => p.options.clone(),
            other => panic!("no particle but {other:?}"),
        }
    };
    let cloud = spawn(&mut s, "area_effect_cloud", y);
    assert!(matches!(shown(&s, cloud), ParticleOptions::Color(_)));
    let mut w = magnetite_jvm::wire::WireWriter::new();
    w.int(2).int(0xff_0000).raw(&2f32.to_le_bytes());
    let hex: String = w.finish().iter().map(|b| format!("{b:02x}")).collect();
    let put = crate::plugin_things::Prop::Text(format!("minecraft:dust,{hex}"));
    crate::plugin_things::apply_pending(&mut s.game, cloud, "particle", &put);
    let dust = ParticleOptions::Dust {
        color: 0xff_0000,
        scale: 2.0,
    };
    assert_eq!(shown(&s, cloud), dust);
    let again = reloaded(&mut s, cloud);
    assert_eq!(shown(&s, again), dust);
}

#[test]
fn a_rabbit_turns_fierce_at_once() {
    let (mut s, y) = world("values-rabbit");
    let rabbit = spawn(&mut s, "rabbit", y);
    keeps(&mut s, rabbit, "variant", Val::Long(99));
    let e = s.game.ent(rabbit).expect("a rabbit");
    let value = |name: &str| e.mob_attribute(name).map(|(_, v)| v);
    assert_eq!(value("armor"), Some(8.0));
    assert_eq!(value("attack_damage"), Some(8.0));
    keeps(&mut s, rabbit, "variant", Val::Long(1));
    let e = s.game.ent(rabbit).expect("a rabbit");
    assert_eq!(e.mob_attribute("attack_damage").map(|(_, v)| v), Some(3.0));
}

#[test]
fn every_zombie_shows_a_drowning() {
    let (mut s, y) = world("values-drown");
    for kind in ["zombified_piglin", "zombie_villager", "drowned", "husk"] {
        let id = spawn(&mut s, kind, y);
        assert_eq!(get(&s, id, "drowned_conversion"), Some(Val::Long(-1)));
        keeps(&mut s, id, "drowned_conversion", Val::Long(40));
        keeps(&mut s, id, "drowned_conversion", Val::Long(-1));
    }
}

#[test]
fn a_bullet_flies_to_the_target_a_plugin_names() {
    use magnetite_entity::Missile;
    let (mut s, y) = world("values-bullet");
    let at = s.game.spawn;
    let far = [at[0] + 12.0, y + 6.0, at[2]];
    let bullet = s.game.summon("minecraft:shulker_bullet", far);
    let bullet = bullet.expect("a bullet");
    let cow = spawn(&mut s, "cow", y);
    let put = crate::plugin_things::Prop::Long(i64::from(cow));
    crate::plugin_things::apply_pending(&mut s.game, bullet, "bullet_target", &put);
    let e = s.game.entities.get_mut(bullet).expect("a bullet");
    let Some(Missile::Bullet(b)) = e.missile_mut() else {
        panic!("not a bullet");
    };
    assert_eq!(b.target, Some(cow));
    assert!(b.steps >= 10 && b.dir.is_some_and(|d| d < 4));
    assert!(b.target_delta.length() > 0.1);
}

#[test]
fn nothing_rides_a_bolt() {
    let (mut s, y) = world("values-bolt");
    let bolt = spawn(&mut s, "lightning_bolt", y);
    let cow = spawn(&mut s, "cow", y);
    let rider = Val::Long(i64::from(cow));
    assert!(apply(&mut s.game, bolt, "ride", &rider).is_none());
    let pig = spawn(&mut s, "pig", y);
    assert!(apply(&mut s.game, pig, "ride", &rider).is_some());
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
    assert!(
        matches!(s.game.store.read_player(uuid), Ok(None)),
        "nothing saved"
    );
    keeps(&mut s, id, "saved", Val::Long(1));
    s.game.save_player(id);
    s.game.store.flush();
    assert!(
        matches!(s.game.store.read_player(uuid), Ok(Some(_))),
        "saved again"
    );
    keeps(&mut s, id, "hurt_direction", Val::Double(45.0));
}
