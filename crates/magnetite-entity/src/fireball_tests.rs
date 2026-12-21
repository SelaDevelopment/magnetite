// Unit tests of the fireball flight.

use super::START_ACCEL;
use crate::entity::{Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::missile::{Missile, new_wind_charge};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::thing::{Pickup, ThingKind, Throwable, new_fireball, shoot_arrow, throw_item};
use magnetite_data::entities;
use magnetite_protocol::types::{MetaValue, ParticleOptions};

struct World {
    blocks: TestWorld,
    near: Vec<NearEntity>,
    griefing: bool,
    loaded: bool,
    rain: bool,
    // Armor stands do not fall.
    floating: bool,
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.near.iter().find(|n| n.id == id).map(|n| NearPlayer {
            id,
            pos: n.pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        self.near.iter().find(|n| n.id == id).map(|n| n.kind)
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().copied());
    }
    fn mob_griefing(&self) -> bool {
        self.griefing
    }
    fn has_chunk_at(&self, _: i32, _: i32) -> bool {
        self.loaded
    }
    fn rain_at(&self, _: i32, _: i32, _: i32) -> bool {
        self.rain
    }
    fn floating_stand(&self, _: i32) -> bool {
        self.floating
    }
}

fn world(blocks: TestWorld, near: Vec<NearEntity>) -> World {
    World {
        blocks,
        near,
        griefing: true,
        loaded: true,
        rain: false,
        floating: false,
    }
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    NearEntity {
        id,
        kind: entities::by_name(name).unwrap().id,
        size: crate::Size::of_id(entities::by_name(name).unwrap().id),
        pos,
        alive: true,
        attackable: true,
        is_player: name == "minecraft:player",
        love: false,
        adult: true,
    }
}

fn ball_at(name: &str, owner: Option<i32>, pos: Vec3, dir: Vec3) -> Entity<()> {
    spawned(new_fireball(1, name, pos, dir, owner, false, Rng::new(3)))
}

fn ball(name: &str, owner: Option<i32>) -> Entity<()> {
    ball_at(
        name,
        owner,
        Vec3::new(0.5, 10.5, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
    )
}

fn empty() -> World {
    world(TestWorld::default(), Vec::new())
}

// Ticks until the fireball is gone or turned.
fn fly(e: &mut Entity<()>, w: &World, fx: &mut Vec<Effect>, most: i32) {
    for _ in 0..most {
        e.tick_thing(w, fx);
        if e.removed || e.vel.x < 0.0 {
            return;
        }
    }
}

fn redirects(fx: &[Effect]) -> Vec<(i32, Option<i32>, bool)> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Redirect {
                target,
                owner,
                by_player,
                ..
            }) => Some((*target, *owner, *by_player)),
            _ => None,
        })
        .collect()
}

fn kindled(fx: &[Effect]) -> Vec<[i32; 3]> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Game(GameOp::Kindle { pos, .. }) => Some(*pos),
            _ => None,
        })
        .collect()
}

#[test]
fn a_fireball_speeds_up_with_drag_before_it_moves() {
    let w = empty();
    let mut e = ball("minecraft:fireball", None);
    let mut fx = Vec::new();
    let (mut x, mut v) = (0.5f64, 0.1f64);
    for t in 0..8 {
        v = (v + START_ACCEL) * f64::from(0.95f32);
        x += v;
        e.tick_thing(&w, &mut fx);
        assert!((e.vel.x - v).abs() < 1.0e-12, "tick {t}");
        assert!((e.pos.x - x).abs() < 1.0e-12, "tick {t}");
    }
    // The speed settles where the push and the drag even out.
    for _ in 0..400 {
        e.tick_thing(&w, &mut fx);
    }
    let top = START_ACCEL * 0.95 / (1.0 - 0.95);
    assert!((e.vel.length() - top).abs() < 1.0e-3, "{:?}", e.vel);
}

#[test]
fn a_fireball_flies_on_until_its_chunk_is_gone() {
    let mut w = empty();
    let mut e = ball_at(
        "minecraft:fireball",
        Some(4),
        Vec3::new(0.5, 10.5, 0.5),
        Vec3::new(0.0, 1.0, 0.0),
    );
    let mut fx = Vec::new();
    for _ in 0..700 {
        e.tick_thing(&w, &mut fx);
    }
    assert!(!e.removed, "no lifetime cap");
    assert!(e.pos.y > 1000.0, "{:?}", e.pos);
    w.loaded = false;
    e.tick_thing(&w, &mut fx);
    assert!(e.removed, "it goes once its chunk is not loaded");
    assert!(!fx.iter().any(|f| matches!(f, Effect::Explode(_))));
}

