// Unit tests of picking sweet berries and glow berries, like vanilla useWithoutItem.

use crate::behaviour::{UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos};
use crate::state::{default_of, flag, int, with_flag, with_int};
use crate::ticking::testlevel::{TestLevel, stack};
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

// The test level that also keeps the sounds and game events.
struct Ears {
    l: TestLevel,
    sounds: Vec<(String, f32, f32)>,
    events: Vec<Emission>,
}

impl Level for Ears {
    fn block(&self, pos: Pos) -> u32 {
        self.l.block(pos)
    }
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        self.l.write(pos, state)
    }
    fn is_loaded(&self, pos: Pos) -> bool {
        self.l.is_loaded(pos)
    }
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.l.block_entity(pos)
    }
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.l.block_entity_mut(pos)
    }
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.l.set_block_entity(pos, be)
    }
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.l.remove_block_entity(pos)
    }
    fn game_time(&self) -> i64 {
        self.l.game_time()
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        self.l.next_int(bound)
    }
    fn next_float(&mut self) -> f32 {
        self.l.next_float()
    }
    fn next_double(&mut self) -> f64 {
        self.l.next_double()
    }
    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.l.schedule_tick(pos, block, delay, priority)
    }
    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.l.schedule_fluid_tick(pos, fluid, delay)
    }
    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.l.has_scheduled_tick(pos, block)
    }
    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.l.level_event(event, pos, data)
    }
    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.l.block_event(pos, block, b0, b1)
    }
    fn sound(&mut self, _pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.sounds.push((sound.to_owned(), volume, pitch));
    }
    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.l.spawn_item(pos, item)
    }
    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.l.spawn_entity(kind, pos, data)
    }
    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        self.l.place_feature(feature, pos)
    }
    fn raw_brightness(&self, pos: Pos) -> i32 {
        self.l.raw_brightness(pos)
    }
    fn is_raining_at(&self, pos: Pos) -> bool {
        self.l.is_raining_at(pos)
    }
    fn game_event(&mut self, e: Emission) {
        self.events.push(e);
    }
}

fn ears() -> Ears {
    Ears {
        l: TestLevel::new(),
        sounds: Vec::new(),
        events: Vec::new(),
    }
}

fn hand(item: ItemStack) -> UseContext {
    UseContext {
        player: 7,
        hand: 0,
        item,
        creative: false,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5, 1.5, 0.5],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 2.6, 2.5],
        actions: Vec::new(),
    }
}

fn picked(l: &Ears, item: &str) -> i32 {
    let id = magnetite_data::registries::ITEM.id(item).unwrap() as i32;
    l.l.items
        .iter()
        .filter(|(_, s)| s.item == id)
        .map(|(_, s)| s.count)
        .sum()
}

#[test]
fn ripe_berry_bushes_give_two_or_three_berries_and_drop_to_age_one() {
    let pos = [0, 1, 0];
    for _ in 0..8 {
        let mut l = ears();
        l.l.put([0, 0, 0], "minecraft:grass_block");
        let ripe = with_int(default_of("minecraft:sweet_berry_bush"), "age", 3);
        l.l.put_state(pos, ripe);
        let r = behaviour(ripe).use_without_item(&mut l, ripe, pos, &mut hand(ItemStack::empty()));
        assert_eq!(r, UseResult::Success);
        let n = picked(&l, "sweet_berries");
        assert!(
            (2..=3).contains(&n),
            "a ripe bush gives one plus one or two, got {n}"
        );
        assert_eq!(
            int(l.block(pos), "age"),
            1,
            "the bush is picked back to age one"
        );
        let (name, volume, pitch) = l.sounds[0].clone();
        assert_eq!(name, "minecraft:block.sweet_berry_bush.pick_berries");
        assert!(volume == 1.0 && (0.8..1.2).contains(&pitch));
        assert_eq!(l.events.len(), 1);
        let e = &l.events[0];
        assert_eq!(e.event, GameEvent::BlockChange);
        assert_eq!(e.block_pos(), pos);
        assert_eq!(
            e.state,
            Some(l.block(pos)),
            "the event carries the picked state"
        );
        assert_eq!(
            e.source.as_ref().map(|s| s.id),
            Some(7),
            "the picker caused it"
        );
    }
}

#[test]
fn berry_bush_ages_and_bone_meal() {
    let pos = [0, 1, 0];
    let mut l = ears();
    l.l.put([0, 0, 0], "minecraft:grass_block");
    // Age two gives one or two berries, age one and below give nothing.
    let two = with_int(default_of("minecraft:sweet_berry_bush"), "age", 2);
    l.l.put_state(pos, two);
    let r = behaviour(two).use_without_item(&mut l, two, pos, &mut hand(ItemStack::empty()));
    assert_eq!(r, UseResult::Success);
    assert!((1..=2).contains(&picked(&l, "sweet_berries")));
    let one = l.block(pos);
    assert_eq!(int(one, "age"), 1);
    let r = behaviour(one).use_without_item(&mut l, one, pos, &mut hand(ItemStack::empty()));
    assert_eq!(r, UseResult::Pass, "nothing to pick");
    assert_eq!(l.sounds.len(), 1);
    // Bone meal on an unripe bush goes to the item, other items fall through to picking.
    let meal = stack("bone_meal", 1);
    let r = behaviour(one).use_item_on(&mut l, one, pos, &mut hand(meal.clone()));
    assert_eq!(r, UseResult::Pass);
    let ripe = with_int(one, "age", 3);
    let r = behaviour(ripe).use_item_on(&mut l, ripe, pos, &mut hand(meal));
    assert_eq!(
        r,
        UseResult::TryEmptyHand,
        "a ripe bush is picked even with bone meal"
    );
    let r = behaviour(one).use_item_on(&mut l, one, pos, &mut hand(stack("stick", 1)));
    assert_eq!(r, UseResult::TryEmptyHand);
}

#[test]
fn cave_vines_with_berries_give_one_glow_berry() {
    for name in ["minecraft:cave_vines", "minecraft:cave_vines_plant"] {
        let pos = [0, 4, 0];
        let mut l = ears();
        l.l.put([0, 5, 0], "minecraft:stone");
        let ripe = with_flag(default_of(name), "berries", true);
        l.l.put_state(pos, ripe);
        let r = behaviour(ripe).use_without_item(&mut l, ripe, pos, &mut hand(ItemStack::empty()));
        assert_eq!(r, UseResult::Success, "{name}");
        assert_eq!(picked(&l, "glow_berries"), 1, "{name} gives one glow berry");
        let now = l.block(pos);
        assert!(!flag(now, "berries"), "{name} loses its berries");
        assert_eq!(crate::state::name(now), name, "still the same vine block");
        assert_eq!(l.sounds[0].0, "minecraft:block.cave_vines.pick_berries");
        let e = &l.events[0];
        assert_eq!(e.event, GameEvent::BlockChange);
        assert_eq!(e.state, Some(now));
        assert_eq!(e.source.as_ref().map(|s| s.id), Some(7));

        let r = behaviour(now).use_without_item(&mut l, now, pos, &mut hand(ItemStack::empty()));
        assert_eq!(r, UseResult::Pass, "bare vines have nothing to pick");
        assert_eq!(picked(&l, "glow_berries"), 1);
    }
}
