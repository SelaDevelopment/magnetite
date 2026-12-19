// Vaults around players with and without a key.

use crate::cmd_host::bounds_tests::{load_square, state};
use crate::game::Game;
use crate::game::test_server::TestServer;
use magnetite_block::blocks::tick_vault;
use magnetite_block::state as bs;
use magnetite_block::{Dir, Level, UseContext, UseResult, flags};
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_inventory::stack::make;
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

fn vault_near_player(name: &str) -> (TestServer, i32, [i32; 3]) {
    let mut s = TestServer::new(name);
    load_square(&mut s.game, 1);
    s.join(0, 1, false);
    s.ingest();
    let pid = *s.game.views.keys().next().expect("player");
    let p = s.game.entities.get(pid).expect("player").pos;
    let at = [
        p.x.floor() as i32 + 2,
        p.y.floor() as i32,
        p.z.floor() as i32,
    ];
    s.game.with_level(|l| {
        magnetite_block::set_block(l, at, state("minecraft:vault"), flags::ALL);
        l.set_block_entity(at, BlockEntity::new("minecraft:vault"));
    });
    fake::listen();
    fake::fired();
    (s, pid, at)
}

fn now(g: &mut Game, at: [i32; 3]) -> &'static str {
    let block = g.with_level(|l| l.block(at));
    bs::prop(block, "vault_state").expect("a vault")
}

// Ticks the vault alone for some game ticks.
fn pass(g: &mut Game, at: [i32; 3], ticks: usize) {
    for _ in 0..ticks {
        g.world.game_time += 1;
        g.with_level(|l| tick_vault(l, at));
    }
}

fn shared(g: &mut Game, at: [i32; 3], key: &str) -> Option<Tag> {
    g.with_level(|l| {
        let data = &l.block_entity(at)?.data;
        data.get("shared_data")?.as_compound()?.get(key).cloned()
    })
}

fn use_key(g: &mut Game, player: i32, at: [i32; 3], item: ItemStack) -> (UseResult, i32) {
    let mut ctx = UseContext {
        may_build: true,
        player,
        hand: 0,
        item,
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: at.map(f64::from),
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: at.map(f64::from),
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    };
    let used = g.with_level(|l| {
        let block = l.block(at);
        magnetite_block::behaviour(block).use_item_on(l, block, at, &mut ctx)
    });
    (used, ctx.item.count)
}

fn thrown(g: &mut Game) -> usize {
    let mut items = 0;
    for id in g.entities.ids() {
        let e = g.entities.get(id).expect("an entity");
        items += usize::from(e.kind.name == "minecraft:item");
    }
    items
}

#[test]
fn a_vault_opens_once_for_a_player_with_a_key() {
    let (mut s, pid, at) = vault_near_player("vault-open");
    let g = &mut s.game;
    pass(g, at, 21);
    assert_eq!(now(g, at), "active");
    assert!(shared(g, at, "display_item").is_some());
    let key = || make("minecraft:trial_key", 2);
    assert_eq!(use_key(g, pid, at, make("minecraft:stone", 1)).1, 1);
    assert_eq!(now(g, at), "active");
    assert_eq!(use_key(g, pid, at, key()), (UseResult::Success, 1));
    assert_eq!(now(g, at), "unlocking");
    pass(g, at, 14);
    assert_eq!(now(g, at), "ejecting");
    let before = thrown(g);
    pass(g, at, 20);
    assert_eq!(thrown(g), before + 1, "one item at a time");
    pass(g, at, 400);
    assert_eq!(now(g, at), "inactive", "the player got the reward before");
    assert_eq!(shared(g, at, "display_item"), None);
    assert_eq!(use_key(g, pid, at, key()), (UseResult::TryEmptyHand, 2));
}

#[test]
fn plugins_hold_a_vault_in_its_state_and_pick_what_it_shows() {
    let (mut s, pid, at) = vault_near_player("vault-plugin");
    let g = &mut s.game;
    fake::answer(ids::VAULT_STATE, vec![CANCELLED]);
    pass(g, at, 41);
    assert_eq!(now(g, at), "inactive");
    fake::clear_answers();
    let stone = make("minecraft:stone", 1);
    fake::answer_with(ids::VAULT_ITEM, 0, |p| {
        p.item(&stone);
    });
    pass(g, at, 21);
    assert_eq!(now(g, at), "active");
    let shown = shared(g, at, "display_item");
    let shown = shown.as_ref().and_then(Tag::as_compound);
    let id = shown.and_then(|c| c.get("id")).and_then(Tag::as_str);
    assert_eq!(id, Some("minecraft:stone"));
    fake::answer(ids::VAULT_STATE, vec![CANCELLED]);
    assert_eq!(use_key(g, pid, at, make("minecraft:trial_key", 1)).1, 1);
    assert_eq!(now(g, at), "active");
    fake::clear_answers();
}