#[test]
fn water_and_a_dangerous_skull_drag_harder() {
    let mut tw = TestWorld::default();
    let water = magnetite_data::blocks::default_state("water").unwrap();
    for x in -2..40 {
        for y in 9..13 {
            tw.blocks.insert([x, y, 0], water);
        }
    }
    let w = world(tw, Vec::new());
    let mut e = ball("minecraft:small_fireball", None);
    let mut fx = Vec::new();
    // The first tick does not know about the water yet.
    e.tick_thing(&w, &mut fx);
    let v = e.vel.x;
    e.tick_thing(&w, &mut fx);
    assert!((e.vel.x - (v + START_ACCEL) * f64::from(0.8f32)).abs() < 1.0e-12);

    let dry = empty();
    let mut skull = ball("minecraft:wither_skull", None);
    skull.meta.set(
        magnetite_data::entity_data::wither_skull::DATA_DANGEROUS.index,
        MetaValue::Boolean(true),
    );
    skull.tick_thing(&dry, &mut fx);
    assert!((skull.vel.x - (0.1 + START_ACCEL) * f64::from(0.73f32)).abs() < 1.0e-12);
}

#[test]
fn a_hit_turns_only_the_ghast_fireball_and_restores_its_push() {
    let look = mth::view_vector(90.0, 0.0);
    let mut e = ball("minecraft:fireball", Some(4));
    if let Some(ThingKind::Fireball { accel, .. }) = e.thing_mut().map(|t| &mut t.kind) {
        *accel = 0.025;
    }
    assert!(e.deflect_fireball(9, true, look));
    assert_eq!(e.vel, look, "it flies where the hitter looks");
    assert_eq!(e.thing().and_then(|t| t.owner), Some(9));
    assert!(e.thing().is_some_and(|t| t.owner_is_player));
    assert_eq!(e.fireball_accel(), Some(START_ACCEL));
    assert!(e.sync_velocity);
    for name in [
        "minecraft:small_fireball",
        "minecraft:dragon_fireball",
        "minecraft:wither_skull",
    ] {
        let mut other = ball(name, Some(4));
        assert!(!other.deflect_fireball(9, true, look), "{name}");
        assert_eq!(other.thing().and_then(|t| t.owner), Some(4));
    }
}

