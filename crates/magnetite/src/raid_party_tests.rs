// In process checks of raiders that join raids and of their weapons.

use crate::mob_world::tests::world;
use crate::raids::{Raid, spawn_group};
use magnetite_entity::mob::equip::{HEAD, is_ominous_banner};

fn place(s: &mut crate::game::test_server::TestServer, id: i32) -> [i32; 3] {
    let p = s.game.entities.get(id).expect("player").pos;
    s.game.raids.active = s.game.dims.active;
    [p.x, p.y, p.z].map(|v| v.floor() as i32)
}

// A running raid around a block.
fn start(s: &mut crate::game::test_server::TestServer, at: [i32; 3], omen: i32) {
    let mut raid = Raid::new(at, 3);
    raid.id = 1;
    raid.omen_level = omen;
    raid.cooldown = 0;
    s.game.raids.cur_mut().push(raid);
}

#[test]
fn a_wave_brings_its_captain_and_seats_its_riders() {
    let (mut s, id, _) = world("raid-wave");
    let at = place(&mut s, id);
    start(&mut s, at, 2);
    s.game.raids.cur_mut()[0].groups_spawned = 4;
    spawn_group(&mut s.game, 0, at);
    let r = &s.game.raids.cur()[0];
    assert_eq!(r.groups_spawned, 5);
    let ids = r.raiders[&5].clone();
    let captain = r.leaders[&5];
    let e = s.game.entities.get(captain).expect("captain");
    assert!(e.leads_patrol() && is_ominous_banner(&e.equipment(HEAD)));
    let mut ravagers = 0;
    for id in ids {
        let e = s.game.entities.get(id).expect("raider");
        if e.kind.name == "minecraft:ravager" {
            ravagers += 1;
            let rider = *e.passengers.first().expect("a rider");
            let rider = s.game.entities.get(rider).expect("rider");
            assert_eq!(rider.kind.name, "minecraft:pillager");
        }
    }
    assert!(ravagers > 0, "wave five has a ravager");
}
