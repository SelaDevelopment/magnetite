// In process checks of fireball redirects, wither skull hits, small fireball fires and shots.

use super::{SkullHit, wither_seconds};
use crate::game::test_server::TestServer;
use magnetite_command::rules::Value;
use magnetite_command::rules::id::MOB_GRIEFING;
use magnetite_entity::{GameOp, Pickup, ThingKind, Vec3, entity_rng, mth, spawned};
use magnetite_world::ChunkPos;

fn world(name: &str) -> TestServer {
    let mut s = TestServer::new(&format!("fireballs-{name}"));
    for x in -1..=1 {
        for z in -1..=1 {
            s.game.ensure_chunk(ChunkPos::new(x, z));
        }
    }
    s
}

fn health(s: &mut TestServer, id: i32) -> f32 {
    s.game
        .entities
        .get(id)
        .and_then(|e| e.mob().map(|m| m.health))
        .expect("mob health")
}

// Amplifier and ticks of wither on a mob.
fn wither(s: &mut TestServer, id: i32) -> Option<(i32, i32)> {
    let w = magnetite_data::registries::MOB_EFFECT.id("wither")? as i32;
    s.game
        .entities
        .get(id)?
        .mob_effects
        .iter()
        .find(|e| e.effect == w)
        .map(|e| (e.amplifier, e.duration))
}

fn ghast_ball(s: &mut TestServer, name: &str, owner: Option<i32>, at: Vec3) -> i32 {
    let e = magnetite_entity::new_fireball(
        0,
        name,
        at,
        Vec3::new(-1.0, 0.0, 0.0),
        owner,
        false,
        entity_rng(),
    );
    s.game.add_entity(spawned(e))
}

#[test]
fn a_hit_projectile_turns_along_its_shooters_view() {
    let mut s = world("redirect");
    let y = s.game.spawn[1];
    let ghast = s
        .game
        .summon("minecraft:ghast", [9.5, y + 6.0, 0.5])
        .expect("ghast");
    let shooter = s
        .game
        .summon("minecraft:skeleton", [-6.5, y, 0.5])
        .expect("skeleton");
    let ball = ghast_ball(
        &mut s,
        "minecraft:fireball",
        Some(ghast),
        Vec3::new(2.5, y + 2.0, 0.5),
    );
    let (yaw, pitch) = (-120.0, -20.0);
    if let Some(e) = s.game.entities.get_mut(shooter) {
        e.yaw = yaw;
        e.pitch = pitch;
    }
    s.game.game_op(GameOp::Redirect {
        target: ball,
        owner: Some(shooter),
        owner_uuid: None,
        by_player: false,
    });
    let f = s.game.entities.get(ball).expect("fireball");
    assert_eq!(
        f.vel,
        mth::view_vector(yaw, pitch),
        "along the shooter's view"
    );
    assert_eq!(f.thing().and_then(|t| t.owner), Some(shooter));
    assert_eq!(f.fireball_accel(), Some(0.1));

    // A shot from nobody keeps the course and frees the fireball of its owner.
    let lone = ghast_ball(
        &mut s,
        "minecraft:fireball",
        Some(ghast),
        Vec3::new(4.5, y + 2.0, 0.5),
    );
    let before = s.game.entities.get(lone).map(|e| e.vel);
    s.game.game_op(GameOp::Redirect {
        target: lone,
        owner: None,
        owner_uuid: None,
        by_player: false,
    });
    let f = s.game.entities.get(lone).expect("fireball");
    assert_eq!(Some(f.vel), before);
    assert_eq!(f.thing().and_then(|t| t.owner), None);

    // A blaze fireball is not turned.
    let small = ghast_ball(
        &mut s,
        "minecraft:small_fireball",
        Some(ghast),
        Vec3::new(6.5, y + 2.0, 0.5),
    );
    s.game.game_op(GameOp::Redirect {
        target: small,
        owner: Some(shooter),
        owner_uuid: None,
        by_player: false,
    });
    let f = s.game.entities.get(small).expect("small fireball");
    assert_eq!(f.thing().and_then(|t| t.owner), Some(ghast));
}