#[test]
fn a_redirect_without_a_look_keeps_the_flight_and_takes_the_owner() {
    let mut e = ball("minecraft:fireball", Some(4));
    if let Some(ThingKind::Fireball { accel, .. }) = e.thing_mut().map(|t| &mut t.kind) {
        *accel = 0.05;
    }
    let before = e.vel;
    let u = uuid::Uuid::from_u128(77);
    assert!(e.redirect_projectile(None, Some(u), false, None));
    assert_eq!(e.vel, before, "an owner that is not here gives no look");
    assert_eq!(e.thing().and_then(|t| t.owner), None);
    assert_eq!(e.thing().and_then(|t| t.owner_uuid), Some(u));
    assert_eq!(e.fireball_accel(), Some(START_ACCEL));

    let mut small = ball("minecraft:small_fireball", Some(4));
    assert!(!small.redirect_projectile(Some(9), None, true, Some(Vec3::new(0.0, 0.0, 1.0))));

    // A fresh player wind charge waits.
    let look = Vec3::new(0.0, 0.0, 1.0);
    let mut wind: Entity<()> = spawned(new_wind_charge(
        2,
        Vec3::new(0.5, 10.5, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        Some(4),
        true,
        false,
        Rng::new(2),
    ));
    assert!(!wind.redirect_projectile(Some(9), None, true, Some(look)));
    if let Some(Missile::Wind(d)) = wind.missile_mut() {
        d.no_deflect = 0;
    }
    assert!(wind.redirect_projectile(Some(9), None, true, Some(look)));
    assert_eq!(wind.vel, look);
    assert!(matches!(wind.missile(), Some(Missile::Wind(d)) if d.accel == START_ACCEL));
    assert_eq!(wind.thing().and_then(|t| t.owner), Some(9));
}

#[test]
fn a_breeze_sends_each_fireball_back_once_at_half_push() {
    for name in [
        "minecraft:fireball",
        "minecraft:small_fireball",
        "minecraft:dragon_fireball",
        "minecraft:wither_skull",
    ] {
        let mut w = world(
            TestWorld::default(),
            vec![near("minecraft:breeze", 7, Vec3::new(1.5, 10.0, 0.5))],
        );
        let mut e = ball(name, None);
        let mut fx = Vec::new();
        fly(&mut e, &w, &mut fx, 10);
        assert!(e.vel.x < 0.0, "{name} turned back");
        assert_eq!(e.fireball_accel(), Some(START_ACCEL / 2.0), "{name}");
        assert!(!e.removed, "{name} does not land on the breeze");
        assert!(fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
        // The same breeze stands in the way again and lets it through.
        w.near[0].pos = Vec3::new(e.pos.x - 1.5, 10.0, 0.5);
        for _ in 0..6 {
            let before = e.vel;
            e.tick_thing(&w, &mut fx);
            assert!(!e.removed, "{name} passes the same breeze");
            let push = (before + before.normalize() * (START_ACCEL / 2.0)) * f64::from(0.95f32);
            assert!((e.vel - push).length() < 1.0e-12, "{name} keeps flying");
        }
        assert!(
            !fx.iter()
                .any(|f| matches!(f, Effect::Explode(_) | Effect::Hurt { .. })),
            "{name} hurt nothing"
        );
    }
}

#[test]
fn fireballs_hurt_and_burst_like_their_kind() {
    let cow = Vec3::new(2.5, 10.0, 0.5);
    let w = world(TestWorld::default(), vec![near("minecraft:cow", 7, cow)]);
    let kind = |fx: &[Effect]| {
        fx.iter().find_map(|f| match f {
            Effect::Hurt { src, amount, .. } => Some((src.kind, src.attacker, *amount)),
            _ => None,
        })
    };
    let dt = crate::entity::DamageSource::kind_of;

    let mut fx = Vec::new();
    let mut small = ball("minecraft:small_fireball", None);
    fly(&mut small, &w, &mut fx, 20);
    assert!(small.removed);
    assert!(fx.iter().any(|f| matches!(
        f,
        Effect::Hurt { target: 7, src, .. } if src.note.kindles == Some(5.0)
    )));
    assert_eq!(
        kind(&fx),
        Some((dt("minecraft:unattributed_fireball"), None, 5.0))
    );
    assert!(!fx.iter().any(|f| matches!(f, Effect::Explode(_))));

    let mut fx = Vec::new();
    let mut large = ball("minecraft:fireball", Some(30));
    fly(&mut large, &w, &mut fx, 20);
    assert_eq!(kind(&fx), Some((dt("minecraft:fireball"), Some(30), 6.0)));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Explode(e) if e.fire && e.power == 1.0))
    );

    // A skull leaves the damage to the game.
    let mut fx = Vec::new();
    let mut skull = ball("minecraft:wither_skull", Some(30));
    fly(&mut skull, &w, &mut fx, 20);
    assert_eq!(kind(&fx), None);
    assert!(fx.iter().any(|f| matches!(
        f,
        Effect::Game(GameOp::SkullHit {
            target: 7,
            owner: Some(30),
            skull: 1,
            ..
        })
    )));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Explode(e) if !e.fire))
    );
}

