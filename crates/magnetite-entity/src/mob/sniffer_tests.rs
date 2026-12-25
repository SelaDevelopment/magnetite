// Unit tests of the sniffer brain.

use super::*;
use crate::entity::spawned;
use crate::math::Rng;
use crate::mob::new_mob;

fn sniffer() -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:sniffer").unwrap();
    spawned(new_mob(9, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(5)).unwrap())
}

#[test]
fn explored_spots_and_cooldown_survive_a_save() {
    let mut s = sniffer();
    {
        let b = s.sniffer();
        b.explored = vec![([3, -1, 4], 0), ([1, 2, 3], 1)];
        b.sniff_cooldown = 500;
    }
    let mut tag = Compound::new();
    s.save_mob(&mut tag);
    let mut back = sniffer();
    back.load_mob(&tag);
    let b = back.sniffer_brain().unwrap();
    assert_eq!(b.explored, vec![([3, -1, 4], 0), ([1, 2, 3], 1)]);
    assert_eq!(b.sniff_cooldown, 500);
}
