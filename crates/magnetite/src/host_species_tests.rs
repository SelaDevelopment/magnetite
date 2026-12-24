// In process checks of the species and riding properties plugins read and write.

use super::{Val, apply, read};
use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_jvm::wire::{WireReader, WireWriter};

fn world(name: &str) -> (TestServer, i32, f64) {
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
    let y = s.game.spawn[1].floor();
    (s, id, y)
}

fn get(s: &mut TestServer, id: i32, key: &str) -> Option<Val> {
    // Safe because the test runs alone with no stage running.
    let e = unsafe { s.game.entities.get_shared(id) }?;
    read(&s.game, e, key)
}

fn set(s: &mut TestServer, id: i32, key: &str, v: Val) -> bool {
    apply(&mut s.game, id, key, &v).is_some()
}

fn yes() -> Val {
    Val::Long(1)
}

fn no() -> Val {
    Val::Long(0)
}

fn spawn(s: &mut TestServer, kind: &str, x: f64, y: f64) -> i32 {
    s.game
        .summon(&format!("minecraft:{kind}"), [x, y, 0.5])
        .expect("spawn")
}

#[test]
fn values_cross_the_wire_unchanged() {
    for v in [
        Val::None,
        Val::Long(-5),
        Val::Double(0.25),
        Val::Text("minecraft:farmer".into()),
    ] {
        let mut w = WireWriter::new();
        v.write(&mut w);
        let bytes = w.finish();
        assert_eq!(Val::read(&mut WireReader::new(&bytes)), Some(v));
    }
}

#[test]
fn plugins_choose_the_treasure_of_a_dolphin() {
    let (mut s, _, y) = world("species-dolphin");
    let spot = |at: &str| Val::Text(at.into());
    let d = spawn(&mut s, "dolphin", 2.5, y);
    assert_eq!(get(&mut s, d, "treasure"), Some(spot("")));
    assert!(set(&mut s, d, "treasure", spot("5,40,-7")));
    assert_eq!(get(&mut s, d, "treasure"), Some(spot("5,40,-7")));
    assert!(set(&mut s, d, "treasure", spot("")));
    assert_eq!(get(&mut s, d, "treasure"), Some(spot("")));
    let cow = spawn(&mut s, "cow", 5.5, y);
    assert_eq!(get(&mut s, cow, "treasure"), None);
}

#[test]
fn creepers_sheep_and_golems_keep_their_state() {
    let (mut s, _, y) = world("species-creeper");
    let c = spawn(&mut s, "creeper", 2.5, y);
    assert_eq!(get(&mut s, c, "powered"), Some(no()));
    assert!(set(&mut s, c, "powered", yes()));
    assert!(set(&mut s, c, "ignited", yes()));
    assert!(set(&mut s, c, "fuse_ticks", Val::Long(12)));
    assert_eq!(get(&mut s, c, "powered"), Some(yes()));
    assert_eq!(get(&mut s, c, "ignited"), Some(yes()));
    assert_eq!(get(&mut s, c, "fuse_ticks"), Some(Val::Long(12)));
    assert_eq!(get(&mut s, c, "max_fuse"), Some(Val::Long(30)));
    assert!(set(&mut s, c, "max_fuse", Val::Long(50)));
    assert!(set(&mut s, c, "explosion_radius", Val::Long(6)));
    assert_eq!(get(&mut s, c, "explosion_radius"), Some(Val::Long(6)));
    let saved = magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(c).expect("creeper"))
        .expect("saved");
    assert_eq!(saved.get("powered"), Some(&magnetite_nbt::Tag::from(true)));
    assert_eq!(saved.get("Fuse"), Some(&magnetite_nbt::Tag::Short(50)));
    assert_eq!(
        saved.get("ExplosionRadius"),
        Some(&magnetite_nbt::Tag::Byte(6))
    );
    // A sheep is no creeper.
    let sheep = spawn(&mut s, "sheep", 5.5, y);
    assert_eq!(get(&mut s, sheep, "powered"), None);
    assert!(!set(&mut s, sheep, "powered", yes()));
    assert!(set(&mut s, sheep, "wool_color", Val::Long(14)));
    assert!(set(&mut s, sheep, "sheared", yes()));
    let e = s.game.entities.get_mut(sheep).expect("sheep");
    assert_eq!(
        e.meta
            .get(magnetite_data::entity_data::sheep::DATA_WOOL_ID.index),
        Some(&magnetite_protocol::types::MetaValue::Byte(14 | 16))
    );
    assert!(
        !set(&mut s, sheep, "wool_color", Val::Long(16)),
        "no such dye"
    );
    let golem = spawn(&mut s, "iron_golem", 9.5, y);
    assert!(set(&mut s, golem, "player_created", yes()));
    assert_eq!(get(&mut s, golem, "player_created"), Some(yes()));
    let slime = spawn(&mut s, "slime", 13.5, y);
    assert!(set(&mut s, slime, "size", Val::Long(4)));
    assert_eq!(get(&mut s, slime, "size"), Some(Val::Long(4)));
    let m = s
        .game
        .entities
        .get_mut(slime)
        .and_then(|e| e.mob())
        .expect("slime");
    assert_eq!(m.max_health, 16.0, "the size sets the health");
}

