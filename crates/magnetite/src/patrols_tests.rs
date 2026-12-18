// In process checks of patrols near players.

use super::spawn;
use crate::mob_world::tests::{of_kind, world};
use magnetite_entity::Rng;
use magnetite_entity::mob::equip::{HEAD, is_ominous_banner};

/// Ticks of a day.
const DAY: i64 = 24_000;

#[test]
fn a_patrol_comes_with_its_captain_after_five_days() {
    let (mut s, id, y) = world("patrol-comes");
    s.game.world.set_day_time(1000);
    for seed in 0..8 {
        spawn(&mut s.game, &mut Rng::new(seed));
    }
    let pillagers = |s: &mut _| of_kind(s, "minecraft:pillager");
    assert!(pillagers(&mut s).is_empty(), "too early");
    s.game.world.set_day_time(DAY * 8 + 1000);
    spawn(&mut s.game, &mut Rng::new(4));
    let patrol = pillagers(&mut s);
    assert!(
        (2..=8).contains(&patrol.len()),
        "{} pillagers",
        patrol.len()
    );
    let player = s.game.entities.get(id).expect("player").pos;
    let mut captains = 0;
    for id in patrol {
        let e = s.game.entities.get(id).expect("a pillager");
        assert!(e.patrolling());
        assert_eq!(e.pos.y, f64::from(y));
        assert!(e.pos.distance_sqr(player) >= 400.0);
        if e.leads_patrol() {
            captains += 1;
            assert!(is_ominous_banner(&e.equipment(HEAD)));
            assert!(e.patrol_target().is_some());
        }
    }
    assert_eq!(captains, 1);
}

#[test]
fn patrols_keep_away_from_villages_and_from_spectators() {
    let (mut s, id, _) = world("patrol-village");
    s.game.world.set_day_time(DAY * 8 + 1000);
    let at = s.game.entities.get(id).expect("player").pos;
    let at = [at.x, at.y, at.z].map(|v| v.floor() as i32);
    let head = magnetite_block::state::with(
        magnetite_data::blocks::default_state("red_bed").expect("a bed"),
        "part",
        "head",
    );
    let pois = &mut s.game.dims.cur.pois;
    pois.changed(at, 0, head);
    assert!(pois.take(at), "a villager claims the bed");
    for seed in 0..8 {
        spawn(&mut s.game, &mut Rng::new(seed));
    }
    assert!(of_kind(&mut s, "minecraft:pillager").is_empty());
}
