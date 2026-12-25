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
