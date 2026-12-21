// Plugin events of eggs, golems, maps, sulfur cubes, game events and effects of players.

use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{held, hold, of, put, run, send, server};
use crate::survival::effects::{self, ActiveEffect};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::mob::equip::BODY;
use magnetite_entity::plugin_hooks::{Answer, CANCELLED, fake, ids};
use magnetite_protocol::packets::play::{EntityHand, UseItem};
use magnetite_protocol::types::ItemStack;

fn start() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
}

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    ItemStack::new(id as i32, count)
}

fn skip(r: &mut Answer) -> i32 {
    let id = r.int().expect("an id");
    assert!(r.str().is_some());
    (0..3).for_each(|_| assert!(r.double().is_some()));
    id
}

fn count(s: &mut TestServer, kind: &str) -> usize {
    let all = s.game.entities.ids();
    let mut is = |id: i32| {
        let e = s.game.entities.get(id);
        e.is_some_and(|e| e.kind.name == kind && !e.removed)
    };
    all.into_iter().filter(|&id| is(id)).count()
}

// Two animals in love.
fn pair(s: &mut TestServer, id: i32, kind: &str) -> [i32; 2] {
    let at = s.game.entities.get(id).expect("player").pos.to_array();
    [1.0, 2.0].map(|x| {
        let mob = s.game.summon(kind, [at[0] + x, at[1], at[2]]).expect("mob");
        let e = s.game.entities.get_mut(mob).expect("mob");
        e.mob_mut().expect("mob").x.love = 600;
        mob
    })
}

#[test]
fn frogs_carry_spawn_and_plugins_refuse_eggs() {
    let (mut s, id) = server("work-eggs");
    start();
    fake::answer(ids::FERTILIZE_EGG, vec![CANCELLED]);
    let [a, b] = pair(&mut s, id, "minecraft:frog");
    s.game.breed(a, b);
    let carries = |s: &mut TestServer, id: i32| s.game.ent(id).is_some_and(|e| e.pregnant());
    assert!(!carries(&mut s, a));
    let fired = fake::fired();
    let mut r = of(&fired, ids::FERTILIZE_EGG).expect("an event");
    assert_eq!((skip(&mut r), skip(&mut r)), (a, b));
    assert_eq!(r.int(), Some(-1));
    fake::clear_answers();
    let [a, b] = pair(&mut s, id, "minecraft:frog");
    s.game.breed(a, b);
    assert!(carries(&mut s, a) && !carries(&mut s, b));
    assert_eq!(count(&mut s, "minecraft:frog"), 4);
    // Cows make no egg.
    fake::fired();
    let [a, b] = pair(&mut s, id, "minecraft:cow");
    s.game.breed(a, b);
    assert!(of(&fake::fired(), ids::FERTILIZE_EGG).is_none());
}

#[test]
fn plugins_keep_a_golem_pattern_as_blocks() {
    let (mut s, _) = server("work-golem");
    let y = s.game.spawn[1].floor() as i32;
    let build = |s: &mut TestServer, x: i32| {
        put(s, [x, y, 0], "snow_block", &[]);
        put(s, [x, y + 1, 0], "snow_block", &[]);
        put(s, [x, y + 2, 0], "carved_pumpkin", &[]);
        count(s, "minecraft:snow_golem")
    };
    start();
    fake::answer(ids::CONSTRUCT, vec![CANCELLED]);
    assert_eq!(build(&mut s, 5), 0);
    assert!(!magnetite_data::blocks::is_air_state(s.game.bs([5, y, 0])));
    let fired = fake::fired();
    let mut r = of(&fired, ids::CONSTRUCT).expect("an event");
    skip(&mut r);
    assert_eq!(r.int(), Some(3));
    fake::clear_answers();
    assert_eq!(build(&mut s, 9), 1);
}

