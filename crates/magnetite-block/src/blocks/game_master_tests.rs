// Unit tests of the game master blocks on a small in memory level.

use super::*;
use crate::behaviour::behaviour;
use crate::level::flags;
use crate::state::default_of;
use crate::update::set_block;
use magnetite_protocol::types::ItemStack;
use std::collections::HashMap;

// Air everywhere unless set.
#[derive(Default)]
struct Mem {
    blocks: HashMap<Pos, u32>,
    entities: HashMap<Pos, BlockEntity>,
    calls: Vec<MasterCall>,
}

impl Level for Mem {
    fn block(&self, pos: Pos) -> u32 {
        self.blocks.get(&pos).copied().unwrap_or(0)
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
        0
    }
    fn next_int(&mut self, _bound: i32) -> i32 {
        0
    }
    fn next_float(&mut self) -> f32 {
        0.0
    }
    fn next_double(&mut self) -> f64 {
        0.0
    }
    fn schedule_tick(&mut self, _p: Pos, _b: u32, _d: i32, _pr: i8) {}
    fn schedule_fluid_tick(&mut self, _p: Pos, _f: u32, _d: i32) {}
    fn has_scheduled_tick(&self, _p: Pos, _b: u32) -> bool {
        false
    }
    fn level_event(&mut self, _e: i32, _p: Pos, _d: i32) {}
    fn block_event(&mut self, _p: Pos, _b: u32, _b0: u8, _b1: u8) {}
    fn sound(&mut self, _pos: [f64; 3], _sound: &str, _v: f32, _p: f32) {}
    fn spawn_item(&mut self, _pos: [f64; 3], _item: ItemStack) {}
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
    fn master(&mut self, call: MasterCall) {
        self.calls.push(call);
    }
}

fn place_ctx(face: Dir, yaw: f32, item: ItemStack) -> PlaceContext {
    PlaceContext {
        pos: [0, 1, 0],
        clicked: [0, 0, 0],
        face,
        hit: [0.5, 1.0, 0.5],
        yaw,
        pitch: 0.0,
        sneaking: false,
        replacing_clicked: false,
        item,
        player: Some(7),
        dispensed: None,
    }
}

