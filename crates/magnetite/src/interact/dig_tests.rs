// Mining speed under water.

use super::{me, progress_in};
use crate::menu_asks::tests::{run, server};
use magnetite_block::state::default_of;
use magnetite_protocol::types::ItemStack;

#[test]
fn mining_is_slow_with_the_eyes_anywhere_in_deep_water() {
    let (mut s, id) = server("dig-water");
    let (stone, water) = (default_of("minecraft:stone"), default_of("minecraft:water"));
    run(&mut s, id, &|| (), &|ctx| {
        let feet = ctx.player.pos.y.floor();
        for up in [0.0, 0.1, 0.3] {
            ctx.player.pos.y = feet + up;
            let who = me(ctx.player).expect("a player");
            let speed = |at: u32| {
                let held = ItemStack::empty();
                progress_in(&|_| at, ctx.player, &who, &held, stone)
            };
            let (wet, dry) = (speed(water), speed(0));
            assert!((wet * 5.0 - dry).abs() < 1.0e-6, "{up} {wet} {dry}");
        }
        ctx.player.pos.y = feet;
    });
}
