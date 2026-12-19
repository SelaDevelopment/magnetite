// What plugins and listeners hear when things end or change by players and commands.

use super::interact::{attack, grab};
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, beside, held, hold, of, run, server};
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{Effect, Gone};
use magnetite_protocol::types::ItemStack;

fn start() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
}

fn summon(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    let at = beside(s, id).map(|v| f64::from(v) + 0.5);
    let thing = s.game.summon(kind, at).expect("a thing");
    s.game.entities.get_mut(thing).expect("a thing").no_gravity = true;
    thing
}

// Hits a thing with all the player has and returns the events and what came of it.
fn smash(s: &mut TestServer, id: i32, thing: i32, creative: bool) -> (Fired, Vec<Effect>) {
    let p = s.game.entities.get_mut(id).expect("a player");
    p.player_mut().expect("a player").creative = creative;
    let (fired, out) = run(s, id, &|| (), &|ctx| {
        let victim = grab(ctx.shared, ctx.lease, thing).expect("a thing");
        let hit = attack(5, ctx.player, victim, 60.0, &mut ctx.out.effects);
        assert!(hit);
    });
    (fired, out.effects)
}

fn drops(fx: &[Effect]) -> usize {
    let item = |f: &&Effect| matches!(f, Effect::Spawn(e) if e.item().is_some());
    fx.iter().filter(item).count()
}

#[test]
fn a_broken_boat_asks_about_its_drop_and_creative_players_get_none() {
    let (mut s, id) = server("end-boat");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let boat = summon(&mut s, id, "minecraft:oak_boat");
    let (fired, fx) = smash(&mut s, id, boat, false);
    assert!(of(&fired, ids::MOB_ITEM).is_some());
    assert_eq!(drops(&fx), 1);
    let boat = summon(&mut s, id, "minecraft:oak_boat");
    fake::answer(ids::MOB_ITEM, vec![CANCELLED]);
    let p = s.game.entities.get_mut(id).expect("a player");
    p.player_mut().expect("a player").creative = false;
    let (_, out) = run(
        &mut s,
        id,
        &|| fake::answer(ids::MOB_ITEM, vec![CANCELLED]),
        &|ctx| {
            let victim = grab(ctx.shared, ctx.lease, boat).expect("a boat");
            attack(5, ctx.player, victim, 60.0, &mut ctx.out.effects);
        },
    );
    assert_eq!(drops(&out.effects), 0, "a plugin keeps the drop");
    let boat = summon(&mut s, id, "minecraft:oak_boat");
    let (fired, fx) = smash(&mut s, id, boat, true);
    assert!(of(&fired, ids::MOB_ITEM).is_none());
    assert_eq!(drops(&fx), 0);
    assert!(s.game.ent(boat).is_none_or(|b| b.removed));
}

#[test]
fn the_source_of_a_game_event_stays_known_after_it_left() {
    let (mut s, id) = server("end-source");
    let cow = summon(&mut s, id, "minecraft:cow");
    s.game.flush_player_events();
    start();
    let e = s.game.entities.get(cow).expect("a cow");
    let mut fx = Vec::new();
    e.game_event(GameEvent::EntityDie, &mut fx);
    let Some(Effect::GameEvent(told)) = fx.pop() else {
        panic!("no game event");
    };
    let told: Emission = *told;
    s.game.queue_game_event(told);
    s.game.remove_entity(cow, Gone::Death);
    s.game.flush_player_events();
    let fired = fake::fired();
    let mut r = of(&fired, ids::GAME_EVENT).expect("an event");
    assert!(r.str().is_some_and(|n| n.ends_with("entity_die")));
    (0..3).for_each(|_| assert!(r.double().is_some()));
    assert_eq!(r.int(), Some(cow));
    assert_eq!(r.str().as_deref(), Some("minecraft:cow"));
}

#[test]
fn a_turtle_from_a_command_lives_where_its_data_says() {
    let (mut s, id) = server("end-turtle");
    let [x, y, z] = beside(&mut s, id);
    let home = |s: &mut TestServer, data: &str| {
        s.game.run_console_capture("kill @e[type=turtle]");
        for _ in 0..25 {
            s.tick();
        }
        s.game
            .run_console_capture(format!("summon turtle {x} {y} {z} {data}").trim());
        s.game
            .run_console_capture("data get entity @e[type=turtle,limit=1] home_pos")
            .1
    };
    assert!(home(&mut s, "").contains(&format!("{x}, {y}, {z}")));
    assert!(home(&mut s, "{NoAI:1b}").contains("0, 0, 0"));
    assert!(home(&mut s, "{home_pos:[I;4,5,6]}").contains("4, 5, 6"));
}

#[test]
fn effects_from_a_player_command_name_the_player() {
    let (mut s, id) = server("end-effect");
    s.game.run_console_capture("op @a");
    let cow = summon(&mut s, id, "minecraft:cow");
    start();
    s.game
        .run_command(Some(id), "effect give @e[type=cow] minecraft:speed 10");
    let fired = fake::fired();
    let mut r = of(&fired, ids::POTION_EFFECT).expect("an event");
    assert_eq!(r.int(), Some(cow));
    r.str();
    (0..3).for_each(|_| assert!(r.double().is_some()));
    r.str();
    assert_eq!(r.str().as_deref(), Some("COMMAND"));
    assert_eq!(r.int(), Some(id));
}

#[test]
fn the_breed_event_names_the_food() {
    let (mut s, id) = server("end-breed");
    let wheat = magnetite_data::registries::ITEM.id("wheat").expect("wheat") as i32;
    let cows = [0, 1].map(|_| summon(&mut s, id, "minecraft:cow"));
    for cow in cows {
        hold(&mut s, id, ItemStack::new(wheat, 2));
        run(&mut s, id, &|| (), &|ctx| {
            let fx = &mut ctx.out.effects;
            crate::mobs::interact(ctx.lease, ctx.shared, ctx.player, cow, fx);
        });
        assert_eq!(held(&mut s, id).count, 1);
    }
    start();
    s.game.breed(cows[0], cows[1]);
    let fired = fake::fired();
    let mut r = of(&fired, ids::BREED_TAME).expect("an event");
    assert_eq!(r.int(), Some(0));
    for _ in 0..3 {
        r.int();
        r.str();
        (0..3).for_each(|_| assert!(r.double().is_some()));
    }
    assert_eq!(r.int(), Some(id));
    assert_eq!(r.item().map(|i| i.item), Some(wheat));
}
