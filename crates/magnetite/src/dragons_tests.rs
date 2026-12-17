// In process checks of what the body of an ender dragon does to a world.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};
use crate::plugin_events::fake as game_events;
use magnetite_block::Level as _;
use magnetite_entity::mob::{DragonTouch, PART_KIND, PARTS, Phase};
use magnetite_entity::plugin_hooks::{fake, ids};
use magnetite_entity::{Aabb, DamageSource, Vec3};
use magnetite_jvm::events as ev;

const FULL: f32 = 200.0;

// A dragon high above the ground that ticked once.
fn dragon(s: &mut TestServer, at: [f64; 3]) -> i32 {
    let id = s
        .game
        .summon("minecraft:ender_dragon", at)
        .expect("the dragon");
    // A summoned dragon only hovers.
    let e = s.game.entities.get_mut(id).expect("the dragon");
    assert!(e.dragon().is_some_and(|d| d.phase().sits()));
    e.set_phase(Phase::Hold);
    s.tick();
    id
}

fn health(s: &mut TestServer, id: i32) -> f32 {
    let e = s.game.entities.get_mut(id).expect("entity");
    match e.player() {
        Some(p) => p.survival.health,
        None => e.mob().map_or(0.0, |m| m.health),
    }
}

fn set(s: &mut TestServer, at: [i32; 3], block: &str) {
    let state = magnetite_data::blocks::default_state(block).expect("block");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state, magnetite_block::flags::ALL);
    });
}

fn block(s: &mut TestServer, at: [i32; 3]) -> &'static str {
    s.game
        .with_level(|l| magnetite_data::blocks::block_of_state(l.block(at)))
        .map_or("", |b| b.name)
}

// A touch that reaches nothing.
fn nothing() -> DragonTouch {
    let away = Aabb::of_entity(Vec3::new(0.0, 10_000.0, 0.0), 1.0, 1.0);
    DragonTouch {
        wings: [away; 2],
        jaws: [away; 2],
        center: Vec3::ZERO,
        walls: [away; 3],
        hurt: false,
    }
}

#[test]
fn a_dragon_reserves_ids_for_its_parts_and_flies() {
    let (mut s, _, y) = world("dragon-flies");
    let at = [8.5, f64::from(y) + 60.0, 8.5];
    let id = dragon(&mut s, at);
    let next = s.game.summon("minecraft:pig", at).expect("the pig");
    assert_eq!(next, id + 1 + PARTS as i32);
    assert_eq!(s.game.dragons.owner(id + 1), (id, Some(0)));
    assert_eq!(s.game.dragons.owner(id + 8), (id, Some(7)));
    assert_eq!(s.game.dragons.owner(next), (next, None));
    let part = s.game.dragons.near(id + 3).expect("the body");
    assert_eq!((part.id, part.kind), (id + 3, PART_KIND));
    let mut seen = Vec::new();
    s.game.dragons.touching(0, &part.bbox(), &mut seen);
    assert!(seen.iter().any(|n| n.id == id + 3));
    s.game.dragons.touching(1, &part.bbox(), &mut seen);
    assert!(seen.iter().all(|n| n.id != id), "only its parts");
    for _ in 0..40 {
        s.tick();
    }
    let e = s.game.ent(id).expect("the dragon flies on");
    let moved = e.pos - Vec3::from_array(at);
    assert!(moved.length() > 2.0, "it moved by {moved:?}");
    let body = s.game.dragons.near(id + 3).expect("the body").pos;
    assert!(body.distance_sqr(e.pos) < 100.0, "the body follows");
}

#[test]
fn new_entities_belong_to_the_world_they_join() {
    use magnetite_data::dims::{END, NETHER, OVERWORLD};
    let (mut s, _, _) = world("dragon-dims");
    for dim in [OVERWORLD, NETHER, END] {
        let id = s
            .game
            .with_dim(dim, |g| g.summon("minecraft:pig", [8.5, 100.0, 8.5]))
            .flatten()
            .expect("the pig");
        assert_eq!(s.game.ent(id).map(|e| e.dim), Some(dim));
        let area = Aabb::of_entity(Vec3::new(8.5, 100.0, 8.5), 2.0, 2.0);
        let near = s.game.with_dim(dim, |g| g.ids_in(&area));
        assert!(near.expect("the world").contains(&id));
    }
}

