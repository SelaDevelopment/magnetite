// Unit tests of arrows and tridents in blocks and on their way.

use super::*;
use crate::entity::{NearPlayer, Shooter, spawned};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM, POTION};
use magnetite_protocol::types::{ComponentValue, PotionContents, TypedComponent, VarInt};

const OWNER: i32 = 5;

struct World {
    blocks: TestWorld,
    near: Vec<NearEntity>,
    // The owner wherever it is.
    shooter: Option<Shooter>,
    pearls_vanish: bool,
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
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().filter(|n| n.bbox().intersects(area)));
    }
    fn shooter(&self, id: i32) -> Option<Shooter> {
        self.shooter.filter(|_| id == OWNER)
    }
    fn pearl_lost(&self, _: i32) -> bool {
        self.pearls_vanish
    }
}

fn id(found: Option<u32>) -> i32 {
    found.expect("an id") as i32
}

fn world(walls: &[[i32; 3]], block: &str) -> World {
    let mut blocks = TestWorld::default();
    let state = magnetite_data::blocks::default_state(block).expect("a block");
    for &at in walls {
        blocks.blocks.insert(at, state);
    }
    World {
        blocks,
        near: Vec::new(),
        shooter: None,
        pearls_vanish: false,
    }
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    let kind = entities::by_name(name).expect("a type");
    NearEntity {
        id,
        kind: kind.id,
        size: crate::Size::of_id(kind.id),
        pos,
        alive: true,
        attackable: true,
        is_player: name == "minecraft:player",
        love: false,
        adult: true,
    }
}

// An arrow at a height that flies east.
fn arrow(name: &str, speed: f32, crit: bool) -> Entity<()> {
    spawned(shoot_arrow(
        1,
        name,
        Vec3::new(0.5, 70.5, 0.5),
        Vec3::new(1.0, 0.0, 0.0),
        speed,
        0.0,
        Some(OWNER),
        false,
        Pickup::Yes,
        crit,
        Rng::new(9),
    ))
}

fn run(e: &mut Entity<()>, w: &World, ticks: usize) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        if e.removed {
            break;
        }
        e.tick_thing(w, &mut fx);
    }
    fx
}

fn loyal(e: &mut Entity<()>, level: i32, spent: bool) {
    if let ThingKind::Arrow { loyalty, dealt, .. } = &mut e.t().kind {
        *loyalty = level;
        *dealt = spent;
    }
}

fn stuck(e: &Entity<()>) -> bool {
    e.thing().is_some_and(Thing::stuck_in_ground)
}

fn flags(e: &Entity<()>) -> Option<&MetaValue> {
    e.meta.get(abstract_arrow::ID_FLAGS.index)
}

fn item_drops(fx: &[Effect]) -> usize {
    fx.iter().filter(|f| matches!(f, Effect::Spawn(_))).count()
}

#[test]
fn an_arrow_stands_off_the_block_and_starts_fresh() {
    let w = world(&[[4, 70, 0]], "stone");
    let mut a = arrow("minecraft:arrow", 2.0, true);
    a.hits_like_a_bolt();
    if let ThingKind::Arrow { pierce, .. } = &mut a.t().kind {
        *pierce = 3;
    }
    assert_eq!(flags(&a), Some(&MetaValue::Byte(CRIT_FLAG)));
    let fx = run(&mut a, &w, 3);
    assert!(stuck(&a));
    assert!((a.pos.x - 3.95).abs() < 1e-6, "{:?}", a.pos);
    assert_eq!(flags(&a), Some(&MetaValue::Byte(0)));
    let slot = abstract_arrow::PIERCE_LEVEL.index;
    assert_eq!(a.meta.get(slot), Some(&MetaValue::Byte(0)));
    let sounds = fx.iter().filter(|f| matches!(f, Effect::Sound { .. }));
    assert_eq!(sounds.count(), 1, "one hit");
    let t = a.thing().expect("an arrow");
    assert_eq!(
        t.api.hit_sound.as_deref(),
        Some("minecraft:entity.arrow.hit"),
        "only the first hit sounds like a crossbow"
    );
}

#[test]
fn an_arrow_falls_when_its_block_goes() {
    let mut w = world(&[[4, 70, 0]], "stone");
    let mut a = arrow("minecraft:arrow", 2.0, false);
    run(&mut a, &w, 10);
    assert!(stuck(&a));
    let at = a.pos;
    w.blocks.blocks.clear();
    run(&mut a, &w, 1);
    assert!(!stuck(&a));
    assert_eq!(a.pos, at, "it falls on the next tick");
    run(&mut a, &w, 5);
    assert!(a.pos.y < at.y);
}

#[test]
fn a_block_that_comes_to_an_arrow_holds_it() {
    let w = world(&[[0, 70, 0]], "stone");
    let mut a = arrow("minecraft:arrow", 2.0, false);
    let at = a.pos;
    run(&mut a, &w, 3);
    assert!(stuck(&a));
    assert_eq!((a.pos, a.vel), (at, Vec3::ZERO));
}

