// Unit tests of nautilus food.

use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::equip::{BODY, SADDLE};
use crate::mob::{Cradle, MountUse, breed_child, new_mob};
use crate::physics::BlockView;
use crate::physics::tests::{TestWorld, item};
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{Holder, ItemStack, MetaValue};
use magnetite_protocol::{Decode, read_varint};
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

    // A pool of still water around the origin.
    fn pool() -> Self {
        let mut w = Self::new();
        let water = magnetite_data::blocks::default_state("water").unwrap();
        for x in -4..=4 {
            for y in 0..4 {
                for z in -4..=4 {
                    w.blocks.blocks.insert([x, y, z], water);
                }
            }
        }
        w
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

fn sounds(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|f| match f {
            Effect::Sound { packet, .. } => {
                let mut b = &packet[..];
                read_varint(&mut b).ok()?;
                let s = Sound::decode(&mut b).ok()?;
                match s.sound {
                    Holder::Reference(id) => magnetite_data::registries::SOUND_EVENT
                        .name(id as u32)
                        .map(str::to_owned),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

#[test]
fn wild_nautiluses_want_taming_food_and_tamed_ones_eat_fish() {
    let owner = uuid::Uuid::from_u128(7);
    let wild = nautilus("nautilus", 1, Vec3::ZERO);
    assert!(wild.nautilus_food(&item("pufferfish")));
    assert!(wild.nautilus_food(&item("pufferfish_bucket")));
    assert!(
        !wild.nautilus_food(&item("cod")),
        "only taming items while wild"
    );
    let tame = tamed("nautilus", 2, owner);
    assert!(tame.nautilus_tame());
    for fish in ["cod", "cooked_salmon", "tropical_fish_bucket", "pufferfish"] {
        assert!(tame.nautilus_food(&item(fish)), "{fish} feeds a tamed one");
    }
    assert!(!tame.nautilus_food(&item("wheat")));
    let mut baby = nautilus("nautilus", 3, Vec3::ZERO);
    baby.apply_age(-24000);
    assert!(baby.nautilus_food(&item("salmon")), "babies eat fish");
    let zombie = tamed("zombie_nautilus", 4, owner);
    assert!(zombie.nautilus_tame(), "zombie nautiluses tame too");
    assert!(zombie.nautilus_food(&item("cod")));
}

#[test]
fn tamed_adults_take_riders_and_saddles_give_steering() {
    let owner = uuid::Uuid::from_u128(7);
    let mut wild = nautilus("nautilus", 1, Vec3::ZERO);
    let empty = ItemStack::empty();
    assert_eq!(wild.mount_use(&empty, false, false), MountUse::Pass);
    let mut n = tamed("nautilus", 2, owner);
    assert_eq!(n.mount_use(&empty, false, false), MountUse::Ride);
    assert_eq!(n.mount_use(&empty, false, true), MountUse::Pass, "sneak");
    assert_eq!(
        n.mount_use(&item("cod"), true, false),
        MountUse::Pass,
        "food"
    );
    assert_eq!(n.mount_columns(), Some(0), "saddle and armor slots only");
    assert!(n.nautilus_can_use_slot());
    wild.apply_age(-100);
    assert!(!wild.nautilus_can_use_slot());
    n.passengers = vec![9];
    n.player_rider = true;
    assert!(
        !n.steered_by_rider(&[]),
        "no saddle, the nautilus swims on its own"
    );
    assert_eq!(
        n.mount_use(&empty, false, false),
        MountUse::Pass,
        "one rider"
    );
    n.set_equipment(SADDLE, item("saddle"));
    assert!(n.nautilus_saddled());
    assert!(n.steered_by_rider(&[]));
    assert!(crate::mob::is_mount("zombie_nautilus"));
}

#[test]
fn a_saddled_nautilus_dashes_and_waits_forty_ticks() {
    let w = World::new();
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(7));
    let mut fx = Vec::new();
    assert!(
        !n.nautilus_start_dash(1, &mut fx),
        "no dash without a saddle"
    );
    n.set_equipment(SADDLE, item("saddle"));
    assert!(
        !n.nautilus_start_dash(0, &mut fx),
        "a zero jump does nothing"
    );
    assert!(n.nautilus_start_dash(60, &mut fx));
    assert!(n.nautilus_dashing());
    assert_eq!(n.nautilus_dash_cooldown(), 40);
    assert_eq!(sounds(&fx), vec!["minecraft:entity.nautilus.dash_land"]);
    fx.clear();
    for t in 1..=40 {
        w.now.set(t);
        n.tick_nautilus(&w, &mut fx);
        assert_eq!(n.nautilus_dashing(), t < 7, "flag at tick {t}");
        if t < 40 {
            assert!(sounds(&fx).is_empty(), "no ready sound at tick {t}");
        }
    }
    assert_eq!(n.nautilus_dash_cooldown(), 0);
    assert_eq!(
        sounds(&fx),
        vec!["minecraft:entity.nautilus.dash_ready_land"]
    );
    let mut z = tamed("zombie_nautilus", 2, uuid::Uuid::from_u128(7));
    z.set_equipment(SADDLE, item("saddle"));
    fx.clear();
    assert!(z.nautilus_start_dash(1, &mut fx));
    assert_eq!(
        sounds(&fx),
        vec!["minecraft:entity.zombie_nautilus.dash_land"]
    );
}

#[test]
fn a_dash_under_water_uses_the_water_sounds() {
    let w = World::pool();
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(7));
    n.pos = Vec3::new(0.5, 1.0, 0.5);
    n.update_fluids(&w);
    n.set_equipment(SADDLE, item("saddle"));
    let mut fx = Vec::new();
    assert!(n.nautilus_start_dash(1, &mut fx));
    assert_eq!(sounds(&fx), vec!["minecraft:entity.nautilus.dash"]);
    assert_eq!(
        n.nautilus_saddle_sound(),
        "minecraft:item.nautilus_saddle_underwater_equip"
    );
}

#[test]
fn the_rider_breathes_while_riding() {
    let w = World::new();
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(7));
    let mut fx = Vec::new();
    n.tick_nautilus(&w, &mut fx);
    assert!(fx.is_empty(), "nobody rides");
    n.passengers = vec![9];
    n.player_rider = true;
    w.now.set(3);
    n.tick_nautilus(&w, &mut fx);
    let breath = magnetite_data::registries::MOB_EFFECT
        .id("breath_of_the_nautilus")
        .unwrap() as i32;
    let given = fx.iter().any(|f| {
        matches!(f, Effect::MobEffect(a)
            if a.target == 9 && a.spec.effect == breath && a.spec.duration == 60 && a.spec.ambient)
    });
    assert!(given, "the rider gets breath of the nautilus");
}

#[test]
fn babies_of_tamed_nautiluses_keep_the_owner() {
    let owner = uuid::Uuid::from_u128(42);
    let a = tamed("nautilus", 1, owner);
    let b = tamed("nautilus", 2, owner);
    let child: Entity<()> = spawned(breed_child(&a, &b, &Cradle::plain()).expect("a baby"));
    assert_eq!(child.owner_uuid(), Some(owner));
    assert!(child.nautilus_tame());
    assert!(child.mob().unwrap().x.age < 0);
    let wa = nautilus("nautilus", 3, Vec3::ZERO);
    let wb = nautilus("nautilus", 4, Vec3::ZERO);
    let wild: Entity<()> = spawned(breed_child(&wa, &wb, &Cradle::plain()).expect("a baby"));
    assert!(!wild.nautilus_tame());
    let za = tamed("zombie_nautilus", 5, owner);
    let zb = tamed("zombie_nautilus", 6, owner);
    assert!(
        breed_child(&za, &zb, &Cradle::plain()).is_none(),
        "zombie nautiluses never breed"
    );
}

#[test]
fn nautiluses_in_love_swim_together_and_breed() {
    let mut w = World::pool();
    let kind = magnetite_data::entities::by_name("nautilus").unwrap();
    w.near.push(NearEntity {
        id: 2,
        kind: kind.id,
        size: crate::Size::of_id(kind.id),
        pos: Vec3::new(2.5, 1.0, 0.5),
        alive: true,
        attackable: true,
        is_player: false,
        love: true,
        adult: true,
    });
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(7));
    n.pos = Vec3::new(0.5, 1.0, 0.5);
    n.m().x.love = 600;
    let mut fx = Vec::new();
    let mut bred = false;
    for t in 1..=120 {
        w.now.set(t);
        // Both rise in the water.
        w.near[0].pos.y = n.pos.y;
        n.tick_mob(&w, &mut fx);
        if fx.iter().any(|f| matches!(f, Effect::Breed { a: 1, b: 2 })) {
            bred = true;
            break;
        }
    }
    assert!(bred, "the two met and bred");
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
fn a_free_tamed_nautilus_makes_its_spot_home_and_moves_it_when_far() {
    let mut wild = nautilus("nautilus", 3, Vec3::new(0.5, 1.0, 0.5));
    wild.nautilus_check_restriction();
    assert_eq!(wild.nautilus_home(), None, "wild ones roam free");

    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(5));
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([0, 1, 0], 32)));
    assert!(n.nautilus_within_home([31, 1, 0]));
    assert!(!n.nautilus_within_home([32, 1, 0]));
    // Within radius plus eight the home stays.
    n.pos = Vec3::new(39.5, 1.0, 0.5);
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([0, 1, 0], 32)));
    n.pos = Vec3::new(40.5, 1.0, 0.5);
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([40, 1, 0], 32)));
    // A saddle shrinks the home to sixteen at once.
    n.set_equipment(SADDLE, item("saddle"));
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([40, 1, 0], 16)));
    assert!(n.nautilus_restricted(8.0));
    n.pos = Vec3::new(80.5, 1.0, 0.5);
    assert!(
        !n.nautilus_restricted(8.0),
        "too far for the home to limit a stroll"
    );
    // A rider keeps the old home in place.
    n.passengers.push(50);
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([40, 1, 0], 16)));
}

