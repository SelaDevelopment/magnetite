// Effects that act when their owner dies.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::EffectCause;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{EffectSpec, Gone, Vec3};

fn with(s: &mut TestServer, kind: &str, at: Vec3, effect: &str) -> i32 {
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(false));
    let id = s.game.summon(kind, at.to_array()).expect("a mob");
    let spec = EffectSpec::named(effect, 0, 600).expect("an effect");
    let e = s.game.entities.get_mut(id).expect("a mob");
    assert!(e.add_mob_effect_by(spec, EffectCause::of("COMMAND")));
    id
}

fn place(s: &TestServer, player: i32) -> Vec3 {
    s.game.ent(player).expect("a player").pos + Vec3::new(6.0, 0.0, 0.0)
}

fn cleared() -> usize {
    fake::fired()
        .iter()
        .filter(|(id, p)| {
            let text = String::from_utf8_lossy(p);
            let mine = text.contains("minecraft:oozing");
            *id == ids::POTION_EFFECT && mine && text.contains("CLEARED") && text.contains("DEATH")
        })
        .count()
}

fn cobwebs(s: &mut TestServer, at: Vec3) -> usize {
    let [x, y, z] = at.to_array().map(|c| c.floor() as i32);
    let web = magnetite_block::state::default_of("minecraft:cobweb");
    let mut found = 0;
    for dx in -2..=2 {
        for dy in -2..=2 {
            for dz in -2..=2 {
                found += usize::from(s.game.bs([x + dx, y + dy, z + dz]) == web);
            }
        }
    }
    found
}

#[test]
fn an_oozing_mob_leaves_slimes() {
    let (mut s, player, _) = world("ooze");
    let at = place(&s, player);
    let cow = with(&mut s, "minecraft:cow", at, "oozing");
    fake::listen();
    s.game.remove_entity(cow, Gone::Death);
    assert_eq!(cleared(), 1);
    let slimes = of_kind(&mut s, "minecraft:slime");
    assert_eq!(slimes.len(), 2);
    for id in slimes {
        let e = s.game.ent(id).expect("a slime");
        assert_eq!(e.birth.reason, SpawnReason::PotionEffect);
        assert_eq!(e.mob().expect("a mob").x.size, 2);
    }
}

#[test]
fn a_crammed_place_gets_fewer_slimes() {
    let (mut s, player, _) = world("ooze-full");
    let at = place(&s, player);
    let cow = with(&mut s, "minecraft:cow", at, "oozing");
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::MAX_ENTITY_CRAMMING, Value::Int(2));
    s.game.summon("minecraft:slime", at.to_array());
    s.game.remove_entity(cow, Gone::Death);
    assert_eq!(of_kind(&mut s, "minecraft:slime").len(), 2);
}

#[test]
fn effects_of_a_discarded_mob_only_end() {
    let (mut s, player, _) = world("ooze-gone");
    let at = place(&s, player);
    for (why, ends) in [(Gone::Discard, 1), (Gone::Unload, 0)] {
        let cow = with(&mut s, "minecraft:cow", at, "oozing");
        fake::listen();
        s.game.remove_entity(cow, why);
        assert_eq!(cleared(), ends);
        assert!(of_kind(&mut s, "minecraft:slime").is_empty());
    }
}

#[test]
fn a_weaving_mob_leaves_cobwebs_where_plugins_and_rules_allow() {
    let (mut s, player, _) = world("weave");
    let at = place(&s, player);
    let cow = with(&mut s, "minecraft:cow", at, "weaving");
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    s.game.remove_entity(cow, Gone::Death);
    fake::clear_answers();
    assert_eq!(cobwebs(&mut s, at), 0);
    let cow = with(&mut s, "minecraft:cow", at, "weaving");
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::MOB_GRIEFING, Value::Bool(false));
    s.game.remove_entity(cow, Gone::Death);
    assert_eq!(cobwebs(&mut s, at), 0);
    let cow = with(&mut s, "minecraft:cow", at, "weaving");
    let rules = &mut s.game.world.cmd.rules;
    rules.set(rule::MOB_GRIEFING, Value::Bool(true));
    s.game.remove_entity(cow, Gone::Death);
    assert!((1..=3).contains(&cobwebs(&mut s, at)));
}

#[test]
fn a_wind_charged_mob_blows_others_away() {
    let (mut s, player, _) = world("gust");
    let at = place(&s, player);
    let cow = with(&mut s, "minecraft:cow", at, "wind_charged");
    let beside = at + Vec3::new(1.0, 0.0, 0.0);
    let pig = s
        .game
        .summon("minecraft:pig", beside.to_array())
        .expect("a pig");
    s.game.remove_entity(cow, Gone::Death);
    let pig = s.game.ent(pig).expect("the pig");
    assert!(pig.vel.length() > 0.1, "moves with {:?}", pig.vel);
    assert_eq!(pig.mob().expect("a mob").health, 10.0);
}

#[test]
fn the_effects_of_a_player_act_at_the_respawn() {
    let (mut s, player, _) = world("ooze-player");
    s.game
        .run_console_capture("effect give @a minecraft:oozing 60");
    s.game.run_console_capture("kill @a");
    s.tick();
    assert!(of_kind(&mut s, "minecraft:slime").is_empty());
    fake::listen();
    crate::survival::death::respawn_for(&mut s.game, player, "DEATH");
    assert_eq!(cleared(), 1);
    assert_eq!(of_kind(&mut s, "minecraft:slime").len(), 2);
}

#[test]
fn plugins_hear_that_a_respawn_takes_the_levels() {
    use crate::plugin_events::fake as events;
    use magnetite_jvm::{events as ev, wire::WireReader};
    use std::{cell::RefCell, rc::Rc};
    let (mut s, player, _) = world("respawn-levels");
    s.game.run_console_capture("xp set @a 7 levels");
    s.tick();
    s.game.run_console_capture("kill @a");
    s.tick();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = heard.clone();
    events::answer(ev::LEVEL_CHANGE, move |p| {
        let mut r = WireReader::new(p);
        log.borrow_mut().push([r.int(), r.int(), r.int()]);
        vec![0]
    });
    crate::survival::death::respawn_for(&mut s.game, player, "DEATH");
    let e = s.game.entities.get_mut(player).expect("a player");
    crate::survival::state(e).expect("state").started = true;
    crate::survival::sync(e);
    events::forget();
    assert_eq!(*heard.borrow(), [[Some(player), Some(7), Some(0)]]);
}
