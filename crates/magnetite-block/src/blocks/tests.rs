// Unit tests of block placement and updates on a small in memory level.

use crate::behaviour::{PlaceContext, UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags};
use crate::state::{self, default_of, flag, prop};
use crate::update::set_block;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::HashMap;

// Stone below y zero.
struct Mem {
    blocks: HashMap<Pos, u32>,
    entities: HashMap<Pos, BlockEntity>,
    items: Vec<ItemStack>,
    sounds: Vec<String>,
    seed: u64,
}

impl Mem {
    fn new() -> Self {
        Self {
            blocks: HashMap::new(),
            entities: HashMap::new(),
            items: Vec::new(),
            sounds: Vec::new(),
            seed: 7,
        }
    }
    fn put(&mut self, pos: Pos, name: &str) {
        self.blocks.insert(pos, default_of(name));
    }
    fn rand(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed >> 33
    }
}

impl Level for Mem {
    fn block(&self, pos: Pos) -> u32 {
        self.blocks.get(&pos).copied().unwrap_or_else(|| {
            if pos[1] <= 0 {
                default_of("minecraft:stone")
            } else {
                0
            }
        })
    }
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        let old = self.block(pos);
        self.blocks.insert(pos, state);
        Some(old)
    }
    fn is_loaded(&self, _pos: Pos) -> bool {
        true
    }
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity> {
        self.entities.get(&pos)
    }
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.entities.get_mut(&pos)
    }
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity) {
        self.entities.insert(pos, be);
    }
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity> {
        self.entities.remove(&pos)
    }
    fn game_time(&self) -> i64 {
        100
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        (self.rand() % bound.max(1) as u64) as i32
    }
    fn next_float(&mut self) -> f32 {
        (self.rand() % 1000) as f32 / 1000.0
    }
    fn next_double(&mut self) -> f64 {
        (self.rand() % 1000) as f64 / 1000.0
    }
    fn schedule_tick(&mut self, _p: Pos, _b: u32, _d: i32, _pr: i8) {}
    fn schedule_fluid_tick(&mut self, _p: Pos, _f: u32, _d: i32) {}
    fn has_scheduled_tick(&self, _p: Pos, _b: u32) -> bool {
        false
    }
    fn level_event(&mut self, _e: i32, _p: Pos, _d: i32) {}
    fn block_event(&mut self, _p: Pos, _b: u32, _b0: u8, _b1: u8) {}
    fn sound(&mut self, _pos: [f64; 3], sound: &str, _v: f32, _p: f32) {
        self.sounds.push(sound.to_string());
    }
    fn spawn_item(&mut self, _pos: [f64; 3], item: ItemStack) {
        self.items.push(item);
    }
    fn spawn_entity(&mut self, _k: &str, _p: [f64; 3], _d: Compound) {}
    fn place_feature(&mut self, _f: &str, _p: Pos) -> bool {
        false
    }
    fn raw_brightness(&self, _p: Pos) -> i32 {
        15
    }
    fn is_raining_at(&self, _p: Pos) -> bool {
        false
    }
}

fn ctx(pos: Pos, face: Dir, yaw: f32) -> PlaceContext {
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    PlaceContext {
        pos,
        clicked: pos,
        face,
        hit: c,
        yaw,
        pitch: 0.0,
        sneaking: false,
        replacing_clicked: false,
        item: ItemStack::empty(),
        player: Some(1),
        dispensed: None,
    }
}

// Places a block like an item would.
fn place(level: &mut Mem, name: &str, c: &PlaceContext) -> Option<u32> {
    let default = default_of(name);
    let b = behaviour(default);
    let s = b.placement_state(level, c, default)?;
    if !b.can_survive(level, s, c.pos) {
        return None;
    }
    set_block(level, c.pos, s, flags::ALL);
    b.placed_by(level, s, c.pos, c.player);
    Some(level.block(c.pos))
}

fn use_ctx() -> UseContext {
    UseContext {
        player: 1,
        hand: 0,
        item: ItemStack::empty(),
        creative: false,
        may_build: true,
        sneaking: false,
        face: Dir::Up,
        hit: [0.5; 3],
        inside: false,
        yaw: 0.0,
        pitch: 0.0,
        eye: [0.5, 1.6, 0.5],
        reach: 4.5,
        actions: Vec::new(),
        clicker: Default::default(),
    }
}

// South facing player.
const SOUTH: f32 = 0.0;

#[test]
fn door_halves_live_and_die_together() {
    let mut l = Mem::new();
    let d = place(
        &mut l,
        "minecraft:oak_door",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(d, "half"), Some("lower"));
    let up = l.block([0, 2, 0]);
    assert!(state::is(up, "minecraft:oak_door"));
    assert_eq!(prop(up, "half"), Some("upper"));
    // Opening the lower half opens the upper half through the shape update.
    let mut u = use_ctx();
    let r = behaviour(d).use_without_item(&mut l, d, [0, 1, 0], &mut u);
    assert_eq!(r, UseResult::Success);
    assert!(flag(l.block([0, 1, 0]), "open"));
    assert!(flag(l.block([0, 2, 0]), "open"));
    // Breaking the lower half removes the upper half.
    crate::update::destroy_block(&mut l, [0, 1, 0], false, flags::LIMIT);
    assert!(state::is_air(l.block([0, 1, 0])));
    assert!(state::is_air(l.block([0, 2, 0])));
}

