// In process checks of dropped items in fire and lava with a plugin that listens.

use crate::game::test_server::TestServer;
use crate::plugin_events::fake;
use magnetite_entity::{DamageSource, Rng, Vec3, new_item, spawned};
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::types::ItemStack;
use std::cell::RefCell;
use std::rc::Rc;

fn world(name: &str) -> (TestServer, i32) {
    crate::plugin_events::hook_hurts();
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    for _ in 0..3 {
        s.tick();
    }
    let y = s.game.spawn[1].floor() as i32;
    (s, y)
}

fn drop_item(s: &mut TestServer, name: &str, at: [f64; 3]) -> i32 {
    let id = magnetite_data::registries::ITEM.id(name).expect("item");
    let stack = ItemStack::new(id as i32, 1);
    let pos = Vec3::new(at[0], at[1], at[2]);
    let mut e = new_item(0, pos, stack, None, 100, Rng::new(5));
    e.vel = Vec3::ZERO;
    s.game.add_entity(spawned(e))
}

#[test]
fn plugins_hear_and_stop_the_damage_of_a_dropped_item() {
    let (mut s, y) = world("item-fire");
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = heard.clone();
    // Listeners of a test only hear its own thread.
    fake::answer(ev::MOB_DAMAGE, move |p| {
        let mut r = WireReader::new(p);
        let id = r.int();
        log.borrow_mut().push((id, r.str().map(str::to_owned)));
        vec![1]
    });
    let id = drop_item(&mut s, "minecraft:stick", [4.5, f64::from(y), 4.5]);
    let fire = DamageSource::named("in_fire");
    let mut burn = || {
        let e = s.game.entities.get_mut(id).expect("the item");
        let hit = e.hurt(&fire, 1.0, 1, &mut Vec::new());
        (hit, e.item().map(|i| i.health))
    };
    assert_eq!(burn(), (false, Some(5)), "a plugin saved the item");
    let told = heard.borrow_mut().pop();
    assert_eq!(told, Some((Some(id), Some("minecraft:item".to_owned()))));
    fake::forget();
    assert_eq!(burn(), (true, Some(4)));
}

#[test]
fn fire_lights_and_eats_a_dropped_item() {
    let (mut s, y) = world("item-fire-block");
    s.game
        .run_command(None, &format!("setblock 4 {y} 4 minecraft:fire"));
    let id = drop_item(&mut s, "minecraft:stick", [4.5, f64::from(y), 4.5]);
    s.tick();
    s.tick();
    let e = s.game.entities.get(id).expect("the item");
    assert!(e.burn_ticks() > Some(0), "it caught fire");
    for _ in 0..10 {
        s.tick();
    }
    assert!(s.game.entities.get(id).is_none(), "the fire ate it");
}

#[test]
fn lava_hurts_a_dropped_item_where_plugins_hear_it() {
    let (mut s, y) = world("item-lava");
    let floor = y - 1;
    for what in [
        format!("fill 3 {floor} 3 5 {y} 5 stone"),
        format!("setblock 4 {y} 4 lava"),
    ] {
        s.game.run_command(None, &what);
    }
    let id = drop_item(&mut s, "minecraft:stick", [4.5, f64::from(y) + 0.3, 4.5]);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = heard.clone();
    fake::answer(ev::MOB_DAMAGE, move |p| {
        log.borrow_mut().push(WireReader::new(p).int());
        Vec::new()
    });
    s.game.block_effects();
    s.game.block_effects();
    fake::forget();
    assert_eq!(heard.borrow().as_slice(), [Some(id), Some(id)]);
    s.tick();
    assert!(s.game.entities.get(id).is_none(), "the lava ate it");
}