fn use_ctx(creative: bool) -> UseContext {
    UseContext {
        may_build: true,
        player: 7,
        hand: 0,
        item: ItemStack::empty(),
        creative,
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

fn data(level: &Mem, pos: Pos) -> &Compound {
    &level.entities[&pos].data
}

#[test]
fn structure_block_defaults_author_and_editor() {
    let mut level = Mem::default();
    let pos = [0, 1, 0];
    let save = state::with(default_of("minecraft:structure_block"), "mode", "save");
    set_block(&mut level, pos, save, flags::ALL);
    let d = data(&level, pos);
    assert_eq!(d.get("mode").and_then(Tag::as_str), Some("SAVE"));
    assert_eq!(d.get("posY").and_then(Tag::as_i64), Some(1));
    assert_eq!(d.get("rotation").and_then(Tag::as_str), Some("NONE"));
    assert_eq!(d.get("showboundingbox").and_then(Tag::as_i64), Some(1));
    assert_eq!(d.get("integrity"), Some(&Tag::Float(1.0)));
    assert_eq!(d.get("seed"), Some(&Tag::Long(0)));
    behaviour(save).placed_by(&mut level, save, pos, Some(7));
    assert_eq!(level.calls, vec![MasterCall::StructureAuthor(pos, 7)]);
    // Only a creative player gets the screen.
    let b = behaviour(save);
    assert_eq!(
        b.use_without_item(&mut level, save, pos, &mut use_ctx(true)),
        UseResult::Success
    );
    assert_eq!(
        b.use_without_item(&mut level, save, pos, &mut use_ctx(false)),
        UseResult::Pass
    );
}

#[test]
fn structure_block_triggers_on_rising_edge_only() {
    let mut level = Mem::default();
    let pos = [0, 1, 0];
    set_block(
        &mut level,
        pos,
        default_of("minecraft:structure_block"),
        flags::ALL,
    );
    let power = default_of("minecraft:redstone_block");
    set_block(&mut level, [1, 1, 0], power, flags::ALL);
    assert_eq!(level.calls, vec![MasterCall::StructureTrigger(pos)]);
    assert_eq!(data(&level, pos).get("powered"), Some(&Tag::Byte(1)));
    // A second source keeps it powered without another trigger.
    set_block(&mut level, [-1, 1, 0], power, flags::ALL);
    assert_eq!(level.calls.len(), 1);
    set_block(&mut level, [1, 1, 0], 0, flags::ALL);
    set_block(&mut level, [-1, 1, 0], 0, flags::ALL);
    assert_eq!(data(&level, pos).get("powered"), Some(&Tag::Byte(0)));
    set_block(&mut level, [0, 2, 0], power, flags::ALL);
    assert_eq!(level.calls.len(), 2);
}

#[test]
fn jigsaw_orientation_and_defaults() {
    assert_eq!(jigsaw_orientation(Dir::North, Dir::South), "north_up");
    // Clicking a top face makes the top point back at the player.
    assert_eq!(jigsaw_orientation(Dir::Up, Dir::South), "up_north");
    assert_eq!(jigsaw_orientation(Dir::Down, Dir::East), "down_west");
    let mut level = Mem::default();
    let default = default_of("minecraft:jigsaw");
    let s = behaviour(default)
        .placement_state(
            &level,
            &place_ctx(Dir::Up, 0.0, ItemStack::empty()),
            default,
        )
        .expect("state");
    assert_eq!(state::prop(s, "orientation"), Some("up_north"));
    set_block(&mut level, [0, 1, 0], s, flags::ALL);
    let d = data(&level, [0, 1, 0]);
    assert_eq!(d.get("pool").and_then(Tag::as_str), Some("minecraft:empty"));
    assert_eq!(d.get("joint").and_then(Tag::as_str), Some("rollable"));
    assert_eq!(
        d.get("final_state").and_then(Tag::as_str),
        Some("minecraft:air")
    );
}

#[test]
fn test_block_modes_log_and_power() {
    let mut level = Mem::default();
    let default = default_of("minecraft:test_block");
    let mut item = ItemStack::new(1, 1);
    crate::items::stack::set_component(
        &mut item,
        "minecraft:block_state",
        ComponentValue::BlockState(vec![("mode".into(), "log".into())]),
    );
    let s = behaviour(default)
        .placement_state(&level, &place_ctx(Dir::Up, 0.0, item), default)
        .expect("state");
    assert_eq!(state::prop(s, "mode"), Some("log"));
    let log = [0, 1, 0];
    set_block(&mut level, log, s, flags::ALL);
    assert_eq!(
        data(&level, log).get("mode").and_then(Tag::as_str),
        Some("log")
    );
    set_block(
        &mut level,
        [1, 1, 0],
        default_of("minecraft:redstone_block"),
        flags::ALL,
    );
    assert_eq!(level.calls, vec![MasterCall::TestLog(log)]);
    // A powered start block gives a signal.
    let start_pos = [5, 1, 0];
    let start = state::with(default, "mode", "start");
    set_block(&mut level, start_pos, start, flags::ALL);
    assert_eq!(
        behaviour(start).signal(&level, start, start_pos, Dir::Up),
        0
    );
    level
        .entities
        .get_mut(&start_pos)
        .expect("start entity")
        .data
        .insert("powered".into(), Tag::Byte(1));
    assert_eq!(
        behaviour(start).signal(&level, start, start_pos, Dir::Up),
        15
    );
    behaviour(start).tick(&mut level, start, start_pos);
    assert_eq!(
        behaviour(start).signal(&level, start, start_pos, Dir::Up),
        0
    );
}

#[test]
fn test_instance_block_defaults() {
    let mut level = Mem::default();
    let s = default_of("minecraft:test_instance_block");
    set_block(&mut level, [0, 1, 0], s, flags::ALL);
    let d = data(&level, [0, 1, 0]);
    let inner = d.get("data").and_then(Tag::as_compound).expect("data");
    assert_eq!(inner.get("status").and_then(Tag::as_str), Some("cleared"));
    assert_eq!(inner.get("size"), Some(&Tag::IntArray(vec![0, 0, 0])));
    assert!(inner.get("test").is_none());
}
