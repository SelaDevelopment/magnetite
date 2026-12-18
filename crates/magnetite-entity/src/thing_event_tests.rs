// Unit tests of what things tell plugins and listeners about their flight and their end.

use crate::entity::{DamageSource, Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::equip::MAINHAND;
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::{TestWorld, item};
use crate::plugin_hooks::{CANCELLED, fake, ids};
use crate::thing::{Throwable, throw_item};
use crate::{new_firework, new_item, new_orb, new_tnt, throw_potion};
use magnetite_data::blocks::default_state;
use magnetite_data::entities;
use magnetite_protocol::types::{ComponentValue, ItemStack, ItemStackTemplate, TypedComponent};
use std::cell::RefCell;

#[derive(Default)]
struct World {
    blocks: TestWorld,
    player: Option<NearPlayer>,
    near: RefCell<Vec<NearEntity>>,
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
    fn nearest_player(&self, at: Vec3, range: f64) -> Option<NearPlayer> {
        self.player
            .filter(|p| p.pos.distance_sqr(at) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|p| p.id == id)
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.borrow().iter().copied());
    }
}

fn someone(id: i32, pos: Vec3) -> Option<NearPlayer> {
    Some(NearPlayer {
        id,
        pos,
        eye_height: 1.62,
        attackable: true,
    })
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    let kind = entities::by_name(name).expect("kind").id;
    NearEntity {
        id,
        kind,
        size: crate::Size::of_id(kind),
        pos,
        alive: true,
        attackable: true,
        is_player: name == "minecraft:player",
        love: false,
        adult: true,
    }
}

fn events(fx: &[Effect], event: GameEvent) -> usize {
    fx.iter()
        .filter(|f| matches!(f, Effect::GameEvent(g) if g.event == event))
        .count()
}

fn start() {
    fake::listen();
    fake::fired();
    fake::clear_answers();
}

fn count(kind: u16) -> usize {
    fake::fired().iter().filter(|f| f.0 == kind).count()
}

#[test]
fn a_dying_mob_takes_the_dying_pose_once() {
    const DYING: i32 = 7;
    let kind = entities::by_name("minecraft:cow").expect("cow");
    let mut cow: Entity<()> =
        spawned(new_mob(4, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(3)).expect("mob"));
    start();
    let mut fx = Vec::new();
    cow.hurt(
        &DamageSource::plain("minecraft:generic_kill"),
        1000.0,
        1,
        &mut fx,
    );
    let fired = fake::fired();
    let poses: Vec<_> = fired.iter().filter(|f| f.0 == ids::POSE).collect();
    assert_eq!(poses.len(), 1);
    let mut r = fake::read(&poses[0].1);
    assert_eq!((r.int(), r.int()), (Some(3), Some(DYING)));
    assert_eq!(cow.pose(), DYING);
    cow.take_pose(DYING);
    assert_eq!(count(ids::POSE), 0, "the same pose is no change");
    cow.plugin_state_mut().fixed_pose = true;
    cow.take_pose(0);
    assert_eq!((count(ids::POSE), cow.pose()), (0, DYING));
}

#[test]
fn an_orb_tells_whom_it_follows_and_whom_it_lost() {
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut w = World {
        player: someone(9, at + Vec3::new(3.0, 0.0, 0.0)),
        ..World::default()
    };
    let mut orb: Entity<()> = spawned(new_orb(5, at, Vec3::ZERO, 1, Rng::new(2)));
    let follows = |e: &Entity<()>| e.orb().and_then(|o| o.follows);
    let mut fx = Vec::new();
    start();
    fake::answer(ids::ENTITY_TARGET, vec![CANCELLED]);
    orb.tick_orb(&w, &mut fx);
    assert_eq!((count(ids::ENTITY_TARGET), follows(&orb)), (1, None));
    fake::clear_answers();
    orb.tick_orb(&w, &mut fx);
    orb.tick_orb(&w, &mut fx);
    assert_eq!((count(ids::ENTITY_TARGET), follows(&orb)), (1, Some(9)));
    w.player = None;
    orb.tick_orb(&w, &mut fx);
    let fired = fake::fired();
    let lost = fired.iter().find(|f| f.0 == ids::ENTITY_TARGET);
    let text = String::from_utf8_lossy(&lost.expect("an event").1).into_owned();
    assert!(text.contains("FORGOT_TARGET"));
    assert_eq!(follows(&orb), None);
}

