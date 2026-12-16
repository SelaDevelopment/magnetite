// Unit tests of currents and of the bodies a flying projectile meets.

use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::thing::Throwable;

// A stone floor under still or flowing water that always runs east.
struct River {
    blocks: TestWorld,
    flows: bool,
    near: Vec<NearEntity>,
    marker: Option<i32>,
    boat: Option<(i32, Vec3, u32)>,
}

fn river(depth: i32, flows: bool) -> River {
    let mut blocks = TestWorld::default();
    let of = |n: &str| magnetite_data::blocks::default_state(n).expect("block");
    for x in -8..=24 {
        for z in -4..=4 {
            blocks.blocks.insert([x, 0, z], of("stone"));
            for y in 1..=depth {
                blocks.blocks.insert([x, y, z], of("water"));
            }
        }
    }
    River {
        blocks,
        flows,
        near: Vec::new(),
        marker: None,
        boat: None,
    }
}

impl BlockView for River {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for River {
    fn tick(&self) -> u64 {
        1
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn fluid_flow(&self, _: i32, _: i32, _: i32) -> Vec3 {
        Vec3::new(f64::from(u8::from(self.flows)), 0.0, 0.0)
    }
    fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().copied());
    }
    fn untouchable(&self, id: i32) -> bool {
        self.marker == Some(id)
    }
    fn place_of(&self, id: i32) -> Option<(Vec3, u32)> {
        self.boat.filter(|b| b.0 == id).map(|b| (b.1, b.2))
    }
}

fn mob(name: &str, at: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("type");
    let mut e = spawned(crate::mob::new_mob(1, kind, at, Rng::new(3)).expect("mob"));
    e.mob_mut().expect("mob").x.no_ai = true;
    e
}

fn near(name: &str, id: i32, pos: Vec3) -> NearEntity {
    NearEntity {
        id,
        kind: magnetite_data::entities::by_name(name).expect("type").id,
        size: crate::Size::of_id(magnetite_data::entities::by_name(name).expect("type").id),
        pos,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    }
}

// How far a current carries an entity east in a second.
fn drift(e: &mut Entity<()>, level: &River) -> f64 {
    let from = e.pos.x;
    let mut fx = Vec::new();
    for _ in 0..20 {
        match e.kind.name {
            "minecraft:item" => {
                e.tick_item(level, &mut fx);
            }
            "minecraft:experience_orb" => e.tick_orb(level, &mut fx),
            _ if e.mob().is_some() => e.tick_mob(level, &mut fx),
            _ => e.tick_thing(level, &mut fx),
        }
    }
    e.pos.x - from
}

#[test]
fn currents_carry_mobs_items_and_boats() {
    let at = Vec3::new(0.5, 1.0, 0.5);
    let stick = magnetite_data::registries::ITEM.id("stick").expect("stick");
    let stack = magnetite_protocol::types::ItemStack::new(stick as i32, 1);
    let make: [(&str, &dyn Fn() -> Entity<()>); 5] = [
        ("cow", &|| mob("minecraft:cow", at)),
        ("item", &|| {
            spawned(crate::new_item(1, at, stack.clone(), None, 0, Rng::new(1)))
        }),
        ("orb", &|| {
            spawned(crate::new_orb(1, at, Vec3::ZERO, 3, Rng::new(1)))
        }),
        ("tnt", &|| {
            spawned(crate::new_tnt(1, at, 80, None, false, Rng::new(1)))
        }),
        ("boat", &|| {
            spawned(crate::new_boat(
                1,
                "minecraft:oak_boat",
                at,
                0.0,
                Rng::new(1),
            ))
        }),
    ];
    let swims = |mut e: Entity<()>| {
        // Mobs without intelligence stay where they are.
        if let Some(m) = e.mob_mut() {
            m.x.no_ai = false;
        }
        e
    };
    for (name, make) in make {
        let make = || swims(make());
        let flowing = drift(&mut make(), &river(1, true));
        let still = drift(&mut make(), &river(1, false));
        assert!(flowing - still > 0.2, "{name} {flowing} {still}");
    }
}

#[test]
fn water_animals_hold_against_a_current() {
    let at = Vec3::new(0.5, 1.2, 0.5);
    for name in ["minecraft:turtle", "minecraft:axolotl", "minecraft:frog"] {
        let flowing = drift(&mut mob(name, at), &river(2, true));
        let still = drift(&mut mob(name, at), &river(2, false));
        assert!((flowing - still).abs() < 1.0e-9, "{name} {flowing} {still}");
    }
}