#[test]
fn tamed_animals_take_owners_sit_and_wear_collars() {
    let (mut s, pid, y) = world("species-wolf");
    let uuid = s.game.entities.get_mut(pid).expect("player").uuid;
    let w = spawn(&mut s, "wolf", 2.5, y);
    assert_eq!(get(&mut s, w, "tamed"), Some(no()));
    assert_eq!(get(&mut s, w, "owner"), Some(Val::Text(String::new())));
    assert!(set(&mut s, w, "owner", Val::Text(uuid.to_string())));
    assert_eq!(get(&mut s, w, "tamed"), Some(yes()));
    assert_eq!(get(&mut s, w, "owner"), Some(Val::Text(uuid.to_string())));
    let e = s.game.entities.get_mut(w).expect("wolf");
    assert_eq!(
        e.mob().and_then(|m| m.x.owner),
        Some(pid),
        "the online owner"
    );
    assert!(set(&mut s, w, "sitting", yes()));
    assert_eq!(get(&mut s, w, "sitting"), Some(yes()));
    assert!(set(&mut s, w, "collar_color", Val::Long(11)));
    assert_eq!(get(&mut s, w, "collar_color"), Some(Val::Long(11)));
    assert!(set(&mut s, w, "angry", yes()));
    assert_eq!(get(&mut s, w, "angry"), Some(yes()));
    assert!(set(&mut s, w, "angry", no()));
    assert_eq!(get(&mut s, w, "angry"), Some(no()));
    assert!(set(&mut s, w, "owner", Val::Text(String::new())));
    assert_eq!(get(&mut s, w, "tamed"), Some(no()));
    assert!(!set(&mut s, w, "owner", Val::Text("not a uuid".into())));
}

#[test]
fn horses_take_colors_temper_jumps_and_riders() {
    let (mut s, pid, y) = world("species-horse");
    let h = spawn(&mut s, "horse", 2.5, y);
    // Chestnut with white dots.
    assert!(set(&mut s, h, "horse_variant", Val::Long(2 | 3 << 8)));
    assert_eq!(get(&mut s, h, "horse_variant"), Some(Val::Long(2 | 3 << 8)));
    assert!(!set(&mut s, h, "horse_variant", Val::Long(9)));
    assert!(set(&mut s, h, "domestication", Val::Long(40)));
    assert_eq!(get(&mut s, h, "domestication"), Some(Val::Long(40)));
    assert!(set(&mut s, h, "jump_strength", Val::Double(0.9)));
    assert_eq!(get(&mut s, h, "jump_strength"), Some(Val::Double(0.9)));
    assert!(set(&mut s, h, "tamed", yes()));
    assert_eq!(get(&mut s, h, "tamed"), Some(yes()));
    // The player boards.
    assert!(set(&mut s, h, "ride", Val::Long(i64::from(pid))));
    assert_eq!(
        get(&mut s, h, "passengers"),
        Some(Val::Text(pid.to_string()))
    );
    assert_eq!(get(&mut s, pid, "vehicle"), Some(Val::Long(i64::from(h))));
    assert!(set(&mut s, pid, "leave", Val::None));
    assert_eq!(get(&mut s, h, "passengers"), Some(Val::Text(String::new())));
    // A zombie rides.
    let z = spawn(&mut s, "zombie", 2.5, y);
    assert!(set(&mut s, h, "ride", Val::Long(i64::from(z))));
    assert_eq!(get(&mut s, z, "vehicle"), Some(Val::Long(i64::from(h))));
    assert!(
        !set(&mut s, h, "unride", Val::Long(i64::from(pid))),
        "not aboard"
    );
    assert!(set(&mut s, h, "eject", Val::None));
    assert_eq!(get(&mut s, z, "vehicle"), Some(Val::Long(-1)));
    assert!(
        !set(&mut s, h, "ride", Val::Long(i64::from(h))),
        "not itself"
    );
}

