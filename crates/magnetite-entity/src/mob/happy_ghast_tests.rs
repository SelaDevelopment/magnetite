// Unit tests of happy ghasts and ghastlings.

use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;

fn ghast(pos: Vec3) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:happy_ghast").unwrap();
    spawned(new_mob(7, kind, pos, Rng::new(3)).unwrap())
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
