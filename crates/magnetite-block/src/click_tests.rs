// What clicks and hoppers do to single blocks.

use crate::GameEvent;
use crate::behaviour::{Clicker, UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, EntityRef, Level, Pos};
use crate::redstone::container::{Cont, read_items, write_items};
use crate::redstone::testlevel::TestLevel;
use crate::state::{default_of, with, with_flag};
use crate::ticking::testlevel::stack;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use magnetite_world::BlockEntity;

const AT: Pos = [0, 1, 0];

fn world() -> TestLevel {
    let mut l = TestLevel::new();
    l.floor(-6..=6, -6..=6);
    l
}

fn using(item: ItemStack, clicker: Clicker) -> UseContext {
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
        clicker,
    }
}

// Uses an item on the block and then the block alone when the item passes it on.
fn click(l: &mut TestLevel, ctx: &mut UseContext) -> UseResult {
    let state = l.block(AT);
    match behaviour(state).use_item_on(l, state, AT, ctx) {
        UseResult::TryEmptyHand => behaviour(state).use_without_item(l, state, AT, ctx),
        r => r,
    }
}

fn stats(ctx: &UseContext) -> Vec<&'static str> {
    let name = |a: &UseAction| match a {
        UseAction::Stat(name) => Some(*name),
        _ => None,
    };
    ctx.actions.iter().filter_map(name).collect()
}

fn fill(l: &mut TestLevel, pos: Pos, items: &[ItemStack], size: usize) {
    let mut slots = vec![ItemStack::empty(); size];
    slots[..items.len()].clone_from_slice(items);
    write_items(l.block_entity_mut(pos).expect("a container"), &slots);
}

fn left(l: &TestLevel, pos: Pos, size: usize) -> i32 {
    let items = read_items(l.block_entity(pos).expect("a container"), size);
    items.iter().map(|s| s.count).sum()
}

#[test]
fn campfires_count_food_and_stay_lit_when_full() {
    let mut l = world();
    l.put(AT, "campfire", &[("lit", "true")]);
    for _ in 0..4 {
        let mut ctx = using(stack("minecraft:beef", 2), Clicker::default());
        assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
        assert_eq!(stats(&ctx), ["minecraft:interact_with_campfire"]);
        assert_eq!(ctx.item.count, 1);
    }
    let mut ctx = using(stack("minecraft:beef", 2), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Consume);
    assert_eq!((stats(&ctx).len(), ctx.item.count), (0, 2));
    let mut ctx = using(stack("minecraft:iron_shovel", 1), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.prop(AT, "lit"), Some("false"));
    assert!(l.level_events.iter().any(|e| e.0 == 1009));
    assert!(stats(&ctx).is_empty());
}

#[test]
fn an_anchor_leaves_glowstone_to_the_other_hand() {
    let mut l = world();
    l.put(AT, "respawn_anchor", &[("charges", "1")]);
    l.dim = Some("minecraft:the_nether");
    let clicker = Clicker {
        other: stack("minecraft:glowstone", 1),
        ..Clicker::default()
    };
    let mut ctx = using(stack("minecraft:stick", 1), clicker);
    assert_eq!(click(&mut l, &mut ctx), UseResult::Pass);
    let mut ctx = using(stack("minecraft:stick", 1), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert!(matches!(ctx.actions[..], [UseAction::SetSpawn { pos: AT }]));
    // A player that already respawns here gains nothing.
    let clicker = Clicker {
        respawn: Some(AT),
        ..Clicker::default()
    };
    let mut ctx = using(ItemStack::empty(), clicker);
    assert_eq!(click(&mut l, &mut ctx), UseResult::Consume);
    assert!(ctx.actions.is_empty());
}

#[test]
fn only_game_masters_change_the_level_of_light() {
    let mut l = world();
    l.put(AT, "light", &[("level", "15")]);
    let mut ctx = using(ItemStack::empty(), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Consume);
    assert_eq!(l.int(AT, "level"), 15);
    ctx.clicker.master = true;
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.int(AT, "level"), 0);
}

