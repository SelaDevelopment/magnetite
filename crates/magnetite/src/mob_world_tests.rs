// In process checks of sieges, cats, the skeleton trap and the spawn compass.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::{DamageSource, Vec3};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::ChunkPos;
use magnetite_worldgen::structure::level::EntitySpawn;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("block")
}

// A flat world with one player standing at spawn.
pub(crate) fn world(name: &str) -> (TestServer, i32, i32) {
    let mut s = TestServer::new(name);
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(false));
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    let id = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1].floor() as i32;
    (s, id, y)
}

fn player_block(s: &mut TestServer, id: i32) -> [i32; 3] {
    let p = s.game.entities.get_mut(id).expect("player").pos;
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

// Live entities of a kind.
pub(crate) fn of_kind(s: &mut TestServer, kind: &str) -> Vec<i32> {
    let ents = &mut s.game.entities;
    let mut out: Vec<i32> = ents
        .ids()
        .into_iter()
        .filter(|&id| {
            ents.get(id)
                .is_some_and(|e| e.kind.name == kind && !e.removed && e.is_alive())
        })
        .collect();
    out.sort_unstable();
    out
}

// Beds villagers claimed.
fn claimed_homes(s: &mut TestServer, center: [i32; 3], half: i32, step: i32) -> usize {
    let head = magnetite_block::state::with(state("red_bed"), "part", "head");
    let pois = &mut s.game.dims.cur.pois;
    let mut n = 0;
    for dx in (-half..=half).step_by(step as usize) {
        for dz in (-half..=half).step_by(step as usize) {
            let p = [center[0] + dx, center[1], center[2] + dz];
            pois.changed(p, 0, head);
            assert!(pois.take(p), "claim the bed");
            n += 1;
        }
    }
    n
}

#[test]
fn a_siege_needs_a_village_at_night_and_sends_its_zombies() {
    let (mut s, id, _) = world("mw-siege");
    let at = player_block(&mut s, id);
    assert!(
        !crate::mob_world::set_up_siege(&mut s.game),
        "no village, no siege"
    );
    claimed_homes(&mut s, at, 56, 8);
    // Just past midnight.
    s.game.world.set_day_time(18_001);
    assert!(s.game.world_info().sky_darken >= 4, "a dark night");
    assert!(crate::mob_world::set_up_siege(&mut s.game));
    let v = &mut s.game.dims.cur.spawners.village;
    assert_eq!(v.zombies_left, 20, "a spot was found");
    let spot = v.spawn_at;
    let d = f64::from(spot[0] - at[0]).hypot(f64::from(spot[2] - at[2]));
    assert!((31.0..=33.5).contains(&d), "thirty two blocks out, {d}");
    v.siege_tonight = true;
    v.siege_set_up = true;
    v.cat_tick = 100_000;
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(true));
    s.game.renew_monsters();
    for _ in 0..80 {
        crate::mob_world::tick(&mut s.game);
    }
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(false));
    let v = &s.game.dims.cur.spawners.village;
    assert_eq!(v.zombies_left, 0);
    assert!(!v.siege_tonight, "the siege ended");
    let zombies = of_kind(&mut s, "minecraft:zombie");
    assert!(
        (10..=20).contains(&zombies.len()),
        "{} zombies",
        zombies.len()
    );
    for z in zombies {
        let p = s.game.entities.get_mut(z).expect("zombie").pos;
        assert!((p.x - f64::from(spot[0])).abs() <= 9.0 && (p.z - f64::from(spot[2])).abs() <= 9.0);
    }
    // Daylight calls it off.
    s.game.world.set_day_time(30_000);
    let v = &mut s.game.dims.cur.spawners.village;
    v.siege_tonight = true;
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(true));
    crate::mob_world::tick(&mut s.game);
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(false));
    assert!(!s.game.dims.cur.spawners.village.siege_tonight);
}

#[test]
fn the_invulnerable_tag_saves_and_spares_all_but_creative_players() {
    let (mut s, pid, y) = world("mw-invulnerable");
    let mut tag = Compound::new();
    tag.insert("Invulnerable".into(), Tag::from(true));
    let e = magnetite_entity::nbt::entity_from_nbt("minecraft:zombie", Vec3::ZERO, &tag, 9)
        .expect("zombie");
    assert!(e.mob().expect("mob").invulnerable);
    let saved = magnetite_entity::nbt::entity_to_nbt(&e).expect("saved");
    assert_eq!(saved.get("Invulnerable"), Some(&Tag::from(true)));
    // A pig wears no armor.
    let z = s
        .game
        .summon("minecraft:pig", [3.5, f64::from(y), 0.5])
        .expect("pig");
    let hp = |s: &mut TestServer| {
        let e = s.game.entities.get_mut(z).expect("pig");
        e.mob().expect("mob").health
    };
    s.game
        .entities
        .get_mut(z)
        .and_then(|e| e.mob_mut())
        .expect("mob")
        .invulnerable = true;
    let full = hp(&mut s);
    let at = s.game.entities.get_mut(pid).expect("player").pos;
    let hit = DamageSource::player_attack(pid, at);
    assert!(!s.game.hurt_entity_hit(z, hit, 5.0));
    assert_eq!(hp(&mut s), full, "a survival player cannot hurt it");
    s.game
        .set_game_mode(pid, magnetite_command::GameMode::Creative);
    assert!(s.game.hurt_entity_hit(z, hit, 5.0));
    assert_eq!(hp(&mut s), full - 5.0, "a creative player can");
    s.game
        .set_game_mode(pid, magnetite_command::GameMode::Survival);
    // Sources that bypass invulnerability still kill it.
    assert!(
        s.game
            .hurt_entity_hit(z, DamageSource::out_of_world(), 100.0)
    );
    assert!(!s.game.entities.get_mut(z).is_some_and(|e| e.is_alive()));
}

// Places mobs the way a structure does and returns their ids.
fn placed(s: &mut TestServer, spawn: &EntitySpawn, count: usize) -> Vec<i32> {
    let (x, _, z) = spawn.pos;
    let tags = vec![spawn.to_nbt(); count];
    let chunk = ChunkPos::new(x >> 4, z >> 4);
    s.game.spawn_saved_entities(vec![(chunk, tags)]);
    of_kind(s, &spawn.id)
}

#[test]
fn structure_horses_differ_and_saved_ones_do_not_change() {
    let (mut s, id, _) = world("mw-horses");
    let p = player_block(&mut s, id);
    let at = (p[0] + 3, p[1], p[2]);
    let health = |s: &mut TestServer, ids: &[i32]| -> Vec<i32> {
        let full = |&id: &i32| s.game.entities.get(id)?.mob().map(|m| m.max_health as i32);
        let mut all: Vec<i32> = ids.iter().filter_map(full).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let mut horse = EntitySpawn::mob("minecraft:horse", at);
    let ids = placed(&mut s, &horse, 20);
    assert!(health(&mut s, &ids).len() > 3);
    for id in ids {
        s.game.remove_entity(id, magnetite_entity::Gone::Discard);
    }
    horse.fresh = false;
    let ids = placed(&mut s, &horse, 20);
    assert_eq!(health(&mut s, &ids).len(), 1);
}
