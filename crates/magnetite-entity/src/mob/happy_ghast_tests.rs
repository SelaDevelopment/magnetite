// Unit tests of happy ghasts and ghastlings.

use super::happy_ghast::{tempts, wrap_degrees_90};
use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::equip::BODY;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::{TestWorld, item};
use magnetite_data::entity_data::happy_ghast::STAYS_STILL;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    player: Option<NearPlayer>,
    lure: bool,
    near: Vec<NearEntity>,
    carrier: Option<(Vec3, u32)>,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld {
                floor: -64,
                ..Default::default()
            },
            now: Cell::new(0),
            player: None,
            lure: false,
            near: Vec::new(),
            carrier: None,
        }
    }
}

impl BlockView for World {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for World {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn holds(&self, _id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        let snowball = magnetite_data::registries::ITEM.id("snowball").unwrap() as i32;
        self.lure && test(snowball)
    }
    fn entities_near(&self, _area: &crate::math::Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().copied());
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        let n = self.near.iter().find(|n| n.id == id)?;
        Some(NearPlayer {
            id,
            pos: n.pos,
            eye_height: f64::from(n.size.eye),
            attackable: n.attackable,
        })
    }
    fn carrier(&self, _id: i32) -> Option<(Vec3, u32)> {
        self.carrier
    }
}

fn ghast(pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:happy_ghast").unwrap();
    spawned(new_mob(7, kind, pos, Rng::new(3)).unwrap())
}

fn run(e: &mut Entity<()>, w: &World, ticks: u32) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
    }
    fx
}

fn player_at(pos: Vec3) -> NearPlayer {
    NearPlayer {
        id: 50,
        pos,
        eye_height: 1.62,
        attackable: true,
    }
}

#[test]
fn happy_ghast_never_attacks_a_player() {
    let mut w = World::new();
    w.player = Some(player_at(Vec3::new(4.0, 40.0, 0.0)));
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    let fx = run(&mut g, &w, 200);
    assert!(g.mob().unwrap().x.target.is_none());
    let fireballs = fx
        .iter()
        .filter(|f| matches!(f, Effect::Spawn(e) if e.kind.name == "minecraft:fireball"));
    assert_eq!(fireballs.count(), 0, "a happy ghast shot a fireball");
    assert_eq!(
        super::Species::of(g.kind),
        Some(super::Species::Animal),
        "happy ghasts are animals"
    );
}

#[test]
fn snowball_tempts_an_adult_closer() {
    let mut w = World::new();
    let target = Vec3::new(15.0, 40.0, 0.5);
    w.player = Some(player_at(target));
    w.lure = true;
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    run(&mut g, &w, 400);
    let end = g.pos.distance_sqr(target).sqrt();
    assert!(end < 9.0, "tempted ghast stayed at {end}");
    // Without the lure it drifts on its own but is not drawn in.
    assert!(tempts(item("snowball").item, true));
    assert!(tempts(item("white_harness").item, false));
    assert!(!tempts(item("white_harness").item, true));
}

#[test]
fn rider_leaving_makes_it_hold_still_then_count_down() {
    let w = World::new();
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    g.set_equipment(BODY, item("white_harness"));
    let mut fx = Vec::new();
    g.passengers.push(50);
    g.player_rider = true;
    g.happy_ghast_boarded(true, false, &mut fx);
    assert!(!g.happy_ghast_still());
    assert!(g.steered_by_rider(&[]));
    g.passengers.clear();
    g.player_rider = false;
    g.happy_ghast_unboarded(&mut fx);
    assert!(g.happy_ghast_still());
    assert_eq!(
        g.meta.get(STAYS_STILL.index),
        Some(&MetaValue::Boolean(true))
    );
    // The countdown waits out the first sixty ticks after loading.
    run(&mut g, &w, 30);
    assert!(g.happy_ghast_still(), "the load grace period ended early");
    run(&mut g, &w, 60);
    assert!(!g.happy_ghast_still());
    assert_eq!(
        g.meta.get(STAYS_STILL.index),
        Some(&MetaValue::Boolean(false))
    );
    // A still ghast is not steered.
    g.passengers.push(50);
    g.player_rider = true;
    g.happy_ghast_unboarded(&mut fx);
    assert!(!g.steered_by_rider(&[]));
    let goggles = fx
        .iter()
        .filter(|f| matches!(f, Effect::Sound { .. }))
        .count();
    assert!(goggles >= 2, "the goggle sounds were not played");
}

