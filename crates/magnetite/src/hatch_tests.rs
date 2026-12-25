// Checks of the mobs that summons and spawn eggs and dispensers bring into a world.

use super::tests::{of_kind, world};
use crate::game::test_server::TestServer;
use magnetite_data::entity_data::{horse, llama};
use magnetite_protocol::types::MetaValue;
use std::collections::HashSet;

const HORSE: &str = "minecraft:horse";

fn looks(s: &mut TestServer, kind: &str, index: u8) -> HashSet<i32> {
    of_kind(s, kind)
        .into_iter()
        .filter_map(|id| s.game.ent(id))
        .map(|e| match e.meta.get(index) {
            Some(MetaValue::Int(v)) => *v,
            _ => 0,
        })
        .collect()
}

fn run(s: &mut TestServer, line: &str) {
    s.game.run_command(None, line);
}

#[test]
fn summoned_mobs_differ_unless_their_data_is_given() {
    let (mut s, _, y) = world("hatch-summon");
    for _ in 0..20 {
        run(&mut s, &format!("summon horse 2 {y} 2"));
        run(&mut s, &format!("summon trader_llama 2 {y} 2"));
    }
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert!(coats.len() > 2, "{coats:?}");
    let wool = looks(
        &mut s,
        "minecraft:trader_llama",
        llama::DATA_VARIANT_ID.index,
    );
    assert!(wool.len() > 1, "{wool:?}");

    let (mut s, _, y) = world("hatch-summon-data");
    for _ in 0..20 {
        run(&mut s, &format!("summon horse 2 {y} 2 {{Tame:1b}}"));
    }
    assert_eq!(of_kind(&mut s, HORSE).len(), 20);
    let coats = looks(&mut s, HORSE, horse::DATA_ID_TYPE_VARIANT.index);
    assert_eq!(coats, HashSet::from([0]));
}
