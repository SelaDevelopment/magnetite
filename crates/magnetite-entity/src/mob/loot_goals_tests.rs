// Unit tests of the goals that walk to items.

use super::*;
use crate::entity::GameOp;
use crate::item_info;
use crate::mob::equip::ominous_banner;
use crate::mob::pickup::tests::{Floor, dropped, item, mob};

#[test]
fn a_raider_walks_to_the_banner_and_puts_it_on() {
    let (w, mut p, mut fx) = (Floor::new(), mob("vindicator"), Vec::new());
    w.lay(50, ominous_banner(), Vec3::new(6.5, 0.0, 0.5));
    let mut g = LootGoal::Banner {
        banner: None,
        given_up: Vec::new(),
    };
    assert!(!g.can_use(&mut p, &w), "its wave has a leader");
    p.m().x.leaderless = true;
    assert!(g.can_use(&mut p, &w));
    g.start(&mut p, &w, &mut fx);
    assert!(g.can_continue(&mut p, &w));
    g.tick(&mut p, &w, &mut fx);
    assert!(fx.is_empty(), "not there yet");
    p.pos = Vec3::new(5.8, 0.0, 0.5);
    g.tick(&mut p, &w, &mut fx);
    assert!(p.wears_banner());
    assert!(
        fx.iter()
            .any(|f| matches!(f, Effect::Remove(50, crate::Gone::Pickup)))
    );
    let leads = |f: &Effect| matches!(f, Effect::Game(GameOp::RaidLeader { mob: 1 }));
    assert!(fx.iter().any(leads));
    assert!(!g.can_continue(&mut p, &w));
}

#[test]
fn a_fox_eats_the_food_in_its_mouth() {
    let (mut f, mut fx) = (mob("fox"), Vec::new());
    f.set_equipment(MAINHAND, item("rabbit_stew"));
    for _ in 0..600 {
        f.fox_tick(&mut fx);
    }
    assert!(!f.equipment(MAINHAND).is_empty());
    f.fox_tick(&mut fx);
    let left = f.equipment(MAINHAND);
    assert_eq!(item_info::item_name(left.item), "bowl");
}

#[test]
fn a_fox_with_an_empty_mouth_goes_for_items() {
    let (w, mut f, mut fx) = (Floor::new(), mob("fox"), Vec::new());
    w.lay(50, item("egg"), Vec3::new(4.5, 0.0, 0.5));
    let mut g = LootGoal::FoxSearch;
    let tries = (0..200).filter(|_| g.can_use(&mut f, &w)).count();
    assert!(tries > 0 && tries < 150, "it looks now and then");
    g.start(&mut f, &w, &mut fx);
    assert!(!f.m().nav.is_done());
    f.set_equipment(MAINHAND, item("egg"));
    assert!((0..200).all(|_| !g.can_use(&mut f, &w)));
}

#[test]
fn a_dolphin_plays_with_items_in_the_water() {
    let (w, mut d, mut fx) = (Floor::new(), mob("dolphin"), Vec::new());
    w.lay(50, item("cod"), Vec3::new(3.5, 0.0, 0.5));
    let mut g = LootGoal::DolphinFetch { wait: 0 };
    assert!(!g.can_use(&mut d, &w), "it lies on dry land");
    w.items.borrow_mut()[0].1.in_water = true;
    assert!(g.can_use(&mut d, &w));
    g.start(&mut d, &w, &mut fx);
    assert_eq!(d.m().nav.wanted(), Some([3, 0, 0]));
    d.set_equipment(MAINHAND, item("cod"));
    let mut play = LootGoal::DolphinPlay;
    assert!(play.can_use(&mut d, &w));
    play.tick(&mut d, &w, &mut fx);
    assert_eq!(dropped(&fx), ["cod"]);
    assert!(!play.can_continue(&mut d, &w));
}

#[test]
fn a_panda_sits_down_to_eat() {
    let (w, mut p, mut fx) = (Floor::new(), mob("panda"), Vec::new());
    let mut g = LootGoal::PandaSit { wait: 0 };
    assert!(!g.can_use(&mut p, &w));
    let plan = p.plan_pickup(&item("bamboo")).expect("it likes bamboo");
    assert!(p.plan_pickup(&item("dirt")).is_none());
    p.take_pickup(&plan, &item("bamboo"), &w, &mut fx);
    assert!(g.can_use(&mut p, &w));
    g.start(&mut p, &w, &mut fx);
    assert!(p.panda_sits());
    let mut chewed = false;
    for _ in 0..4000 {
        p.panda_tick(&w, &mut fx);
        chewed |= p.panda_bites() > 0;
        if p.equipment(MAINHAND).is_empty() {
            break;
        }
    }
    assert!(chewed && p.equipment(MAINHAND).is_empty());
    assert!(!p.panda_sits(), "it gets up after the meal");
}
