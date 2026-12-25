// Unit tests of the fireball flight.

use super::START_ACCEL;
use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::thing::{ThingKind, Throwable, new_fireball, throw_item};
use magnetite_data::entities;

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

// Ticks until the fireball is gone or turned.
fn fly(e: &mut Entity<()>, w: &World, fx: &mut Vec<Effect>, most: i32) {
    for _ in 0..most {
        e.tick_thing(w, fx);
        if e.removed || e.vel.x < 0.0 {
            return;
        }
    }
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
