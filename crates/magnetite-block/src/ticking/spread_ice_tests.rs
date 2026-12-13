// Tests of ice, frosted ice and brittle ice.

use super::spread_ice::{brittle_ice_step_on, ice_player_destroy, is_brittle_ice};
use crate::level::{EntityRef, Level, Pos, flags};
use crate::state::{default_of, int, is, is_air, with_int};
use crate::ticking::testlevel::TestLevel;
use crate::update::set_block;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_nbt::Compound;
use magnetite_protocol::types::{ComponentValue, EnchantmentLevel, ItemStack};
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

fn entity(kind: &str, living: bool) -> EntityRef {
    EntityRef {
        id: 3,
        kind: kind.to_owned(),
        pos: [0.5, 1.0, 0.5],
        living,
        spectator: false,
        ignores_triggers: false,
    }
}

fn brittle(age: i32) -> u32 {
    with_int(default_of("minecraft:brittle_ice"), "age", age)
}

fn kinds(l: &Ears) -> Vec<GameEvent> {
    l.events.iter().map(|e| e.event).collect()
}

const ICE: Pos = [0, 0, 0];

#[test]
fn frosted_ice_cracking_emits_a_block_change() {
    let mut l = ears();
    l.l.ground = -10;
    let old = default_of("minecraft:frosted_ice");
    l.l.put_state(ICE, old);
    for _ in 0..50 {
        crate::behaviour(old).tick(&mut l, old, ICE);
        if int(l.block(ICE), "age") == 1 {
            break;
        }
    }
    assert_eq!(int(l.block(ICE), "age"), 1);
    let e = &l.events[0];
    assert_eq!(e.event, GameEvent::BlockChange);
    assert_eq!(
        e.state,
        Some(old),
        "the context is the state before the crack"
    );
    assert!(l.sounds.is_empty(), "frosted ice cracks without a sound");
}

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

#[test]
fn brittle_ice_cracks_under_a_player() {
    let mut l = ears();
    l.l.put_state(ICE, brittle(0));
    let id = crate::state::block_id(brittle(0));
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:player", true), Some(false));
    assert_eq!(l.block(ICE), brittle(1));
    assert_eq!(l.sounds, ["minecraft:block.brittle_ice.crack"]);
    assert_eq!(l.l.events, [(2014, ICE, brittle(0) as i32)]);
    assert_eq!(kinds(&l), [GameEvent::BlockChange]);
    assert_eq!(l.events[0].state, Some(brittle(0)));
    let t = l.l.block_ticks.iter().find(|t| t.3 == ICE).unwrap();
    assert_eq!((t.0 - l.l.time, t.4), (24, id));
    // The scheduled tick works as a cooldown, so standing on it again does nothing.
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:player", true), Some(false));
    assert_eq!(l.block(ICE), brittle(1));
    // The tick itself does nothing, the next step cracks it again.
    l.l.run(24);
    assert_eq!(l.block(ICE), brittle(1));
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:player", true), Some(false));
    assert_eq!(l.block(ICE), brittle(2));
    assert_eq!(
        l.l.events.len(),
        1,
        "only the first crack shows the particles"
    );
}

#[test]
fn brittle_ice_spares_protected_players_and_some_entities() {
    let mut l = ears();
    l.l.put_state(ICE, brittle(0));
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:player", true), Some(true));
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:stray", true), None);
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:frostbite", true), None);
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:item", false), None);
    assert_eq!(l.block(ICE), brittle(0));
    assert!(l.l.block_ticks.is_empty());
}

#[test]
fn brittle_ice_needs_mob_griefing_for_mobs() {
    let mut l = ears();
    l.l.put_state(ICE, brittle(0));
    l.l.rules.insert("mob_griefing".into(), 0);
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:zombie", true), None);
    assert_eq!(l.block(ICE), brittle(0));
    l.l.rules.insert("mob_griefing".into(), 1);
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:zombie", true), None);
    assert_eq!(l.block(ICE), brittle(1));
}

#[test]
fn old_brittle_ice_breaks_without_drops_and_cracks_its_neighbours() {
    let mut l = ears();
    l.l.ground = -10;
    l.l.put_state(ICE, brittle(3));
    l.l.put_state([1, 0, 0], brittle(0));
    l.l.put_state([0, 1, 0], brittle(3));
    let id = crate::state::block_id(brittle(0));
    brittle_ice_step_on(&mut l, ICE, &entity("minecraft:player", true), None);
    assert!(is_air(l.block(ICE)));
    assert!(
        l.l.items.is_empty(),
        "brittle ice drops nothing when it melts"
    );
    assert!(l.l.events.contains(&(2001, ICE, brittle(3) as i32)));
    assert_eq!(l.block([1, 0, 0]), brittle(1));
    assert!(l.l.has_scheduled_tick([1, 0, 0], id));
    assert!(is_air(l.block([0, 1, 0])), "an old neighbour melts as well");
    assert!(l.l.has_scheduled_tick(ICE, id));
    assert!(kinds(&l).contains(&GameEvent::BlockDestroy));
}

#[test]
fn brittle_ice_has_no_random_tick() {
    let s = brittle(0);
    assert!(is_brittle_ice(s));
    assert!(!is_brittle_ice(default_of("minecraft:frosted_ice")));
    assert!(!crate::behaviour(s).is_randomly_ticking(s));
}

fn silk_pickaxe() -> ItemStack {
    let mut s = crate::items::stack::stack_of("minecraft:diamond_pickaxe", 1);
    let id = magnetite_data::network::registry("minecraft:enchantment")
        .unwrap()
        .id_of("minecraft:silk_touch")
        .unwrap();
    crate::items::stack::set_component(
        &mut s,
        "minecraft:enchantments",
        ComponentValue::Enchantments(vec![EnchantmentLevel {
            enchantment: id as i32,
            level: 1,
        }]),
    );
    s
}

#[test]
fn mined_ice_over_a_solid_block_turns_to_water() {
    let pos = [0, 1, 0];
    let ice = default_of("minecraft:ice");
    let mut l = TestLevel::new();
    ice_player_destroy(&mut l, ice, pos, &ItemStack::empty());
    assert!(is(l.block(pos), "minecraft:water"));
    let mut l = TestLevel::new();
    ice_player_destroy(&mut l, ice, pos, &silk_pickaxe());
    assert!(
        is_air(l.block(pos)),
        "silk touch keeps the ice from melting"
    );
    let mut l = TestLevel::new();
    ice_player_destroy(&mut l, ice, [0, 5, 0], &ItemStack::empty());
    assert!(is_air(l.block([0, 5, 0])), "ice over air leaves nothing");
    let mut l = TestLevel::new();
    l.dim = Some("minecraft:the_nether");
    ice_player_destroy(&mut l, ice, pos, &ItemStack::empty());
    assert!(is_air(l.block(pos)));
    let mut l = TestLevel::new();
    ice_player_destroy(&mut l, brittle(0), pos, &ItemStack::empty());
    assert!(is_air(l.block(pos)), "brittle ice melts into air");
    let mut l = TestLevel::new();
    ice_player_destroy(
        &mut l,
        default_of("minecraft:packed_ice"),
        pos,
        &ItemStack::empty(),
    );
    assert!(is_air(l.block(pos)), "packed ice is no ice block");
}
