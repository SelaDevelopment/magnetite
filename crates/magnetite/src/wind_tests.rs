// Game side checks of wind charges turned by a hit and breezes shrugging off breeze damage.

use super::{breeze_immune, player_hit};
use crate::game::test_server::TestServer;
use magnetite_entity::{DamageSource, Effect, Missile, Vec3, mth};
use magnetite_world::ChunkPos;

fn world(name: &str) -> TestServer {
    let mut s = TestServer::new(&format!("wind-{name}"));
    for x in -1..=1 {
        for z in -1..=1 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s
}

#[test]
fn a_breeze_takes_no_damage_a_breeze_caused() {
    let mut s = world("breeze");
    let y = s.game.spawn[1];
    let a = s
        .game
        .summon("minecraft:breeze", [2.5, y, 2.5])
        .expect("breeze");
    let b = s
        .game
        .summon("minecraft:breeze", [6.5, y, 2.5])
        .expect("breeze");
    let z = s
        .game
        .summon("minecraft:zombie", [9.5, y, 2.5])
        .expect("zombie");
    let hp = |s: &mut TestServer, id: i32| {
        s.game
            .entities
            .get_mut(id)
            .and_then(|e| e.mob().map(|m| m.health))
    };
    let full = hp(&mut s, a).expect("health");
    let from = |owner: i32| {
        DamageSource::projectile("minecraft:wind_charge", Some(owner), false, Vec3::ZERO)
    };
    assert!(breeze_immune(&s.game, a, &from(b)));
    s.game.hurt_entity(a, from(b), 1.0);
    assert_eq!(
        hp(&mut s, a),
        Some(full),
        "another breeze's charge does nothing"
    );
    assert!(!breeze_immune(&s.game, z, &from(b)), "other mobs feel it");
    s.game.hurt_entity(a, from(z), 1.0);
    assert_eq!(
        hp(&mut s, a),
        Some(full - 1.0),
        "a zombie's hit still hurts"
    );
}

#[test]
fn a_player_hit_turns_a_wind_charge_and_takes_it_over() {
    let mut s = world("deflect");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let wid = s
        .game
        .summon("minecraft:wind_charge", [1.5, y + 1.5, 0.5])
        .expect("wind charge");
    // Safe because the player and the wind charge are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let w = unsafe { s.game.entities.get_unchecked(wid) }.expect("wind charge");
    p.yaw = 90.0;
    p.pitch = 0.0;
    let mut fx = Vec::new();
    if let Some(Missile::Wind(d)) = w.missile_mut() {
        d.no_deflect = 2;
    }
    assert!(
        player_hit(p, w, false, &mut fx),
        "a fresh charge still takes the hit"
    );
    assert_ne!(
        w.thing().and_then(|t| t.owner),
        Some(pid),
        "but does not turn"
    );
    if let Some(Missile::Wind(d)) = w.missile_mut() {
        d.no_deflect = 0;
    }
    fx.clear();
    assert!(player_hit(p, w, false, &mut fx));
    assert_eq!(w.vel, mth::view_vector(90.0, 0.0));
    assert_eq!(w.thing().and_then(|t| t.owner), Some(pid));
    assert!(
        fx.iter().any(|f| matches!(f, Effect::Sound { .. })),
        "the no damage sound"
    );
    let zid = s
        .game
        .summon("minecraft:zombie", [3.5, y, 0.5])
        .expect("zombie");
    // Safe because the player and the zombie are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let z = unsafe { s.game.entities.get_unchecked(zid) }.expect("zombie");
    assert!(
        !player_hit(p, z, false, &mut fx),
        "other targets take a normal hit"
    );
}

#[test]
fn a_player_hit_sends_a_ghast_fireball_back_but_not_a_blaze_one() {
    let mut s = world("fireball");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let ghast = s
        .game
        .summon("minecraft:ghast", [9.5, y + 4.0, 0.5])
        .expect("ghast");
    let ball = |s: &mut TestServer, name: &str| {
        let e = magnetite_entity::new_fireball(
            0,
            name,
            Vec3::new(1.5, y + 1.5, 0.5),
            Vec3::new(-1.0, 0.0, 0.0),
            Some(ghast),
            false,
            magnetite_entity::entity_rng(),
        );
        s.game.add_entity(magnetite_entity::spawned(e))
    };
    let fid = ball(&mut s, "minecraft:fireball");
    let sid = ball(&mut s, "minecraft:small_fireball");
    // Safe because the player and the fireballs are different entities and nothing else runs.
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let f = unsafe { s.game.entities.get_unchecked(fid) }.expect("fireball");
    p.yaw = 90.0;
    p.pitch = 0.0;
    let mut fx = Vec::new();
    assert!(player_hit(p, f, true, &mut fx));
    assert_eq!(
        f.vel,
        mth::view_vector(90.0, 0.0),
        "back where the player looks"
    );
    assert_eq!(f.thing().and_then(|t| t.owner), Some(pid));
    assert_eq!(f.fireball_accel(), Some(0.1));
    assert!(fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
    let small = unsafe { s.game.entities.get_unchecked(sid) }.expect("small fireball");
    assert!(
        !player_hit(p, small, false, &mut fx),
        "only redirectable projectiles turn"
    );
    assert_eq!(small.thing().and_then(|t| t.owner), Some(ghast));
}
