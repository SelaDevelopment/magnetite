// Unit tests of piglins and the items they want.

use super::*;
use crate::mob::pickup::tests::{item, mob};

#[test]
fn plugins_extend_what_it_trades_for_and_loves() {
    let mut p = mob("piglin");
    let list = |n: &str| Some(Tag::List(vec![Tag::String(n.into())]));
    p.set_kept(BARTER_LIST, list("minecraft:emerald"));
    p.set_kept(INTEREST_LIST, list("minecraft:diamond"));
    assert!(p.takes_gold(&item("emerald")));
    assert!(!p.takes_gold(&item("diamond")));
    assert!(p.piglin_loves(&item("diamond")));
}