#[test]
fn a_tipped_arrow_loses_its_potion_in_a_block() {
    let w = world(&[[4, 70, 0]], "stone");
    let mut a = arrow("minecraft:arrow", 2.0, false);
    let mut tipped = ItemStack::new(id(ITEM.id("tipped_arrow")), 1);
    tipped.components.added.push(TypedComponent {
        kind: id(DATA_COMPONENT_TYPE.id("potion_contents")),
        value: ComponentValue::PotionContents(PotionContents {
            potion: Some(VarInt(id(POTION.id("poison")))),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        }),
    });
    a.t().api.item = Some(tipped);
    let color = arrow::ID_EFFECT_COLOR.index;
    a.meta.set(color, MetaValue::Int(0x87a363));
    run(&mut a, &w, 590);
    assert_eq!(a.meta.get(color), Some(&MetaValue::Int(0x87a363)));
    run(&mut a, &w, 20);
    assert_eq!(a.meta.get(color), Some(&MetaValue::Int(-1)));
    let left = a.thing().and_then(|t| t.api.item.as_ref());
    assert_eq!(left.map(|i| i.item), Some(id(ITEM.id("arrow"))));
}

#[test]
fn a_stuck_arrow_goes_after_a_minute_but_a_loyal_trident_stays() {
    let w = world(&[[4, 70, 0]], "stone");
    let mut a = arrow("minecraft:arrow", 2.0, false);
    run(&mut a, &w, 1250);
    assert!(a.removed);
    let mut t = arrow("minecraft:trident", 2.0, false);
    loyal(&mut t, 2, false);
    run(&mut t, &w, 1300);
    assert!(!t.removed, "its owner may come back");
    let mut plain = arrow("minecraft:trident", 2.0, false);
    run(&mut plain, &w, 1250);
    assert!(plain.removed);
}

#[test]
fn a_projectile_spares_its_owner_until_it_is_away() {
    let mut w = world(&[], "stone");
    w.near = vec![near("minecraft:cow", OWNER, Vec3::new(0.5, 70.0, 0.5))];
    let mut a = arrow("minecraft:arrow", 0.2, false);
    let fx = run(&mut a, &w, 6);
    assert!(!a.thing().expect("an arrow").left_owner(), "{:?}", a.pos);
    assert!(!fx.iter().any(|f| matches!(f, Effect::Strike(_))));
    let mut fast = arrow("minecraft:arrow", 3.0, false);
    run(&mut fast, &w, 1);
    assert!(!fast.thing().expect("an arrow").left_owner());
    run(&mut fast, &w, 2);
    assert!(fast.thing().expect("an arrow").left_owner());
    // It can come back to its owner now.
    fast.vel = Vec3::new(-3.0, 0.0, 0.0);
    let fx = run(&mut fast, &w, 4);
    let hit = fx.iter().find_map(|f| match f {
        Effect::Strike(s) => Some(s.target),
        _ => None,
    });
    assert_eq!(hit, Some(OWNER));
}

#[test]
fn a_loyal_trident_drops_for_a_dead_owner() {
    let mut w = world(&[], "stone");
    let owner = Shooter {
        eye: Vec3::new(20.5, 71.0, 0.5),
        width: 0.6,
        is_player: true,
        takes_back: false,
    };
    w.shooter = Some(owner);
    let mut t = arrow("minecraft:trident", 1.0, false);
    loyal(&mut t, 1, true);
    let fx = run(&mut t, &w, 1);
    assert!(t.removed);
    assert_eq!(item_drops(&fx), 1);
    // A trident of a mob vanishes at its owner.
    let near = Shooter {
        eye: Vec3::new(1.0, 70.5, 0.5),
        is_player: false,
        takes_back: true,
        ..owner
    };
    w.shooter = Some(near);
    let mut t = arrow("minecraft:trident", 0.0, false);
    loyal(&mut t, 1, true);
    let fx = run(&mut t, &w, 1);
    assert!(t.removed);
    assert_eq!(item_drops(&fx), 0);
}

#[test]
fn a_returning_trident_flies_through_walls() {
    let mut w = world(&[[3, 70, 0], [3, 71, 0], [3, 69, 0]], "stone");
    w.shooter = Some(Shooter {
        eye: Vec3::new(8.5, 70.5, 0.5),
        width: 0.6,
        is_player: true,
        takes_back: true,
    });
    let mut t = arrow("minecraft:trident", 0.0, false);
    loyal(&mut t, 3, true);
    run(&mut t, &w, 30);
    assert!(t.pos.x > 5.0, "{:?}", t.pos);
    assert!(!stuck(&t));
}

#[test]
fn an_ender_pearl_goes_with_its_dead_owner() {
    let mut w = world(&[], "stone");
    let pearl = || -> Entity<()> {
        spawned(throw_item(
            1,
            Throwable::EnderPearl,
            Vec3::new(0.5, 70.5, 0.5),
            0.0,
            0.0,
            1.0,
            Some(OWNER),
            true,
            Rng::new(2),
        ))
    };
    let mut kept = pearl();
    run(&mut kept, &w, 3);
    assert!(!kept.removed);
    w.pearls_vanish = true;
    let mut lost = pearl();
    run(&mut lost, &w, 1);
    assert!(lost.removed);
}
