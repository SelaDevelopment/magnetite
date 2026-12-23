// Pets, babies and called zombies in a running game.

use crate::game::test_server::TestServer;
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::Vec3;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::reason;
use magnetite_entity::plugin_hooks::{fake, ids};

// A flat night with one creative player and no natural spawns.
fn world(name: &str) -> (TestServer, i32, [f64; 3]) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.ingest();
    for c in [
        "gamemode creative @a",
        "time set midnight",
        "gamerule advance_time false",
    ] {
        s.game.run_console_capture(c);
    }
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = *s.game.views.keys().next().expect("player");
    for _ in 0..3 {
        s.tick();
    }
    s.drain();
    let sp = s.game.spawn;
    (s, id, [sp[0].floor() + 0.5, sp[1], sp[2].floor() + 0.5])
}

fn of_kind(s: &TestServer, kind: &str) -> Vec<i32> {
    let mut out: Vec<i32> = s
        .game
        .entities
        .ids()
        .into_iter()
        .filter(|id| s.game.ent(*id).is_some_and(|e| e.kind.name == kind))
        .collect();
    out.sort_unstable();
    out
}

fn pet(s: &mut TestServer, kind: &str, owner: i32, at: [f64; 3]) -> i32 {
    let uuid = s.game.ent(owner).expect("owner").uuid;
    let id = s.game.summon(kind, at).expect("pet");
    let e = s.game.entities.get_mut(id).expect("pet");
    assert!(e.tame(owner));
    e.set_owner_uuid(uuid);
    id
}

#[test]
fn a_hurt_zombie_calls_another_one_on_hard() {
    fake::listen();
    let (mut s, player, at) = world("pets-calls");
    let z = s.game.summon("minecraft:zombie", at).expect("zombie");
    let e = s.game.entities.get_mut(z).expect("zombie");
    assert!(e.set_mob_attribute_base("spawn_reinforcements", 1.0));
    crate::survival::rules::set_difficulty(3);
    // No monsters spawn while the rule is off.
    crate::mob_world::reinforce(&mut s.game, z, player);
    assert_eq!(of_kind(&s, "minecraft:zombie"), [z]);
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(true));
    fake::fired();
    let mut called = Vec::new();
    for _ in 0..60 {
        crate::mob_world::reinforce(&mut s.game, z, player);
        called = of_kind(&s, "minecraft:zombie");
        called.retain(|id| *id != z);
        if !called.is_empty() {
            break;
        }
    }
    let [new] = called[..] else {
        panic!("{} zombies came", called.len());
    };
    let why = |p: &[u8]| String::from_utf8_lossy(p).contains(reason::REINFORCEMENT_TARGET);
    let asked = fake::fired();
    assert!(
        asked
            .iter()
            .any(|(id, p)| *id == ids::ENTITY_TARGET && why(p))
    );
    let e = s.game.ent(new).expect("the new zombie");
    assert_eq!(e.birth.reason, SpawnReason::Reinforcements);
    assert_eq!(e.mob().expect("mob").x.target, Some(player));
    let far = e.pos - s.game.ent(player).expect("player").pos;
    assert!(far.length() >= 6.0);
    for (id, charge) in [(z, "caller"), (new, "callee")] {
        let e = s.game.ent(id).expect("zombie");
        let (a, _) = e.mob_attribute("spawn_reinforcements").expect("attribute");
        let name = format!("minecraft:reinforcement_{charge}_charge");
        assert!(a.modifiers.iter().any(|m| m.id == name && m.amount < 0.0));
    }
}

#[test]
fn only_hard_worlds_send_reinforcements() {
    let (mut s, player, at) = world("pets-normal");
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::SPAWN_MOBS, Value::Bool(true));
    let z = s.game.summon("minecraft:zombie", at).expect("zombie");
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.set_mob_attribute_base("spawn_reinforcements", 1.0);
    crate::survival::rules::set_difficulty(2);
    for _ in 0..20 {
        crate::mob_world::reinforce(&mut s.game, z, player);
    }
    assert_eq!(of_kind(&s, "minecraft:zombie"), [z]);
}