#[test]
fn chests_join_when_placed_next_to_each_other() {
    let mut l = Mem::new();
    let a = place(&mut l, "minecraft:chest", &ctx([0, 1, 0], Dir::Up, SOUTH)).unwrap();
    assert_eq!(prop(a, "type"), Some("single"));
    assert_eq!(prop(a, "facing"), Some("north"));
    let b = place(&mut l, "minecraft:chest", &ctx([1, 1, 0], Dir::Up, SOUTH)).unwrap();
    assert_ne!(prop(b, "type"), Some("single"));
    assert_ne!(prop(l.block([0, 1, 0]), "type"), Some("single"));
    assert!(l.block_entity([0, 1, 0]).is_some());
}

#[test]
fn chest_drops_its_items_when_removed() {
    let mut l = Mem::new();
    place(&mut l, "minecraft:chest", &ctx([0, 1, 0], Dir::Up, SOUTH)).unwrap();
    let mut item = Compound::new();
    item.insert("Slot".into(), Tag::Byte(0));
    item.insert("id".into(), Tag::String("minecraft:stick".into()));
    item.insert("count".into(), Tag::Int(5));
    l.block_entity_mut([0, 1, 0])
        .unwrap()
        .data
        .insert("Items".into(), Tag::List(vec![Tag::Compound(item)]));
    set_block(&mut l, [0, 1, 0], 0, flags::ALL);
    let total: i32 = l.items.iter().map(|i| i.count).sum();
    assert_eq!(total, 5);
}

#[test]
fn beds_place_both_parts() {
    let mut l = Mem::new();
    let foot = place(&mut l, "minecraft:red_bed", &ctx([0, 1, 0], Dir::Up, SOUTH)).unwrap();
    assert_eq!(prop(foot, "part"), Some("foot"));
    let head = l.block([0, 1, 1]);
    assert_eq!(prop(head, "part"), Some("head"));
    let mut u = use_ctx();
    behaviour(head).use_without_item(&mut l, head, [0, 1, 1], &mut u);
    assert_eq!(u.actions, vec![UseAction::Sleep { pos: [0, 1, 1] }]);
    set_block(&mut l, [0, 1, 0], 0, flags::ALL);
    assert!(state::is_air(l.block([0, 1, 1])));
}

#[test]
fn basic_calls_on_every_block_do_not_panic() {
    for b in magnetite_data::blocks::BLOCKS {
        let default = b.default_state;
        let beh = behaviour(default);
        let mut l = Mem::new();
        let c = ctx([0, 1, 0], Dir::Up, SOUTH);
        let s = beh.placement_state(&l, &c, default).unwrap_or(default);
        let _ = beh.can_survive(&l, s, [0, 1, 0]);
        l.blocks.insert([0, 1, 0], s);
        for d in Dir::ALL {
            let n = crate::level::offset([0, 1, 0], d);
            let nb = l.block(n);
            let _ = beh.update_shape(&mut l, s, [0, 1, 0], d, n, nb);
        }
        let _ = beh.new_block_entity(s);
        let _ = beh.analog_output(&l, s, [0, 1, 0]);
        let mut u = use_ctx();
        beh.use_without_item(&mut l, s, [0, 1, 0], &mut u);
        beh.use_item_on(&mut l, s, [0, 1, 0], &mut u);
        beh.pre_remove(&mut l, s, [0, 1, 0]);
    }
}

#[test]
fn block_entities_exist_for_entity_blocks() {
    for name in [
        "minecraft:chest",
        "minecraft:furnace",
        "minecraft:oak_sign",
        "minecraft:white_banner",
        "minecraft:skeleton_skull",
        "minecraft:barrel",
        "minecraft:ender_chest",
        "minecraft:enchanting_table",
        "minecraft:lectern",
        "minecraft:bell",
    ] {
        let s = default_of(name);
        let be = behaviour(s).new_block_entity(s);
        assert!(be.is_some(), "{name} needs a block entity");
    }
}

fn obsidian_frame(l: &mut Mem) {
    for x in 0..=3 {
        for y in 1..=5 {
            let edge = x == 0 || x == 3 || y == 1 || y == 5;
            if edge {
                l.put([x, y, 0], "minecraft:obsidian");
            }
        }
    }
}

#[test]
fn fire_in_an_obsidian_frame_lights_a_portal() {
    let mut l = Mem::new();
    obsidian_frame(&mut l);
    set_block(&mut l, [1, 2, 0], default_of("minecraft:fire"), flags::ALL);
    for x in 1..=2 {
        for y in 2..=4 {
            let s = l.block([x, y, 0]);
            assert!(state::is(s, "minecraft:nether_portal"), "{x} {y}");
            assert_eq!(prop(s, "axis"), Some("x"));
        }
    }
    // Breaking a frame block removes the portal.
    set_block(&mut l, [0, 3, 0], 0, flags::ALL);
    assert!(state::is_air(l.block([1, 3, 0])));
}

#[test]
fn plugins_see_a_portal_before_it_is_lit() {
    use magnetite_entity::plugin_hooks::{CANCELLED, fake, ids};
    fake::listen();
    fake::answer(ids::WORLD_CHANGE, vec![CANCELLED]);
    let mut l = Mem::new();
    obsidian_frame(&mut l);
    crate::plugin::lit_by(9, || {
        set_block(&mut l, [1, 2, 0], default_of("minecraft:fire"), flags::ALL);
    });
    fake::clear_answers();
    assert!(!state::is(l.block([1, 3, 0]), "minecraft:nether_portal"));
    let fired = fake::fired();
    let portal = fired.iter().find(|f| f.0 == ids::WORLD_CHANGE);
    let mut r = fake::read(&portal.expect("a portal event").1);
    assert_eq!((r.int(), r.str().as_deref()), (Some(1), Some("FIRE")));
    assert_eq!((r.int(), r.int()), (Some(9), Some(10 + 6)));
}