#[test]
fn players_sit_on_entities_that_are_no_mobs() {
    let (mut s, pid, y) = world("species-seats");
    let seat = |s: &mut TestServer, id: i32| {
        assert!(set(s, id, "ride", Val::Long(i64::from(pid))));
        s.tick();
        assert_eq!(get(s, pid, "vehicle"), Some(Val::Long(i64::from(id))));
        let sits = s.game.ent(pid).expect("the player").pos.y;
        assert!(set(s, pid, "leave", Val::None));
        sits - y
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1.0e-4;
    // A player touches its seat 0.6 blocks above the feet.
    let hitbox = spawn(&mut s, "interaction", 2.5, y);
    assert!(close(seat(&mut s, hitbox), 0.4));
    let stand = spawn(&mut s, "armor_stand", 2.5, y);
    assert!(close(seat(&mut s, stand), 1.375));
    let display = spawn(&mut s, "item_display", 2.5, y);
    assert!(close(seat(&mut s, display), -0.6));
    let marker = spawn(&mut s, "marker", 2.5, y);
    set(&mut s, marker, "ride", Val::Long(i64::from(pid)));
    assert_eq!(get(&mut s, pid, "vehicle"), Some(Val::Long(-1)));
}

#[test]
fn villagers_change_profession_type_level_and_experience() {
    let (mut s, _, y) = world("species-villager");
    let v = spawn(&mut s, "villager", 2.5, y);
    assert!(set(
        &mut s,
        v,
        "profession",
        Val::Text("minecraft:librarian".into())
    ));
    assert_eq!(
        get(&mut s, v, "profession"),
        Some(Val::Text("minecraft:librarian".into()))
    );
    assert!(set(
        &mut s,
        v,
        "villager_type",
        Val::Text("minecraft:taiga".into())
    ));
    assert!(set(&mut s, v, "villager_level", Val::Long(3)));
    assert!(set(&mut s, v, "villager_xp", Val::Long(70)));
    assert_eq!(
        get(&mut s, v, "villager_type"),
        Some(Val::Text("minecraft:taiga".into()))
    );
    assert_eq!(get(&mut s, v, "villager_level"), Some(Val::Long(3)));
    assert_eq!(get(&mut s, v, "villager_xp"), Some(Val::Long(70)));
    assert_eq!(
        get(&mut s, v, "profession"),
        Some(Val::Text("minecraft:librarian".into())),
        "the type keeps the profession"
    );
    assert!(!set(&mut s, v, "villager_level", Val::Long(6)));
    assert!(!set(
        &mut s,
        v,
        "profession",
        Val::Text("minecraft:wizard".into())
    ));
}

#[test]
fn endermen_and_armor_stands_show_what_plugins_set() {
    let (mut s, _, y) = world("species-stand");
    let en = spawn(&mut s, "enderman", 2.5, y);
    let grass = magnetite_data::blocks::default_state("grass_block").expect("grass");
    assert!(set(
        &mut s,
        en,
        "carried_block",
        Val::Long(i64::from(grass))
    ));
    assert_eq!(
        get(&mut s, en, "carried_block"),
        Some(Val::Long(i64::from(grass)))
    );
    assert!(set(&mut s, en, "screaming", yes()));
    assert_eq!(get(&mut s, en, "screaming"), Some(yes()));
    let st = spawn(&mut s, "armor_stand", 6.5, y);
    assert_eq!(
        get(&mut s, st, "pose_left_arm"),
        Some(Val::Text("-10,0,-10".into())),
        "the vanilla default pose"
    );
    assert!(set(&mut s, st, "pose_head", Val::Text("30,-45,0".into())));
    assert_eq!(
        get(&mut s, st, "pose_head"),
        Some(Val::Text("30,-45,0".into()))
    );
    assert!(!set(&mut s, st, "pose_head", Val::Text("1,2".into())));
    // Small with arms and no base plate.
    assert!(set(&mut s, st, "stand_flags", Val::Long(1 | 4 | 8)));
    assert_eq!(get(&mut s, st, "stand_flags"), Some(Val::Long(13)));
    assert!(set(&mut s, st, "invulnerable", yes()));
    assert_eq!(get(&mut s, st, "invulnerable"), Some(yes()));
}

#[test]
fn common_flags_reach_the_entity() {
    let (mut s, _, y) = world("species-common");
    let pig = spawn(&mut s, "pig", 2.5, y);
    for key in [
        "glowing",
        "invisible",
        "silent",
        "invulnerable",
        "persistent",
    ] {
        assert!(set(&mut s, pig, key, yes()), "{key}");
        assert_eq!(get(&mut s, pig, key), Some(yes()), "{key}");
    }
    assert!(set(&mut s, pig, "gravity", no()));
    assert_eq!(get(&mut s, pig, "gravity"), Some(no()));
    assert!(s.game.entities.get_mut(pig).expect("pig").no_gravity);
    assert!(set(&mut s, pig, "fire_ticks", Val::Long(60)));
    assert_eq!(get(&mut s, pig, "fire_ticks"), Some(Val::Long(60)));
    assert!(set(&mut s, pig, "freeze_ticks", Val::Long(100)));
    assert_eq!(get(&mut s, pig, "freeze_ticks"), Some(Val::Long(100)));
    assert!(set(&mut s, pig, "fall_distance", Val::Double(3.5)));
    assert_eq!(get(&mut s, pig, "fall_distance"), Some(Val::Double(3.5)));
    // The invulnerable flag is the one hurts check.
    let mut fx = Vec::new();
    let src = magnetite_entity::DamageSource::named("generic");
    let e = s.game.entities.get_mut(pig).expect("pig");
    assert!(!e.hurt(&src, 2.0, 1, &mut fx));
    assert_eq!(get(&mut s, pig, "no_such_thing"), None);
    assert!(!set(&mut s, -77, "glowing", yes()), "no such entity");
}

#[test]
fn a_projectile_names_its_shooter() {
    let (mut s, pid, y) = world("species-shooter");
    let arrow = spawn(&mut s, "arrow", 2.5, y + 3.0);
    assert!(set(&mut s, arrow, "shooter", Val::Long(i64::from(pid))));
    assert_eq!(
        get(&mut s, arrow, "shooter"),
        Some(Val::Long(i64::from(pid)))
    );
    let t = s
        .game
        .entities
        .get_mut(arrow)
        .and_then(|e| e.thing())
        .expect("arrow");
    assert!(t.owner_is_player);
    assert!(set(&mut s, arrow, "shooter", Val::Long(-1)));
    assert_eq!(get(&mut s, arrow, "shooter"), Some(Val::Long(-1)));
}

fn text(s: &str) -> Val {
    Val::Text(s.into())
}

fn act(s: &mut TestServer, id: i32, action: &str, v: Val) -> Option<Val> {
    super::act::act(&mut s.game, id, action, &v)
}

#[test]
fn synched_species_slots_take_vanilla_values() {
    let (mut s, _, y) = world("species-slots");
    let fox = spawn(&mut s, "fox", 2.5, y);
    assert!(set(&mut s, fox, "variant", text("minecraft:snow")));
    assert_eq!(get(&mut s, fox, "variant"), Some(text("minecraft:snow")));
    assert!(!set(&mut s, fox, "variant", text("minecraft:blue")));
    for key in [
        "crouching",
        "interested",
        "leaping",
        "faceplanted",
        "defending",
        "sitting",
    ] {
        assert!(set(&mut s, fox, key, yes()), "{key}");
        assert_eq!(get(&mut s, fox, key), Some(yes()), "{key}");
    }
    assert!(set(&mut s, fox, "crouching", no()));
    assert_eq!(get(&mut s, fox, "crouching"), Some(no()));
    assert_eq!(
        get(&mut s, fox, "defending"),
        Some(yes()),
        "one bit at a time"
    );
    let wolf = spawn(&mut s, "wolf", 4.5, y);
    assert!(set(&mut s, wolf, "variant", text("minecraft:black")));
    assert_eq!(get(&mut s, wolf, "variant"), Some(text("minecraft:black")));
    assert!(!set(
        &mut s,
        wolf,
        "variant",
        text("minecraft:no_such_wolf")
    ));
    let panda = spawn(&mut s, "panda", 6.5, y);
    assert!(set(&mut s, panda, "main_gene", text("minecraft:weak")));
    assert_eq!(
        get(&mut s, panda, "main_gene"),
        Some(text("minecraft:weak"))
    );
    assert!(set(&mut s, panda, "on_back", yes()));
    assert!(set(&mut s, panda, "eat_ticks", Val::Long(7)));
    assert_eq!(get(&mut s, panda, "eat_ticks"), Some(Val::Long(7)));
    let llama = spawn(&mut s, "llama", 8.5, y);
    assert!(set(&mut s, llama, "strength", Val::Long(4)));
    assert!(
        !set(&mut s, llama, "strength", Val::Long(6)),
        "strength is one to five"
    );
    let shulker = spawn(&mut s, "shulker", 10.5, y);
    assert_eq!(
        get(&mut s, shulker, "color"),
        Some(Val::Long(16)),
        "no color by default"
    );
    assert!(set(&mut s, shulker, "color", Val::Long(3)));
    assert!(set(&mut s, shulker, "attach_face", Val::Long(1)));
    assert_eq!(get(&mut s, shulker, "attach_face"), Some(Val::Long(1)));
    assert!(set(&mut s, shulker, "peek", Val::Long(50)));
    assert_eq!(get(&mut s, shulker, "peek"), Some(Val::Long(50)));
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(shulker).expect("shulker"))
            .expect("saved");
    assert_eq!(saved.get("Peek"), Some(&magnetite_nbt::Tag::Byte(50)));
    assert_eq!(saved.get("Color"), Some(&magnetite_nbt::Tag::Byte(3)));
    let goat = spawn(&mut s, "goat", 12.5, y);
    assert!(set(&mut s, goat, "left_horn", no()));
    assert_eq!(get(&mut s, goat, "left_horn"), Some(no()));
    let fish = spawn(&mut s, "pufferfish", 14.5, y);
    assert!(set(&mut s, fish, "puff_state", Val::Long(2)));
    assert!(!set(&mut s, fish, "puff_state", Val::Long(3)));
    assert!(set(&mut s, fish, "from_bucket", yes()));
    assert_eq!(get(&mut s, fish, "from_bucket"), Some(yes()));
}

