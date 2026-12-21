// Visits of traders and what stands still in a frozen world.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::{Effect, Vec3, VehicleOp};
use magnetite_nbt::Tag;

#[test]
fn a_trader_llama_leaves_with_its_trader_or_alone() {
    let (mut s, _, y) = world("trader-llama");
    let at = [6.5, f64::from(y), 6.5];
    for kind in [
        "wandering_trader",
        "trader_llama",
        "trader_llama",
        "trader_llama",
    ] {
        s.game
            .summon(&format!("minecraft:{kind}"), at)
            .expect("a mob");
    }
    let trader = of_kind(&mut s, "minecraft:wandering_trader")[0];
    let [led, tame, alone] = of_kind(&mut s, "minecraft:trader_llama")[..] else {
        panic!("three llamas");
    };
    let e = s.game.entities.get_mut(led).expect("a llama");
    e.leash_to(trader, &mut Vec::new());
    let stay = |s: &TestServer, id: i32| {
        let e = s.game.ent(id).expect("a llama");
        let tag = magnetite_entity::nbt::entity_state_nbt(e);
        tag.get("DespawnDelay").and_then(Tag::as_i64)
    };
    assert_eq!(stay(&s, alone), Some(47_999));
    s.game.run_console_capture(
        "data merge entity @e[type=wandering_trader,limit=1] {DespawnDelay:4}",
    );
    let e = s.game.entities.get_mut(tame).expect("a llama");
    e.tame_horse(uuid::Uuid::from_u128(5), &mut Vec::new());
    s.tick();
    s.tick();
    assert_eq!(stay(&s, alone), Some(47_997));
    (0..6).for_each(|_| s.tick());
    let left = of_kind(&mut s, "minecraft:trader_llama");
    assert_eq!(left, [tame, alone]);
    assert!(of_kind(&mut s, "minecraft:lead").is_empty());
}

#[test]
fn traders_wait_while_mobs_may_not_spawn_or_ticks_are_frozen() {
    let (mut s, _, _) = world("trader-waits");
    let wait = |s: &TestServer| s.game.dims.cur.spawners.trader.tick_delay;
    let start = wait(&s);
    s.tick();
    assert_eq!(wait(&s), start, "mobs may not spawn");
    s.game
        .world
        .cmd
        .rules
        .set(rule::SPAWN_MOBS, Value::Bool(true));
    s.tick();
    assert_eq!(wait(&s), start - 1);
    s.game.run_console_capture("tick freeze");
    (0..3).for_each(|_| s.tick());
    assert_eq!(wait(&s), start - 1, "a frozen world");
    s.game.run_console_capture("tick unfreeze");
    s.tick();
    assert_eq!(wait(&s), start - 2);
}

#[test]
fn a_freeze_spares_only_what_carries_a_player() {
    let (mut s, id, y) = world("freeze-riders");
    s.game.run_console_capture("gamemode survival @a");
    s.game.run_console_capture(&format!(
        "fill 2 {y} 4 12 {y} 4 powered_rail[shape=east_west,powered=true]"
    ));
    s.game
        .run_console_capture(&format!("setblock 9 {y} 9 fire"));
    for (kind, at) in [
        ("minecart", [4.5, 4.5]),
        ("minecart", [9.5, 4.5]),
        ("cow", [9.5, 9.5]),
    ] {
        let at = [at[0], f64::from(y) + 0.0625, at[1]];
        s.game
            .summon(&format!("minecraft:{kind}"), at)
            .expect("an entity");
    }
    let [ridden, empty] = of_kind(&mut s, "minecraft:minecart")[..] else {
        panic!("two carts");
    };
    let cow = of_kind(&mut s, "minecraft:cow")[0];
    let mount = VehicleOp::Mount {
        passenger: id,
        vehicle: ridden,
        force: true,
    };
    s.game.apply_effects(vec![Effect::Vehicle(mount)]);
    s.game.run_console_capture("tick freeze");
    s.tick();
    for cart in [ridden, empty] {
        let e = s.game.entities.get_mut(cart).expect("a cart");
        e.vel = Vec3::new(0.2, 0.0, 0.0);
    }
    let health = |s: &TestServer| s.game.ent(cow).and_then(|e| e.mob()).map(|m| m.health);
    let start = [ridden, empty].map(|c| s.game.ent(c).expect("a cart").pos.x);
    let before = health(&s);
    (0..25).for_each(|_| s.tick());
    let end = [ridden, empty].map(|c| s.game.ent(c).expect("a cart").pos.x);
    assert!(end[0] > start[0] && end[1] == start[1], "{start:?} {end:?}");
    assert_eq!(health(&s), before, "the fire waits as well");
    s.game.run_console_capture("tick unfreeze");
    (0..25).for_each(|_| s.tick());
    assert!(health(&s) < before);
}