#[test]
fn plugins_hear_of_new_maps_and_change_them() {
    let (mut s, id) = server("work-map");
    hold(&mut s, id, stack("map", 1));
    let swap = || {
        fake::answer_with(ids::MAP_FILLED, 0, |p| {
            p.item(&stack("stick", 2));
        });
    };
    let (fired, _) = run(&mut s, id, &swap, &|ctx| {
        let packet = UseItem {
            hand: EntityHand::Main,
            sequence: 1,
            yaw: 0.0,
            pitch: 0.0,
        };
        send(ctx, &packet);
    });
    assert!(of(&fired, ids::MAP_INIT).is_some_and(|mut r| r.int() == Some(0)));
    let mut r = of(&fired, ids::MAP_FILLED).expect("an event");
    assert_eq!(r.int(), Some(id));
    assert_eq!(r.item().map(|i| i.item), Some(stack("map", 1).item));
    assert_eq!(r.item().map(|i| i.item), Some(stack("filled_map", 1).item));
    let got = held(&mut s, id);
    assert_eq!((got.item, got.count), (stack("stick", 2).item, 2));
}

#[test]
fn plugins_choose_what_a_sulfur_cube_swallows() {
    let (mut s, id) = server("work-cube");
    let y = s.game.spawn[1];
    let mut feed = || {
        let cube = s.game.summon("minecraft:sulfur_cube", [1.5, y, 0.5]);
        let cube = cube.expect("a cube");
        hold(&mut s, id, stack("stone", 3));
        let given = held(&mut s, id);
        // Safe because the player and the cube are different entities and nothing else runs.
        let p: &mut GameEntity = unsafe { s.game.entities.get_unchecked(id) }.expect("player");
        let e: &mut GameEntity = unsafe { s.game.entities.get_unchecked(cube) }.expect("cube");
        let took = crate::sulfur::click((p, 0), e, &given, true, &mut Vec::new());
        let inside = e.equipment(BODY);
        (took, inside, held(&mut s, id).count)
    };
    start();
    let (took, inside, left) = feed();
    assert_eq!(
        (took, inside.item, left),
        (Some(true), stack("stone", 1).item, 2)
    );
    assert!(of(&fake::fired(), ids::CUBE_SWALLOW).is_some());
    fake::answer(ids::CUBE_SWALLOW, vec![CANCELLED]);
    let (took, inside, left) = feed();
    assert_eq!((took, inside.is_empty(), left), (Some(false), true, 3));
    fake::answer_with(ids::CUBE_SWALLOW, 0, |p| {
        p.int(1).item(&stack("dirt", 1));
    });
    let (took, inside, left) = feed();
    assert_eq!(
        (took, inside.item, left),
        (Some(true), stack("dirt", 1).item, 3)
    );
    fake::clear_answers();
}

#[test]
fn plugins_hear_game_events_with_their_source() {
    let (mut s, id) = server("work-game-event");
    let at = s.game.entities.get(id).expect("player").pos.to_array();
    start();
    s.game
        .queue_game_event(Emission::new(GameEvent::BlockPlace, at));
    s.game.flush_player_events();
    let fired = fake::fired();
    let mut r = of(&fired, ids::GAME_EVENT).expect("an event");
    assert!(r.str().is_some_and(|n| n.ends_with("block_place")));
    assert_eq!([(); 3].map(|()| r.double()), at.map(Some));
    assert_eq!(r.int(), Some(-1));
}

#[test]
fn plugins_stop_the_effects_of_players() {
    let (mut s, id) = server("work-effect");
    let mut hurt = || {
        let e = s.game.entities.get_mut(id).expect("player");
        let why = EffectCause::of(cause::UNKNOWN);
        let poison = ActiveEffect::named("poison", 2, 200).expect("effect");
        effects::add_effect(e, poison, why, 1, &mut Vec::new());
        e.player_mut().expect("player").survival.health = 20.0;
        (1..60).for_each(|t| effects::tick(e, t, &mut Vec::new()));
        e.player().expect("player").survival.health < 20.0
    };
    start();
    fake::answer(ids::EFFECT_TICK, vec![CANCELLED]);
    assert!(!hurt());
    let fired = fake::fired();
    let mut r = of(&fired, ids::EFFECT_TICK).expect("an event");
    assert_eq!(skip(&mut r), id);
    assert_eq!(r.str().as_deref(), Some("minecraft:poison"));
    assert_eq!(r.int(), Some(2));
    fake::clear_answers();
    assert!(hurt());
}