#[test]
fn a_wolf_comes_to_its_owner_far_away_and_fights_for_it() {
    let (mut s, player, at) = world("pets-wolf");
    let wolf = pet(&mut s, "minecraft:wolf", player, at);
    let there = Vec3::new(at[0] + 30.0, at[1], at[2]);
    s.game.entities.get_mut(player).expect("player").pos = there;
    s.game.rehome(player);
    let mut near = false;
    for _ in 0..100 {
        s.tick();
        s.game.entities.get_mut(player).expect("player").pos = there;
        near |= (s.game.ent(wolf).expect("wolf").pos - there).length() < 8.0;
    }
    assert!(near, "the wolf stayed away");
    let sheep = s
        .game
        .summon("minecraft:cow", [there.x + 3.0, there.y, there.z])
        .expect("cow");
    let tick = s.game.tick;
    let p = s.game.entities.get_mut(player).expect("player");
    crate::combat::note_victim(p, Some(sheep), tick);
    let mut hunts = false;
    for _ in 0..20 {
        s.tick();
        let m = s.game.ent(wolf).and_then(|e| e.mob()).expect("wolf");
        hunts |= m.x.target == Some(sheep);
    }
    assert!(hunts, "the wolf helps its owner");
}

#[test]
fn red_and_yellow_sheep_have_an_orange_lamb() {
    let (mut s, _, at) = world("pets-lamb");
    let [a, b] = [14, 4].map(|color| {
        let id = s.game.summon("minecraft:sheep", at).expect("sheep");
        let e = s.game.entities.get_mut(id).expect("sheep");
        e.mob_mut().expect("mob").sheep_color = color;
        id
    });
    let (a, b) = (s.game.ent(a).unwrap(), s.game.ent(b).unwrap());
    let lamb = crate::mobs::baby_of(a, b).expect("a lamb");
    assert_eq!(lamb.mob().expect("mob").sheep_color, 1);
}

#[test]
fn a_horse_and_a_donkey_in_love_bring_a_mule() {
    let (mut s, _, at) = world("pets-mule");
    let parents = ["minecraft:horse", "minecraft:donkey"].map(|kind| {
        let id = s.game.summon(kind, at).expect("parent");
        let e = s.game.entities.get_mut(id).expect("parent");
        e.apply_age(0);
        e.mob_mut().expect("mob").x.love = 600;
        id
    });
    for _ in 0..200 {
        s.tick();
    }
    let mules = of_kind(&s, "minecraft:mule");
    assert_eq!(mules.len(), 1);
    let m = s.game.ent(mules[0]).expect("mule");
    assert!(m.is_young());
    for id in parents {
        assert_eq!(s.game.ent(id).unwrap().mob().unwrap().x.love, 0);
    }
}

#[test]
fn a_pet_stays_on_the_enemy_of_its_owner() {
    let (mut s, player, at) = world("pets-bite");
    pet(&mut s, "minecraft:wolf", player, at);
    let cow = s
        .game
        .summon("minecraft:cow", [at[0] - 5.0, at[1], at[2] - 5.0])
        .expect("cow");
    let e = s.game.entities.get_mut(cow).expect("cow");
    e.mob_mut().expect("mob").x.no_ai = true;
    let full = e.mob().expect("mob").health;
    let tick = s.game.tick;
    let p = s.game.entities.get_mut(player).expect("player");
    crate::combat::note_victim(p, Some(cow), tick);
    fake::listen();
    fake::fired();
    for _ in 0..100 {
        s.tick();
    }
    let hurt = s.game.ent(cow).and_then(|e| e.mob()).map(|m| m.health);
    assert!(hurt.is_none_or(|h| h < full), "{hurt:?}");
}