#[test]
fn player_on_top_keeps_it_still() {
    let mut w = World::new();
    let high = ghast(Vec3::new(0.5, 40.0, 0.5));
    let over = Vec3::new(0.5, high.bbox().max.y + 0.1, 0.5);
    // A rider counts where its vehicle is unless that is a happy ghast.
    for (kind, still) in [("minecraft:pig", true), ("minecraft:happy_ghast", false)] {
        let kind = magnetite_data::entities::by_name(kind).expect("a type").id;
        w.carrier = Some((over, kind));
        w.near = vec![NearEntity {
            id: 50,
            kind: crate::player_type().id,
            size: crate::Size::of_id(crate::player_type().id),
            pos: over + Vec3::new(0.0, 5.0, 0.0),
            alive: true,
            attackable: true,
            is_player: true,
            love: false,
            adult: true,
        }];
        assert_eq!(high.player_above(&w), still);
    }
    (w.carrier, w.near) = (None, Vec::new());
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    let top = g.bbox().max.y;
    w.near.push(NearEntity {
        id: 50,
        kind: crate::player_type().id,
        size: crate::Size::of_id(crate::player_type().id),
        pos: Vec3::new(0.5, top + 0.1, 0.5),
        alive: true,
        attackable: true,
        is_player: true,
        love: false,
        adult: true,
    });
    run(&mut g, &w, 3);
    assert!(g.happy_ghast_still());
    let before = g.pos;
    run(&mut g, &w, 40);
    assert!(
        g.pos.distance_sqr(before).sqrt() < 1.0e-6,
        "a still ghast moved"
    );
}

#[test]
fn ghastling_is_small_and_grows_up() {
    let w = World::new();
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    let adult = g.bbox();
    g.apply_age(-24_000);
    let baby = g.bbox();
    let ratio = (baby.max.x - baby.min.x) / (adult.max.x - adult.min.x);
    assert!((ratio - 0.2375).abs() < 1.0e-6, "{ratio}");
    assert!((g.eye_height() - 0.46875).abs() < 1.0e-9);
    // Babies never fall in love and the harness slot is for adults only.
    assert!(!g.can_fall_in_love());
    g.apply_age(-1);
    run(&mut g, &w, 2);
    assert!(g.mob().unwrap().x.age >= 0, "the ghastling did not grow up");
}

#[test]
fn ghastling_follows_a_player_with_snowballs() {
    let mut w = World::new();
    let target = Vec3::new(10.0, 40.0, 0.5);
    w.player = Some(player_at(target));
    w.lure = true;
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    g.apply_age(-24_000);
    let start = g.pos.distance_sqr(target).sqrt();
    run(&mut g, &w, 400);
    assert!(
        g.pos.distance_sqr(target).sqrt() < start - 3.0,
        "the ghastling stayed at {}",
        g.pos.distance_sqr(target).sqrt()
    );
}

#[test]
fn home_radius_depends_on_age_and_harness() {
    let w = World::new();
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    run(&mut g, &w, 1);
    assert_eq!(g.mob_home().map(|h| h.1), Some(64));
    g.set_equipment(BODY, item("white_harness"));
    run(&mut g, &w, 1);
    assert_eq!(g.mob_home().map(|h| h.1), Some(32));
}

#[test]
fn heals_slowly_out_of_rain() {
    let w = World::new();
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    g.set_health(10.0);
    run(&mut g, &w, 650);
    let h = g.mob().unwrap().health;
    assert!((11.0..12.0).contains(&h), "health {h}");
}

#[test]
fn still_timeout_and_home_survive_a_save() {
    let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
    let mut fx = Vec::new();
    g.happy_ghast_unboarded(&mut fx);
    let mut tag = magnetite_nbt::Compound::new();
    g.save_mob(&mut tag);
    assert_eq!(
        tag.get("still_timeout")
            .and_then(magnetite_nbt::Tag::as_i64),
        Some(10)
    );
    let mut back = ghast(Vec3::new(0.5, 40.0, 0.5));
    back.load_mob(&tag);
    assert!(back.happy_ghast_still());
}

#[test]
fn snaps_to_right_angles() {
    assert_eq!(wrap_degrees_90(91.0), 1.0);
    assert_eq!(wrap_degrees_90(134.0), 44.0);
    assert_eq!(wrap_degrees_90(136.0), -44.0);
    assert_eq!(wrap_degrees_90(-100.0), -10.0);
}

#[test]
fn ghastlings_follow_grown_friendly_mobs_they_see() {
    let target = Vec3::new(10.0, 40.0, 0.5);
    // How far from the other mob a ghastling ends up.
    let gap = |kind: &str, wall: bool| {
        let kind = magnetite_data::entities::by_name(kind).expect("a type").id;
        let mut w = World::new();
        w.near = vec![NearEntity {
            id: 50,
            kind,
            size: crate::Size::of_id(kind),
            pos: target,
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        }];
        if wall {
            let stone = magnetite_data::blocks::default_state("stone").unwrap();
            for y in 20..60 {
                for z in -20..20 {
                    w.blocks.blocks.insert([8, y, z], stone);
                }
            }
        }
        let mut g = ghast(Vec3::new(0.5, 40.0, 0.5));
        g.apply_age(-24_000);
        let mut least = f64::MAX;
        for _ in 0..200 {
            run(&mut g, &w, 1);
            least = least.min(g.pos.distance_sqr(target).sqrt());
        }
        least
    };
    let cow = gap("minecraft:cow", false);
    let others = [gap("minecraft:creeper", false), gap("minecraft:cow", true)];
    assert!(cow < 5.0, "{cow}");
    assert!(others.iter().all(|&d| d > cow), "{cow} {others:?}");
}