#[test]
fn a_dragon_that_is_gone_has_no_parts() {
    let (mut s, _, y) = world("dragon-gone");
    let id = dragon(&mut s, [8.5, f64::from(y) + 60.0, 8.5]);
    s.game.remove_entity(id, magnetite_entity::Gone::Discard);
    s.tick();
    assert_eq!(s.game.dragons.owner(id + 1), (id + 1, None));
    assert!(s.game.dragons.near(id + 1).is_none());
}

#[test]
fn hits_on_parts_hurt_the_dragon() {
    let (mut s, pid, y) = world("dragon-parts");
    let id = dragon(&mut s, [8.5, f64::from(y) + 60.0, 8.5]);
    let at = s.game.ent(pid).expect("player").pos;
    let mut by = DamageSource::mob_attack(pid, at);
    by.by_player = true;
    // The head takes it all and the rest a quarter and one.
    assert!(s.game.hurt_entity_hit(id + 1, by, 8.0));
    assert_eq!(health(&mut s, id), FULL - 8.0);
    for _ in 0..12 {
        s.tick();
    }
    let before = health(&mut s, id);
    assert!(s.game.hurt_entity_hit(id + 4, by, 8.0));
    assert_eq!(health(&mut s, id), before - 3.0);
}

#[test]
fn wings_throw_and_jaws_bite() {
    let (mut s, pid, y) = world("dragon-wings");
    let id = dragon(&mut s, [8.5, f64::from(y) + 60.0, 8.5]);
    let pig = s
        .game
        .summon("minecraft:pig", [3.5, f64::from(y), 3.5])
        .expect("the pig");
    let cow = s
        .game
        .summon("minecraft:cow", [-3.5, f64::from(y), 3.5])
        .expect("the cow");
    for _ in 0..5 {
        s.tick();
    }
    let (under, jaw) = (
        s.game.ent(pig).expect("the pig"),
        s.game.ent(cow).expect("the cow"),
    );
    let mut t = nothing();
    t.wings[0] = under.bbox();
    t.jaws[0] = jaw.bbox();
    t.center = under.pos - Vec3::new(2.0, 0.0, 0.0);
    let was = under.vel;
    fake::listen();
    s.game.dragon_touches(id, &t);
    let fired = fake::fired();
    fake::clear_answers();
    assert!(
        fired.iter().any(|f| f.0 == ids::KNOCKBACK),
        "plugins hear the push"
    );
    assert_eq!(health(&mut s, pig), 5.0, "a wing deals five");
    assert_eq!(health(&mut s, cow), 0.0, "a bite deals ten");
    let push = s.game.ent(pig).expect("the pig").vel - was;
    assert!(push.x > 0.5, "away from the body and not {push:?}");

    // A sitting dragon still throws but no longer hurts.
    let hen = s
        .game
        .summon("minecraft:chicken", [5.5, f64::from(y), -3.5])
        .expect("the chicken");
    let e = s.game.entities.get_mut(id).expect("the dragon");
    e.set_phase(Phase::Scanning);
    let mut t = nothing();
    t.wings[1] = s.game.ent(hen).expect("the chicken").bbox();
    s.game.dragon_touches(id, &t);
    assert_eq!(health(&mut s, hen), 4.0);
    let _ = pid;
}

