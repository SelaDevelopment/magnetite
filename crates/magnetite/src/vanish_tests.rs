// Mobs vanish far from the players that keep them around.

use crate::game::test_server::TestServer;
use crate::mob_world::tests::{of_kind, world};

const COD: &str = "minecraft:cod";

// Puts a cod this far from the player and tells whether it stays.
fn stays(s: &mut TestServer, id: i32, distance: f64) -> bool {
    let at = s.game.entities.get(id).expect("player").pos;
    let cod = s.game.summon(COD, [at.x + distance, at.y, at.z]);
    let cod = cod.expect("a cod");
    let e = s.game.entities.get_mut(cod).expect("cod");
    e.mob_mut().expect("mob").x.persistent = false;
    (0..3).for_each(|_| s.tick());
    of_kind(s, COD).contains(&cod)
}

#[test]
fn small_fish_vanish_far_from_players_that_count() {
    let (mut s, id, _) = world("vanish-cod");
    assert!(stays(&mut s, id, 50.0));
    assert!(!stays(&mut s, id, 70.0));
    let p = s.game.entities.get_mut(id).expect("player");
    p.player_mut().expect("player").plugin.affects_spawning = false;
    assert!(stays(&mut s, id, 70.0), "nobody counts");
}
