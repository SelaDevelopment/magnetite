// Tests of experience orbs, trades and what villagers remember.

use super::*;
use crate::game::test_server::TestServer;
use crate::menu_asks::tests::server;
use crate::mob_world::tests::of_kind;
use magnetite_entity::OrbReason;

const ORB: &str = "minecraft:experience_orb";

// Value, merged count and origin of every orb.
fn orbs(s: &mut TestServer) -> Vec<(i32, i32, OrbOrigin)> {
    of_kind(s, ORB)
        .into_iter()
        .filter_map(|id| s.game.ent(id)?.orb().map(|o| (o.value, o.count, o.origin)))
        .collect()
}

// A point far from the player who would pick orbs up.
fn far(s: &mut TestServer, id: i32) -> Vec3 {
    let p = s.game.ent(id).expect("player").pos;
    Vec3::new(p.x + 9.5, p.y, p.z + 0.5)
}

#[test]
fn experience_splits_into_orbs_that_know_their_origin() {
    let (mut s, id) = server("orb-origin");
    let at = far(&mut s, id);
    let me = s.game.ent(id).expect("player").uuid;
    let from = uuid::Uuid::from_u128(7);
    let award = Award::new(at, 20, OrbReason::EntityDeath).by(Some(id), Some(from));
    s.game.award(award);
    let origin = OrbOrigin {
        reason: OrbReason::EntityDeath,
        trigger: Some(me),
        source: Some(from),
    };
    assert_eq!(orbs(&mut s), [(17, 1, origin), (3, 1, origin)]);
    // The save keeps it.
    let first = of_kind(&mut s, ORB)[0];
    let tag = magnetite_entity::nbt::entity_to_nbt(s.game.ent(first).expect("orb")).expect("tag");
    let back = magnetite_entity::nbt::entity_from_nbt(ORB, at, &tag, 999).expect("orb");
    assert_eq!(back.orb().map(|o| o.origin), Some(origin));
}
