// Game rules and difficulty of several worlds.

use super::*;
use crate::dimension::{END, NETHER};
use crate::game::test_server::TestServer;
use magnetite_command::rules::RULES;

fn server(name: &str) -> TestServer {
    TestServer::new(name)
}

fn bool_rule(game: &Game, dim: u8, index: usize) -> bool {
    game.world.cmd.rules_of(name(dim)).bool(index)
}

#[test]
fn a_rule_changes_only_the_world_it_was_set_in() {
    let mut s = server("rules-one-world");
    s.game.with_dim(NETHER, |g| {
        g.set_rule(rule::SPAWN_MOBS, Value::Bool(false));
        g.set_rule(rule::KEEP_INVENTORY, Value::Bool(true));
        assert!(crate::survival::rules::keep_inventory());
    });
    assert!(!crate::survival::rules::keep_inventory());
    assert!(!bool_rule(&s.game, NETHER, rule::SPAWN_MOBS));
    for dim in [OVERWORLD, END] {
        assert!(bool_rule(&s.game, dim, rule::SPAWN_MOBS));
        assert!(!bool_rule(&s.game, dim, rule::KEEP_INVENTORY));
    }
}

#[test]
fn the_difficulty_and_its_lock_belong_to_one_world() {
    let mut s = server("difficulty-one-world");
    let before = s.game.world.difficulty;
    s.game.with_dim(NETHER, |g| {
        g.set_difficulty(Difficulty::Hard, true, None);
        g.set_difficulty_locked(true);
        g.set_difficulty(Difficulty::Easy, false, None);
        assert_eq!(crate::survival::rules::difficulty(), 3);
    });
    let of = |dim| s.game.world.difficulty_of(name(dim));
    assert_eq!(of(NETHER), (Difficulty::Hard, true));
    assert_eq!(of(OVERWORLD), (before, false));
    assert_eq!(of(END), (before, false));
    assert_eq!(crate::survival::rules::difficulty(), before as u8);
}

#[test]
fn every_world_saves_its_own_rules_and_difficulty() {
    let mut s = server("rules-saved");
    s.game.set_rule(rule::PVP, Value::Bool(false));
    s.game.with_dim(NETHER, |g| {
        g.set_rule(rule::RANDOM_TICK_SPEED, Value::Int(7));
        g.set_difficulty(Difficulty::Peaceful, true, None);
    });
    s.game.save_world_data();
    s.game.store.flush();
    let store = &s.game.store;
    let mut w = WorldState::default();
    for dim in [NETHER, END] {
        load(&store.files, &store.root, name(dim), false, &mut w);
    }
    assert_eq!(w.cmd.rules_of(name(NETHER)).int(rule::RANDOM_TICK_SPEED), 7);
    assert!(w.cmd.rules_of(name(NETHER)).bool(rule::PVP));
    assert_eq!(w.cmd.rules_of(name(END)).int(rule::RANDOM_TICK_SPEED), 3);
    assert_eq!(w.difficulty_of(name(NETHER)).0, Difficulty::Peaceful);
}

#[test]
fn worlds_of_an_older_save_start_with_the_shared_rules() {
    let s = server("rules-older-save");
    let store = &s.game.store;
    let mut w = WorldState::default();
    w.cmd.rules.set(rule::PVP, Value::Bool(false));
    let root = store.root.join("nothing");
    load(&store.files, &root, name(NETHER), true, &mut w);
    load(&store.files, &root, "test:fresh", false, &mut w);
    assert!(!w.cmd.rules_of(name(NETHER)).bool(rule::PVP));
    assert!(w.cmd.rules_of("test:fresh").bool(rule::PVP));
    assert_eq!(RULES[rule::PVP].id, "pvp");
}

#[test]
fn only_some_changes_ask_again_whether_monsters_spawn() {
    let mut s = server("monsters-asked-again");
    let makes = |g: &Game| g.mob_spawn.plugin.allows(true);
    s.game.begin_spawning();
    assert!(makes(&s.game));
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(false));
    assert!(makes(&s.game), "the rule for all mobs does not ask");
    s.game.set_difficulty(Difficulty::Normal, true, None);
    assert!(!makes(&s.game));
    s.game.set_rule(rule::SPAWN_MOBS, Value::Bool(true));
    assert!(!makes(&s.game), "monsters stay off until asked again");
    s.game.with_dim(NETHER, |g| {
        g.set_difficulty(Difficulty::Hard, true, None);
        assert!(g.mob_spawn.plugin.allows(true));
    });
    assert!(!makes(&s.game), "another world decided");
    s.game.set_difficulty_locked(true);
    assert!(!makes(&s.game));
    s.game.set_rule(rule::SPAWN_MONSTERS, Value::Bool(true));
    assert!(makes(&s.game));
    assert!(s.game.mob_spawn.plugin.allows(false));
}