#[test]
fn a_rocket_on_a_flier_hits_what_is_in_the_way() {
    let rocket = || -> Entity<()> {
        spawned(new_firework(
            6,
            item("firework_rocket"),
            Vec3::new(0.5, 10.0, 0.5),
            Some(9),
            true,
            Some(9),
            None,
            Rng::new(4),
        ))
    };
    let to = Vec3::new(1.5, 10.0, 0.5);
    let mut w = World {
        player: someone(9, to),
        ..World::default()
    };
    w.near.borrow_mut().push(near("minecraft:player", 9, to));
    let mut fx = Vec::new();
    start();
    let mut e = rocket();
    e.tick_thing(&w, &mut fx);
    assert_eq!(count(ids::PROJECTILE_HIT), 0, "its own flier is not hit");
    let stone = default_state("stone").expect("stone");
    w.blocks.blocks.insert([2, 10, 0], stone);
    let mut e = rocket();
    e.tick_thing(&w, &mut fx);
    assert_eq!(count(ids::PROJECTILE_HIT), 1);
    assert!(!e.removed, "a rocket without stars flies on");
    w.blocks.blocks.clear();
    let cow = near("minecraft:cow", 12, to + Vec3::new(1.2, 0.0, 0.0));
    w.near.borrow_mut().push(cow);
    let mut e = rocket();
    e.tick_thing(&w, &mut fx);
    assert_eq!(count(ids::PROJECTILE_HIT), 1);
    assert!(e.removed, "the hit ends it");
    assert_eq!(events(&fx, GameEvent::Explode), 1);
}

#[test]
fn things_that_land_are_heard() {
    let w = World::default();
    let high = Vec3::new(0.5, 3.0, 0.5);
    let mut fx = Vec::new();
    let mut stone: Entity<()> = spawned(new_item(
        4,
        high,
        item("stone"),
        Some(Vec3::ZERO),
        10,
        Rng::new(1),
    ));
    for _ in 0..40 {
        stone.tick_item(&w, &mut fx);
    }
    assert_eq!(events(&fx, GameEvent::HitGround), 1);
    fx.clear();
    let mut tnt: Entity<()> = spawned(new_tnt(5, high, 60, None, false, Rng::new(1)));
    (0..40).for_each(|_| tnt.tick_thing(&w, &mut fx));
    assert_eq!(events(&fx, GameEvent::HitGround), 1);
}

#[test]
fn blocks_react_to_potions_and_rockets() {
    start();
    let high = Vec3::new(0.5, 1.0, 0.5);
    let bottle = item("splash_potion");
    let seed = Rng::new(4);
    let potion = throw_potion(
        5,
        bottle,
        false,
        high,
        Vec3::new(0.0, -1.0, 0.0),
        None,
        false,
        seed,
    );
    let down = Some((Vec3::new(0.0, -1.0, 0.0), 1.6));
    let seed = Rng::new(4);
    let rocket = new_firework(
        6,
        item("firework_rocket"),
        high,
        None,
        false,
        None,
        down,
        seed,
    );
    for thrown in [potion, rocket] {
        let name = thrown.kind.name;
        let mut e: Entity<()> = spawned(thrown);
        let mut fx = Vec::new();
        for _ in 0..3 {
            if !e.removed && events(&fx, GameEvent::ProjectileLand) == 0 {
                e.tick_thing(&World::default(), &mut fx);
            }
        }
        let struck = |f: &&Effect| matches!(f, Effect::BlockHit { kind, .. } if *kind == name);
        assert_eq!(fx.iter().filter(struck).count(), 1, "{name}");
        assert_eq!(events(&fx, GameEvent::ProjectileLand), 1, "{name}");
    }
}

#[test]
fn a_shot_does_not_hit_what_it_starts_in() {
    let w = World::default();
    let at = Vec3::new(0.5, 10.0, 0.5);
    w.near.borrow_mut().push(near("minecraft:cow", 12, at));
    let mut egg: Entity<()> = spawned(throw_item(
        3,
        Throwable::Egg,
        at + Vec3::new(0.0, 0.7, 0.0),
        0.0,
        0.0,
        0.1,
        None,
        false,
        Rng::new(2),
    ));
    let mut fx = Vec::new();
    start();
    for _ in 0..10 {
        egg.tick_thing(&w, &mut fx);
    }
    assert_eq!(count(ids::PROJECTILE_HIT), 0);
    assert!(!egg.removed);
}

#[test]
fn a_destroyed_container_item_spills_what_it_held() {
    let held = ItemStackTemplate::new(item("stone").item, 5);
    let mut stack = item("shulker_box");
    let inside = ComponentValue::Container(vec![None, Some(held)]);
    let inside = TypedComponent::named("container", inside);
    stack.components.added.push(inside);
    let mut e: Entity<()> = spawned(new_item(4, Vec3::ZERO, stack, None, 10, Rng::new(3)));
    start();
    let mut fx = Vec::new();
    e.hurt(&DamageSource::named("explosion"), 50.0, 0, &mut fx);
    assert!(e.removed);
    assert_eq!(count(ids::MOB_ITEM), 1);
    let left: Vec<&ItemStack> = fx
        .iter()
        .filter_map(|f| match f {
            Effect::Spawn(s) => s.item().map(|i| &i.stack),
            _ => None,
        })
        .collect();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].item, left[0].count), (item("stone").item, 5));
}

#[test]
fn a_vex_holds_a_sword_it_never_drops() {
    let kind = entities::by_name("minecraft:vex").expect("vex");
    let mut vex: Entity<()> = spawned(new_mob(4, kind, Vec3::ZERO, Rng::new(3)).expect("mob"));
    vex.finalize_equipment(2, 0.0);
    assert_eq!(vex.equipment(MAINHAND).item, item("iron_sword").item);
    let chance = vex.mob().map(|m| m.x.equip.drop[MAINHAND]);
    assert_eq!(chance, Some(0.0));
}
