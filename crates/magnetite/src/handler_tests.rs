// In process checks of what listeners change while their event runs.

use super::*;
use crate::entities::TileOut;
use crate::game::test_server::{TestServer, on_tile};
use crate::host::field;
use crate::packets::PlayerCtx;
use magnetite_entity::{DamageSource, Effect, Vec3};
use magnetite_inventory::stack::item_id;
use magnetite_jvm::Host as _;
use magnetite_jvm::events as ev;
use std::sync::Mutex;

const CANCEL: u8 = 1;

fn server(name: &str) -> (TestServer, i32) {
    let mut s = TestServer::new(name);
    s.join(0, 1, false);
    s.tick();
    let id = *s.game.views.keys().next().expect("player");
    (s, id)
}

fn stones(count: i32) -> ItemStack {
    ItemStack::new(item_id("minecraft:stone"), count)
}

// Runs work for one player on its tile. Returns what the tile gives back to the game.
fn act(s: &mut TestServer, id: i32, f: impl Fn(&mut PlayerCtx<'_, '_, '_>) + Sync) -> Vec<Effect> {
    let out = Mutex::new(Vec::new());
    on_tile(s, id, &|lease, shared| {
        let mut tile = TileOut::new(2, lease.tile());
        // Safe because the test runs this one tile alone.
        let player = unsafe { shared.entities.get_unchecked(id) }.expect("player");
        let mut ctx = PlayerCtx {
            lease,
            shared,
            id,
            player,
            out: &mut tile,
        };
        f(&mut ctx);
        out.lock().unwrap().append(&mut tile.effects);
    });
    out.into_inner().unwrap()
}

fn hold(s: &mut TestServer, id: i32, stack: &ItemStack) {
    let p = s.game.entities.get_mut(id).unwrap().player_mut().unwrap();
    p.inventory.slots[0] = stack.clone();
    p.host.inventory.lock()[0] = stack.clone();
}

fn held(s: &mut TestServer, id: i32) -> ItemStack {
    let p = s.game.entities.get(id).unwrap().player().unwrap();
    p.inventory.slots[0].clone()
}

fn cow(s: &mut TestServer, at: Vec3, far: f64) -> i32 {
    let at = [at.x + far, at.y, at.z];
    s.game.summon("minecraft:cow", at).expect("cow")
}

fn falls(fx: &[Effect]) -> bool {
    fx.iter().any(|f| matches!(f, Effect::Spawn(_)))
}

#[test]
fn a_dropped_item_is_gone_until_a_listener_cancels() {
    let (mut s, id) = server("handler-drop");
    for cancel in [false, true] {
        hold(&mut s, id, &stones(3));
        let fx = act(&mut s, id, |ctx| {
            let host = ctx.player.player().unwrap().host.clone();
            fake::answer(ev::DROP_ITEM, move |_| {
                assert!(host.inventory.lock()[0].is_empty(), "still in the hand");
                vec![if cancel { CANCEL } else { 0 }]
            });
            crate::interact::plugin_drop(ctx, true);
            fake::forget();
        });
        assert_eq!(falls(&fx), !cancel);
        let left = if cancel {
            stones(3)
        } else {
            ItemStack::empty()
        };
        assert_eq!(held(&mut s, id), left);
    }
}

#[test]
fn health_set_in_a_damage_event_counts_for_the_hit() {
    let (mut s, id) = server("handler-heal");
    let host = s.game.host.clone();
    fake::answer(ev::ENTITY_DAMAGE, move |_| {
        host.set_player_state(id, field::HEALTH as i32, 15f64.to_bits() as i64);
        vec![0]
    });
    let p = s.game.entities.get_mut(id).unwrap();
    let src = DamageSource::named("generic");
    let hurt = crate::survival::damage::hurt_simple(p, &src, 4.0, 200, &mut Vec::new());
    fake::forget();
    let health = crate::survival::state(p).unwrap().health;
    assert_eq!((hurt, health), (true, 11.0));
}

#[test]
fn a_block_a_listener_removed_is_not_mined() {
    let (mut s, id) = server("handler-mine");
    let at = s.game.entities.get(id).unwrap().pos;
    let at = [
        at.x.floor() as i32,
        at.y.floor() as i32 - 1,
        at.z.floor() as i32,
    ];
    let host = s.game.host.clone();
    for (removed, broke) in [(true, false), (false, true)] {
        act(&mut s, id, |ctx| {
            let stone = magnetite_data::blocks::default_state("stone").unwrap();
            magnetite_block::set_block(
                &mut crate::interact::level_of(ctx),
                at,
                stone,
                magnetite_block::flags::ALL,
            );
            let host = host.clone();
            fake::answer(ev::BLOCK_BREAK, move |_| {
                if removed {
                    host.set_blocks(0, &[at[0], at[1], at[2], 0], 1);
                }
                vec![0]
            });
            assert_eq!(crate::interact::plugin_break(ctx, at), broke);
            fake::forget();
            let left = magnetite_block::Level::block(&crate::interact::level_of(ctx), at);
            assert_eq!(left, 0);
        });
    }
}

#[test]
fn clicks_need_reach_and_another_entity() {
    let (mut s, id) = server("handler-click");
    let at = s.game.entities.get(id).unwrap().pos;
    let near = cow(&mut s, at, 5.0);
    let far = cow(&mut s, at, 7.5);
    act(&mut s, id, |ctx| {
        let may = |who| crate::player_events::may_click(ctx.shared, ctx.player, who);
        assert!(may(near));
        assert!(!may(far));
        assert!(!may(id));
    });
}