#[test]
fn saved_species_fields_survive_the_save() {
    let (mut s, _, y) = world("species-saved");
    let z = spawn(&mut s, "zombie", 2.5, y);
    assert_eq!(get(&mut s, z, "can_break_doors"), Some(no()));
    assert!(set(&mut s, z, "can_break_doors", yes()));
    assert!(set(&mut s, z, "drowned_conversion", Val::Long(120)));
    assert_eq!(get(&mut s, z, "drowned_conversion"), Some(Val::Long(120)));
    assert!(set(&mut s, z, "arms_raised", yes()));
    assert_eq!(get(&mut s, z, "arms_raised"), Some(yes()));
    assert!(set(&mut s, z, "burn_in_day", no()));
    assert_eq!(get(&mut s, z, "burn_in_day"), Some(no()));
    let saved = magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(z).expect("zombie"))
        .expect("saved");
    assert_eq!(
        saved.get("CanBreakDoors"),
        Some(&magnetite_nbt::Tag::from(true))
    );
    assert_eq!(
        saved.get("DrownedConversionTime"),
        Some(&magnetite_nbt::Tag::Int(120))
    );
    assert!(set(&mut s, z, "drowned_conversion", Val::Long(-1)));
    assert_eq!(get(&mut s, z, "drowned_conversion"), Some(Val::Long(-1)));
    let p = spawn(&mut s, "pillager", 4.5, y);
    assert!(set(&mut s, p, "wave", Val::Long(3)));
    assert!(set(&mut s, p, "patrol_target", text("10,64,-4")));
    assert_eq!(get(&mut s, p, "patrol_target"), Some(text("10,64,-4")));
    assert!(set(&mut s, p, "celebrating", yes()));
    assert_eq!(get(&mut s, p, "raid"), Some(Val::Long(-1)), "in no raid");
    let saved = magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(p).expect("pillager"))
        .expect("saved");
    assert_eq!(saved.get("Wave"), Some(&magnetite_nbt::Tag::Int(3)));
    let rabbit = spawn(&mut s, "rabbit", 6.5, y);
    assert!(set(&mut s, rabbit, "variant", Val::Long(99)));
    assert!(set(&mut s, rabbit, "more_carrot_ticks", Val::Long(40)));
    assert_eq!(
        get(&mut s, rabbit, "more_carrot_ticks"),
        Some(Val::Long(40))
    );
    let cow = spawn(&mut s, "mooshroom", 8.5, y);
    assert!(set(
        &mut s,
        cow,
        "stew_effects",
        text("minecraft:night_vision,100;speed,40")
    ));
    assert_eq!(
        get(&mut s, cow, "stew_effects"),
        Some(text("minecraft:night_vision,100;minecraft:speed,40"))
    );
    assert!(!set(&mut s, cow, "stew_effects", text("minecraft:fake,1")));
    assert!(set(&mut s, cow, "variant", text("brown")));
    assert_eq!(get(&mut s, cow, "variant"), Some(text("minecraft:brown")));
}

