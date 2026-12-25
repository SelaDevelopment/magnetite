// Feeding and taming animals by hand.

use crate::game::test_server::TestServer;
use crate::menu_asks::tests::{Fired, held, hold, run, server};
use magnetite_entity::Effect;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_inventory::stack::item_id;
use magnetite_protocol::types::ItemStack;

type Mob = crate::game::GameEntity;

fn near(s: &mut TestServer, id: i32, kind: &str) -> i32 {
    s.game.run_console_capture("gamerule spawn_mobs false");
    let p = s.game.entities.get(id).expect("a player").pos;
    s.game
        .summon(kind, [p.x + 1.0, p.y, p.z])
        .expect("an animal")
}

fn mob(s: &mut TestServer, id: i32) -> &mut Mob {
    s.game.entities.get_mut(id).expect("a mob")
}

// Clicks with five of an item. Returns the events and what is left.
fn offer(s: &mut TestServer, id: i32, to: i32, item: &str) -> (Fired, i32) {
    let (fired, _, left) = offer_with(s, id, to, item, &|| ());
    (fired, left)
}

fn offer_with(
    s: &mut TestServer,
    id: i32,
    to: i32,
    item: &str,
    answers: &(dyn Fn() + Sync),
) -> (Fired, Vec<Effect>, i32) {
    let stack = match item {
        "" => ItemStack::empty(),
        _ => ItemStack::new(item_id(&format!("minecraft:{item}")), 5),
    };
    hold(s, id, stack);
    let (fired, out) = run(s, id, answers, &|ctx| {
        let fx = &mut ctx.out.effects;
        crate::mobs::interact(ctx.lease, ctx.shared, ctx.player, to, fx);
    });
    (fired, out.effects, held(s, id).count)
}

#[test]
fn a_bone_tames_a_calm_wolf() {
    let (mut s, id) = server("feed-bone");
    let wolf = near(&mut s, id, "minecraft:wolf");
    let refuse = || fake::answer(ids::BREED_TAME, vec![CANCELLED]);
    for _ in 0..20 {
        let (_, _, left) = offer_with(&mut s, id, wolf, "bone", &refuse);
        assert_eq!(left, 4);
        assert!(!mob(&mut s, wolf).is_tame());
    }
    let end = s.game.world_info().game_time + 100;
    mob(&mut s, wolf).set_anger_end(end);
    assert_eq!(offer(&mut s, id, wolf, "bone").1, 5);
    mob(&mut s, wolf).set_anger_end(0);
    for _ in 0..80 {
        if mob(&mut s, wolf).is_tame() {
            break;
        }
        offer(&mut s, id, wolf, "bone");
    }
    let m = mob(&mut s, wolf).mob().unwrap();
    assert!(m.x.owner == Some(id) && m.x.sitting && m.max_health == 40.0);
}
