// Game side checks of scooping fish into a water bucket and letting them out again.

use super::click;
use crate::game::GameEntity;
use crate::game::test_server::TestServer;
use magnetite_entity::player_hooks::ids;
use magnetite_entity::plugin_hooks::{CANCELLED, fake};
use magnetite_protocol::types::ItemStack;

fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM
        .id(name)
        .expect("vanilla item");
    ItemStack::new(id as i32, count)
}

fn hold(p: &mut GameEntity, s: ItemStack) {
    let sim = p.player_mut().expect("player");
    let slot = sim.inventory.selected;
    sim.inventory.slots[slot] = s;
}

fn held(p: &GameEntity) -> ItemStack {
    let sim = p.player().expect("player");
    sim.inventory.slots[sim.inventory.selected].clone()
}

#[test]
fn a_cancelled_bucket_entity_event_leaves_the_fish() {
    let mut s = TestServer::new("fish-bucket-cancel");
    crate::cmd_host::bounds_tests::load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let y = s.game.spawn[1];
    let cod = s.game.summon("minecraft:cod", [1.5, y, 0.5]).expect("cod");
    let p = unsafe { s.game.entities.get_unchecked(pid) }.expect("player");
    let e = unsafe { s.game.entities.get_unchecked(cod) }.expect("cod");
    let mut fx = Vec::new();
    hold(p, stack("water_bucket", 1));
    let h = held(p);
    fake::listen();
    fake::answer(ids::BUCKET_ENTITY, vec![CANCELLED]);
    let r = click(p, e, &h, &mut fx);
    fake::clear_answers();
    assert_eq!(r, Some(false), "the listener refused");
    assert!(!e.removed, "the cod stays");
    assert_eq!(held(p), h, "the hand keeps its water");
    let fired: Vec<_> = fake::fired()
        .into_iter()
        .filter(|(k, _)| *k == ids::BUCKET_ENTITY)
        .collect();
    assert_eq!(fired.len(), 1);
    let mut r = fake::read(&fired[0].1);
    assert_eq!((r.int(), r.int()), (Some(pid), Some(cod)));
    // The cod goes into the bucket in place of the water.
    let r = click(p, e, &h, &mut fx);
    assert_eq!(r, Some(true));
    assert!(e.removed);
    assert_eq!(held(p).item, stack("cod_bucket", 1).item);
}
