// Mining speed under water and swords in creative mode.

use super::destroy;
use crate::entities::TileOut;
use crate::game::test_server::on_tile;
use crate::menu_asks::tests::{beside, hold, run, server};
use crate::packets::PlayerCtx;
use crate::plugin_events::fake;
use crate::stats::Kind;
use magnetite_block::state::default_of;
use magnetite_inventory::stack::{damage, make};
use magnetite_jvm::events::BLOCK_BREAK;
use magnetite_jvm::wire::WireReader;
use std::cell::Cell;
use std::rc::Rc;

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
fn rust_listeners_change_the_drops_and_experience_of_a_block() {
    use magnetite_api::event::{BlockBreakEvent, EventPriority};
    use parking_lot::Mutex;
    use std::sync::Arc;
    let (mut s, id) = server("dig-native");
    let at = beside(&mut s, id);
    let answer = Arc::new(Mutex::new((true, None, false)));
    let given = answer.clone();
    crate::native_plugins::tests::events(&s)
        .listen::<BlockBreakEvent>(EventPriority::Normal, move |e, _| {
            assert!(e.drop_items);
            let (drops, xp, stop) = *given.lock();
            e.drop_items = drops;
            e.experience = xp.unwrap_or(e.experience);
            magnetite_api::event::Cancellable::set_cancelled(e, stop);
        })
        .expect("a listener");
    let native = s.game.native.clone();
    let mut dig = |tool: &str, drops: bool, xp: Option<u32>, stop: bool| {
        *answer.lock() = (drops, xp, stop);
        hold(&mut s, id, make(&format!("minecraft:{tool}"), 1));
        let done = Mutex::new((0, 0));
        on_tile(&mut s, id, &|lease, shared| {
            let phase = magnetite_api::tick::Phase::Players;
            let _here = native.stage_guard(lease.tile(), phase, lease);
            let mut out = TileOut::new(2, lease.tile());
            // Safe because the test runs this one tile alone.
            let player = unsafe { shared.entities.get_unchecked(id) }.expect("a player");
            let mut ctx = PlayerCtx {
                lease,
                shared,
                id,
                player,
                out: &mut out,
            };
            let ore = default_of("minecraft:emerald_ore");
            let mut level = crate::interact::level_of(&mut ctx);
            magnetite_block::set_block(&mut level, at, ore, magnetite_block::flags::ALL);
            drop(level);
            assert_eq!(destroy(&mut ctx, at), !stop);
            let xp: i32 = out.blocks.awards.iter().map(|a| a.amount).sum();
            *done.lock() = (out.blocks.items.len(), xp);
        });
        done.into_inner()
    };
    let (items, xp) = dig("diamond_pickaxe", true, None, false);
    assert!(items == 1 && xp > 0, "{items} {xp}");
    assert_eq!(dig("diamond_pickaxe", false, Some(0), false), (0, 0));
    assert_eq!(dig("diamond_pickaxe", true, Some(40), false), (1, 40));
    // The wrong tool gives only what a listener adds.
    assert_eq!(dig("stick", true, None, false), (0, 0));
    assert_eq!(dig("stick", true, Some(5), false), (0, 5));
    assert_eq!(dig("diamond_pickaxe", true, Some(5), true), (0, 0));
}
