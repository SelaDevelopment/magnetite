// Unit tests of the sounds of mobs and of the experience they give.

use super::Voice;
use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::tests::TestWorld;
use crate::sound::sound_id;
use std::convert::Infallible;

#[test]
fn every_sound_of_a_mob_exists() {
    let world = TestWorld::default();
    for kind in (0..).map_while(magnetite_data::entities::by_id) {
        for (baby, wet) in [(false, false), (true, false), (false, true), (true, true)] {
            let at = Vec3::new(0.5, 0.0, 0.5);
            let Some(e) = new_mob(7, kind, at, Rng::new(9)) else {
                continue;
            };
            let mut e: Entity<Infallible> = spawned(e);
            if baby {
                e.make_baby();
            }
            e.in_water = wet;
            e.water_height = if wet { 9.0 } else { 0.0 };
            for target in [None, Some(3)] {
                e.m().x.target = target;
                let mut names = vec![e.voice(Voice::Hurt), e.voice(Voice::Death)];
                names.extend(e.voices().map(Some).map(|n| n.filter(|n| !n.is_empty())));
                let said: Vec<_> = (0..40).filter_map(|_| e.ambient_voice(&world)).collect();
                for n in names
                    .into_iter()
                    .flatten()
                    .chain(said.iter().map(String::as_str))
                {
                    assert!(sound_id(n).is_some(), "{} says {n}", kind.name);
                }
            }
            assert!(e.voice_volume() > 0.0);
        }
    }
}
