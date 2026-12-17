// Unit tests of the owners mobs keep.

use crate::entity::{Entity, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::nbt::{entity_from_nbt, entity_to_nbt};
use crate::physics::BlockView;
use uuid::Uuid;

const EVOKER: Uuid = Uuid::from_u128(77);

// An evoker with this id stands around.
struct Around(Option<i32>);

impl BlockView for Around {
    fn block(&self, _: i32, _: i32, _: i32) -> u32 {
        0
    }
}

impl Level for Around {
    fn tick(&self) -> u64 {
        1
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        (self.0 == Some(id)).then_some(EVOKER)
    }
    fn find_uuid(&self, _: Vec3, uuid: Uuid) -> Option<i32> {
        self.0.filter(|_| uuid == EVOKER)
    }
}

fn vex() -> Entity<()> {
    let kind = magnetite_data::entities::by_name("vex").expect("a type");
    spawned(crate::mob::new_mob(3, kind, Vec3::ZERO, Rng::new(1)).expect("a vex"))
}

#[test]
fn a_vex_finds_its_summoner_again_after_a_load() {
    let mut e = vex();
    e.mob_mut().expect("mob").x.owner = Some(40);
    e.resolve_mob_owner(&Around(Some(40)));
    let saved = entity_to_nbt(&e).expect("saved");
    assert!(saved.contains_key("owner"));
    let back = entity_from_nbt("minecraft:vex", Vec3::ZERO, &saved, 4);
    let mut back = back.expect("loaded");
    assert_eq!(back.mob().expect("mob").x.owner, None);
    back.resolve_mob_owner(&Around(None));
    assert_eq!(back.mob().expect("mob").x.owner, None);
    back.resolve_mob_owner(&Around(Some(9)));
    assert_eq!(back.mob().expect("mob").x.owner, Some(9));
}
