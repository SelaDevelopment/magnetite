// Tests of ice.

use crate::level::{Level, Pos, flags};
use crate::state::{default_of, is, is_air, with_int};
use crate::ticking::testlevel::TestLevel;
use crate::update::set_block;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

// The test level that also keeps the sounds and game events.
struct Ears {
    l: TestLevel,
    sounds: Vec<String>,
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
    fn sound(&mut self, _pos: [f64; 3], sound: &str, _volume: f32, _pitch: f32) {
        self.sounds.push(sound.to_owned());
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
    fn dimension(&self) -> &str {
        self.l.dimension()
    }
    fn rule(&self, name: &str) -> i32 {
        self.l.rule(name)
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

fn kinds(l: &Ears) -> Vec<GameEvent> {
    l.events.iter().map(|e| e.event).collect()
}

const ICE: Pos = [0, 0, 0];

#[test]
fn frosted_ice_melts_with_the_destroy_event() {
    let mut l = ears();
    let s = with_int(default_of("minecraft:frosted_ice"), "age", 3);
    set_block(&mut l, ICE, s, flags::ALL);
    l.events.clear();
    for _ in 0..50 {
        crate::behaviour(s).tick(&mut l, s, ICE);
        if !is(l.block(ICE), "minecraft:frosted_ice") {
            break;
        }
    }
    assert!(is(l.block(ICE), "minecraft:water"));
    assert_eq!(kinds(&l), [GameEvent::BlockDestroy]);
}

#[test]
fn melting_ice_emits_the_destroy_event_even_when_water_evaporates() {
    let mut l = ears();
    l.l.dim = Some("minecraft:the_nether");
    l.l.put([0, 1, 0], "minecraft:ice");
    l.l.put([1, 1, 0], "minecraft:lava");
    let s = l.block([0, 1, 0]);
    crate::behaviour(s).random_tick(&mut l, s, [0, 1, 0]);
    assert!(is_air(l.block([0, 1, 0])));
    assert_eq!(kinds(&l), [GameEvent::BlockDestroy]);
}
