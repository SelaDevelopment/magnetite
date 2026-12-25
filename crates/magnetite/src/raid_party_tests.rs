// In process checks of raiders that join raids and of their weapons.

use super::{enchant_odds, enlist, gather, weapon};
use crate::mob_world::tests::world;
use crate::raids::{Raid, spawn_group, tick_raid};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::mob::equip::{HEAD, MAINHAND, is_ominous_banner};
use magnetite_inventory::stack::enchantments;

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
fn free_raiders_join_a_raid_next_to_them() {
    let (mut s, id, _) = world("raid-join");
    let at = place(&mut s, id);
    start(&mut s, at, 0);
    s.game.raids.cur_mut()[0].groups_spawned = 2;
    let spot = |dx: f64| [f64::from(at[0]) + dx, f64::from(at[1]), f64::from(at[2])];
    let mut add = |name: &str, dx: f64| {
        let why = SpawnReason::Natural;
        s.game.spawn_kind(name, spot(dx), why).expect("spawned")
    };
    let (pillager, witch) = (add("minecraft:pillager", 6.0), add("minecraft:witch", 5.0));
    let late = add("minecraft:evoker", 4.0);
    s.game.world.game_time = 41;
    gather(&mut s.game);
    assert!(s.game.raids.membership(pillager).is_none(), "once a second");
    // The called one joins at once.
    enlist(&mut s.game, late, pillager);
    assert!(s.game.raids.membership(late).is_none());
    s.game.world.game_time = 60;
    gather(&mut s.game);
    assert_eq!(s.game.raids.membership(pillager), Some((1, 2, false)));
    assert!(
        s.game.raids.membership(witch).is_none(),
        "wild witches stay"
    );
    let e = s.game.entities.get(pillager).expect("pillager");
    assert!(e.mob().is_some_and(|m| m.x.raid.is_some_and(|r| r.active)));
    enlist(&mut s.game, witch, pillager);
    assert!(s.game.raids.membership(witch).is_none());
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

#[test]
fn raiders_hear_that_the_village_lost() {
    let (mut s, id, _) = world("raid-lost");
    let at = place(&mut s, id);
    start(&mut s, at, 0);
    s.game.raids.cur_mut()[0].groups_spawned = 1;
    let pos = at.map(f64::from);
    let why = SpawnReason::Raid;
    let mob = s.game.spawn_kind("minecraft:pillager", pos, why);
    let mob = mob.expect("spawned");
    super::join(&mut s.game, 0, 1, mob);
    // Nobody lives here any more.
    s.game.tick = 40;
    tick_raid(&mut s.game, 0);
    super::tell(&mut s.game, 0);
    let e = s.game.entities.get(mob).expect("pillager");
    let raid = e.mob().and_then(|m| m.x.raid).expect("still in the raid");
    assert!(raid.lost && raid.over);
}

#[test]
fn later_waves_carry_better_weapons() {
    let level = |name: &str, wave: i32| {
        let w = weapon(name, wave, true).expect("a weapon");
        enchantments(&w, false).first().map(|e| e.level)
    };
    assert_eq!(level("pillager", 3), None);
    assert_eq!(level("pillager", 4), Some(1));
    assert_eq!(level("pillager", 6), Some(2));
    assert_eq!(level("vindicator", 1), Some(1));
    assert_eq!(level("vindicator", 6), Some(2));
    assert!(weapon("pillager", 6, false).is_none(), "keeps its crossbow");
    let plain = weapon("vindicator", 6, false).expect("an axe");
    assert!(enchantments(&plain, false).is_empty());
    assert!(weapon("witch", 6, true).is_none());
    assert_eq!((enchant_odds(1), enchant_odds(5)), (0.0, 0.75));
    assert_eq!(MAINHAND, 0);
}

#[test]
fn one_raider_takes_a_banner_that_many_want() {
    let (mut s, id, _) = world("raid-banner");
    let at = place(&mut s, id);
    let spot = [
        f64::from(at[0]) + 8.5,
        f64::from(at[1]),
        f64::from(at[2]) + 0.5,
    ];
    let raiders: Vec<i32> = (0..8)
        .map(|n| {
            // All of them reach the banner once it can be picked up.
            let far = if n & 1 == 0 { 1.2 } else { -1.2 };
            let [dx, dz] = if n & 2 == 0 { [far, 0.0] } else { [0.0, far] };
            let from = [spot[0] + dx, spot[1], spot[2] + dz];
            let why = SpawnReason::Natural;
            let r = s.game.spawn_kind("minecraft:vindicator", from, why);
            let r = r.expect("spawned");
            let e = s.game.entities.get_mut(r).expect("a raider");
            e.mob_mut().expect("a mob").x.leaderless = true;
            // Some come with a banner of their own.
            e.set_equipment(HEAD, magnetite_protocol::types::ItemStack::empty());
            r
        })
        .collect();
    let banner = magnetite_entity::mob::equip::ominous_banner();
    let rng = magnetite_entity::Rng::new(1);
    let pos = magnetite_entity::Vec3::new(spot[0], spot[1], spot[2]);
    let item = magnetite_entity::new_item(0, pos, banner, None, 20, rng);
    s.game.add_entity(magnetite_entity::spawned(item));
    let wearers = |s: &mut crate::game::test_server::TestServer| {
        let wears = |r: &&i32| {
            let e = s.game.entities.get(**r).expect("a raider");
            is_ominous_banner(&e.equipment(HEAD))
        };
        raiders.iter().filter(wears).count()
    };
    for _ in 0..100 {
        s.tick();
        assert!(wearers(&mut s) <= 1, "one banner for one head");
    }
    assert_eq!(wearers(&mut s), 1);
}
