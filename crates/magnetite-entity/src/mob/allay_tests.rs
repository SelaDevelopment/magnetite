// Unit tests of allays and the items they bring.

use super::*;
use crate::gameevent::containing;
use crate::mob::pickup::tests::{Floor, PLAYER, PLAYER_UUID, dropped, item, mob};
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
fn it_takes_one_item_and_remembers_who_gave_it() {
    let e = friend();
    assert_eq!(e.equipment(MAINHAND).count, 1);
    assert_eq!(e.liked_player(), Some(PLAYER_UUID));
}

#[test]
fn it_collects_whole_stacks_of_what_it_holds() {
    let mut e = friend();
    assert_eq!(collect(&mut e, &many("cookie", 40)), Some(0));
    assert_eq!(pockets(&e), 40);
    assert_eq!(
        collect(&mut e, &many("cookie", 40)),
        Some(16),
        "the stack is full"
    );
    assert_eq!(pockets(&e), 64);
    assert_eq!(collect(&mut e, &many("cookie", 1)), None);
    assert_eq!(collect(&mut e, &many("dirt", 1)), None);
}

#[test]
fn it_throws_one_item_at_a_time_to_its_player() {
    let mut e = friend();
    collect(&mut e, &many("cookie", 2));
    let level = Floor::new();
    level.player.set(Some(e.pos + Vec3::new(1.5, -1.0, 0.0)));
    let mut fx = Vec::new();
    e.allay_ai(&level, &mut fx);
    assert_eq!(dropped(&fx), ["cookie"]);
    assert_eq!(pockets(&e), 1);
    let thrown = fx.iter().find_map(|f| match f {
        Effect::Spawn(i) => i.item().and_then(|d| d.thrower),
        _ => None,
    });
    assert_eq!(thrown, Some(e.uuid));
    let told = fx.iter().any(|f| {
        matches!(f, Effect::Trigger { player: PLAYER, trigger, .. }
            if *trigger == "minecraft:allay_drop_item_on_block")
    });
    assert!(told, "the advancement hears about it");
    e.allay_ai(&level, &mut fx);
    assert_eq!(dropped(&fx).len(), 2);
    assert_eq!(pockets(&e), 0);
    assert_eq!(
        collect(&mut e, &many("cookie", 1)),
        None,
        "it rests after a throw"
    );
}

#[test]
fn it_flies_to_items_it_wants_and_back_to_its_player() {
    let mut e = friend();
    let level = Floor::new();
    let far = e.pos + Vec3::new(20.0, 0.0, 0.0);
    level.player.set(Some(far));
    e.age = 20;
    e.allay_ai(&level, &mut Vec::new());
    let goal = |e: &Entity<Infallible>| e.mob().and_then(|m| m.nav.wanted());
    assert!(goal(&e).is_some_and(|t| t[0] > 15), "to the player");
    let cookie = e.pos + Vec3::new(-6.0, 0.5, 0.0);
    level.lay(50, many("cookie", 1), cookie);
    e.allay_ai(&level, &mut Vec::new());
    assert_eq!(goal(&e), Some(containing(cookie.to_array())));
}

#[test]
fn an_empty_hand_gets_everything_back() {
    let mut e = friend();
    collect(&mut e, &many("cookie", 5));
    let mut fx = Vec::new();
    let back = e.allay_return(&mut fx).expect("the cookie");
    assert_eq!(back.count, 1);
    assert_eq!(dropped(&fx), ["cookie"]);
    assert_eq!(pockets(&e), 0);
    assert!(e.equipment(MAINHAND).is_empty());
    assert_eq!(e.liked_player(), None);
    assert!(e.allay_return(&mut fx).is_none());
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
fn it_leaves_everything_behind_when_it_dies() {
    let mut e = friend();
    collect(&mut e, &many("cookie", 5));
    let (mut out, mut worn) = (Vec::new(), Vec::new());
    e.allay_loot(&mut out, &mut worn);
    let counts: Vec<i32> = out.iter().map(|s| s.count).collect();
    assert_eq!(counts, [5, 1]);
    assert_eq!(worn, [MAINHAND]);
}

#[test]
fn its_player_can_not_hurt_it() {
    let mut e = friend();
    let mut src = DamageSource::player_attack(PLAYER, Vec3::ZERO);
    assert!(e.allay_spares(&src));
    src.attacker = Some(PLAYER + 1);
    assert!(!e.allay_spares(&src));
    src.attacker = Some(PLAYER);
    e.like_player(None);
    assert!(!e.allay_spares(&src));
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
