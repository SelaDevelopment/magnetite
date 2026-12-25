use crate::entity::{DamageSource, Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_data::registries::ITEM;
use magnetite_protocol::types::ItemStack;

fn pillager(held: Option<&str>) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:pillager").unwrap();
    let mut e: Entity<()> = spawned(new_mob(1, kind, Vec3::ZERO, Rng::new(5)).unwrap());
    if let Some(item) = held {
        let id = ITEM.id(item).unwrap() as i32;
        e.set_equipment(1, ItemStack::new(id, 1));
    }
    e
}

fn strike(e: &mut Entity<()>, kind: &str) {
    e.hurt(&DamageSource::named(kind), 1000.0, 100, &mut Vec::new());
}

#[test]
fn a_held_totem_saves_a_mob_once() {
    let mut e = pillager(Some("totem_of_undying"));
    strike(&mut e, "generic");
    assert!(e.is_alive());
    assert!(e.equipment(1).is_empty(), "the totem is used up");
    for name in ["regeneration", "absorption", "fire_resistance"] {
        assert!(e.has_mob_effect(name), "{name}");
    }
    let mut empty = pillager(None);
    strike(&mut empty, "generic");
    assert!(!empty.is_alive());
    let mut void = pillager(Some("totem_of_undying"));
    strike(&mut void, "out_of_world");
    assert!(!void.is_alive(), "the void ignores totems");
}

#[test]
fn plugins_decide_about_dying_mobs() {
    fake::listen();
    fake::fired();
    fake::answer(ids::RESURRECT, vec![0]);
    let mut e = pillager(None);
    strike(&mut e, "generic");
    assert!(e.is_alive(), "a plugin may save a mob without a totem");
    fake::answer(ids::RESURRECT, vec![CANCELLED]);
    let mut e = pillager(Some("totem_of_undying"));
    strike(&mut e, "generic");
    assert!(!e.is_alive());
    let asked = fake::fired();
    assert_eq!(asked.iter().filter(|f| f.0 == ids::RESURRECT).count(), 2);
    fake::clear_answers();
}