#[test]
fn a_dragon_flies_through_soft_blocks() {
    let (mut s, _, y) = world("dragon-walls");
    let id = dragon(&mut s, [8.5, f64::from(y) + 60.0, 8.5]);
    let spot = [4, y + 5, 4];
    let wall = Aabb::of_entity(Vec3::new(4.5, f64::from(y) + 5.1, 4.5), 0.5, 0.5);
    let mut t = nothing();
    t.walls[0] = wall;
    let walled = |s: &TestServer| {
        let e = s.game.ent(id).expect("the dragon");
        e.dragon().expect("its state").in_wall
    };
    set(&mut s, spot, "dirt");
    s.game.dragon_touches(id, &t);
    assert_eq!(block(&mut s, spot), "minecraft:air");
    assert!(!walled(&s), "dirt does not slow it down");
    assert!(of_kind(&mut s, "minecraft:item").is_empty(), "no drops");

    set(&mut s, spot, "obsidian");
    s.game.dragon_touches(id, &t);
    assert_eq!(block(&mut s, spot), "minecraft:obsidian");
    assert!(walled(&s), "obsidian does");

    // Plugins may keep the blocks.
    set(&mut s, spot, "dirt");
    game_events::answer(ev::EXPLODE, |_| vec![ev::CANCELLED]);
    s.game.dragon_touches(id, &t);
    assert_eq!(block(&mut s, spot), "minecraft:dirt");
    game_events::forget();

    // They may also let them drop.
    game_events::answer(ev::EXPLODE, move |_| {
        let mut w = magnetite_jvm::wire::WireWriter::new();
        w.double(1.0).int(1);
        for c in spot {
            w.int(c);
        }
        let mut out = vec![0];
        out.extend(w.finish());
        out
    });
    s.game.dragon_touches(id, &t);
    game_events::forget();
    assert_eq!(block(&mut s, spot), "minecraft:air");
    assert_eq!(of_kind(&mut s, "minecraft:item").len(), 1);
}

#[test]
fn plugins_read_the_parts_and_move_the_podium() {
    use crate::host_species::{Val, apply, read};
    let (mut s, _, y) = world("dragon-species");
    let at = [8.5, f64::from(y) + 60.0, 8.5];
    let id = s.game.summon("minecraft:ender_dragon", at).expect("dragon");
    let get = |s: &mut TestServer, key: &str| {
        // Safe because the test runs alone with no stage running.
        let e = unsafe { s.game.entities.get_shared(id) }.expect("the dragon");
        assert_eq!((e.yaw, e.head_yaw), (0.0, 0.0));
        read(&s.game, e, key)
    };
    s.tick();
    assert_eq!(get(&mut s, "phase"), Some(Val::Long(Phase::Hover as i64)));
    assert_eq!(get(&mut s, "podium"), Some(Val::Text("0,0,0".into())));
    assert_eq!(get(&mut s, "death_ticks"), Some(Val::Long(0)));
    let Some(Val::Text(parts)) = get(&mut s, "parts") else {
        panic!("no parts");
    };
    let parts: Vec<_> = parts.split(';').map(|p| p.split(',').count()).collect();
    assert_eq!(parts, [3; PARTS]);
    assert!(apply(&mut s.game, id, "phase", &Val::Long(0)).is_some());
    assert_eq!(get(&mut s, "phase"), Some(Val::Long(Phase::Hold as i64)));
    let podium = Val::Text("3,70,4".into());
    assert!(apply(&mut s.game, id, "podium", &podium).is_some());
    assert_eq!(get(&mut s, "podium"), Some(podium));
    // The id of a part leads to the dragon.
    let host = &s.game.host;
    assert_eq!(host.dragon_of(id), None);
    assert_eq!(host.dragon_of(id + 1), Some(id));
    assert_eq!(host.dragon_of(id + PARTS as i32), Some(id));
    assert_eq!(host.dragon_of(id + PARTS as i32 + 1), None);
}

#[test]
fn a_blast_hurts_the_parts_it_reaches() {
    let (mut s, _, y) = world("dragon-blast");
    let id = dragon(&mut s, [8.5, f64::from(y) + 60.0, 8.5]);
    let body = s.game.dragons.near(id + 3).expect("the body").pos;
    s.game.explode(magnetite_entity::Explosion {
        pos: body + Vec3::new(0.0, 1.0, 0.0),
        power: 4.0,
        fire: false,
        breaks_blocks: true,
        source: None,
        direct: None,
        by_player: true,
        damage_kind: DamageSource::kind_of("minecraft:explosion"),
        interaction: magnetite_entity::ExplosionInteraction::Block,
        block: None,
    });
    assert!(health(&mut s, id) < FULL);
}
