// Checks of what a mob hit does besides its damage.

use crate::combat::mob_melee::melee;
use crate::combat::tests::{mob, world};
use crate::game::test_server::TestServer;
use crate::survival::rules::set_difficulty;
use magnetite_block::state::default_of;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::mob::equip::MAINHAND;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{DamageSource, Vec3};
use magnetite_protocol::types::ItemStack;

// How many of some cows a zombie sets alight.
fn lit(s: &mut TestServer, y: f64, fire: i32, held: &ItemStack) -> usize {
    let z = mob(s, "minecraft:zombie", Vec3::new(9.5, y, 8.5));
    let e = s.game.entities.get_mut(z).expect("zombie");
    e.set_equipment(MAINHAND, held.clone());
    e.mob_mut().expect("mob").x.fire_ticks = fire;
    let mut burning = 0;
    for _ in 0..40 {
        let cow = mob(s, "minecraft:cow", Vec3::new(8.5, y, 8.5));
        melee(&mut s.game, z, cow, 1.0);
        let e = s.game.entities.get(cow).expect("cow");
        burning += usize::from(e.mob().expect("mob").x.fire_ticks > 0);
    }
    burning
}

#[test]
fn a_burning_zombie_sets_what_it_hits_alight() {
    let (mut s, _, y) = world("melee-singe", 1);
    let bare = ItemStack::empty();
    set_difficulty(1);
    assert_eq!(lit(&mut s, y, 200, &bare), 0, "too short on easy");
    set_difficulty(3);
    let n = lit(&mut s, y, 200, &bare);
    assert!((1..40).contains(&n), "{n}");
    assert_eq!(lit(&mut s, y, 0, &bare), 0);
    let sword = enchanted_stack("iron_sword", &[]);
    assert_eq!(lit(&mut s, y, 200, &sword), 0);
    fake::listen();
    fake::fired();
    fake::answer(ids::COMBUST, vec![CANCELLED]);
    assert_eq!(lit(&mut s, y, 200, &bare), 0, "a plugin may refuse");
    fake::clear_answers();
    let asked = fake::fired().iter().filter(|f| f.0 == ids::COMBUST).count();
    assert!(asked > 0);
}

#[test]
fn plugins_may_refuse_the_rose_of_a_wither() {
    let (mut s, _, y) = world("melee-rose", 1);
    let wither = mob(&mut s, "minecraft:wither", Vec3::new(8.5, y + 6.0, 0.5));
    let skull = DamageSource::named("wither_skull").caused_by(wither, Vec3::ZERO, false);
    let at = [3, y as i32, 0];
    let dirt = default_of("minecraft:dirt");
    s.game.set_block_with_light([at[0], at[1] - 1, at[2]], dirt);
    let cow = mob(&mut s, "minecraft:cow", Vec3::new(3.5, y, 0.5));
    fake::listen();
    fake::fired();
    fake::answer(ids::BLOCK_FORM, vec![CANCELLED]);
    assert!(s.game.hurt_entity_hit(cow, skull, 500.0));
    fake::clear_answers();
    assert_ne!(s.game.bs(at), default_of("minecraft:wither_rose"));
    let fired = fake::fired();
    let formed = fired.iter().filter(|f| f.0 == ids::BLOCK_FORM).count();
    let dropped = fired.iter().filter(|f| f.0 == ids::MOB_ITEM).count();
    assert_eq!((formed, dropped), (1, 1), "the item drops instead");
}

#[test]
fn a_wither_shrugs_off_its_friends() {
    let (mut s, _, y) = world("melee-friends", 1);
    let wither = mob(&mut s, "minecraft:wither", Vec3::new(8.5, y + 6.0, 0.5));
    let friend = mob(&mut s, "minecraft:skeleton", Vec3::new(5.5, y, 0.5));
    let foe = mob(&mut s, "minecraft:iron_golem", Vec3::new(3.5, y, 0.5));
    let by = |id: i32| DamageSource::named("mob_attack").caused_by(id, Vec3::ZERO, false);
    assert!(!s.game.hurt_entity_hit(wither, by(friend), 10.0));
    assert!(s.game.hurt_entity_hit(wither, by(foe), 10.0));
}