#[test]
fn a_dragon_fireball_leaves_a_breath_cloud_but_passes_its_owner() {
    // The fireball runs into its owner and flies on past the owner grace.
    let w = world(
        TestWorld::default(),
        vec![near("minecraft:cow", 9, Vec3::new(4.0, 10.0, 0.5))],
    );
    let mut fx = Vec::new();
    let mut e = ball("minecraft:dragon_fireball", Some(9));
    fly(&mut e, &w, &mut fx, 12);
    assert!(!e.removed, "it flies through its own owner");
    assert!(e.pos.x > 4.5);
    assert!(fx.iter().any(|f| matches!(f, Effect::GameEvent(_))));

    let cow = Vec3::new(2.5, 10.0, 0.5);
    let w = world(TestWorld::default(), vec![near("minecraft:cow", 7, cow)]);
    let mut fx = Vec::new();
    let mut e = ball("minecraft:dragon_fireball", None);
    fly(&mut e, &w, &mut fx, 20);
    assert!(e.removed);
    assert!(
        !fx.iter()
            .any(|f| matches!(f, Effect::Hurt { .. } | Effect::Explode(_)))
    );
    assert!(fx.iter().any(|f| matches!(
        f,
        Effect::Game(GameOp::LevelEvent {
            event: 2006,
            data: 1,
            ..
        })
    )));
    let cloud = fx
        .iter()
        .find_map(|f| match f {
            Effect::Spawn(s) if s.kind.name == "minecraft:area_effect_cloud" => Some(s),
            _ => None,
        })
        .expect("a breath cloud");
    assert_eq!(cloud.pos, cow, "it settles on the cow");
    let particle = cloud
        .meta
        .get(magnetite_data::entity_data::area_effect_cloud::DATA_PARTICLE.index);
    assert!(matches!(
        particle,
        Some(MetaValue::Particle(p)) if p.options == ParticleOptions::Power(1.0)
    ));
}

#[test]
fn the_push_of_a_fireball_is_saved() {
    let w = world(
        TestWorld::default(),
        vec![near("minecraft:breeze", 7, Vec3::new(1.5, 10.0, 0.5))],
    );
    let mut e = ball("minecraft:fireball", Some(4));
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 10);
    assert_eq!(e.fireball_accel(), Some(START_ACCEL / 2.0));
    let tag = crate::nbt::entity_to_nbt(&e).unwrap();
    assert_eq!(
        tag.get("acceleration_power"),
        Some(&magnetite_nbt::Tag::Double(START_ACCEL / 2.0))
    );
    let back = crate::nbt::entity_from_tag(&tag, 2).unwrap();
    assert_eq!(back.fireball_accel(), Some(START_ACCEL / 2.0));
    assert_eq!(back.vel, e.vel, "the motion comes back as it was");
}

