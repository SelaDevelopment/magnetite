// Unit tests of block placement and updates on a small in memory level.

use crate::behaviour::{PlaceContext, UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags};
use crate::state::{self, default_of, flag, int, prop};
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
fn class_data() {
    use magnetite_data::block_data;
    let door = default_of("minecraft:oak_door");
    assert_eq!(block_data::class(door), "DoorBlock");
    assert!(block_data::is_a(
        default_of("minecraft:chest"),
        "BaseEntityBlock"
    ));
    assert_eq!(block_data::destroy_time(default_of("minecraft:stone")), 1.5);
    assert_eq!(block_data::item(door), Some("minecraft:oak_door"));
    assert_eq!(
        block_data::block_entity(default_of("minecraft:chest")),
        Some("minecraft:chest")
    );
}

#[test]
fn slab_bottom_top_double() {
    let mut l = Mem::new();
    let mut c = ctx([0, 1, 0], Dir::Up, SOUTH);
    let s = place(&mut l, "minecraft:oak_slab", &c).unwrap();
    assert_eq!(prop(s, "type"), Some("bottom"));
    c.pos = [2, 1, 0];
    c.face = Dir::Down;
    let s = place(&mut l, "minecraft:oak_slab", &c).unwrap();
    assert_eq!(prop(s, "type"), Some("top"));
    // Clicking the side of a block in the upper half gives a top slab.
    let mut c = ctx([4, 1, 0], Dir::North, SOUTH);
    c.hit[1] = 1.75;
    let s = place(&mut l, "minecraft:oak_slab", &c).unwrap();
    assert_eq!(prop(s, "type"), Some("top"));
    // Another slab on the bottom slab makes a double slab.
    let mut c = ctx([0, 1, 0], Dir::Up, SOUTH);
    c.item = crate::blocks::util::stack("minecraft:oak_slab", 1);
    let old = l.block([0, 1, 0]);
    assert!(behaviour(old).can_be_replaced(old, &{
        let mut r = c.clone();
        r.replacing_clicked = true;
        r
    }));
    let s = place(&mut l, "minecraft:oak_slab", &c).unwrap();
    assert_eq!(prop(s, "type"), Some("double"));
}

#[test]
fn stairs_make_corners() {
    let mut l = Mem::new();
    // A stair facing north.
    let a = place(
        &mut l,
        "minecraft:oak_stairs",
        &ctx([0, 1, 0], Dir::Up, 180.0),
    )
    .unwrap();
    assert_eq!(prop(a, "facing"), Some("north"));
    assert_eq!(prop(a, "shape"), Some("straight"));
    let b = place(
        &mut l,
        "minecraft:oak_stairs",
        &ctx([0, 1, 1], Dir::Up, 90.0),
    )
    .unwrap();
    assert_eq!(prop(b, "facing"), Some("west"));
    // The second stair sits in front of the first.
    assert_eq!(prop(l.block([0, 1, 0]), "shape"), Some("inner_left"));
    assert_eq!(prop(l.block([0, 1, 1]), "shape"), Some("straight"));
    // A stair behind the first one.
    let mut l = Mem::new();
    place(
        &mut l,
        "minecraft:oak_stairs",
        &ctx([0, 1, 0], Dir::Up, 180.0),
    )
    .unwrap();
    place(
        &mut l,
        "minecraft:oak_stairs",
        &ctx([0, 1, -1], Dir::Up, 270.0),
    )
    .unwrap();
    assert_eq!(prop(l.block([0, 1, 0]), "shape"), Some("outer_right"));
}