#[test]
fn heads_go_on_top_of_note_blocks() {
    let mut l = world();
    l.put(AT, "note_block", &[]);
    let mut ctx = using(stack("minecraft:zombie_head", 1), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Pass);
    assert_eq!(l.int(AT, "note"), 0);
    ctx.face = Dir::North;
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.int(AT, "note"), 1);
}

#[test]
fn ore_lights_up_and_lets_only_fitting_blocks_through() {
    let mut l = world();
    l.put(AT, "redstone_ore", &[]);
    let mut ctx = using(stack("minecraft:stone", 1), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Pass);
    assert_eq!(l.prop(AT, "lit"), Some("true"));
    l.put([0, 2, 0], "stone", &[]);
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    let mut ctx = using(stack("minecraft:stick", 1), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
}

#[test]
fn a_shield_in_the_other_hand_stops_tools_on_blocks() {
    let mut l = world();
    l.put(AT, "oak_log", &[]);
    let state = l.block(AT);
    let clicker = Clicker {
        other: stack("minecraft:shield", 1),
        ..Clicker::default()
    };
    let mut ctx = using(stack("minecraft:iron_axe", 1), clicker);
    let r = crate::items::use_on(&mut l, state, AT, &mut ctx);
    assert_eq!((r, l.name(AT)), (UseResult::Pass, "minecraft:oak_log"));
    ctx.sneaking = true;
    let r = crate::items::use_on(&mut l, state, AT, &mut ctx);
    assert_eq!(
        (r, l.name(AT)),
        (UseResult::Success, "minecraft:stripped_oak_log")
    );
}

#[test]
fn roots_fall_out_of_the_clicked_face() {
    let mut l = world();
    l.put(AT, "rooted_dirt", &[]);
    let state = l.block(AT);
    let mut ctx = using(stack("minecraft:iron_hoe", 1), Clicker::default());
    ctx.face = Dir::East;
    crate::items::use_on(&mut l, state, AT, &mut ctx);
    assert_eq!(l.name(AT), "minecraft:dirt");
    let (kind, at, data) = l.spawned.first().expect("roots");
    assert_eq!(kind, "minecraft:item");
    assert!((at[0] - 1.125).abs() < 1.0e-9, "{at:?}");
    let Some(Tag::List(motion)) = data.get("Motion") else {
        panic!("no motion");
    };
    assert_eq!(motion[0], Tag::Double(0.1));
}

#[test]
fn hoppers_fill_holders_only_with_what_they_hold() {
    for (block, good, bad) in [
        ("jukebox", "minecraft:music_disc_cat", "minecraft:stone"),
        ("chiseled_bookshelf", "minecraft:book", "minecraft:stone"),
        (
            "shulker_box",
            "minecraft:stone",
            "minecraft:red_shulker_box",
        ),
    ] {
        let mut l = world();
        l.put(AT, block, &[]);
        l.put([0, 2, 0], "hopper", &[("facing", "down")]);
        fill(&mut l, [0, 2, 0], &[stack(bad, 1)], 5);
        l.run(20);
        assert_eq!(left(&l, [0, 2, 0], 5), 1, "{block} takes {bad}");
        fill(&mut l, [0, 2, 0], &[stack(good, 1)], 5);
        l.run(20);
        assert_eq!(left(&l, [0, 2, 0], 5), 0, "{block} refuses {good}");
    }
}

#[test]
fn a_disc_from_a_hopper_plays() {
    let mut l = world();
    l.put(AT, "jukebox", &[]);
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    let disc = stack("minecraft:music_disc_cat", 1);
    fill(&mut l, [0, 2, 0], &[disc], 5);
    l.run(20);
    assert_eq!(l.prop(AT, "has_record"), Some("true"));
    assert!(l.level_events.iter().any(|e| e.0 == 1010));
}

#[test]
fn crafters_keep_their_closed_slots_empty_and_fill_evenly() {
    let mut l = world();
    l.put(AT, "crafter", &[]);
    let off = Tag::IntArray(vec![0, 3, 4, 5, 6, 7, 8]);
    let be = l.block_entity_mut(AT).expect("a crafter");
    be.data.insert("disabled_slots".into(), off);
    l.put([0, 2, 0], "hopper", &[("facing", "down")]);
    fill(&mut l, [0, 2, 0], &[stack("minecraft:stone", 4)], 5);
    l.run(60);
    let items = read_items(l.block_entity(AT).expect("a crafter"), 9);
    let counts: Vec<i32> = items.iter().map(|s| s.count).collect();
    assert_eq!(counts, [0, 2, 2, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn composters_read_the_layers_of_the_item() {
    let layers = |n: i32| {
        let mut item = stack("minecraft:stone", 1);
        let value =
            ComponentValue::ResolvableInt(magnetite_protocol::types::ResolvableInt::Constant(n));
        crate::items::stack::set_component(&mut item, "minecraft:compostable", value);
        item
    };
    let mut l = world();
    l.put(AT, "composter", &[]);
    let mut ctx = using(layers(3), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.int(AT, "level"), 3);
    let mut ctx = using(layers(9), Clicker::default());
    click(&mut l, &mut ctx);
    assert_eq!(l.int(AT, "level"), 7, "it never grows past full");
    let mut ctx = using(stack("minecraft:stone", 1), Clicker::default());
    l.put(AT, "composter", &[]);
    assert_eq!(click(&mut l, &mut ctx), UseResult::Pass);
}

#[test]
fn picking_a_block_gives_the_right_item() {
    let item = |state: u32| crate::items::clone_item(state, None, false);
    let name = |state: u32| crate::items::stack::item_name(item(state).item);
    let of = |block: &str| default_of(&format!("minecraft:{block}"));
    for (block, want) in [
        ("red_candle_cake", "minecraft:cake"),
        ("attached_melon_stem", "minecraft:melon_seeds"),
        ("kelp_plant", "minecraft:kelp"),
        ("cave_vines_plant", "minecraft:glow_berries"),
        ("tall_seagrass", "minecraft:seagrass"),
        ("bamboo_sapling", "minecraft:bamboo"),
        ("potted_flowering_azalea_bush", "minecraft:flowering_azalea"),
        ("wheat", "minecraft:wheat_seeds"),
        ("stone", "minecraft:stone"),
    ] {
        assert_eq!(name(of(block)), want, "{block}");
    }
    assert_eq!(
        name(with(of("piston_head"), "type", "sticky")),
        "minecraft:sticky_piston"
    );
    assert!(item(of("nether_portal")).is_empty());
    let kept = |item: &ItemStack| match crate::items::stack::patched(item, "minecraft:block_state")
    {
        Some(ComponentValue::BlockState(p)) => p.clone(),
        _ => Vec::new(),
    };
    let pair = |k: &str, v: &str| vec![(k.to_owned(), v.to_owned())];
    assert_eq!(
        kept(&item(with(of("light"), "level", "7"))),
        pair("level", "7")
    );
    let hive = with(of("beehive"), "honey_level", "5");
    assert!(kept(&item(hive)).is_empty());
    let full = crate::items::clone_item(hive, None, true);
    assert_eq!(kept(&full), pair("honey_level", "5"));
}

#[test]
fn dispensed_stands_keep_the_name_of_their_item() {
    let mut l = world();
    l.put(AT, "dispenser", &[("facing", "up")]);
    let mut parts = Compound::new();
    parts.insert("minecraft:custom_name".into(), Tag::from("Bob"));
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::from("minecraft:armor_stand"));
    saved.insert("components".into(), Tag::Compound(parts));
    let stand = magnetite_entity::item_from_nbt(&saved).expect("a stand");
    fill(&mut l, AT, &[stand], 9);
    l.put([1, 1, 0], "redstone_block", &[]);
    l.run(6);
    let (kind, _, data) = l.spawned.first().expect("a stand");
    assert_eq!(kind, "minecraft:armor_stand");
    assert!(data.contains_key("CustomName"));
}

#[test]
fn powered_shelves_swap_only_when_there_is_something() {
    let mut l = world();
    l.put(AT, "oak_shelf", &[]);
    let powered = with_flag(l.block(AT), "powered", true);
    l.write(AT, powered);
    let mut ctx = using(ItemStack::empty(), Clicker::default());
    ctx.face = Dir::from_name(l.prop(AT, "facing").expect("a facing")).expect("a side");
    ctx.hit = [0.5, 1.5, 0.5];
    assert_eq!(click(&mut l, &mut ctx), UseResult::Consume);
    assert!(ctx.actions.is_empty());
    ctx.clicker.hotbar = 1 << 8;
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert!(matches!(
        ctx.actions[..],
        [UseAction::ShelfSwap { pos: AT }]
    ));
}

#[test]
fn adventure_players_leave_wires_and_candles_alone() {
    for (block, props) in [
        ("redstone_wire", &[][..]),
        ("candle", &[("lit", "true")][..]),
    ] {
        let mut l = world();
        l.put(AT, block, props);
        let before = l.block(AT);
        let mut ctx = using(ItemStack::empty(), Clicker::default());
        ctx.may_build = false;
        assert!(!click(&mut l, &mut ctx).consumes(), "{block}");
        assert_eq!(l.block(AT), before, "{block}");
        ctx.may_build = true;
        assert!(click(&mut l, &mut ctx).consumes(), "{block}");
        assert_ne!(l.block(AT), before, "{block}");
    }
}

#[test]
fn honey_takes_the_bottle_of_creative_players_too() {
    for creative in [false, true] {
        let mut l = world();
        l.put(AT, "beehive", &[("honey_level", "5")]);
        let bottle = stack("minecraft:glass_bottle", 1);
        let mut ctx = using(bottle, Clicker::default());
        ctx.creative = creative;
        assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
        assert_eq!(ctx.item, stack("minecraft:honey_bottle", 1));
        assert_eq!(l.int(AT, "honey_level"), 0);
    }
}

#[test]
fn pots_shake_for_what_goes_in_and_what_does_not() {
    let mut l = world();
    l.put(AT, "decorated_pot", &[]);
    l.set_block_entity(AT, BlockEntity::new("minecraft:decorated_pot"));
    let pot = crate::state::block_id(l.block(AT));
    let mut ctx = using(stack("minecraft:bone", 2), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    let inside = |l: &TestLevel| {
        let item = l.block_entity(AT)?.data.get("item")?;
        Some(magnetite_entity::item_from_nbt(item.as_compound()?)?.count)
    };
    assert_eq!((ctx.item.count, inside(&l)), (1, Some(1)));
    assert_eq!(l.events.pop_back(), Some((AT, pot, 1, 0)));
    assert_eq!(
        l.sounds.pop().as_deref(),
        Some("minecraft:block.decorated_pot.insert")
    );
    for item in [stack("minecraft:stick", 1), ItemStack::empty()] {
        let mut ctx = using(item, Clicker::default());
        assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
        assert_eq!(l.events.pop_back(), Some((AT, pot, 1, 1)));
        let sound = l.sounds.pop();
        assert_eq!(
            sound.as_deref(),
            Some("minecraft:block.decorated_pot.insert_fail")
        );
        assert_eq!(inside(&l), Some(1));
    }
    // Clients hear only about the two ways to shake.
    let state = l.block(AT);
    let mut told = |a, b| behaviour(state).triggered_event(&mut l, state, AT, a, b);
    assert!(told(1, 0) && told(1, 1) && !told(1, 2) && !told(2, 0));
}

#[test]
fn a_bookshelf_hands_its_book_over() {
    let mut l = world();
    l.put(AT, "chiseled_bookshelf", &[("facing", "north")]);
    l.set_block_entity(AT, BlockEntity::new("minecraft:chiseled_bookshelf"));
    let front = |item| UseContext {
        face: Dir::North,
        hit: [0.9, 1.9, 0.0],
        ..using(item, Clicker::default())
    };
    let mut ctx = front(stack("minecraft:book", 1));
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.prop(AT, "slot_0_occupied"), Some("true"));
    l.vibes.clear();
    let mut ctx = front(ItemStack::empty());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.prop(AT, "slot_0_occupied"), Some("false"));
    let given = |a: &UseAction| matches!(a, UseAction::Give(b) if b.count == 1);
    assert!(ctx.actions.iter().any(given) && ctx.item.is_empty());
    let sources: Vec<Option<i32>> = l.vibes.iter().map(|v| v.source.map(|s| s.id)).collect();
    assert_eq!(sources, [None, Some(7)]);
}

fn filled(ctx: &UseContext) -> Vec<(ItemStack, bool)> {
    let new = |a: &UseAction| match a {
        UseAction::Give(i) => Some((i.clone(), true)),
        UseAction::Fill(i) => Some((i.clone(), false)),
        _ => None,
    };
    ctx.actions.iter().filter_map(new).collect()
}

#[test]
fn creative_players_keep_what_they_dip_into_a_cauldron() {
    let mut l = world();
    l.put(AT, "water_cauldron", &[("level", "3")]);
    let bottle = stack("minecraft:glass_bottle", 1);
    let mut ctx = using(bottle.clone(), Clicker::default());
    ctx.creative = true;
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!((l.int(AT, "level"), &ctx.item), (2, &bottle));
    let water = crate::blocks::water_potion_stack();
    assert_eq!(filled(&ctx), [(water.clone(), false)]);
    // A washed box always comes on top.
    l.put(AT, "water_cauldron", &[("level", "3")]);
    let mut ctx = using(stack("minecraft:red_shulker_box", 1), Clicker::default());
    ctx.creative = true;
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(ctx.item, stack("minecraft:red_shulker_box", 1));
    assert_eq!(filled(&ctx), [(stack("minecraft:shulker_box", 1), true)]);
    // Others trade the held item for the result.
    let mut ctx = using(bottle, Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(ctx.item, water);
    assert!(filled(&ctx).is_empty());
}

#[test]
fn a_lever_names_nobody_as_the_one_who_pulled_it() {
    let mut l = world();
    l.put(AT, "lever", &[("face", "floor"), ("facing", "north")]);
    let mut ctx = using(ItemStack::empty(), Clicker::default());
    assert_eq!(click(&mut l, &mut ctx), UseResult::Success);
    assert_eq!(l.prop(AT, "powered"), Some("true"));
    assert_eq!(l.sounds, ["minecraft:block.lever.click"]);
    let pulls = l
        .vibes
        .iter()
        .filter(|e| e.event == GameEvent::BlockActivate);
    let by: Vec<_> = pulls.map(|e| e.source).collect();
    assert_eq!(by, [None]);
}

#[test]
fn hoppers_leave_only_bottles_behind_an_ingredient() {
    let mut l = world();
    l.put(AT, "brewing_stand", &[]);
    let wart = stack("minecraft:nether_wart", 1);
    let bottle = stack("minecraft:glass_bottle", 1);
    let stand = Cont::at(&l, AT).expect("a brewing stand");
    for side in [Dir::Down, Dir::North] {
        assert!(!stand.can_take(3, &wart, side, &[]), "{side:?}");
        assert!(stand.can_take(3, &bottle, side, &[]), "{side:?}");
        assert!(stand.can_take(0, &wart, side, &[]), "{side:?}");
    }
}

#[test]
fn an_arrow_beside_a_wooden_button_does_not_press_it() {
    let press = |x: f64| {
        let mut l = world();
        l.put([1, 1, 0], "stone", &[]);
        l.put(AT, "oak_button", &[("face", "wall"), ("facing", "west")]);
        l.shape = vec![[0.875, 0.375, 0.3125, 1.0, 0.625, 0.6875]];
        let arrow = EntityRef {
            id: 9,
            kind: "minecraft:arrow".into(),
            pos: [x, 1.5, 0.5],
            living: false,
            spectator: false,
            ignores_triggers: false,
            on_ground: false,
        };
        l.mobs.push(arrow.clone());
        let s = l.block(AT);
        behaviour(s).entity_inside(&mut l, s, AT, &arrow);
        l.prop(AT, "powered") == Some("true")
    };
    assert!(press(0.9), "it touches the button");
    assert!(!press(0.2), "it only flies by in the same block");
}