#[test]
fn mob_logic_fields_take_plugin_values() {
    let (mut s, pid, y) = world("species-logic");
    let uuid = s.game.entities.get_mut(pid).expect("player").uuid;
    let v = spawn(&mut s, "villager", 2.5, y);
    assert!(set(&mut s, v, "restocks_today", Val::Long(2)));
    assert_eq!(get(&mut s, v, "restocks_today"), Some(Val::Long(2)));
    let gossip = format!("{uuid},major_positive,20;{uuid},trading,5");
    assert!(set(&mut s, v, "gossips", text(&gossip)));
    assert_eq!(get(&mut s, v, "gossips"), Some(text(&gossip)));
    assert!(!set(&mut s, v, "gossips", text("x,y,z")));
    let r = spawn(&mut s, "ravager", 6.5, y);
    assert!(set(&mut s, r, "stun_ticks", Val::Long(30)));
    assert_eq!(get(&mut s, r, "stun_ticks"), Some(Val::Long(30)));
    let e = spawn(&mut s, "evoker", 9.5, y);
    assert!(set(&mut s, e, "spell", Val::Long(3)));
    assert_eq!(get(&mut s, e, "spell"), Some(Val::Long(3)));
    assert!(!set(&mut s, e, "spell", Val::Long(9)));
    let t = spawn(&mut s, "turtle", 12.5, y);
    assert!(set(&mut s, t, "home", text("1,2,3")));
    assert_eq!(get(&mut s, t, "home"), Some(text("1,2,3")));
    assert!(set(&mut s, t, "has_egg", yes()));
    assert_eq!(get(&mut s, t, "has_egg"), Some(yes()));
    let bee = spawn(&mut s, "bee", 14.5, y + 2.0);
    assert!(set(&mut s, bee, "hive", text("5,60,5")));
    assert!(set(&mut s, bee, "nectar", yes()));
    assert_eq!(get(&mut s, bee, "hive"), Some(text("5,60,5")));
    assert_eq!(get(&mut s, bee, "nectar"), Some(yes()));
    assert!(set(&mut s, bee, "anger", Val::Long(400)));
    assert_eq!(get(&mut s, bee, "anger"), Some(Val::Long(400)));
    assert!(set(&mut s, bee, "has_stung", yes()));
    assert_eq!(get(&mut s, bee, "has_stung"), Some(yes()));
    let pig = spawn(&mut s, "pig", 16.5, y);
    assert!(set(&mut s, pig, "saddle", yes()));
    assert_eq!(get(&mut s, pig, "saddle"), Some(yes()));
    assert!(set(&mut s, pig, "boost_ticks", Val::Long(200)));
    assert!(set(&mut s, pig, "boost_current", Val::Long(50)));
    assert_eq!(get(&mut s, pig, "boost_current"), Some(Val::Long(50)));
    assert!(!set(&mut s, pig, "boost_current", Val::Long(500)));
    assert!(set(&mut s, pig, "love_ticks", Val::Long(300)));
    assert_eq!(get(&mut s, pig, "love_ticks"), Some(Val::Long(300)));
    assert_eq!(get(&mut s, pig, "breed_item:minecraft:carrot"), Some(yes()));
    assert_eq!(get(&mut s, pig, "breed_item:minecraft:wheat"), Some(no()));
    // A locked baby stays a baby.
    assert!(set(&mut s, pig, "age", Val::Long(-100)));
    assert!(set(&mut s, pig, "age_locked", yes()));
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(get(&mut s, pig, "age"), Some(Val::Long(-100)));
    let horse = spawn(&mut s, "skeleton_horse", 18.5, y);
    assert!(set(&mut s, horse, "trap", yes()));
    assert_eq!(get(&mut s, horse, "trap"), Some(yes()));
    let stand = spawn(&mut s, "armor_stand", 20.5, y);
    assert!(set(&mut s, stand, "stand_disabled", Val::Long(1 << 4)));
    assert_eq!(get(&mut s, stand, "stand_disabled"), Some(Val::Long(16)));
    assert_eq!(
        s.game
            .entities
            .get_mut(stand)
            .expect("stand")
            .stand_disabled(),
        16
    );
}