#[test]
fn an_arrow_turns_a_ghast_fireball_and_bounces_off() {
    let target = near("minecraft:fireball", 20, Vec3::new(5.5, 10.0, 0.5));
    let w = world(TestWorld::default(), vec![target]);
    let mut a: Entity<()> = spawned(shoot_arrow(
        2,
        "minecraft:arrow",
        Vec3::new(0.5, 10.4, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        3.0,
        0.0,
        Some(9),
        true,
        Pickup::Yes,
        false,
        Rng::new(1),
    ));
    let mut fx = Vec::new();
    for _ in 0..4 {
        a.tick_thing(&w, &mut fx);
        if !redirects(&fx).is_empty() {
            break;
        }
    }
    assert_eq!(redirects(&fx), vec![(20, Some(9), true)]);
    assert!(!a.removed, "the arrow survives the bounce");
    assert!(a.vel.x < 0.0 && a.vel.x > -0.4, "back slowly {:?}", a.vel);
    assert!(
        !fx.iter()
            .any(|f| matches!(f, Effect::Hurt { .. } | Effect::ArrowHit { .. })),
        "a fireball takes no damage"
    );

    // A burning arrow does not light it either.
    let mut flame: Entity<()> = spawned(shoot_arrow(
        3,
        "minecraft:arrow",
        Vec3::new(0.5, 10.4, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        3.0,
        0.0,
        None,
        false,
        Pickup::Yes,
        false,
        Rng::new(1),
    ));
    if let Some(ThingKind::Arrow { flame, .. }) = flame.thing_mut().map(|t| &mut t.kind) {
        *flame = true;
    }
    let mut fx = Vec::new();
    for _ in 0..4 {
        flame.tick_thing(&w, &mut fx);
    }
    assert_eq!(redirects(&fx), vec![(20, None, false)], "an ownerless turn");
    assert!(!fx.iter().any(|f| matches!(f, Effect::Ignite { .. })));
}

#[test]
fn a_trident_bounces_off_a_fireball_and_hits_nothing_after() {
    let w = world(
        TestWorld::default(),
        vec![
            near("minecraft:fireball", 20, Vec3::new(4.5, 10.0, 0.5)),
            near("minecraft:cow", 21, Vec3::new(4.0, 5.0, 0.5)),
        ],
    );
    let mut t: Entity<()> = spawned(shoot_arrow(
        2,
        "minecraft:trident",
        Vec3::new(0.5, 10.4, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        2.5,
        0.0,
        Some(9),
        true,
        Pickup::Yes,
        false,
        Rng::new(1),
    ));
    let mut fx = Vec::new();
    for _ in 0..30 {
        t.tick_thing(&w, &mut fx);
    }
    assert_eq!(redirects(&fx), vec![(20, Some(9), true)]);
    assert!(!t.removed);
    assert!(matches!(
        t.thing().map(|x| &x.kind),
        Some(ThingKind::Arrow { dealt: true, .. })
    ));
    assert!(
        !fx.iter().any(|f| matches!(f, Effect::Hurt { .. })),
        "the cow below is not hit by a trident that dealt its hit"
    );
}

#[test]
fn thrown_items_and_wind_charges_turn_ghast_fireballs_only() {
    let at = Vec3::new(4.5, 10.0, 0.5);
    for (name, hit) in [
        ("minecraft:fireball", true),
        ("minecraft:small_fireball", false),
        ("minecraft:wither_skull", false),
        ("minecraft:dragon_fireball", false),
    ] {
        let w = world(TestWorld::default(), vec![near(name, 20, at)]);
        let mut s: Entity<()> = spawned(throw_item(
            2,
            Throwable::Snowball,
            Vec3::new(0.5, 10.4, 0.5),
            -90.0,
            0.0,
            1.5,
            Some(9),
            true,
            Rng::new(4),
        ));
        let mut fx = Vec::new();
        for _ in 0..6 {
            s.tick_thing(&w, &mut fx);
        }
        assert_eq!(!redirects(&fx).is_empty(), hit, "snowball on {name}");
        assert_eq!(s.removed, hit, "a snowball breaks only on what it hits");

        // An owner that left the world would end the charge.
        let mut c: Entity<()> = spawned(new_wind_charge(
            3,
            Vec3::new(0.5, 10.6, 0.5),
            Vec3::new(1.5, 0.0, 0.0),
            None,
            false,
            false,
            Rng::new(5),
        ));
        let mut fx = Vec::new();
        for _ in 0..4 {
            c.tick_thing(&w, &mut fx);
        }
        assert_eq!(!redirects(&fx).is_empty(), hit, "wind charge on {name}");
    }
    // Wind charges pass each other.
    let w = world(
        TestWorld::default(),
        vec![near("minecraft:wind_charge", 20, at)],
    );
    let mut c: Entity<()> = spawned(new_wind_charge(
        3,
        Vec3::new(0.5, 10.6, 0.5),
        Vec3::new(1.5, 0.0, 0.0),
        None,
        false,
        false,
        Rng::new(5),
    ));
    let mut fx = Vec::new();
    for _ in 0..4 {
        c.tick_thing(&w, &mut fx);
    }
    assert!(redirects(&fx).is_empty());
}

#[test]
fn fireballs_fly_through_armor_stands_without_gravity() {
    let at = Vec3::new(3.5, 10.0, 0.5);
    let mut w = world(
        TestWorld::default(),
        vec![near("minecraft:armor_stand", 20, at)],
    );
    for floating in [false, true] {
        w.floating = floating;
        let mut e = ball("minecraft:small_fireball", None);
        fly(&mut e, &w, &mut Vec::new(), 12);
        assert_eq!(e.removed, !floating, "floating {floating}");
    }
}

#[test]
fn a_fireball_that_hits_a_ghast_fireball_turns_it_and_bursts() {
    let w = world(
        TestWorld::default(),
        vec![near("minecraft:fireball", 20, Vec3::new(3.5, 10.0, 0.5))],
    );
    let mut e = ball("minecraft:fireball", Some(30));
    if let Some(t) = e.thing_mut() {
        t.owner_uuid = Some(uuid::Uuid::from_u128(5));
    }
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 20);
    assert!(e.removed);
    assert!(fx.iter().any(|f| matches!(
        f,
        Effect::Game(GameOp::Redirect {
            target: 20,
            owner: Some(30),
            owner_uuid: Some(u),
            by_player: false,
        }) if u.as_u128() == 5
    )));
    assert!(fx.iter().any(|f| matches!(f, Effect::Explode(_))));
}

#[test]
fn a_small_fireball_sets_fire_before_the_face_it_hit() {
    let down = Vec3::new(0.0, -1.0, 0.0);
    let from = Vec3::new(0.5, 3.5, 0.5);
    let mut w = world(TestWorld::default(), Vec::new());
    let mut e = ball_at("minecraft:small_fireball", None, from, down);
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 30);
    assert!(e.removed);
    assert_eq!(kindled(&fx), vec![[0, 0, 0]], "on top of the floor");
    assert!(
        fx.iter().any(|f| matches!(
            f,
            Effect::BlockHit {
                kind: "minecraft:small_fireball",
                ..
            }
        )),
        "the block hears the hit"
    );

    // A slab top is a face inside its cell.
    let slab = magnetite_data::blocks::default_state("stone_slab").unwrap();
    w.blocks.blocks.insert([0, 0, 0], slab);
    let mut e = ball_at("minecraft:small_fireball", None, from, down);
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 30);
    assert_eq!(kindled(&fx), vec![[0, 1, 0]]);

    // A wall hit lights the block in front of the wall.
    let stone = magnetite_data::blocks::default_state("stone").unwrap();
    w.blocks.blocks.insert([4, 3, 0], stone);
    let mut e = ball_at(
        "minecraft:small_fireball",
        None,
        from,
        Vec3::new(1.0, 0.0, 0.0),
    );
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 30);
    assert_eq!(kindled(&fx), vec![[3, 3, 0]]);

    // Other fireballs set no block on fire this way.
    for name in ["minecraft:fireball", "minecraft:wither_skull"] {
        let mut e = ball_at(name, None, from, down);
        let mut fx = Vec::new();
        fly(&mut e, &w, &mut fx, 30);
        assert!(kindled(&fx).is_empty(), "{name}");
        assert!(
            fx.iter().any(|f| matches!(f, Effect::BlockHit { .. })),
            "{name} still hits the block"
        );
    }
}