#[test]
fn a_wither_skull_withers_by_difficulty_and_heals_on_a_kill() {
    assert_eq!(
        [0, 1, 2, 3].map(wither_seconds),
        [0, 0, 10, 40],
        "peaceful, easy, normal, hard"
    );
    let mut s = world("skull");
    let y = s.game.spawn[1];
    let owner = s
        .game
        .summon("minecraft:zombie", [-8.5, y, 0.5])
        .expect("zombie");
    if let Some(e) = s.game.entities.get_mut(owner) {
        e.set_health(10.0);
    }
    let cow = s.game.summon("minecraft:cow", [2.5, y, 2.5]).expect("cow");
    let hit = |target: i32, owner: Option<i32>| SkullHit {
        target,
        skull: 999,
        owner,
        by_player: false,
        pos: Vec3::new(0.5, y + 1.0, 0.5),
    };
    s.game.skull_hit(hit(cow, Some(owner)), 2);
    assert_eq!(health(&mut s, cow), 2.0, "eight damage");
    assert_eq!(
        wither(&mut s, cow),
        Some((1, 200)),
        "ten seconds of wither two"
    );
    assert_eq!(health(&mut s, owner), 10.0, "no heal while the cow lives");

    let chicken = s
        .game
        .summon("minecraft:chicken", [-2.5, y, 4.5])
        .expect("chicken");
    s.game.skull_hit(hit(chicken, Some(owner)), 3);
    assert!(
        !s.game.entities.get(chicken).is_some_and(|e| e.is_alive()),
        "the chicken dies"
    );
    assert_eq!(health(&mut s, owner), 15.0, "a kill heals the owner");

    let hard = s.game.summon("minecraft:cow", [5.5, y, -4.5]).expect("cow");
    s.game.skull_hit(hit(hard, Some(owner)), 3);
    assert_eq!(wither(&mut s, hard), Some((1, 800)));

    // Easy gives no wither, an ownerless skull hits for five magic.
    let easy = s
        .game
        .summon("minecraft:cow", [-5.5, y, -4.5])
        .expect("cow");
    s.game.skull_hit(hit(easy, None), 1);
    assert_eq!(health(&mut s, easy), 5.0);
    assert_eq!(wither(&mut s, easy), None);

    // The wither's own kin shrug off the effect.
    let skeleton = s
        .game
        .summon("minecraft:wither_skeleton", [6.5, y, 6.5])
        .expect("wither skeleton");
    s.game.skull_hit(hit(skeleton, Some(owner)), 3);
    assert_eq!(wither(&mut s, skeleton), None);

    // A hit that does not land neither withers nor heals.
    if let Some(e) = s.game.entities.get_mut(owner) {
        e.set_health(10.0);
    }
    s.game.skull_hit(hit(cow, Some(owner)), 3);
    assert_eq!(health(&mut s, cow), 2.0, "the cow is still invulnerable");
    assert_eq!(wither(&mut s, cow), Some((1, 200)), "no new wither");
}

#[test]
fn a_small_fireball_kindles_only_an_empty_block() {
    let mut s = world("kindle");
    let y = s.game.spawn[1].floor() as i32;
    let air = [3, y, 3];
    s.game.kindle(air, None);
    assert_eq!(
        magnetite_block::state::name(s.game.bs(air)),
        "minecraft:fire"
    );
    let stone = magnetite_block::state::default_of("minecraft:stone");
    let full = [5, y, 5];
    s.game
        .with_level(|l| magnetite_block::set_block(l, full, stone, magnetite_block::flags::ALL));
    s.game.kindle(full, None);
    assert_eq!(s.game.bs(full), stone);
    let soul = magnetite_block::state::default_of("minecraft:soul_sand");
    s.game.with_level(|l| {
        magnetite_block::set_block(l, [7, y, 7], soul, magnetite_block::flags::ALL)
    });
    s.game.kindle([7, y + 1, 7], None);
    assert_eq!(
        magnetite_block::state::name(s.game.bs([7, y + 1, 7])),
        "minecraft:soul_fire"
    );
}