#[test]
fn a_resting_entity_gets_the_least_push() {
    let mut e = mob("minecraft:cow", Vec3::new(0.5, 1.0, 0.5));
    let mut shallow = river(0, true);
    // The lowest water is one ninth of a block high.
    let low = magnetite_data::blocks::by_name("minecraft:water")
        .and_then(|b| b.state_with(&[("level", "7")]))
        .expect("water");
    for x in -8..=24 {
        for z in -4..=4 {
            shallow.blocks.blocks.insert([x, 1, z], low);
        }
    }
    e.base_fluids(&shallow);
    assert!((e.vel.x - 0.014).abs() < 1.0e-12, "{}", e.vel.x);
    let lava = magnetite_data::blocks::default_state("lava").expect("lava");
    let mut hot = river(0, true);
    for x in -8..=24 {
        for z in -4..=4 {
            hot.blocks.blocks.insert([x, 1, z], lava);
        }
    }
    let mut e = mob("minecraft:cow", Vec3::new(0.5, 1.0, 0.5));
    e.base_fluids(&hot);
    assert!((e.vel.x - super::NUDGE).abs() < 1.0e-12, "{}", e.vel.x);
}

#[test]
fn a_floating_boat_keeps_its_rider_dry() {
    let kind = magnetite_data::entities::by_name("minecraft:oak_boat").expect("boat");
    let mut e = mob("minecraft:silverfish", Vec3::new(0.5, 1.7, 0.5));
    let mut w = river(1, false);
    e.base_fluids(&w);
    assert!(e.in_water, "a swimmer next to no boat is wet");
    w.boat = Some((9, Vec3::new(0.5, 1.6, 0.5), kind.id));
    e.vehicle = Some(9);
    e.base_fluids(&w);
    assert!(!e.in_water, "the hull keeps the water out");
    let mut deep = river(4, false);
    deep.boat = w.boat;
    e.base_fluids(&deep);
    assert!(e.in_water, "a sunk boat keeps nothing out");
}

// What a snowball from the origin flying east deals its hit to.
fn struck(level: &River) -> Option<i32> {
    let mut ball: Entity<()> = spawned(crate::thing::throw_item_along(
        1,
        Throwable::Snowball,
        (Vec3::new(0.5, 3.0, 0.5), Vec3::new(1.0, 0.0, 0.0)),
        (1.5, 0.0),
        Some(2),
        true,
        Rng::new(1),
    ));
    let mut fx = Vec::new();
    for _ in 0..4 {
        ball.tick_thing(level, &mut fx);
    }
    fx.iter().find_map(|f| match f {
        Effect::Hurt { target, .. } => Some(*target),
        _ => None,
    })
}

#[test]
fn projectiles_hit_crystals_vehicles_and_frames() {
    for name in [
        "minecraft:end_crystal",
        "minecraft:oak_boat",
        "minecraft:bamboo_raft",
        "minecraft:chest_minecart",
        "minecraft:item_frame",
        "minecraft:painting",
        "minecraft:tnt",
        "minecraft:shulker_bullet",
    ] {
        let mut w = river(0, false);
        w.near.push(near(name, 7, Vec3::new(3.5, 2.7, 0.5)));
        assert_eq!(struck(&w), Some(7), "{name}");
    }
    for name in ["minecraft:item", "minecraft:interaction", "minecraft:arrow"] {
        let mut w = river(0, false);
        w.near.push(near(name, 7, Vec3::new(3.5, 2.7, 0.5)));
        assert_eq!(struck(&w), None, "{name}");
    }
    let mut w = river(0, false);
    w.near
        .push(near("minecraft:armor_stand", 7, Vec3::new(3.5, 2.0, 0.5)));
    assert_eq!(struck(&w), Some(7));
    w.marker = Some(7);
    assert_eq!(struck(&w), None, "nothing hits a marker");
}

#[test]
fn a_thrown_item_falls_before_it_moves() {
    let w = river(0, false);
    let mut ball: Entity<()> = spawned(crate::thing::throw_item_along(
        1,
        Throwable::Snowball,
        (Vec3::new(0.5, 3.0, 0.5), Vec3::new(1.0, 0.0, 0.0)),
        (1.5, 0.0),
        None,
        false,
        Rng::new(1),
    ));
    ball.tick_thing(&w, &mut Vec::new());
    let drag = f64::from(0.99f32);
    assert!(
        (ball.pos.x - 0.5 - 1.5 * drag).abs() < 1.0e-9,
        "{}",
        ball.pos.x
    );
    assert!(
        (ball.pos.y - 3.0 + 0.03 * drag).abs() < 1.0e-9,
        "{}",
        ball.pos.y
    );
}