#[test]
fn species_actions_change_the_world() {
    let (mut s, _, y) = world("species-act");
    let c = spawn(&mut s, "creeper", 2.5, y);
    assert_eq!(act(&mut s, c, "explode", Val::None), Some(Val::None));
    assert!(
        s.game
            .entities
            .get(c)
            .is_none_or(|e| e.removed || !e.is_alive()),
        "the creeper blew up"
    );
    let v = spawn(&mut s, "villager", 6.5, y);
    assert!(set(&mut s, v, "profession", text("minecraft:farmer")));
    assert_eq!(act(&mut s, v, "increase_level", Val::Long(2)), Some(yes()));
    assert_eq!(get(&mut s, v, "villager_level"), Some(Val::Long(3)));
    let offers = s
        .game
        .entities
        .get_mut(v)
        .and_then(|e| e.trade_offers())
        .expect("offers")
        .0;
    assert!(offers.len() >= 4, "two levels of trades came, {offers:?}");
    assert_eq!(act(&mut s, v, "add_trades", Val::Long(1)), Some(yes()));
    assert_eq!(
        act(&mut s, v, "increase_level", Val::Long(3)),
        None,
        "past five"
    );
    assert_eq!(act(&mut s, v, "restock", Val::None), Some(Val::None));
    assert_eq!(get(&mut s, v, "restocks_today"), Some(Val::Long(1)));
    assert_eq!(act(&mut s, v, "shake_head", Val::None), Some(Val::None));
    assert_eq!(get(&mut s, v, "unhappy_ticks"), Some(Val::Long(40)));
    let z = act(&mut s, v, "zombify", Val::None)
        .and_then(|v| v.long())
        .expect("zombie") as i32;
    assert!(s.game.entities.get(v).is_none(), "the villager is gone");
    assert_eq!(
        get(&mut s, z, "profession"),
        Some(text("minecraft:farmer")),
        "the zombie keeps the trade"
    );
    let sheep = spawn(&mut s, "sheep", 10.5, y);
    assert_eq!(get(&mut s, sheep, "ready_to_shear"), Some(yes()));
    assert_eq!(act(&mut s, sheep, "shear", Val::Long(7)), Some(Val::None));
    assert_eq!(get(&mut s, sheep, "sheared"), Some(yes()));
    let armadillo = spawn(&mut s, "armadillo", 12.5, y);
    assert_eq!(
        act(&mut s, armadillo, "roll_up", Val::None),
        Some(Val::None)
    );
    assert_eq!(get(&mut s, armadillo, "state"), Some(Val::Long(1)));
    let allay = spawn(&mut s, "allay", 14.5, y + 1.0);
    let copy = act(&mut s, allay, "duplicate", Val::None)
        .and_then(|v| v.long())
        .expect("copy") as i32;
    assert_eq!(
        get(&mut s, copy, "duplication_cooldown"),
        Some(Val::Long(6000))
    );
    assert_eq!(act(&mut s, sheep, "explode", Val::None), None, "no creeper");
}

#[test]
fn conversion_counters_are_the_conversion_state() {
    let (mut s, _, y) = world("species-convert");
    let sk = spawn(&mut s, "skeleton", 2.5, y);
    assert_eq!(get(&mut s, sk, "stray_conversion"), Some(Val::Long(-1)));
    assert!(set(&mut s, sk, "stray_conversion", Val::Long(90)));
    assert_eq!(
        s.game.entities.get(sk).and_then(|e| e.tracker_conversion()),
        Some(90)
    );
    assert!(set(&mut s, sk, "powder_snow_time", Val::Long(12)));
    assert_eq!(get(&mut s, sk, "powder_snow_time"), Some(Val::Long(12)));
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(sk).expect("skeleton"))
            .expect("saved");
    assert_eq!(
        saved.get("StrayConversionTime"),
        Some(&magnetite_nbt::Tag::Int(90))
    );
    let piglin = spawn(&mut s, "piglin", 4.5, y);
    assert!(set(&mut s, piglin, "time_in_overworld", Val::Long(40)));
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(piglin).expect("piglin"))
            .expect("saved");
    assert_eq!(
        saved.get("TimeInOverworld"),
        Some(&magnetite_nbt::Tag::Int(40))
    );
    let tadpole = spawn(&mut s, "tadpole", 6.5, y);
    assert!(set(&mut s, tadpole, "age", Val::Long(100)));
    assert_eq!(get(&mut s, tadpole, "age"), Some(Val::Long(100)));
    // An old enough tadpole grows up at once.
    assert!(set(&mut s, tadpole, "age", Val::Long(24000)));
    assert!(s.game.entities.get(tadpole).is_none(), "it became a frog");
}

