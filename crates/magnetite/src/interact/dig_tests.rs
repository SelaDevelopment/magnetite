// Mining speed under water and swords in creative mode.

use super::{destroy, me, progress_in};
use crate::menu_asks::tests::{beside, hold, run, server};
use crate::plugin_events::fake;
use crate::stats::Kind;
use magnetite_block::state::default_of;
use magnetite_entity::enchant_fx::enchanted_stack;
use magnetite_inventory::stack::{damage, make};
use magnetite_jvm::events::BLOCK_BREAK;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::types::ItemStack;
use std::cell::Cell;
use std::rc::Rc;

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

#[test]
fn efficiency_speeds_mining_up_once() {
    let (mut s, id) = server("dig-fast");
    let stone = default_of("minecraft:stone");
    let mut speed = |enchants: &[(&str, i32)]| {
        hold(&mut s, id, enchanted_stack("diamond_pickaxe", enchants));
        s.tick();
        let found = Cell::new(0.0);
        let e = s.game.entities.get_mut(id).expect("a player");
        e.on_ground = true;
        let who = me(e).expect("a player");
        let held = crate::interact::held(e, 0);
        found.set(progress_in(&|_| 0, e, &who, &held, stone));
        found.get()
    };
    let (plain, fast) = (speed(&[]), speed(&[("efficiency", 5)]));
    assert!((fast / plain - 34.0 / 8.0).abs() < 1.0e-3, "{plain} {fast}");
}

#[test]
fn swords_break_blocks_in_creative_mode_only_when_a_plugin_lets_them() {
    let (mut s, id) = server("dig-sword");
    s.game.run_console_capture("gamemode creative @a");
    s.tick();
    let at = beside(&mut s, id);
    for (item, starts) in [("minecraft:diamond_sword", 1), ("minecraft:stick", 0)] {
        hold(&mut s, id, make(item, 1));
        for listens in [false, true] {
            run(&mut s, id, &|| (), &|ctx| {
                let heard = Rc::new(Cell::new(-1));
                let note = heard.clone();
                if listens {
                    fake::answer(BLOCK_BREAK, move |payload| {
                        let mut r = WireReader::new(payload);
                        let last = std::iter::from_fn(|| r.int()).last();
                        note.set(last.unwrap_or(-1));
                        vec![0]
                    });
                }
                let stone = default_of("minecraft:stone");
                let mut level = crate::interact::level_of(ctx);
                magnetite_block::set_block(&mut level, at, stone, magnetite_block::flags::ALL);
                drop(level);
                let broke = destroy(ctx, at);
                fake::forget();
                assert_eq!(broke, listens || starts == 0, "{item}");
                assert_eq!(heard.get(), if listens { starts } else { -1 });
            });
        }
    }
}

#[test]
fn every_broken_block_counts_as_a_use_of_the_tool() {
    let (mut s, id) = server("dig-used");
    let at = beside(&mut s, id);
    for (tool, block, wear) in [
        ("diamond_pickaxe", "stone", 1),
        ("diamond_pickaxe", "torch", 0),
        ("shears", "short_grass", 1),
        ("shears", "fire", 0),
        ("stick", "stone", 0),
    ] {
        let stack = make(&format!("minecraft:{tool}"), 1);
        let item = stack.item;
        hold(&mut s, id, stack);
        run(&mut s, id, &|| (), &|ctx| {
            let uses = |ctx: &crate::packets::PlayerCtx<'_, '_, '_>| {
                let stats = &ctx.player.player().expect("a player").stats;
                stats.get(Kind::Used, item)
            };
            let before = uses(ctx);
            let state = default_of(&format!("minecraft:{block}"));
            let mut level = crate::interact::level_of(ctx);
            magnetite_block::set_block(&mut level, at, state, magnetite_block::flags::ALL);
            drop(level);
            assert!(destroy(ctx, at), "{tool} {block}");
            let counts = i32::from(tool != "stick");
            assert_eq!(uses(ctx) - before, counts, "{tool} {block}");
            let held = crate::interact::player::held(ctx.player, 0);
            assert_eq!(damage(&held), wear, "{tool} {block}");
        });
    }
}

#[test]
fn shears_cut_a_tripwire_without_a_signal() {
    use magnetite_block::state::{flag, with};
    let (mut s, id) = server("dig-wire");
    let at = beside(&mut s, id);
    let side = |n: i32| [at[0] + n, at[1], at[2]];
    for (tool, rings) in [("stick", true), ("shears", false)] {
        hold(&mut s, id, make(&format!("minecraft:{tool}"), 1));
        run(&mut s, id, &|| (), &|ctx| {
            let mut level = crate::interact::level_of(ctx);
            let mut set = |pos, state| {
                magnetite_block::set_block(&mut level, pos, state, magnetite_block::flags::ALL);
            };
            let hook = default_of("minecraft:tripwire_hook");
            for n in [-2, 2] {
                set(side(n), default_of("minecraft:stone"));
            }
            set(side(-1), with(hook, "facing", "east"));
            set(side(1), with(hook, "facing", "west"));
            set(at, default_of("minecraft:tripwire"));
            drop(level);
            assert!(destroy(ctx, at), "{tool}");
            let level = crate::interact::level_of(ctx);
            let hook = magnetite_block::Level::block(&level, side(1));
            assert_eq!(flag(hook, "powered"), rings, "{tool}");
        });
    }
}
