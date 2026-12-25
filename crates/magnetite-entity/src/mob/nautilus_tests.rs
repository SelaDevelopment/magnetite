// Unit tests of nautilus food.

use crate::entity::{Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::equip::{BODY, SADDLE};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::{TestWorld, item};
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;

struct World {
    blocks: TestWorld,
    now: Cell<u64>,
    near: Vec<NearEntity>,
}

impl World {
    fn new() -> Self {
        Self {
            blocks: TestWorld::default(),
            now: Cell::new(0),
            near: Vec::new(),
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
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn entities_near(&self, _area: &crate::math::Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.iter().copied());
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.near.iter().copied().find(|n| n.id == id)
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.entity(id).map(|n| NearPlayer {
            id,
            pos: n.pos,
            eye_height: f64::from(n.size.height) * 0.85,
            attackable: n.attackable,
        })
    }
}

fn nautilus(name: &str, id: i32, pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    spawned(new_mob(id, kind, pos, Rng::new(11)).unwrap())
}

fn tamed(name: &str, id: i32, owner: uuid::Uuid) -> Entity<()> {
    let mut n = nautilus(name, id, Vec3::new(0.5, 1.0, 0.5));
    assert!(n.tame(50));
    n.set_owner_uuid(owner);
    n
}

#[test]
fn a_tamed_nautilus_keeps_owner_gear_and_love_through_a_save() {
    let owner = uuid::Uuid::from_u128(99);
    let mut n = tamed("nautilus", 1, owner);
    n.set_equipment(SADDLE, item("saddle"));
    n.set_equipment(BODY, item("golden_nautilus_armor"));
    n.m().x.love = 321;
    let tag = crate::nbt::entity_to_nbt(&n).expect("saved");
    let back: Entity<()> = spawned(crate::nbt::entity_from_tag(&tag, 7).expect("loaded"));
    assert!(back.is_nautilus());
    assert_eq!(back.owner_uuid(), Some(owner));
    assert!(back.nautilus_tame());
    assert!(back.nautilus_saddled());
    assert_eq!(
        back.equipment(BODY).item,
        item("golden_nautilus_armor").item
    );
    assert_eq!(back.mob().unwrap().x.love, 321);
    let mut z = tamed("zombie_nautilus", 2, owner);
    let warm = magnetite_data::network::registry("minecraft:zombie_nautilus_variant")
        .and_then(|r| r.id_of("minecraft:warm"))
        .expect("warm variant") as i32;
    let index = magnetite_data::entity_data::zombie_nautilus::DATA_VARIANT_ID.index;
    z.meta.set(index, MetaValue::ZombieNautilusVariant(warm));
    let tag = crate::nbt::entity_to_nbt(&z).expect("saved");
    let back: Entity<()> = spawned(crate::nbt::entity_from_tag(&tag, 8).expect("loaded"));
    assert_eq!(
        back.meta.get(index),
        Some(&MetaValue::ZombieNautilusVariant(warm))
    );
    assert_eq!(back.owner_uuid(), Some(owner));
}

#[test]
fn the_home_is_saved_and_strolls_stay_inside_it() {
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(5));
    n.set_mob_home(Some(([0, 1, 0], 3)));
    let tag = crate::nbt::entity_to_nbt(&n).expect("saved");
    assert_eq!(tag.get("home_radius"), Some(&magnetite_nbt::Tag::Int(3)));
    let back: Entity<()> = spawned(crate::nbt::entity_from_tag(&tag, 7).expect("loaded"));
    assert_eq!(back.mob_home(), Some(([0, 1, 0], 3)));

    // A small home inside a wide pool keeps strolls near it.
    let mut n = nautilus("nautilus", 2, Vec3::new(0.5, 1.0, 0.5));
    n.set_mob_home(Some(([0, 1, 0], 3)));
    let mut w = World::new();
    let water = magnetite_data::blocks::default_state("water").unwrap();
    for x in -12..=12 {
        for y in -3..6 {
            for z in -12..=12 {
                w.blocks.blocks.insert([x, y, z], water);
            }
        }
    }
    let mut fx = Vec::new();
    let mut picked = 0;
    for t in 1..=400 {
        w.now.set(t);
        n.tick_mob(&w, &mut fx);
        if let Some(p) = n.mob().and_then(|m| m.nav.wanted()) {
            assert!(n.within_home(p), "stroll to {p:?}");
            picked += 1;
        }
    }
    assert!(picked > 0, "it strolled at all");
}