#[test]
fn mob_inventories_show_saddle_armor_and_chest() {
    use magnetite_entity::mob::equip::SADDLE;
    use magnetite_protocol::types::ItemStack;
    let (mut s, _, y) = world("species-items");
    let item = |name: &str, n: i32| {
        ItemStack::new(
            magnetite_data::registries::ITEM.id(name).expect("item") as i32,
            n,
        )
    };
    let horse = spawn(&mut s, "horse", 2.5, y);
    let e = s.game.entities.get_mut(horse).expect("horse");
    assert_eq!(super::items::slots(e).map(|v| v.len()), Some(2));
    assert!(super::items::set_slot(e, 0, item("saddle", 1)).is_some());
    assert_eq!(e.equipment(SADDLE).count, 1);
    assert!(
        super::items::set_slot(e, 2, item("stick", 1)).is_none(),
        "no chest"
    );
    let donkey = spawn(&mut s, "donkey", 4.5, y);
    assert!(set(&mut s, donkey, "carrying_chest", yes()));
    let e = s.game.entities.get_mut(donkey).expect("donkey");
    assert_eq!(super::items::slots(e).map(|v| v.len()), Some(17));
    assert!(super::items::set_slot(e, 5, item("stick", 3)).is_some());
    assert_eq!(e.mount_items()[3].count, 3);
    let villager = spawn(&mut s, "villager", 6.5, y);
    let e = s.game.entities.get_mut(villager).expect("villager");
    assert!(super::items::set_slot(e, 7, item("bread", 2)).is_some());
    assert_eq!(super::items::slots(e).expect("pockets")[7].count, 2);
    assert!(super::items::set_slot(e, 8, item("bread", 2)).is_none());
    let pillager = spawn(&mut s, "pillager", 8.5, y);
    let e = s.game.entities.get_mut(pillager).expect("pillager");
    assert!(super::items::set_slot(e, 3, item("white_banner", 1)).is_some());
    assert_eq!(super::items::slots(e).expect("saved")[3].count, 1);
    // Commands and slots loot entries read the same inventory.
    assert_eq!(e.slot_item(303).map(|i| i.count), Some(1));
    let saved = magnetite_entity::nbt::entity_to_nbt(e).expect("saved");
    assert!(matches!(saved.get("Inventory"), Some(magnetite_nbt::Tag::List(l)) if l.len() == 1));
    let cow = spawn(&mut s, "cow", 10.5, y);
    assert!(super::items::slots(s.game.entities.get_mut(cow).expect("cow")).is_none());
}

#[test]
fn wardens_goats_and_shooters_take_plugin_orders() {
    let (mut s, _, y) = world("species-orders");
    let w = spawn(&mut s, "warden", 2.5, y);
    let z = spawn(&mut s, "zombie", 8.5, y);
    assert_eq!(
        act(&mut s, w, "add_anger", text(&format!("{z},50"))),
        Some(Val::None)
    );
    assert_eq!(
        get(&mut s, w, &format!("anger_at:{z}")),
        Some(Val::Long(50))
    );
    assert_eq!(get(&mut s, w, "highest_anger"), Some(Val::Long(50)));
    assert_eq!(
        get(&mut s, w, "angry_at"),
        Some(Val::Long(-1)),
        "only agitated"
    );
    assert!(act(&mut s, w, "set_anger", text(&format!("{z},90"))).is_some());
    assert_eq!(
        get(&mut s, w, &format!("anger_at:{z}")),
        Some(Val::Long(90))
    );
    assert_eq!(get(&mut s, w, "angry_at"), Some(Val::Long(i64::from(z))));
    assert!(act(&mut s, w, "clear_anger", Val::Long(i64::from(z))).is_some());
    assert_eq!(get(&mut s, w, "highest_anger"), Some(Val::Long(0)));
    assert_eq!(act(&mut s, w, "disturb", text("3,4,5")), Some(yes()));
    let goat = spawn(&mut s, "goat", 12.5, y);
    assert_eq!(
        act(&mut s, goat, "ram", Val::Long(i64::from(z))),
        Some(yes())
    );
    assert_eq!(act(&mut s, z, "ram", Val::Long(i64::from(goat))), None);
    let sk = spawn(&mut s, "skeleton", 14.5, y);
    let arrows = |s: &TestServer| {
        s.game
            .entities
            .ids()
            .into_iter()
            .filter(|&i| {
                s.game
                    .ent(i)
                    .is_some_and(|e| e.kind.name == "minecraft:arrow")
            })
            .count()
    };
    let before = arrows(&s);
    assert_eq!(
        act(&mut s, sk, "ranged_attack", text(&format!("{z},1.0"))),
        Some(Val::None)
    );
    assert_eq!(arrows(&s), before + 1, "the skeleton shot");
    assert_eq!(
        act(&mut s, goat, "ranged_attack", text(&format!("{z},1.0"))),
        None
    );
}

#[test]
fn paper_fields_live_with_the_entity_data() {
    let (mut s, pid, y) = world("species-paper");
    let uuid = s.game.entities.get_mut(pid).expect("player").uuid;
    let stand = spawn(&mut s, "armor_stand", 2.5, y);
    assert_eq!(get(&mut s, stand, "can_tick"), Some(yes()));
    assert!(set(&mut s, stand, "can_tick", no()));
    let saved =
        magnetite_entity::nbt::entity_to_nbt(s.game.entities.get_mut(stand).expect("stand"))
            .expect("saved");
    assert_eq!(
        saved.get("Paper.CanTickOverride"),
        Some(&magnetite_nbt::Tag::from(false))
    );
    let slime = spawn(&mut s, "slime", 4.5, y);
    assert_eq!(get(&mut s, slime, "can_wander"), Some(yes()));
    assert!(set(&mut s, slime, "can_wander", no()));
    assert_eq!(get(&mut s, slime, "can_wander"), Some(no()));
    let phantom = spawn(&mut s, "phantom", 6.5, y + 4.0);
    assert!(set(
        &mut s,
        phantom,
        "spawning_entity",
        text(&uuid.to_string())
    ));
    assert_eq!(
        get(&mut s, phantom, "spawning_entity"),
        Some(text(&uuid.to_string()))
    );
    let piglin = spawn(&mut s, "piglin", 8.5, y);
    assert!(set(
        &mut s,
        piglin,
        "barter_list",
        text("gold_ingot,minecraft:stick")
    ));
    assert_eq!(
        get(&mut s, piglin, "barter_list"),
        Some(text("minecraft:gold_ingot,minecraft:stick"))
    );
    assert!(!set(
        &mut s,
        piglin,
        "barter_list",
        text("minecraft:no_such_item")
    ));
}

