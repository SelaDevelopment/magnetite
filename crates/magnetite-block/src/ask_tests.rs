// What the answers of plugins change about blocks.

use crate::behaviour::{UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags};
use crate::redstone::container::{read_items, write_items};
use crate::redstone::testlevel::TestLevel;
use crate::state::{default_of, with};
use crate::ticking::testlevel::stack;
use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

const AT: Pos = [0, 1, 0];

fn world() -> TestLevel {
    fake::listen();
    fake::clear_answers();
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn using(item: ItemStack) -> UseContext {
    UseContext {
        may_build: true,
        player: 7,
        hand: 0,
        item,
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5, 2.0, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 3.0, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

fn use_item(l: &mut TestLevel, item: ItemStack) -> (UseResult, UseContext) {
    let state = l.block(AT);
    let mut ctx = using(item);
    let result = behaviour(state).use_item_on(l, state, AT, &mut ctx);
    (result, ctx)
}

// The payloads of one event since the last look.
fn fired(id: u16) -> Vec<Vec<u8>> {
    let all = fake::fired().into_iter();
    all.filter(|(k, _)| *k == id).map(|(_, p)| p).collect()
}

fn fill(l: &mut TestLevel, pos: Pos, items: &[ItemStack], size: usize) {
    let mut slots = vec![ItemStack::empty(); size];
    slots[..items.len()].clone_from_slice(items);
    write_items(l.block_entity_mut(pos).expect("a container"), &slots);
}

fn count(l: &TestLevel, pos: Pos, size: usize) -> i32 {
    let be = l.block_entity(pos).expect("a container");
    read_items(be, size).iter().map(|s| s.count).sum()
}

fn chest(l: &mut TestLevel, pos: Pos) {
    l.put(pos, "chest", &[]);
    l.set_block_entity(pos, BlockEntity::new("minecraft:chest"));
}

#[test]
fn powered_tnt_asks_with_its_cause() {
    let mut l = world();
    fake::answer(ids::TNT_PRIME, vec![CANCELLED]);
    l.put(AT, "tnt", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    assert_eq!(l.name(AT), "minecraft:tnt");
    let asked = fired(ids::TNT_PRIME);
    let mut r = fake::read(&asked[0]);
    assert_eq!([r.int(), r.int(), r.int()], [Some(0), Some(1), Some(0)]);
    assert_eq!(r.str().as_deref(), Some("REDSTONE"));
    fake::clear_answers();
    l.put([1, 1, 0], "air", &[]);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(1);
    assert_eq!(l.name(AT), "minecraft:air");
    assert_eq!(l.spawned.len(), 1);
}

#[test]
fn a_refused_bell_stays_silent() {
    let mut l = world();
    l.put(AT, "bell", &[("attachment", "floor"), ("facing", "north")]);
    fake::answer(ids::BELL_RING, vec![CANCELLED]);
    assert!(!crate::redstone::ring_bell(&mut l, AT, None, Some(7)));
    assert!(l.sounds.is_empty());
    fake::clear_answers();
    assert!(crate::redstone::ring_bell(&mut l, AT, None, None));
    assert!(!l.sounds.is_empty());
    let asked = fired(ids::BELL_RING);
    let mut r = fake::read(&asked[0]);
    let all: Vec<_> = (0..5).filter_map(|_| r.int()).collect();
    assert_eq!((all.len(), all[4]), (5, 7), "{all:?}");
}

#[test]
fn bottles_only_change_when_the_cauldron_may() {
    let mut l = world();
    l.put(AT, "water_cauldron", &[("level", "3")]);
    fake::answer(ids::CAULDRON, vec![CANCELLED]);
    let (_, ctx) = use_item(&mut l, stack("minecraft:glass_bottle", 1));
    assert_eq!(l.int(AT, "level"), 3);
    assert_eq!(ctx.item, stack("minecraft:glass_bottle", 1));
    fake::clear_answers();
    let (_, ctx) = use_item(&mut l, stack("minecraft:glass_bottle", 1));
    assert_eq!(l.int(AT, "level"), 2);
    assert_ne!(ctx.item, stack("minecraft:glass_bottle", 1));
    let asked = fired(ids::CAULDRON);
    let mut r = fake::read(&asked[1]);
    let _ = (r.int(), r.int(), r.int(), r.int());
    assert_eq!(r.int(), Some(7));
    assert_eq!(r.str().as_deref(), Some("BOTTLE_FILL"));
    // A listener may pick the state itself.
    fake::answer_with(ids::CAULDRON, 0, |p| {
        p.int(default_of("minecraft:cauldron") as i32);
    });
    use_item(&mut l, stack("minecraft:glass_bottle", 1));
    assert_eq!(l.name(AT), "minecraft:cauldron");
    fake::clear_answers();
}

#[test]
fn buckets_ask_at_a_cauldron_too() {
    use magnetite_entity::player_hooks::ids::{BUCKET_EMPTY, BUCKET_FILL};
    // A bucket acts after the cauldron itself passed.
    let pour = |l: &mut TestLevel, bucket: &str| {
        let state = l.block(AT);
        let mut ctx = using(stack(bucket, 1));
        (crate::items::use_on(l, state, AT, &mut ctx), ctx)
    };
    let mut l = world();
    fake::fired();
    l.put(AT, "cauldron", &[]);
    fake::answer(BUCKET_EMPTY, vec![CANCELLED]);
    let (result, ctx) = pour(&mut l, "minecraft:lava_bucket");
    assert_eq!(result, UseResult::Pass);
    assert_eq!(fired(BUCKET_EMPTY).len(), 1);
    assert_eq!(l.name(AT), "minecraft:cauldron");
    assert_eq!(ctx.item, stack("minecraft:lava_bucket", 1));
    fake::clear_answers();
    // A listener may leave another item in the hand.
    fake::answer_with(BUCKET_EMPTY, 0, |p| {
        p.item(&stack("minecraft:stick", 1));
    });
    let (_, ctx) = pour(&mut l, "minecraft:lava_bucket");
    assert_eq!(l.name(AT), "minecraft:lava_cauldron");
    assert_eq!(ctx.item, stack("minecraft:stick", 1));
    assert_eq!(fired(BUCKET_EMPTY).len(), 1);
    fake::clear_answers();
    let (_, ctx) = pour(&mut l, "minecraft:bucket");
    assert_eq!(l.name(AT), "minecraft:cauldron");
    assert_eq!(ctx.item, stack("minecraft:lava_bucket", 1));
    let asked = fired(BUCKET_FILL);
    let mut r = fake::read(&asked[0]);
    let all: Vec<_> = (0..9).filter_map(|_| r.int()).collect();
    assert_eq!(all, [7, 0, 1, 0, 0, 1, 0, Dir::Up.id() as i32, 0]);
}

#[test]
fn plugins_choose_how_much_a_composter_fills() {
    let mut l = world();
    l.put(AT, "composter", &[]);
    fake::answer_with(ids::COMPOST, 0, |p| {
        p.int(3);
    });
    use_item(&mut l, stack("minecraft:wheat_seeds", 2));
    assert_eq!(l.int(AT, "level"), 3);
    fake::answer(ids::COMPOST, vec![CANCELLED]);
    let (_, ctx) = use_item(&mut l, stack("minecraft:wheat_seeds", 2));
    assert_eq!(l.int(AT, "level"), 3);
    assert_eq!(ctx.item.count, 2, "a refused item stays in the hand");
    fake::clear_answers();
}

#[test]
fn a_player_changes_a_composter_only_when_plugins_let_it() {
    let mut l = world();
    l.put(AT, "composter", &[]);
    fake::fired();
    use_item(&mut l, stack("minecraft:wheat_seeds", 2));
    let count = || {
        let all = fake::fired().into_iter();
        all.filter(|(k, _)| *k == ids::ENTITY_CHANGE_BLOCK).count()
    };
    assert_eq!((l.int(AT, "level"), count()), (1, 1));
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    fake::answer_with(ids::COMPOST, 0, |p| {
        p.int(1);
    });
    let (_, ctx) = use_item(&mut l, stack("minecraft:wheat_seeds", 2));
    assert_eq!((l.int(AT, "level"), ctx.item.count), (1, 2));
    l.put(AT, "composter", &[("level", "8")]);
    let empty = |l: &mut TestLevel| {
        let state = l.block(AT);
        let mut ctx = using(ItemStack::empty());
        behaviour(state).use_without_item(l, state, AT, &mut ctx);
    };
    empty(&mut l);
    assert_eq!(l.int(AT, "level"), 8, "the bone meal stays inside");
    fake::clear_answers();
    empty(&mut l);
    assert_eq!(l.int(AT, "level"), 0);
}

#[test]
fn a_refused_plant_stays_out_of_the_pot() {
    let mut l = world();
    l.put(AT, "flower_pot", &[]);
    fake::answer(ids::FLOWER_POT, vec![CANCELLED]);
    let (_, ctx) = use_item(&mut l, stack("minecraft:poppy", 1));
    assert_eq!(l.name(AT), "minecraft:flower_pot");
    assert_eq!(ctx.item.count, 1);
    fake::clear_answers();
    use_item(&mut l, stack("minecraft:poppy", 1));
    assert_eq!(l.name(AT), "minecraft:potted_poppy");
}

#[test]
fn a_lectern_takes_the_book_a_listener_gives() {
    let mut l = world();
    l.put(AT, "lectern", &[]);
    l.set_block_entity(AT, BlockEntity::new("minecraft:lectern"));
    fake::answer(ids::LECTERN_INSERT, vec![CANCELLED]);
    use_item(&mut l, stack("minecraft:writable_book", 1));
    assert_eq!(l.prop(AT, "has_book"), Some("false"));
    fake::answer_with(ids::LECTERN_INSERT, 0, |p| {
        p.item(&stack("minecraft:written_book", 1));
    });
    use_item(&mut l, stack("minecraft:writable_book", 1));
    fake::clear_answers();
    assert_eq!(l.prop(AT, "has_book"), Some("true"));
    let saved = format!("{:?}", l.block_entity(AT).expect("a lectern").data);
    assert!(saved.contains("written_book"), "{saved}");
}

#[test]
fn berries_drop_what_a_listener_leaves() {
    let mut l = world();
    l.put(AT, "sweet_berry_bush", &[("age", "3")]);
    let pick = |l: &mut TestLevel| {
        let state = l.block(AT);
        let mut ctx = using(ItemStack::empty());
        behaviour(state).use_without_item(l, state, AT, &mut ctx);
    };
    fake::answer(ids::HARVEST, vec![CANCELLED]);
    pick(&mut l);
    assert_eq!(l.int(AT, "age"), 3);
    assert!(l.drops.is_empty());
    fake::answer_with(ids::HARVEST, 0, |p| {
        p.int(1).item(&stack("minecraft:diamond", 2));
    });
    pick(&mut l);
    fake::clear_answers();
    assert_eq!(l.int(AT, "age"), 1);
    assert_eq!(l.drops, vec![stack("minecraft:diamond", 2)]);
}

#[test]
fn a_dispenser_asks_about_its_slot_and_its_empty_click() {
    let mut l = world();
    l.put(AT, "dispenser", &[("facing", "east")]);
    fill(&mut l, AT, &[stack("minecraft:snowball", 2)], 9);
    fake::answer(ids::PRE_DISPENSE, vec![CANCELLED]);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
    assert_eq!(count(&l, AT, 9), 2);
    assert!(l.spawned.is_empty());
    assert_eq!(fired(ids::PRE_DISPENSE).len(), 1);
    fill(&mut l, AT, &[], 9);
    fake::answer_with(ids::FAILED_DISPENSE, 0, |p| {
        p.int(0);
    });
    l.level_events.clear();
    l.put([0, 1, 1], "air", &[]);
    l.run(6);
    l.put([0, 1, 1], "redstone_block", &[]);
    l.run(6);
    fake::clear_answers();
    assert!(l.level_events.is_empty(), "{:?}", l.level_events);
}

#[test]
fn a_hopper_obeys_the_search_and_the_denied_slots() {
    let mut l = world();
    chest(&mut l, AT);
    chest(&mut l, [3, 1, 0]);
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    let items = [stack("minecraft:stone", 2), stack("minecraft:dirt", 2)];
    fill(&mut l, [0, 2, 0], &items, 5);
    // No container at all.
    fake::answer_with(ids::HOPPER_SEARCH, 0, |p| {
        p.int(1);
    });
    l.run(10);
    assert_eq!(count(&l, [0, 2, 0], 5), 4);
    // The chest at another place.
    fake::answer_with(ids::HOPPER_SEARCH, 0, |p| {
        p.int(2).pos([3, 1, 0]);
    });
    fake::answer_with(ids::HOPPER_TRANSFER, 0, |p| {
        p.int(1).int(0);
    });
    l.run(40);
    fake::clear_answers();
    assert_eq!(count(&l, AT, 27), 0);
    assert_eq!(count(&l, [3, 1, 0], 27), 2);
    let left = read_items(l.block_entity([0, 2, 0]).expect("a hopper"), 5);
    assert_eq!(left[0].count, 2, "a denied slot keeps its items");
}

#[test]
fn a_hopper_asks_only_when_it_has_something_to_move() {
    let mut l = world();
    chest(&mut l, AT);
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    chest(&mut l, [0, 3, 0]);
    fake::answer_with(ids::HOPPER_TRANSFER, 0, |p| {
        p.int(0);
    });
    let asked = || {
        let of = |(k, _): &(u16, Vec<u8>)| *k == ids::HOPPER_TRANSFER;
        fake::fired().iter().filter(|f| of(f)).count()
    };
    l.run(20);
    assert_eq!(asked(), 0, "all of them are empty");
    fill(&mut l, [0, 2, 0], &[stack("minecraft:stone", 2)], 5);
    l.run(40);
    assert_eq!(asked(), 2, "one for each stone");
    fake::clear_answers();
    assert_eq!(count(&l, AT, 27), 2);
}

#[test]
fn a_piston_breaks_a_block_with_the_drops_a_listener_leaves() {
    let mut l = world();
    l.put(AT, "piston", &[("facing", "east")]);
    l.put([1, 1, 0], "poppy", &[]);
    fake::answer_with(ids::BLOCK_BREAK_BLOCK, 0, |p| {
        p.int(3).int(1).item(&stack("minecraft:diamond", 1));
    });
    l.put([-1, 1, 0], "redstone_block", &[]);
    l.run(4);
    fake::clear_answers();
    assert_eq!(l.drops, vec![stack("minecraft:diamond", 1)]);
    assert_eq!(l.spawned.len(), 1, "the experience {:?}", l.spawned);
    let asked = fired(ids::BLOCK_BREAK_BLOCK);
    let mut r = fake::read(&asked[0]);
    let all: Vec<_> = (0..6).filter_map(|_| r.int()).collect();
    assert_eq!(all, [1, 1, 0, 0, 1, 0]);
}

#[test]
fn a_refused_destroy_keeps_the_block() {
    let mut l = world();
    l.put(AT, "stone", &[]);
    fake::answer(ids::BLOCK_DESTROY, vec![CANCELLED]);
    assert!(!crate::destroy_block(&mut l, AT, true, 512));
    assert_eq!(l.name(AT), "minecraft:stone");
    // Some experience but no particles.
    fake::answer_with(ids::BLOCK_DESTROY, 0, |p| {
        p.int(default_of("minecraft:stone") as i32).int(5);
        p.int(1).int(0);
    });
    l.level_events.clear();
    assert!(crate::destroy_block(&mut l, AT, true, 512));
    fake::clear_answers();
    assert!(l.level_events.is_empty());
    assert!(l.spawned.iter().any(|s| s.0 == "minecraft:experience_orb"));
}

#[test]
fn shears_carve_a_pumpkin_unless_a_plugin_says_no() {
    let mut l = world();
    l.put(AT, "pumpkin", &[]);
    fake::answer_with(ids::SHEAR_BLOCK, CANCELLED, |_| {});
    let (result, _) = use_item(&mut l, stack("minecraft:shears", 1));
    assert_eq!(result, UseResult::Pass);
    assert_eq!(l.block(AT), default_of("minecraft:pumpkin"));
    fake::clear_answers();
    let (result, _) = use_item(&mut l, stack("minecraft:stick", 1));
    assert_eq!(result, UseResult::TryEmptyHand);
    let (result, _) = use_item(&mut l, stack("minecraft:shears", 1));
    assert_eq!(result, UseResult::Success);
    let carved = l.block(AT);
    assert_eq!(crate::state::name(carved), "minecraft:carved_pumpkin");
    // A click on the top carves the side toward the player.
    assert_eq!(crate::state::prop(carved, "facing"), Some("north"));
    let seeds = l.spawned.iter().filter(|s| s.0 == "minecraft:item").count();
    assert_eq!(seeds, 1);
}

#[test]
fn a_refused_bite_leaves_the_cake() {
    let mut l = world();
    l.put(AT, "cake", &[]);
    let bite = |l: &mut TestLevel| {
        let state = l.block(AT);
        let mut ctx = using(ItemStack::empty());
        let result = behaviour(state).use_without_item(l, state, AT, &mut ctx);
        (result, ctx.actions)
    };
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    let (result, actions) = bite(&mut l);
    assert_eq!((result, l.int(AT, "bites")), (UseResult::Pass, 0));
    assert!(matches!(actions[..], [UseAction::Resync]));
    fake::clear_answers();
    let (_, actions) = bite(&mut l);
    assert_eq!(l.int(AT, "bites"), 1);
    assert!(actions.iter().any(|a| matches!(a, UseAction::Eat { .. })));
}

#[test]
fn a_hit_lights_ore_when_plugins_let_it() {
    let mut l = world();
    let ore = l.put(AT, "redstone_ore", &[]);
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    behaviour(ore).attack(&mut l, ore, AT, 7);
    assert_eq!(l.prop(AT, "lit"), Some("false"));
    let asked = fired(ids::ENTITY_CHANGE_BLOCK);
    assert_eq!(fake::read(&asked[0]).int(), Some(7));
    fake::clear_answers();
    behaviour(ore).attack(&mut l, ore, AT, 7);
    assert_eq!(l.prop(AT, "lit"), Some("true"));
}

#[test]
fn plugins_keep_a_plant_that_lost_its_ground() {
    let mut l = world();
    let above = [0, 2, 0];
    l.put(AT, "grass_block", &[]);
    l.put(above, "poppy", &[]);
    fake::fired();
    fake::answer(ids::BLOCK_PHYSICS, vec![CANCELLED]);
    l.put(AT, "air", &[]);
    assert_eq!(l.name(above), "minecraft:poppy");
    assert!(!fired(ids::BLOCK_PHYSICS).is_empty());
    fake::clear_answers();
    l.put([1, 2, 0], "stone", &[]);
    assert_eq!(l.name(above), "minecraft:air");
}

#[test]
fn plugins_keep_the_lower_half_of_a_tall_plant() {
    let mut l = world();
    let lower = default_of("minecraft:sunflower");
    let upper = with(lower, "half", "upper");
    crate::set_block(&mut l, AT, lower, flags::KNOWN_SHAPE);
    crate::set_block(&mut l, [0, 2, 0], upper, flags::KNOWN_SHAPE);
    fake::answer(ids::BLOCK_PHYSICS, vec![CANCELLED]);
    crate::blocks::prevent_bottom_drop(&mut l, upper, [0, 2, 0], 7);
    assert_eq!(l.name(AT), "minecraft:sunflower");
    fake::clear_answers();
    crate::blocks::prevent_bottom_drop(&mut l, upper, [0, 2, 0], 7);
    assert_eq!(l.name(AT), "minecraft:air");
}

#[test]
fn a_refused_item_changes_nothing() {
    let cases = [
        ("minecraft:iron_axe", "oak_log"),
        ("minecraft:iron_hoe", "dirt"),
        ("minecraft:honeycomb", "copper_block"),
        ("minecraft:flint_and_steel", "candle"),
        ("minecraft:fire_charge", "stone"),
        ("minecraft:ender_eye", "end_portal_frame"),
    ];
    for (item, block) in cases {
        let mut l = world();
        let old = l.put(AT, block, &[]);
        let mut ctx = using(stack(item, 1));
        l.refuses = true;
        let result = crate::items::use_on(&mut l, old, AT, &mut ctx);
        assert_eq!((result, l.block(AT)), (UseResult::Fail, old), "{item}");
        assert_eq!(ctx.item, stack(item, 1));
        let (at, new) = l.asked.pop().expect("a question");
        l.refuses = false;
        crate::items::use_on(&mut l, old, AT, &mut ctx);
        assert_eq!(l.block(at), new, "{item}");
    }
}
