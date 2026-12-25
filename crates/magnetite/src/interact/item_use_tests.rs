// What bottles, books, weapons and totems do for the player who uses them.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{held, hold, run, send, server};
use magnetite_block::items::stack::damage;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_entity::{Pickup, ThingKind};
use magnetite_inventory::stack::make;
use magnetite_protocol::packets::play::{EntityHand, PlayerAction, UseItem, player_action_kind};
use magnetite_protocol::types::{BlockPos, ItemStack};

fn click(s: &mut TestServer, id: i32, pitch: f32) {
    let packet = UseItem {
        hand: EntityHand::Main,
        sequence: 1,
        yaw: 0.0,
        pitch,
    };
    let (_, out) = run(s, id, &|| (), &|ctx| send(ctx, &packet));
    s.game.apply_effects(out.effects);
}

// Lets go of the item in use after some ticks.
fn release(s: &mut TestServer, id: i32, after: u64) {
    s.game.tick += after;
    let packet = PlayerAction {
        action: player_action_kind::RELEASE_USE_ITEM,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        face: 0,
        sequence: 0,
    };
    let (_, out) = run(s, id, &|| (), &|ctx| send(ctx, &packet));
    s.game.apply_effects(out.effects);
}

fn put_slot(s: &mut TestServer, id: i32, slot: usize, item: ItemStack) {
    let e = s.game.entities.get_mut(id).expect("player");
    e.player_mut().expect("player").inventory.slots[slot] = item;
}

fn slot(s: &TestServer, id: i32, slot: usize) -> ItemStack {
    let p = s.game.ent(id).and_then(|e| e.player()).expect("player");
    p.inventory.slots[slot].clone()
}

fn pickups(s: &TestServer) -> Vec<Pickup> {
    let all = s.game.entities.ids().into_iter();
    let pickup = |id| match &s.game.ent(id)?.thing()?.kind {
        ThingKind::Arrow { pickup, .. } => Some(*pickup),
        _ => None,
    };
    all.filter_map(pickup).collect()
}

#[test]
fn a_bow_with_infinity_keeps_its_arrow_and_nobody_gets_the_shot_one() {
    for (enchants, left, pickup) in [
        (&[("infinity", 1)][..], 3, Pickup::CreativeOnly),
        (&[][..], 2, Pickup::Yes),
    ] {
        let (mut s, id) = server(&format!("item-bow-{left}"));
        hold(&mut s, id, enchanted_stack("bow", enchants));
        put_slot(&mut s, id, 9, make("arrow", 3));
        click(&mut s, id, 0.0);
        release(&mut s, id, 20);
        assert_eq!(slot(&s, id, 9).count, left);
        assert_eq!(pickups(&s), [pickup]);
        assert_eq!(damage(&held(&mut s, id)), 1);
    }
}