#[test]
fn wall_gets_tall_arms_under_blocks() {
    let mut l = Mem::new();
    place(
        &mut l,
        "minecraft:cobblestone_wall",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    place(
        &mut l,
        "minecraft:cobblestone_wall",
        &ctx([1, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    // A full block above the east wall makes its west arm tall.
    set_block(&mut l, [1, 2, 0], default_of("minecraft:stone"), flags::ALL);
    assert_eq!(prop(l.block([1, 1, 0]), "west"), Some("tall"));
}

#[test]
fn fences_connect() {
    let mut l = Mem::new();
    l.put([1, 1, 0], "minecraft:stone");
    let f = place(
        &mut l,
        "minecraft:oak_fence",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert!(flag(f, "east"));
    assert!(!flag(f, "west"));
    let g = place(
        &mut l,
        "minecraft:oak_fence",
        &ctx([-1, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert!(flag(g, "east"));
    // The first fence learned about its new neighbour through the shape update.
    assert!(flag(l.block([0, 1, 0]), "west"));
    // A nether brick fence does not connect to wooden fences.
    let n = place(
        &mut l,
        "minecraft:nether_brick_fence",
        &ctx([-2, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert!(!flag(n, "east"));
}

#[test]
fn walls_get_posts_and_arms() {
    let mut l = Mem::new();
    let a = place(
        &mut l,
        "minecraft:cobblestone_wall",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert!(flag(a, "up"));
    place(
        &mut l,
        "minecraft:cobblestone_wall",
        &ctx([1, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(l.block([0, 1, 0]), "east"), Some("low"));
    assert_eq!(prop(l.block([1, 1, 0]), "west"), Some("low"));
}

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
fn iron_door_ignores_hands() {
    let mut l = Mem::new();
    let d = place(
        &mut l,
        "minecraft:iron_door",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    let r = behaviour(d).use_without_item(&mut l, d, [0, 1, 0], &mut use_ctx());
    assert_eq!(r, UseResult::Pass);
}

#[test]
fn trapdoor_and_gate_toggle() {
    let mut l = Mem::new();
    let t = place(
        &mut l,
        "minecraft:oak_trapdoor",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(t, "half"), Some("bottom"));
    behaviour(t).use_without_item(&mut l, t, [0, 1, 0], &mut use_ctx());
    assert!(flag(l.block([0, 1, 0]), "open"));
    assert!(!l.sounds.is_empty());
    let g = place(
        &mut l,
        "minecraft:oak_fence_gate",
        &ctx([3, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    behaviour(g).use_without_item(&mut l, g, [3, 1, 0], &mut use_ctx());
    assert!(flag(l.block([3, 1, 0]), "open"));
}

#[test]
fn torches_need_support() {
    let mut l = Mem::new();
    assert!(place(&mut l, "minecraft:torch", &ctx([0, 5, 0], Dir::Up, SOUTH)).is_none());
    assert!(place(&mut l, "minecraft:torch", &ctx([0, 1, 0], Dir::Up, SOUTH)).is_some());
    l.put([5, 1, 5], "minecraft:stone");
    let w = place(
        &mut l,
        "minecraft:wall_torch",
        &ctx([6, 1, 5], Dir::East, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(w, "facing"), Some("east"));
    // Removing the support breaks the torch through the shape update.
    set_block(&mut l, [5, 1, 5], 0, flags::ALL);
    assert!(state::is_air(l.block([6, 1, 5])));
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
fn pillar_axis_and_facing_blocks() {
    let mut l = Mem::new();
    let log = place(
        &mut l,
        "minecraft:oak_log",
        &ctx([0, 1, 0], Dir::East, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(log, "axis"), Some("x"));
    let f = place(&mut l, "minecraft:furnace", &ctx([2, 1, 0], Dir::Up, SOUTH)).unwrap();
    assert_eq!(prop(f, "facing"), Some("north"));
    let g = place(
        &mut l,
        "minecraft:white_glazed_terracotta",
        &ctx([4, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert_eq!(prop(g, "facing"), Some("north"));
}

#[test]
fn cake_is_eaten_in_bites() {
    let mut l = Mem::new();
    let c = place(&mut l, "minecraft:cake", &ctx([0, 1, 0], Dir::Up, SOUTH)).unwrap();
    let mut u = use_ctx();
    behaviour(c).use_without_item(&mut l, c, [0, 1, 0], &mut u);
    assert_eq!(int(l.block([0, 1, 0]), "bites"), 1);
    assert!(matches!(
        u.actions[..],
        [
            UseAction::Stat("minecraft:eat_cake_slice"),
            UseAction::Eat { .. }
        ]
    ));
    // A full player leaves it alone.
    let mut u = use_ctx();
    u.clicker.sated = true;
    let cake = l.block([0, 1, 0]);
    let r = behaviour(cake).use_without_item(&mut l, cake, [0, 1, 0], &mut u);
    assert_eq!(r, UseResult::Pass);
    assert_eq!(int(l.block([0, 1, 0]), "bites"), 1);
}

#[test]
fn sign_edit_side() {
    let mut l = Mem::new();
    let s = place(
        &mut l,
        "minecraft:oak_sign",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    assert!(l.block_entity([0, 1, 0]).is_some());
    let mut u = use_ctx();
    u.eye = [0.5, 1.6, -5.0];
    behaviour(s).use_without_item(&mut l, s, [0, 1, 0], &mut u);
    assert!(matches!(
        u.actions[0],
        UseAction::EditSign { front: true, .. }
    ));
    let mut u = use_ctx();
    u.eye = [0.5, 1.6, 5.0];
    behaviour(s).use_without_item(&mut l, s, [0, 1, 0], &mut u);
    assert!(matches!(
        u.actions[0],
        UseAction::EditSign { front: false, .. }
    ));
}

#[test]
fn adventure_players_leave_signs_alone() {
    let mut l = Mem::new();
    let at = [0, 1, 0];
    let s = place(&mut l, "minecraft:oak_sign", &ctx(at, Dir::Up, SOUTH)).unwrap();
    let dye = magnetite_inventory::stack::make("minecraft:red_dye", 1);
    write_sign(&mut l, at, "hello");
    for may_build in [false, true] {
        let mut u = use_ctx();
        u.may_build = may_build;
        behaviour(s).use_without_item(&mut l, s, at, &mut u);
        assert_eq!(u.actions.len(), usize::from(may_build));
        u.item = dye.clone();
        let used = crate::items::use_on_pre(&mut l, s, at, &mut u);
        assert_eq!(matches!(used, UseResult::Success), may_build);
    }
}

// Writes the first line of both sides of a sign.
fn write_sign(l: &mut Mem, at: Pos, line: &str) {
    let data = &mut l.block_entity_mut(at).expect("a sign").data;
    for side in ["front_text", "back_text"] {
        let Some(Tag::Compound(text)) = data.get_mut(side) else {
            panic!("no text");
        };
        let mut lines = vec![Tag::String(String::new()); 4];
        lines[0] = Tag::String(line.into());
        text.insert("messages".into(), Tag::List(lines));
    }
}

#[test]
fn only_written_signs_take_dye() {
    let mut l = Mem::new();
    let at = [0, 1, 0];
    let s = place(&mut l, "minecraft:oak_sign", &ctx(at, Dir::Up, SOUTH)).unwrap();
    let using = |l: &mut Mem, item: &str| {
        let mut u = use_ctx();
        u.item = magnetite_inventory::stack::make(item, 1);
        crate::items::use_on_pre(l, s, at, &mut u)
    };
    for item in ["minecraft:red_dye", "minecraft:glow_ink_sac"] {
        write_sign(&mut l, at, "");
        assert!(matches!(using(&mut l, item), UseResult::TryEmptyHand));
        write_sign(&mut l, at, "hello");
        assert!(matches!(using(&mut l, item), UseResult::Success));
    }
    // Wax goes on any sign.
    write_sign(&mut l, at, "");
    let wax = using(&mut l, "minecraft:honeycomb");
    assert!(matches!(wax, UseResult::Success));
}

#[test]
fn a_sign_takes_the_color_a_dye_carries() {
    let mut l = Mem::new();
    let at = [0, 1, 0];
    let s = place(&mut l, "minecraft:oak_sign", &ctx(at, Dir::Up, SOUTH)).unwrap();
    write_sign(&mut l, at, "hello");
    let mut dye = magnetite_inventory::stack::make("minecraft:red_dye", 1);
    let part = crate::items::stack::component_id("minecraft:dye");
    let using = |l: &mut Mem, item: &ItemStack| {
        let mut u = use_ctx();
        u.item = item.clone();
        crate::items::use_on_pre(l, s, at, &mut u)
    };
    let lime = magnetite_protocol::types::ComponentValue::VarInt(5);
    crate::items::stack::set_component(&mut dye, "minecraft:dye", lime);
    assert!(matches!(using(&mut l, &dye), UseResult::Success));
    let data = &l.block_entity(at).expect("a sign").data;
    let colors: Vec<_> = ["front_text", "back_text"]
        .iter()
        .filter_map(|side| data.get(*side)?.as_compound()?.get("color")?.as_str())
        .collect();
    assert!(colors.contains(&"lime"), "{colors:?}");
    dye.components.added.clear();
    dye.components.removed.push(part);
    assert!(matches!(using(&mut l, &dye), UseResult::TryEmptyHand));
}

#[test]
fn cauldron_gives_water_bottles() {
    let mut l = Mem::new();
    let c = place(
        &mut l,
        "minecraft:water_cauldron",
        &ctx([0, 1, 0], Dir::Up, SOUTH),
    )
    .unwrap();
    let c = state::with_int(c, "level", 2);
    l.blocks.insert([0, 1, 0], c);
    let mut u = use_ctx();
    u.item = crate::blocks::util::stack("minecraft:glass_bottle", 1);
    let r = behaviour(c).use_item_on(&mut l, c, [0, 1, 0], &mut u);
    assert_eq!(r, UseResult::Success);
    assert_eq!(int(l.block([0, 1, 0]), "level"), 1);
    assert!(crate::blocks::util::item_is(&u.item, "minecraft:potion"));
}

#[test]
fn candles_stack_and_light() {
    let mut l = Mem::new();
    let c = place(&mut l, "minecraft:candle", &ctx([0, 1, 0], Dir::Up, SOUTH)).unwrap();
    assert_eq!(int(c, "candles"), 1);
    let mut p = ctx([0, 1, 0], Dir::Up, SOUTH);
    p.item = crate::blocks::util::stack("minecraft:candle", 1);
    assert!(behaviour(c).can_be_replaced(c, &p));
    let s = place(&mut l, "minecraft:candle", &p).unwrap();
    assert_eq!(int(s, "candles"), 2);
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
fn hanging_wall_signs_and_grindstones_need_no_support() {
    for name in ["minecraft:oak_wall_hanging_sign", "minecraft:grindstone"] {
        let mut l = Mem::new();
        l.put([0, 5, 0], name);
        let s = l.block([0, 5, 0]);
        let beh = behaviour(s);
        assert!(beh.can_survive(&l, s, [0, 5, 0]), "{name}");
        for d in Dir::ALL {
            let n = crate::level::offset([0, 5, 0], d);
            let after = beh.update_shape(&mut l, s, [0, 5, 0], d, n, 0);
            assert_eq!(after, s, "{name}");
        }
    }
    let mut l = Mem::new();
    l.put([0, 5, 0], "minecraft:lever");
    let lever = l.block([0, 5, 0]);
    assert!(!behaviour(lever).can_survive(&l, lever, [0, 5, 0]));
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

#[test]
fn fire_outside_a_frame_makes_no_portal() {
    let mut l = Mem::new();
    obsidian_frame(&mut l);
    l.put([0, 3, 0], "minecraft:stone");
    set_block(&mut l, [1, 2, 0], default_of("minecraft:fire"), flags::ALL);
    assert!(!state::is(l.block([2, 3, 0]), "minecraft:nether_portal"));
}

#[test]
fn eyes_complete_the_end_portal() {
    let mut l = Mem::new();
    let eye = |l: &mut Mem, p: Pos, f: Dir| {
        let s = state::with_flag(default_of("minecraft:end_portal_frame"), "eye", true);
        l.blocks
            .insert(p, crate::blocks::util::with_dir(s, "facing", f));
    };
    for k in -1..=1 {
        eye(&mut l, [k, 1, -2], Dir::South);
        eye(&mut l, [k, 1, 2], Dir::North);
        eye(&mut l, [-2, 1, k], Dir::East);
        eye(&mut l, [2, 1, k], Dir::West);
    }
    // Take one eye out and put it back with an ender eye item.
    let p = [0, 1, -2];
    let s = state::with_flag(l.block(p), "eye", false);
    l.blocks.insert(p, s);
    let mut u = use_ctx();
    u.item = crate::blocks::util::stack("minecraft:ender_eye", 1);
    assert_eq!(
        crate::items::use_on(&mut l, s, p, &mut u),
        UseResult::Success
    );
    assert!(u.item.is_empty());
    assert!(state::is(l.block([0, 1, 0]), "minecraft:end_portal"));
    assert!(state::is(l.block([1, 1, 1]), "minecraft:end_portal"));
}

#[test]
fn creative_players_get_full_hives_and_shulker_boxes_back() {
    let at = [0, 1, 0];
    let box_state = default_of("minecraft:shulker_box");
    let hive = default_of("minecraft:beehive");
    let full = state::with_int(hive, "honey_level", 3);
    for (state, filled) in [
        (box_state, false),
        (hive, false),
        (box_state, true),
        (full, true),
    ] {
        for creative in [false, true] {
            let mut l = Mem::new();
            let mut be = behaviour(state).new_block_entity(state).expect("entity");
            if filled && state == box_state {
                let mut slot = Compound::new();
                slot.insert("Slot".into(), Tag::Byte(0));
                slot.insert("id".into(), Tag::String("minecraft:stick".into()));
                slot.insert("count".into(), Tag::Int(2));
                be.data
                    .insert("Items".into(), Tag::List(vec![Tag::Compound(slot)]));
            }
            l.blocks.insert(at, state);
            l.entities.insert(at, be);
            behaviour(state).player_will_destroy(&mut l, state, at, 1, creative);
            assert_eq!(l.items.len(), usize::from(filled && creative));
            let parts = l.items.first().map(|i| i.components.added.len());
            assert!(parts.is_none_or(|n| n > 0), "the item keeps the contents");
        }
    }
}

#[test]
fn blocks_attach_to_the_clicked_side_first() {
    use crate::behaviour::PlaceContext;
    let at = [0, 1, 0];
    let mut l = Mem::new();
    l.write([0, 1, -1], default_of("minecraft:stone"));
    l.write([0, 0, 0], default_of("minecraft:stone"));
    // The player looks down and clicks the side of the stone.
    let steep = PlaceContext {
        pitch: 80.0,
        ..ctx(at, Dir::South, 180.0)
    };
    assert_eq!(steep.nearest_looking_directions()[0], Dir::North);
    assert_eq!(steep.nearest_looking_directions()[1], Dir::Down);
    assert_eq!(steep.nearest_looking_direction(), Dir::Down);
    for block in ["minecraft:lever", "minecraft:stone_button"] {
        let s = place(&mut l, block, &steep).expect("placed");
        assert_eq!(prop(s, "face"), Some("wall"), "{block}");
        assert_eq!(prop(s, "facing"), Some("south"), "{block}");
        l.write(at, 0);
    }
    // A replaced block has no clicked side.
    let inside = PlaceContext {
        replacing_clicked: true,
        ..steep
    };
    let s = place(&mut l, "minecraft:lever", &inside).expect("placed");
    assert_eq!(prop(s, "face"), Some("floor"));
}

#[test]
fn a_frame_takes_fire_at_its_sides_and_top() {
    let portal = |l: &Mem| state::is(l.block([1, 2, 0]), "minecraft:nether_portal");
    // The side of a frame block that looks into the frame is clicked.
    for (clicked, face) in [([0, 3, 0], Dir::East), ([1, 5, 0], Dir::Down)] {
        let mut l = Mem::new();
        obsidian_frame(&mut l);
        let mut c = use_ctx();
        c.item = crate::blocks::util::stack("minecraft:flint_and_steel", 1);
        c.face = face;
        let s = l.block(clicked);
        assert!(state::is(s, "minecraft:obsidian"), "{clicked:?}");
        crate::items::use_on(&mut l, s, clicked, &mut c);
        assert!(portal(&l), "{clicked:?}");
    }
    // A broken frame takes no fire in the air.
    let mut l = Mem::new();
    obsidian_frame(&mut l);
    l.write([1, 5, 0], 0);
    assert!(!crate::ticking::fire_can_be_lit_at(&l, [1, 4, 0]));
}

#[test]
fn doors_stand_only_on_sturdy_blocks() {
    let mut l = Mem::new();
    for (below, stands) in [("stone", true), ("oak_leaves", false), ("glass", true)] {
        l.put([0, 1, 0], &format!("minecraft:{below}"));
        l.write([0, 2, 0], 0);
        let door = place(
            &mut l,
            "minecraft:oak_door",
            &ctx([0, 2, 0], Dir::Up, SOUTH),
        );
        assert_eq!(door.is_some(), stands, "{below}");
        l.write([0, 2, 0], 0);
        l.write([0, 3, 0], 0);
    }
}

#[test]
fn only_source_water_fills_blocks() {
    let at = [0, 1, 0];
    for block in [
        "rail",
        "lightning_rod",
        "sculk_sensor",
        "sculk_shrieker",
        "scaffolding",
    ] {
        for (level, wet) in [(0, true), (3, false)] {
            let mut l = Mem::new();
            l.write(
                at,
                state::with_int(default_of("minecraft:water"), "level", level),
            );
            let name = format!("minecraft:{block}");
            let s = place(&mut l, &name, &ctx(at, Dir::Up, SOUTH)).expect("placed");
            assert_eq!(flag(s, "waterlogged"), wet, "{block} in water {level}");
        }
    }
}

#[test]
fn a_door_takes_over_the_half_of_another_door() {
    let (at, above) = ([0, 1, 0], [0, 2, 0]);
    let mut l = Mem::new();
    let lower = default_of("minecraft:oak_door");
    let other = state::with(default_of("minecraft:spruce_door"), "half", "upper");
    let shape = behaviour(lower).update_shape(&mut l, lower, at, Dir::Up, above, other);
    assert_eq!(shape, state::with(other, "half", "lower"));
    let stone = default_of("minecraft:stone");
    let shape = behaviour(lower).update_shape(&mut l, lower, at, Dir::Up, above, stone);
    assert_eq!(shape, 0);
}

#[test]
fn a_stack_of_any_size_drops_in_a_few_parts() {
    let stone = magnetite_data::registries::ITEM.id("stone").unwrap() as i32;
    for count in [1, 64, 5000, i32::MAX] {
        let mut l = crate::ticking::testlevel::TestLevel::new();
        let stack = ItemStack::new(stone, count);
        super::containers::drop_items(&mut l, [0, 1, 0], vec![stack]);
        let parts: Vec<i32> = l.items.iter().map(|i| i.1.count).collect();
        assert_eq!(
            parts.iter().map(|n| i64::from(*n)).sum::<i64>(),
            i64::from(count)
        );
        assert!(parts.len() <= 64);
        assert!(count > 640 || parts.iter().all(|n| *n <= 30));
    }
}