#[test]
fn a_mob_fireball_needs_mob_griefing_to_set_fire() {
    let down = Vec3::new(0.0, -1.0, 0.0);
    let from = Vec3::new(0.5, 3.5, 0.5);
    let far = Vec3::new(40.0, 0.0, 40.0);
    for (owner, griefing, fire) in [
        ("minecraft:blaze", true, true),
        ("minecraft:blaze", false, false),
        ("minecraft:player", false, true),
        ("minecraft:armor_stand", false, true),
    ] {
        let mut w = world(TestWorld::default(), vec![near(owner, 30, far)]);
        w.griefing = griefing;
        let mut e = ball_at("minecraft:small_fireball", Some(30), from, down);
        let mut fx = Vec::new();
        fly(&mut e, &w, &mut fx, 30);
        assert_eq!(
            !kindled(&fx).is_empty(),
            fire,
            "{owner} griefing {griefing}"
        );
    }
    // An owner that is gone counts as none.
    let mut w = empty();
    w.griefing = false;
    let mut e = ball_at("minecraft:small_fireball", Some(30), from, down);
    let mut fx = Vec::new();
    fly(&mut e, &w, &mut fx, 30);
    assert_eq!(kindled(&fx), vec![[0, 0, 0]]);
}

#[test]
fn only_burning_projectiles_burn_and_rain_puts_out_an_arrow() {
    for (name, burns) in [
        ("minecraft:fireball", true),
        ("minecraft:small_fireball", true),
        ("minecraft:dragon_fireball", false),
        ("minecraft:wither_skull", false),
    ] {
        assert_eq!(ball(name, None).projectile_burning(), burns, "{name}");
    }
    let arrow = |flame: bool| {
        let mut a: Entity<()> = spawned(shoot_arrow(
            2,
            "minecraft:arrow",
            Vec3::new(0.5, 10.4, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            0.0,
            None,
            false,
            Pickup::Yes,
            false,
            Rng::new(1),
        ));
        if let Some(ThingKind::Arrow { flame: f, .. }) = a.thing_mut().map(|t| &mut t.kind) {
            *f = flame;
        }
        a
    };
    assert!(!arrow(false).projectile_burning());
    let mut a = arrow(true);
    assert!(a.projectile_burning());
    let mut w = empty();
    let mut fx = Vec::new();
    a.tick_thing(&w, &mut fx);
    assert!(a.projectile_burning(), "dry air keeps it burning");
    w.rain = true;
    a.tick_thing(&w, &mut fx);
    assert!(!a.projectile_burning(), "rain puts it out");
    w.rain = false;
    a.tick_thing(&w, &mut fx);
    assert!(!a.projectile_burning(), "for good");
}

// Throws a ball item east at a mob of a type four blocks away.
fn ball_hits(what: Throwable, target: &str) -> (Entity<()>, Vec<Effect>) {
    let w = world(
        TestWorld::default(),
        vec![near(target, 20, Vec3::new(4.5, 10.0, 0.5))],
    );
    let mut s: Entity<()> = spawned(throw_item(
        2,
        what,
        Vec3::new(0.5, 10.4, 0.5),
        -90.0,
        0.0,
        1.5,
        Some(9),
        true,
        Rng::new(4),
    ));
    let mut fx = Vec::new();
    for _ in 0..6 {
        s.tick_thing(&w, &mut fx);
    }
    (s, fx)
}

fn hurt_by(fx: &[Effect]) -> Option<f32> {
    fx.iter().find_map(|f| match f {
        Effect::Hurt {
            target: 20, amount, ..
        } => Some(*amount),
        Effect::ItemHit(h) if h.target == 20 => Some(h.amount),
        _ => None,
    })
}

#[test]
fn an_ice_ball_hurts_by_its_speed_and_breaks_with_a_sound() {
    let (ball, fx) = ball_hits(Throwable::IceBall, "minecraft:cow");
    assert!(ball.removed);
    assert_eq!(ball.kind.name, "minecraft:ice_ball");
    assert_eq!(hurt_by(&fx), Some(2.0));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Tracking { id: 2, .. }))
    );
    assert!(fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
    // A snowball only hurts blazes and breaks without a sound.
    let (_, fx) = ball_hits(Throwable::Snowball, "minecraft:cow");
    assert_eq!(hurt_by(&fx), Some(0.0));
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Tracking { id: 2, .. }))
    );
    assert!(!fx.iter().any(|f| matches!(f, Effect::Sound { .. })));
    let (_, fx) = ball_hits(Throwable::Snowball, "minecraft:blaze");
    assert_eq!(hurt_by(&fx), Some(3.0));
}

