use crate::entity::{Entity, spawned};
use crate::entity_events::Burner;
use crate::math::{Rng, Vec3};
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
