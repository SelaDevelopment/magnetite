// Unit tests of allays and the items they bring.

use super::*;
use crate::mob::pickup::tests::{Floor, PLAYER, PLAYER_UUID, item, mob};
use crate::nbt::{entity_from_tag, entity_to_nbt};
use crate::plugin_hooks::{CANCELLED, fake, ids};
use std::convert::Infallible;

type Mob = Entity<Infallible>;

fn many(name: &str, count: i32) -> ItemStack {
    let mut s = item(name);
    s.count = count;
    s
}

// An allay that holds a cookie for the player.
fn friend() -> Mob {
    let mut e = mob("allay");
    e.m().x.persistent = true;
    let cookie = many("cookie", 3);
    assert!(e.allay_accept((PLAYER, PLAYER_UUID), &cookie, &mut Vec::new()));
    e
}

fn pockets(e: &Mob) -> i32 {
    let items = e.carried_items().expect("an inventory");
    items.iter().map(|s| s.count).sum()
}

fn collect(e: &mut Mob, s: &ItemStack) -> Option<i32> {
    let plan = e.plan_pickup(s)?;
    let left = plan.left;
    e.take_pickup(&plan, s, &Floor::new(), &mut Vec::new());
    Some(left)
}

#[test]
fn it_remembers_everything_after_a_restart() {
    let mut e = friend();
    collect(&mut e, &many("cookie", 5));
    e.allay().note_block = Some([3, 4, 5]);
    e.allay().note_cooldown = 70;
    e.allay().pickup_rest = 30;
    let tag = entity_to_nbt(&e).expect("a save");
    let back = entity_from_tag(&tag, 4).expect("an allay");
    assert_eq!(back.liked_player(), Some(PLAYER_UUID));
    assert_eq!(pockets(&back), 5);
    let a = back.allay_state().expect("its state");
    assert_eq!(a.note_block, Some([3, 4, 5]));
    assert_eq!((a.note_cooldown, a.pickup_rest), (70, 30));
}

#[test]
fn plugins_may_keep_it_from_fetching_an_item() {
    fake::listen();
    let level = Floor::new();
    let fetches = || {
        let mut e = friend();
        e.age = 20;
        level.lay(50, many("cookie", 1), e.pos + Vec3::new(-6.0, 0.5, 0.0));
        e.allay_ai(&level, &mut Vec::new());
        e.mob().and_then(|m| m.nav.wanted()).is_some()
    };
    fake::answer(ids::ENTITY_TARGET, vec![CANCELLED]);
    assert!(!fetches());
    assert!(fake::fired().iter().any(|f| f.0 == ids::ENTITY_TARGET));
    fake::clear_answers();
    assert!(fetches());
}
