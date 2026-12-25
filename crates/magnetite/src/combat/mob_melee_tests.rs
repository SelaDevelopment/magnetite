// Checks of what a mob hit does besides its damage.

use crate::combat::tests::{mob, world};
use magnetite_block::state::default_of;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_entity::{DamageSource, Vec3};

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