#[test]
fn zombie_villagers_keep_their_villager_data_slot() {
    let (mut s, _, y) = world("species-zv");
    let zv = spawn(&mut s, "zombie_villager", 2.5, y);
    assert!(set(&mut s, zv, "profession", text("minecraft:cleric")));
    assert!(set(&mut s, zv, "villager_level", Val::Long(3)));
    assert_eq!(
        get(&mut s, zv, "profession"),
        Some(text("minecraft:cleric"))
    );
    assert_eq!(get(&mut s, zv, "villager_level"), Some(Val::Long(3)));
    let e = s.game.entities.get_mut(zv).expect("zombie villager");
    // The slot before the data is the converting flag.
    assert!(matches!(
        e.meta
            .get(magnetite_data::entity_data::zombie_villager::DATA_CONVERTING_ID.index),
        None | Some(magnetite_protocol::types::MetaValue::Boolean(_))
    ));
}

#[test]
fn sulfur_cubes_and_sniffers_answer_plugin_calls() {
    let (mut s, _, y) = world("species-cubes");
    let cube = spawn(&mut s, "sulfur_cube", 2.5, y);
    assert_eq!(
        act(&mut s, cube, "ignite", no()),
        Some(no()),
        "nothing to burn"
    );
    let tnt = magnetite_protocol::types::ItemStack::new(
        magnetite_data::registries::ITEM.id("tnt").expect("tnt") as i32,
        1,
    );
    let mut fx = Vec::new();
    let e = s.game.entities.get_mut(cube).expect("cube");
    assert!(e.sulfur_swallow(&tnt, &mut fx));
    let can = e.sulfur_can_explode();
    assert_eq!(act(&mut s, cube, "ignite", no()), Some(bool_of(can)));
    let sniffer = spawn(&mut s, "sniffer", 8.5, y);
    assert!(act(&mut s, sniffer, "can_dig", Val::None).is_some());
    assert!(matches!(
        act(&mut s, sniffer, "dig_spot", Val::None),
        Some(Val::Text(_))
    ));
    assert_eq!(act(&mut s, cube, "can_dig", Val::None), None);
}

fn bool_of(b: bool) -> Val {
    Val::Long(i64::from(b))
}

#[test]
fn spawned_entities_keep_their_reason_and_place() {
    let (mut s, _, y) = world("species-birth");
    let pig = spawn(&mut s, "pig", 2.5, y);
    let text = |v: &str| Some(Val::Text(v.to_owned()));
    assert_eq!(get(&mut s, pig, "spawn_reason"), text("COMMAND"));
    assert_eq!(get(&mut s, pig, "from_spawner"), Some(no()));
    let place = text(&format!("0,2.5,{y},0.5"));
    assert_eq!(get(&mut s, pig, "origin"), place);
    let raider = s
        .game
        .spawn_kind("minecraft:pillager", [4.5, y, 0.5], SpawnReason::Raid)
        .expect("pillager");
    assert_eq!(get(&mut s, raider, "spawn_reason"), text("RAID"));
    // A save keeps all of it.
    let e = s.game.entities.get_mut(pig).expect("pig");
    e.pos.x += 3.0;
    let saved = magnetite_entity::nbt::entity_to_nbt(e).expect("saved");
    let back = magnetite_entity::nbt::entity_from_tag(&saved, 0).expect("loaded");
    assert_eq!(back.birth.reason, SpawnReason::Command);
    assert_eq!(back.birth.origin, Some([2.5, y, 0.5]));
}

#[test]
fn a_plugin_is_asked_once_about_a_new_boat() {
    let (mut s, _, y) = world("species-boat");
    let at = [2.5, y, 0.5];
    fake::listen();
    let asked = |fired: Vec<(u16, Vec<u8>)>| fired.iter().filter(|f| f.0 == ids::VEHICLE).count();
    fake::fired();
    let boat = s.game.summon("minecraft:oak_boat", at);
    assert!(boat.is_some());
    assert_eq!(asked(fake::fired()), 1);
    fake::answer(ids::VEHICLE, vec![CANCELLED]);
    assert_eq!(s.game.summon("minecraft:oak_boat", at), None);
    fake::clear_answers();
}

#[test]
fn projectiles_burn_for_the_ticks_a_plugin_sets() {
    let (mut s, _, y) = world("species-burn");
    let ball = spawn(&mut s, "snowball", 2.5, y + 60.0);
    assert_eq!(get(&mut s, ball, "fire_ticks"), Some(Val::Long(0)));
    assert!(set(&mut s, ball, "fire_ticks", Val::Long(3)));
    assert_eq!(get(&mut s, ball, "fire_ticks"), Some(Val::Long(3)));
    let burning = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(ball).expect("snowball");
        e.projectile_burning()
    };
    assert!(burning(&mut s));
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(get(&mut s, ball, "fire_ticks"), Some(Val::Long(0)));
    assert!(!burning(&mut s));
}
