// Unit tests of rain, water damage, the wolf shake, ravagers, hoglins, armadillos and turtles.

use super::new_mob;
use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};

fn mob(name: &str, pos: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let mut e = spawned(new_mob(1, kind, pos, Rng::new(seed)).unwrap());
    e.on_ground = true;
    e
}

#[test]
fn ravager_timers_and_turtle_home_are_saved() {
    let mut r = mob("ravager", Vec3::new(0.5, 0.0, 0.5), 7);
    if let Some(s) = r.stun_mut() {
        s.stunned = 12;
        s.roar = 3;
    }
    let mut tag = magnetite_nbt::Compound::new();
    r.save_mob(&mut tag);
    let mut back = mob("ravager", Vec3::new(0.5, 0.0, 0.5), 8);
    back.load_mob(&tag);
    assert_eq!(back.stun_state().unwrap().stunned, 12);
    assert_eq!(back.stun_state().unwrap().roar, 3);

    let mut t = mob("turtle", Vec3::new(10.5, 4.0, -3.5), 9);
    assert_eq!(
        t.home_state().unwrap().pos,
        [10, 4, -4],
        "home is where it spawned"
    );
    t.set_has_egg(true);
    let mut tag = magnetite_nbt::Compound::new();
    t.save_mob(&mut tag);
    let mut back = mob("turtle", Vec3::new(0.5, 0.0, 0.5), 10);
    back.load_mob(&tag);
    assert_eq!(back.home_state().unwrap().pos, [10, 4, -4]);
    assert!(back.has_egg());
}
