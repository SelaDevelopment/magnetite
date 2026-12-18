// Unit tests of piglins and the items they want.

use super::*;
use crate::entity::DamageSource;
use crate::mob::equip::HEAD;
use crate::mob::pickup::tests::{Floor, PLAYER, dropped, item, mob};
use std::convert::Infallible;

fn run(e: &mut Entity<Infallible>, w: &Floor, ticks: u64, fx: &mut Vec<Effect>) {
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.piglin_tick(w, fx);
    }
}

fn baby() -> Entity<Infallible> {
    let mut p = mob("piglin");
    p.apply_age(-1);
    p
}

fn take(e: &mut Entity<Infallible>, name: &str, w: &Floor, fx: &mut Vec<Effect>) -> bool {
    let s = item(name);
    let Some(plan) = e.plan_pickup(&s) else {
        return false;
    };
    e.take_pickup(&plan, &s, w, fx);
    true
}

fn offhand(e: &Entity<Infallible>) -> &'static str {
    let s = e.equipment(OFFHAND);
    if s.is_empty() { "" } else { item_name(s.item) }
}

#[test]
fn gold_is_admired_then_traded_to_the_player() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    w.player.set(Some(Vec3::new(4.5, 0.0, 0.5)));
    assert!(p.takes_gold(&item("gold_ingot")));
    assert!(!p.takes_gold(&item("gold_block")));
    p.admire_item(item("gold_ingot"), &mut fx);
    assert!(!p.takes_gold(&item("gold_ingot")), "it is busy");
    assert_eq!(offhand(&p), "gold_ingot");
    run(&mut p, &w, 118, &mut fx);
    assert!(dropped(&fx).is_empty());
    run(&mut p, &w, 1, &mut fx);
    assert_eq!(offhand(&p), "");
    assert!(!dropped(&fx).is_empty(), "goods for the gold");
    let toward = fx.iter().any(|f| match f {
        Effect::Spawn(e) => e.vel.x > 0.2,
        _ => false,
    });
    assert!(toward, "thrown at the player");
    assert!(!p.mob().unwrap().x.persistent);
}

#[test]
fn a_hit_ends_the_admiring_and_players_offend() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    w.player.set(Some(Vec3::new(4.5, 0.0, 0.5)));
    p.admire_item(item("gold_ingot"), &mut fx);
    let hit = DamageSource {
        attacker: Some(PLAYER),
        ..DamageSource::plain("minecraft:player_attack")
    };
    p.hurt(&hit, 1.0, 5, &mut fx);
    fx.clear();
    run(&mut p, &w, 1, &mut fx);
    assert!(!p.admiring());
    assert_eq!(offhand(&p), "");
    assert!(dropped(&fx).is_empty(), "the gold is lost without a trade");
    assert!(!p.takes_gold(&item("gold_ingot")));
    run(&mut p, &w, 400, &mut fx);
    assert!(p.takes_gold(&item("gold_ingot")));
}

#[test]
fn loved_gold_is_kept_and_worn() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    assert!(take(&mut p, "golden_helmet", &w, &mut fx));
    assert!(p.admiring());
    assert_eq!(offhand(&p), "golden_helmet");
    assert!(!take(&mut p, "gold_block", &w, &mut fx), "one at a time");
    run(&mut p, &w, 119, &mut fx);
    assert_eq!(offhand(&p), "");
    assert_eq!(item_name(p.equipment(HEAD).item), "golden_helmet");
    assert!(take(&mut p, "gold_block", &w, &mut fx));
    p.set_equipment(MAINHAND, item("golden_sword"));
    run(&mut p, &w, 119, &mut fx);
    let bag = p.carried_items().unwrap();
    assert_eq!(item_name(bag[0].item), "gold_block");
}

#[test]
fn food_is_eaten_once_in_a_while() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    p.set_equipment(MAINHAND, item("golden_sword"));
    assert!(take(&mut p, "porkchop", &w, &mut fx));
    assert!(!take(&mut p, "porkchop", &w, &mut fx), "it is full");
    run(&mut p, &w, 200, &mut fx);
    assert!(take(&mut p, "porkchop", &w, &mut fx));
    assert!(dropped(&fx).is_empty());
    assert!(!take(&mut p, "soul_torch", &w, &mut fx), "it fears that");
    assert!(!take(&mut p, "dirt", &w, &mut fx));
}

#[test]
fn babies_never_trade() {
    let (w, mut p, mut fx) = (Floor::new(), baby(), Vec::new());
    assert!(!p.takes_gold(&item("gold_ingot")));
    assert!(take(&mut p, "gold_ingot", &w, &mut fx));
    p.set_equipment(MAINHAND, item("stick"));
    run(&mut p, &w, 119, &mut fx);
    assert_eq!(item_name(p.equipment(MAINHAND).item), "gold_ingot");
    assert!(!take(&mut p, "leather", &w, &mut fx));
}

#[test]
fn it_walks_to_gold_in_sight_and_gives_up_after_a_while() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    w.lay(50, item("gold_ingot"), Vec3::new(15.5, 0.0, 0.5));
    run(&mut p, &w, 20, &mut fx);
    assert!(!p.admiring(), "too far");
    w.items.borrow_mut()[0].1.pos.x = 6.5;
    run(&mut p, &w, 20, &mut fx);
    assert!(p.admiring());
    assert_eq!(p.admired_item(&w), Some(Vec3::new(6.5, 0.0, 0.5)));
    w.items.borrow_mut().clear();
    run(&mut p, &w, 21, &mut fx);
    assert!(!p.admiring(), "somebody took it");
}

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

#[test]
fn a_zombifying_piglin_gives_up_its_things() {
    let (w, mut p, mut fx) = (Floor::new(), mob("piglin"), Vec::new());
    p.set_equipment(MAINHAND, item("golden_sword"));
    take(&mut p, "gold_nugget", &w, &mut fx);
    p.admire_item(item("gold_ingot"), &mut fx);
    let names: Vec<_> = p
        .piglin_gives_up()
        .iter()
        .map(|s| item_name(s.item))
        .collect();
    assert_eq!(names, ["gold_ingot", "gold_nugget"]);
    assert_eq!(item_name(p.equipment(MAINHAND).item), "golden_sword");
}
