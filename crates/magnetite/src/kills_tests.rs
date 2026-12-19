// In process checks of what a kill leaves behind.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use magnetite_command::rules::{Value, id as rule};
use magnetite_entity::{DamageSource, Effect, Explosion, ExplosionInteraction, Rng, Vec3, new_mob};

fn health(s: &TestServer, id: i32) -> f32 {
    let mob = s.game.ent(id).and_then(|e| e.mob());
    mob.map_or(0.0, |m| m.health)
}

fn dropped(s: &mut TestServer, name: &str) -> i32 {
    let want = magnetite_inventory::stack::make(name, 1).item;
    let items = of_kind(s, "minecraft:item").into_iter();
    let stacks = items.filter_map(|id| Some(s.game.ent(id)?.item()?.stack.clone()));
    stacks.filter(|i| i.item == want).map(|i| i.count).sum()
}

#[test]
fn a_charged_creeper_makes_one_head() {
    for (powered, drops, heads) in [(1, true, 1), (1, false, 0), (0, true, 0)] {
        let (mut s, _, y) = world(&format!("kills-heads-{powered}-{heads}"));
        s.game.run_console_capture("gamemode creative @a");
        s.game
            .world
            .cmd
            .rules
            .set(rule::MOB_DROPS, Value::Bool(drops));
        for x in [8, 9, 10] {
            let data = "{NoAI:1b,Health:1f,IsBaby:0b}";
            let line = format!("summon minecraft:zombie {x} {y} 8 {data}");
            s.game.run_console_capture(&line);
        }
        let data = format!("{{powered:{powered}b,ignited:1b,Fuse:1s}}");
        let line = format!("summon minecraft:creeper 9 {y} 9 {data}");
        s.game.run_console_capture(&line);
        for _ in 0..5 {
            s.tick();
        }
        assert!(of_kind(&mut s, "minecraft:creeper").is_empty());
        assert_eq!(dropped(&mut s, "zombie_head"), heads, "{powered} {drops}");
    }
}

#[test]
fn a_ghast_dies_of_the_fireball_a_player_sends_back() {
    let (mut s, player, y) = world("kills-ghast");
    let at = [8.5, f64::from(y) + 8.0, 8.5];
    let ball = s.game.summon("minecraft:fireball", at).expect("a fireball");
    let small = s.game.summon("minecraft:small_fireball", at);
    let small = small.expect("a small fireball");
    let ghast = s.game.summon("minecraft:ghast", at).expect("a ghast");
    for (by, by_player, ball, dies) in [
        (ghast, false, ball, false),
        (player, true, small, false),
        (player, true, ball, true),
    ] {
        let pos = Vec3::from_array(at);
        let src = DamageSource::projectile("minecraft:fireball", Some(by), by_player, pos);
        let hit = s.game.hurt_entity_hit(ghast, src.dealt_by(ball), 6.0);
        assert_eq!(hit, dies);
        assert_eq!(health(&s, ghast) == 0.0, dies);
    }
}

#[test]
fn the_blast_of_a_breeze_spares_other_breezes() {
    let (mut s, _, y) = world("kills-breeze");
    let mut summon = |kind: &str, x: f64| {
        let at = [x, f64::from(y), 8.5];
        s.game.summon(kind, at).expect("a mob")
    };
    let breeze = summon("minecraft:breeze", 8.5);
    let friend = summon("minecraft:breeze", 10.5);
    let pig = summon("minecraft:pig", 6.5);
    let full = health(&s, friend);
    s.game.explode(Explosion {
        pos: Vec3::new(8.5, f64::from(y) + 0.5, 8.5),
        power: 3.0,
        fire: false,
        breaks_blocks: false,
        source: Some(breeze),
        direct: None,
        by_player: false,
        damage_kind: DamageSource::kind_of("minecraft:explosion"),
        interaction: ExplosionInteraction::None,
        block: None,
    });
    assert_eq!(health(&s, friend), full);
    assert!(health(&s, pig) < 10.0);
}

#[test]
fn one_zoglin_in_five_is_born_young() {
    let (s, _, y) = world("kills-zoglin");
    let at = Vec3::new(8.5, f64::from(y), 8.5);
    let born = |kind: &str, seed: u64| {
        let kind = magnetite_data::entities::by_name(kind).expect("a kind");
        let mut mob = new_mob(90_000, kind, at, Rng::new(seed)).expect("a mob");
        let reason = crate::spawning::rules::Reason::Natural;
        let fx = crate::mob_world::finalize_mob(&s.game, &mut mob, reason);
        (mob, fx)
    };
    let young = |seed: &u64| born("minecraft:zoglin", *seed).0.hoglin_baby();
    let young = (0..300).filter(young).count();
    assert!((30..90).contains(&young), "{young}");
    let sounds = |kind: &str| {
        let fx = born(kind, 1).1;
        let sound = |e: &&Effect| matches!(e, Effect::Sound { .. });
        fx.iter().filter(sound).count()
    };
    assert_eq!(sounds("minecraft:copper_golem"), 1);
    assert_eq!(sounds("minecraft:iron_golem"), 0);
}

#[test]
fn a_blast_on_the_floor_hurts_what_stands_beside_it() {
    let (mut s, _, y) = world("kills-floor");
    let at = |x: f64| [x, f64::from(y), 8.5];
    let pig = s.game.summon("minecraft:pig", at(10.5)).expect("a pig");
    let behind = s.game.summon("minecraft:pig", at(5.5)).expect("a pig");
    let wall = format!("fill 7 {y} 5 7 {} 11 minecraft:obsidian", y + 4);
    s.game.run_console_capture(&wall);
    s.game.explode(Explosion {
        pos: Vec3::from_array(at(8.5)),
        power: 3.0,
        fire: false,
        breaks_blocks: false,
        source: None,
        direct: None,
        by_player: false,
        damage_kind: DamageSource::kind_of("minecraft:explosion"),
        interaction: ExplosionInteraction::None,
        block: None,
    });
    assert_eq!(health(&s, pig), 0.0);
    assert_eq!(health(&s, behind), 9.0);
}