#[test]
fn a_leash_holds_the_nautilus_home_and_letting_go_clears_it() {
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(5));
    let mut fx = Vec::new();
    n.leash_to(60, &mut fx);
    let holder = crate::leash::Holder {
        pos: Vec3::new(3.5, 2.0, -1.5),
        yaw: 0.0,
        width: 0.6,
        height: 1.8,
        knot: false,
        id: 60,
        quad: false,
        motion: Vec3::ZERO,
    };
    n.tick_leash(Some(holder), &mut fx);
    assert_eq!(n.nautilus_home(), Some(([3, 2, -2], 5)));
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([3, 2, -2], 5)), "the lead rules");
    n.unleash(false, &mut fx);
    assert_eq!(n.nautilus_home(), None);
    n.nautilus_check_restriction();
    assert_eq!(n.nautilus_home(), Some(([0, 1, 0], 32)));
}

#[test]
fn the_home_is_saved_and_strolls_stay_inside_it() {
    let mut n = tamed("nautilus", 1, uuid::Uuid::from_u128(5));
    n.set_nautilus_home(Some(([0, 1, 0], 3)));
    let tag = crate::nbt::entity_to_nbt(&n).expect("saved");
    assert_eq!(tag.get("home_radius"), Some(&magnetite_nbt::Tag::Int(3)));
    let back: Entity<()> = spawned(crate::nbt::entity_from_tag(&tag, 7).expect("loaded"));
    assert_eq!(back.nautilus_home(), Some(([0, 1, 0], 3)));

    // A small home inside a wide pool keeps strolls near it.
    let mut n = nautilus("nautilus", 2, Vec3::new(0.5, 1.0, 0.5));
    n.set_nautilus_home(Some(([0, 1, 0], 3)));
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
            assert!(n.nautilus_within_home(p), "stroll to {p:?}");
            picked += 1;
        }
    }
    assert!(picked > 0, "it strolled at all");
}
