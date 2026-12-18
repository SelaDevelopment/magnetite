// What mobs do for players and to each other on the game side.

use super::*;
use crate::menu_asks::tests::server;
use magnetite_entity::Effect;

#[test]
fn an_axolotl_helps_the_player_that_killed_its_prey() {
    let (mut s, id) = server("axolotl-help");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    let mut summon = |kind: &str, x: f64| {
        let made = s.game.summon(kind, [p.x + x, p.y, p.z]);
        made.expect("an animal")
    };
    let axolotl = summon("minecraft:axolotl", 2.0);
    let prey = [summon("minecraft:cod", 3.0), summon("minecraft:cod", 4.0)];
    let tired = "effect give @a minecraft:mining_fatigue 60";
    s.game.run_console_capture(tired);
    let (hits, tick) = (DamageSource::mob_attack(axolotl, p), s.game.tick);
    let players = DamageSource::player_attack(id, p);
    let mut saves = |prey: i32, src: DamageSource| {
        let e = s.game.entities.get_mut(prey).expect("a fish");
        e.hurt(&src, 100.0, tick, &mut Vec::new());
        let op = GameOp::AxolotlSaves { axolotl, prey };
        s.game.apply_effects(vec![Effect::Game(op)]);
        let p = s.game.entities.get(id).expect("a player");
        let left = effects::effect_of(p, "regeneration").map(|f| f.duration);
        (left, effects::has_effect(p, "mining_fatigue"))
    };
    assert_eq!(saves(prey[0], hits), (None, true), "nobody helped it");
    assert_eq!(saves(prey[1], players), (Some(100), false));
    assert_eq!(saves(prey[1], players), (Some(200), false), "it adds up");
}

#[test]
fn a_cat_hisses_at_phantoms() {
    let (mut s, id) = server("cat-hiss");
    let p = s.game.entities.get(id).expect("a player").pos;
    let cat = s.game.summon("minecraft:cat", [p.x + 1.0, p.y, p.z]);
    let cat = cat.expect("a cat");
    s.game
        .apply_effects(vec![Effect::Game(GameOp::Hiss { cat })]);
    let mut fx = Vec::new();
    s.game.entities.get_mut(cat).expect("a cat").hiss(&mut fx);
    assert!(fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
}

#[test]
fn a_warm_frog_turns_a_magma_cube_into_a_froglight() {
    let (mut s, id) = server("frog-meal");
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    let mut summon = |kind: &str, x: f64| {
        let made = s.game.summon(kind, [p.x + x, p.y, p.z]);
        made.expect("a mob")
    };
    let frog = summon("minecraft:frog", 2.0);
    let prey = summon("minecraft:magma_cube", 3.5);
    let e = s.game.entities.get_mut(frog).expect("a frog");
    e.set_frog_variant("warm");
    let e = s.game.entities.get_mut(prey).expect("a cube");
    e.set_cube_size(1);
    let mut tongue = |bite: Option<f32>| {
        let op = GameOp::Tongue { frog, prey, bite };
        s.game.apply_effects(vec![Effect::Game(op)]);
        s.game.entities.get(prey).map(|e| e.vel)
    };
    let pull = tongue(None).expect("a live cube");
    assert!(pull.x < -0.7 && pull.length() < 0.76, "{pull:?}");
    assert_eq!(tongue(Some(10.0)), None, "it is gone at once");
    let light = magnetite_data::registries::ITEM.id("pearlescent_froglight");
    let ents = &mut s.game.entities;
    let lights = ents.ids().into_iter().filter(|id| {
        let item = ents.get(*id).and_then(|e| e.item());
        item.is_some_and(|i| Some(i.stack.item as u32) == light)
    });
    assert_eq!(lights.count(), 1);
}