// Places tnt and shoots it with a burning or cold arrow, returns the owner uuid of the primed tnt.
fn shoot_tnt(
    s: &mut TestServer,
    at: [i32; 3],
    owner: Option<i32>,
    flame: bool,
) -> Option<Option<uuid::Uuid>> {
    let tnt = magnetite_block::state::default_of("minecraft:tnt");
    s.game
        .with_level(|l| magnetite_block::set_block(l, at, tnt, magnetite_block::flags::ALL));
    let mut a = magnetite_entity::shoot_arrow(
        0,
        "minecraft:arrow",
        Vec3::new(at[0] as f64 - 2.0, at[1] as f64 + 0.5, at[2] as f64 + 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        2.0,
        0.0,
        owner,
        false,
        Pickup::Yes,
        false,
        entity_rng(),
    );
    if let Some(ThingKind::Arrow { flame: f, .. }) = a.thing_mut().map(|t| &mut t.kind) {
        *f = flame;
    }
    let arrow = s.game.add_entity(spawned(a));
    let before = s.game.entities.ids();
    let hit = Vec3::new(at[0] as f64, at[1] as f64 + 0.5, at[2] as f64 + 0.5);
    s.game.projectile_block_hit(
        hit,
        (Vec3::new(1.0, 0.0, 0.0), 1.0),
        "minecraft:arrow",
        owner,
        arrow,
    );
    let primed = s.game.entities.ids().into_iter().find(|id| {
        !before.contains(id)
            && s.game
                .entities
                .get(*id)
                .is_some_and(|e| e.kind.name == "minecraft:tnt")
    })?;
    assert_eq!(
        magnetite_block::state::name(s.game.bs(at)),
        "minecraft:air",
        "the block goes when it primes"
    );
    s.game
        .entities
        .get(primed)
        .map(|e| e.thing().and_then(|t| t.owner_uuid))
}

#[test]
fn a_burning_arrow_gives_the_tnt_to_its_shooter() {
    let mut s = world("tnt");
    let fy = s.game.spawn[1];
    let y = fy.floor() as i32;
    let zombie = s
        .game
        .summon("minecraft:zombie", [-9.5, fy, -9.5])
        .expect("zombie");
    let uuid = s.game.entities.get(zombie).map(|e| e.uuid);
    assert_eq!(
        shoot_tnt(&mut s, [4, y, 4], Some(zombie), true),
        Some(uuid),
        "the shooter owns the primed tnt"
    );
    assert_eq!(shoot_tnt(&mut s, [4, y, -4], None, true), Some(None));
    assert_eq!(
        shoot_tnt(&mut s, [-4, y, 4], Some(zombie), false),
        None,
        "a cold arrow does nothing"
    );
    s.game.world.cmd.rules.set(MOB_GRIEFING, Value::Bool(false));
    assert_eq!(
        shoot_tnt(&mut s, [-4, y, -4], Some(zombie), true),
        None,
        "a mob's arrow needs mob griefing"
    );
    assert_eq!(
        shoot_tnt(&mut s, [8, y, 8], None, true),
        Some(None),
        "an ownerless one does not"
    );
}

#[test]
fn a_ghast_fireball_primes_tnt_for_the_ghast() {
    let mut s = world("ghast-tnt");
    let fy = s.game.spawn[1];
    let y = fy.floor() as i32;
    let ghast = s
        .game
        .summon("minecraft:ghast", [-9.5, fy + 8.0, -9.5])
        .expect("ghast");
    let at = [4, y, 4];
    let tnt = magnetite_block::state::default_of("minecraft:tnt");
    s.game
        .with_level(|l| magnetite_block::set_block(l, at, tnt, magnetite_block::flags::ALL));
    let ball = ghast_ball(
        &mut s,
        "minecraft:fireball",
        Some(ghast),
        Vec3::new(6.0, y as f64 + 0.5, 4.5),
    );
    let skull = ghast_ball(
        &mut s,
        "minecraft:wither_skull",
        Some(ghast),
        Vec3::new(6.0, y as f64 + 0.5, 4.5),
    );
    let hit = Vec3::new(5.0, y as f64 + 0.5, 4.5);
    let dir = Vec3::new(-1.0, 0.0, 0.0);
    s.game.projectile_block_hit(
        hit,
        (dir, 1.0),
        "minecraft:wither_skull",
        Some(ghast),
        skull,
    );
    assert_eq!(
        magnetite_block::state::name(s.game.bs(at)),
        "minecraft:tnt",
        "a wither skull never burns"
    );
    s.game
        .projectile_block_hit(hit, (dir, 1.0), "minecraft:fireball", Some(ghast), ball);
    assert_eq!(magnetite_block::state::name(s.game.bs(at)), "minecraft:air");
    let uuid = s.game.entities.get(ghast).map(|e| e.uuid);
    let owner = s.game.entities.ids().into_iter().find_map(|id| {
        let e = s.game.entities.get(id)?;
        (e.kind.name == "minecraft:tnt").then(|| e.thing().and_then(|t| t.owner_uuid))
    });
    assert_eq!(owner, Some(uuid));
}

#[test]
fn a_wither_skull_withers_a_player_only_when_the_hit_lands() {
    let mut s = world("skull-player");
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let owner = s
        .game
        .summon("minecraft:zombie", [-8.5, y, 0.5])
        .expect("zombie");
    let hit = SkullHit {
        target: pid,
        skull: 999,
        owner: Some(owner),
        by_player: false,
        pos: Vec3::new(0.5, y + 1.0, 0.5),
    };
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.game_mode = magnetite_command::GameMode::Creative;
    }
    s.game.skull_hit(hit, 2);
    let withered = |s: &mut TestServer| {
        s.game
            .entities
            .get(pid)
            .is_some_and(|e| crate::survival::effects::has_effect(e, "wither"))
    };
    assert!(!withered(&mut s), "a creative player takes no hit");
    if let Some(p) = s.game.entities.get_mut(pid).and_then(|e| e.player_mut()) {
        p.game_mode = magnetite_command::GameMode::Survival;
    }
    s.game.skull_hit(hit, 2);
    assert!(withered(&mut s), "a survival player withers");
}
