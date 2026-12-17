use crate::entity::{DamageSource, Effect, Entity, spawned};
use crate::entity_events::Burner;
use crate::gameevent::GameEvent;
use crate::math::{Rng, Vec3};
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::ItemStack;

fn item(name: &str) -> Entity<()> {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    let stack = ItemStack::new(id as i32, 1);
    spawned(crate::new_item(4, Vec3::ZERO, stack, None, 10, Rng::new(3)))
}

fn asked() -> usize {
    let fired = fake::fired();
    fired.iter().filter(|(k, _)| *k == ids::COMBUST).count()
}

#[test]
fn fire_asks_every_time_and_lava_only_before_something_burns() {
    fake::listen();
    let at = Burner::Block([0, 0, 0]);
    let mut e = item("minecraft:stick");
    fake::answer(ids::COMBUST, vec![CANCELLED]);
    e.combust_thing(160, at, false);
    assert_eq!((asked(), e.burn_ticks()), (1, Some(0)), "a plugin said no");
    fake::clear_answers();
    e.combust_thing(160, at, false);
    e.combust_thing(160, at, false);
    assert_eq!((asked(), e.burn_ticks()), (2, Some(160)));
    e.combust_thing(300, at, true);
    assert_eq!((asked(), e.burn_ticks()), (0, Some(300)));
    let mut tough = item("minecraft:netherite_ingot");
    tough.combust_thing(160, at, false);
    assert_eq!((asked(), tough.burn_ticks()), (0, Some(0)));
    fake::clear_answers();
}

#[test]
fn a_burning_item_loses_health_once_a_second() {
    let w = TestWorld::default();
    let mut fx = Vec::new();
    let mut e = item("minecraft:stick");
    e.set_burn(100);
    for _ in 0..21 {
        e.tick_burn(&w, &mut fx);
    }
    assert_eq!(e.item().map(|i| i.health), Some(3));
    for _ in 0..60 {
        e.tick_burn(&w, &mut fx);
    }
    assert!(e.removed, "five points of health last five seconds");
    let mut wet = item("minecraft:stick");
    wet.set_burn(100);
    wet.in_water = true;
    wet.tick_burn(&w, &mut fx);
    assert_eq!(wet.burn_ticks(), Some(0), "water puts it out");
}

#[test]
fn lava_spares_items_that_resist_it() {
    let lava = DamageSource::named("lava");
    let mut fx: Vec<Effect> = Vec::new();
    let mut tough = item("minecraft:netherite_ingot");
    assert!(!tough.hurt(&lava, 4.0, 0, &mut fx) && !tough.removed);
    let blast = DamageSource::named("explosion");
    assert!(tough.hurt(&blast, 9.0, 0, &mut fx) && tough.removed);
    let mut stick = item("minecraft:stick");
    assert!(stick.hurt(&lava, 4.0, 0, &mut fx));
    assert!(stick.hurt(&lava, 4.0, 0, &mut fx) && stick.removed);
}

#[test]
fn mobs_spare_items_without_mob_griefing() {
    let blow = DamageSource::mob_attack(9, Vec3::ZERO);
    let mut fx: Vec<Effect> = Vec::new();
    let mut stick = item("minecraft:stick");
    crate::drop_rules::set_mob_griefing(false);
    let spared = !stick.hurt(&blow, 1.0, 0, &mut fx);
    crate::drop_rules::set_mob_griefing(true);
    assert!(spared && stick.hurt(&blow, 1.0, 0, &mut fx));
}

#[test]
fn frames_name_who_changed_them() {
    let mut frame = spawned::<()>(crate::new_frame(0, false, [0; 3], 3, Rng::new(4)));
    let stick = item("minecraft:stick")
        .item()
        .expect("an item")
        .stack
        .clone();
    let mut fx = Vec::new();
    assert_eq!(frame.frame_use(7, &stick, &mut fx), Some(true));
    assert_eq!(frame.frame_use(7, &stick, &mut fx), Some(false));
    assert!(frame.hurt(&DamageSource::mob_attack(9, frame.pos), 1.0, 0, &mut fx));
    let by = fx.iter().filter_map(|f| match f {
        Effect::GameEvent(e) if e.event == GameEvent::BlockChange => e.source.map(|s| s.id),
        _ => None,
    });
    assert_eq!(by.collect::<Vec<_>>(), [7, 7, 9]);
}

#[test]
fn lightning_adds_one_tick_of_fire() {
    let mut e = item("minecraft:stick");
    e.singe();
    assert_eq!(e.burn_ticks(), Some(1));
    e.set_burn(50);
    e.singe();
    assert_eq!(e.burn_ticks(), Some(51));
}
