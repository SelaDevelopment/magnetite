// Cooking and brewing with plugins that listen.

use super::*;
use crate::cmd_host::bounds_tests::{load_square, state};
use crate::game::Game;
use crate::game::test_server::TestServer;
use magnetite_entity::plugin_hooks::{CANCELLED, fake};
use magnetite_inventory::stack::{item_name, make};
use magnetite_world::BlockEntity;

const AT: [i32; 3] = [4, 100, 4];

fn put(g: &mut Game, kind: &str, save: impl FnOnce(&mut magnetite_nbt::Compound)) {
    let mut be = BlockEntity::new(kind);
    save(&mut be.data);
    g.with_level(|l| {
        magnetite_block::set_block(l, AT, state(kind), flags::ALL);
        l.set_block_entity(AT, be);
    });
}

fn run(g: &mut Game, kind: &str, ticks: usize) {
    for _ in 0..ticks {
        assert!(g.with_level(|l| tick(l, AT, kind)));
    }
}

fn read<T>(g: &mut Game, load: impl Fn(&magnetite_nbt::Compound) -> T) -> T {
    g.with_level(|l| load(&l.block_entity(AT).expect("the block entity").data))
}

fn count(kind: u16) -> usize {
    fake::fired().iter().filter(|(k, _)| *k == kind).count()
}

fn server(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    load_square(&mut s.game, 1);
    fake::listen();
    fake::fired();
    s
}

#[test]
fn plugins_set_how_long_a_furnace_smelts() {
    let mut s = server("furnace-start");
    let g = &mut s.game;
    let items = vec![
        make("minecraft:raw_iron", 2),
        make("minecraft:coal", 1),
        ItemStack::empty(),
    ];
    let f = Furnace {
        items,
        ..Default::default()
    };
    put(g, "minecraft:furnace", |d| f.save(d));
    fake::answer_with(ids::SMELT_START, 0, |p| {
        p.int(5);
    });
    run(g, "minecraft:furnace", 7);
    fake::clear_answers();
    let f = read(g, Furnace::load);
    assert_eq!(f.items[2].count, 1, "five ticks are enough");
    assert_eq!(count(ids::SMELT_START), 2, "once per item");
}

#[test]
fn plugins_may_keep_food_on_a_campfire() {
    let mut s = server("campfire-cook");
    let g = &mut s.game;
    let mut fire = Campfire {
        items: vec![ItemStack::empty(); 4],
        ..Default::default()
    };
    fire.place(&make("minecraft:beef", 1));
    fire.times[0] = fire.totals[0] - 1;
    put(g, "minecraft:campfire", |d| fire.save(d));
    fake::answer(ids::CAMPFIRE_COOK, vec![CANCELLED]);
    run(g, "minecraft:campfire", 3);
    fake::clear_answers();
    assert!(count(ids::CAMPFIRE_COOK) > 0);
    assert!(!read(g, Campfire::load).items[0].is_empty());
    run(g, "minecraft:campfire", 1);
    assert!(read(g, Campfire::load).items[0].is_empty());
}

fn stand() -> Brewing {
    let water = magnetite_block::blocks::water_potion_stack();
    Brewing {
        items: vec![
            water,
            ItemStack::empty(),
            ItemStack::empty(),
            make("minecraft:nether_wart", 1),
            make("minecraft:blaze_powder", 1),
        ],
        ..Default::default()
    }
}

#[test]
fn plugins_change_every_step_of_brewing() {
    let mut s = server("brewing-steps");
    let g = &mut s.game;
    put(g, "minecraft:brewing_stand", |d| stand().save(d));
    fake::answer_with(ids::BREW_FUEL, 0, |p| {
        p.int(3).int(0);
    });
    fake::answer_with(ids::BREW_START, 0, |p| {
        p.int(4).int(8);
    });
    fake::answer_with(ids::BREW, 0, |p| {
        p.int(3)
            .item(&make("minecraft:stone", 1))
            .item(&ItemStack::empty())
            .item(&ItemStack::empty());
    });
    run(g, "minecraft:brewing_stand", 2);
    let b = read(g, Brewing::load);
    assert_eq!(b.items[4].count, 1, "the powder stays");
    assert_eq!(b.fuel, 2, "three uses and one is brewing");
    run(g, "minecraft:brewing_stand", 5);
    fake::clear_answers();
    let b = read(g, Brewing::load);
    assert_eq!(item_name(b.items[0].item), "minecraft:stone");
    assert!(b.items[3].is_empty(), "the wart is used up");
    let kinds: Vec<u16> = fake::fired().iter().map(|(k, _)| *k).collect();
    let of = |id: u16| kinds.iter().filter(|k| **k == id).count();
    assert_eq!(
        (of(ids::BREW_FUEL), of(ids::BREW_START), of(ids::BREW)),
        (1, 1, 1)
    );
}

#[test]
fn a_cancelled_brew_keeps_its_ingredients() {
    let mut s = server("brewing-cancel");
    let g = &mut s.game;
    put(g, "minecraft:brewing_stand", |d| stand().save(d));
    fake::answer(ids::BREW, vec![CANCELLED]);
    fake::answer_with(ids::BREW_START, 0, |p| {
        p.int(2).int(2);
    });
    run(g, "minecraft:brewing_stand", 4);
    fake::clear_answers();
    let b = read(g, Brewing::load);
    assert_eq!(b.items[3].count, 1);
    assert!(magnetite_block::blocks::is_water_potion(&b.items[0]));
}

#[test]
fn brewing_stands_show_the_bottles_they_hold() {
    let mut s = server("brewing-bottles");
    let g = &mut s.game;
    let mut items = vec![ItemStack::empty(); 5];
    items[1] = make("minecraft:glass_bottle", 1);
    let stand = Brewing {
        items,
        ..Default::default()
    };
    put(g, "minecraft:brewing_stand", |d| stand.save(d));
    run(g, "minecraft:brewing_stand", 1);
    let shown = g.bs(AT);
    let flags = BOTTLES.map(|key| bs::flag(shown, key));
    assert_eq!(flags, [false, true, false]);
    let empty = Brewing::default();
    g.with_level(|l| {
        let be = l.block_entity_mut(AT).expect("a stand");
        empty.save(&mut be.data);
    });
    run(g, "minecraft:brewing_stand", 1);
    let shown = g.bs(AT);
    assert!(BOTTLES.iter().all(|key| !bs::flag(shown, key)));
}