#[test]
fn an_ice_ball_keeps_its_type_across_a_save() {
    let ball: Entity<()> = spawned(throw_item(
        2,
        Throwable::IceBall,
        Vec3::new(0.5, 10.4, 0.5),
        0.0,
        0.0,
        1.5,
        None,
        false,
        Rng::new(4),
    ));
    let tag = crate::nbt::entity_to_nbt(&ball).unwrap();
    let back = crate::nbt::entity_from_nbt("minecraft:ice_ball", ball.pos, &tag, 3).unwrap();
    assert!(matches!(
        back.thing().map(|t| &t.kind),
        Some(ThingKind::Thrown(Throwable::IceBall))
    ));
    assert_eq!(
        Throwable::of_entity("minecraft:ice_ball"),
        Some(Throwable::IceBall)
    );
    assert_eq!(Throwable::IceBall.entity_name(), "minecraft:ice_ball");
}

#[test]
fn a_snowball_splashes_once_when_it_meets_water() {
    let mut blocks = TestWorld::default();
    let water = magnetite_data::blocks::default_state("water").unwrap();
    for x in 3..40 {
        blocks.blocks.insert([x, 9, 0], water);
        blocks.blocks.insert([x, 10, 0], water);
    }
    let w = world(blocks, Vec::new());
    let mut s: Entity<()> = spawned(throw_item(
        2,
        Throwable::Snowball,
        Vec3::new(0.5, 10.4, 0.5),
        -90.0,
        0.0,
        1.0,
        None,
        false,
        Rng::new(4),
    ));
    let mut fx = Vec::new();
    fly(&mut s, &w, &mut fx, 10);
    assert!(s.in_water);
    let splash = |f: &&Effect| matches!(f, Effect::GameEvent(e) if e.event == GameEvent::Splash);
    assert_eq!(fx.iter().filter(splash).count(), 1);
}
