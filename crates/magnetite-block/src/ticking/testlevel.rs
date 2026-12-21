// An in memory world for unit tests of the ticking blocks.

use crate::level::{Level, Pos};
use crate::state::default_of;
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::HashMap;

/// Item stack by item name.
pub(crate) fn stack(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).unwrap();
    ItemStack::new(id as i32, count)
}

/// A flat world with stone up to a ground height.
pub struct TestLevel {
    /// Written blocks.
    pub blocks: HashMap<Pos, u32>,
    /// Highest ground block.
    pub ground: i32,
    /// How far from the center the world border lies.
    pub border: Option<i32>,
    /// Game time.
    pub time: i64,
    /// Block entities.
    pub entities: HashMap<Pos, BlockEntity>,
    /// Pending block ticks, due time, priority, order, position and block id.
    pub block_ticks: Vec<(i64, i8, i64, Pos, u32)>,
    /// Pending fluid ticks.
    pub fluid_ticks: Vec<(i64, i8, i64, Pos, u32)>,
    /// Dropped items.
    pub items: Vec<([f64; 3], ItemStack)>,
    /// Spawned entities.
    pub spawned: Vec<(String, [f64; 3], Compound)>,
    /// Requested features.
    pub features: Vec<(String, Pos)>,
    /// Level events.
    pub events: Vec<(i32, Pos, i32)>,
    /// Game rules that differ from the defaults.
    pub rules: HashMap<String, i32>,
    pub raining: bool,
    /// Light level reported everywhere.
    pub light: i32,
    /// Sky light before the night darkens it.
    pub sky: i32,
    /// Dimension name.
    pub dim: Option<&'static str>,
    /// Entities loot tables find by id.
    pub party: Vec<magnetite_entity::loot::KillerGear>,
    /// Containers someone looks into.
    pub opened: Vec<Pos>,
    /// Names of the sounds played.
    pub sounds: Vec<String>,
    seed: u64,
    order: i64,
}

impl TestLevel {
    /// Flat world with stone up to y zero.
    pub fn new() -> Self {
        Self {
            blocks: HashMap::new(),
            ground: 0,
            border: None,
            time: 100,
            entities: HashMap::new(),
            block_ticks: Vec::new(),
            fluid_ticks: Vec::new(),
            items: Vec::new(),
            spawned: Vec::new(),
            features: Vec::new(),
            events: Vec::new(),
            rules: HashMap::new(),
            raining: false,
            light: 15,
            sky: 0,
            dim: None,
            party: Vec::new(),
            opened: Vec::new(),
            sounds: Vec::new(),
            seed: 0x1234_5678_9abc_def1,
            order: 0,
        }
    }

    /// Sets a block without any updates.
    pub fn put(&mut self, pos: Pos, name: &str) {
        self.blocks.insert(pos, default_of(name));
    }

    /// Sets a block state without any updates.
    pub fn put_state(&mut self, pos: Pos, state: u32) {
        self.blocks.insert(pos, state);
    }

    /// Fills a box of blocks without updates.
    pub fn fill(&mut self, a: Pos, b: Pos, name: &str) {
        for x in a[0].min(b[0])..=a[0].max(b[0]) {
            for y in a[1].min(b[1])..=a[1].max(b[1]) {
                for z in a[2].min(b[2])..=a[2].max(b[2]) {
                    self.put([x, y, z], name);
                }
            }
        }
    }

    /// Runs the due block and fluid ticks of the next game ticks.
    pub fn run(&mut self, ticks: i32) {
        for _ in 0..ticks {
            self.time += 1;
            let now = self.time;
            let mut due: Vec<_> = self
                .block_ticks
                .iter()
                .filter(|t| t.0 <= now)
                .copied()
                .collect();
            self.block_ticks.retain(|t| t.0 > now);
            due.sort_by_key(|t| (t.0, t.1, t.2));
            for (_, _, _, pos, kind) in due {
                let s = self.block(pos);
                if super::util::bid(s) == kind {
                    crate::behaviour(s).tick(self, s, pos);
                }
            }
            let mut due: Vec<_> = self
                .fluid_ticks
                .iter()
                .filter(|t| t.0 <= now)
                .copied()
                .collect();
            self.fluid_ticks.retain(|t| t.0 > now);
            due.sort_by_key(|t| (t.0, t.1, t.2));
            for (_, _, _, pos, kind) in due {
                super::fluid_tick(self, pos, kind);
            }
        }
    }

    /// Random ticks the block at a position once.
    pub fn random_tick(&mut self, pos: Pos) {
        let s = self.block(pos);
        crate::behaviour(s).random_tick(self, s, pos);
    }

    fn rand(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }
}

impl Default for TestLevel {
    fn default() -> Self {
        Self::new()
    }
}

impl Level for TestLevel {
    fn container_open(&self, pos: Pos) -> bool {
        self.opened.contains(&pos)
    }
    fn block(&self, pos: Pos) -> u32 {
        if let Some(&s) = self.blocks.get(&pos) {
            return s;
        }
        if pos[1] <= self.ground && pos[1] >= -64 {
            default_of("minecraft:stone")
        } else {
            0
        }
    }

    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        let old = self.block(pos);
        self.blocks.insert(pos, state);
        Some(old)
    }

    fn in_border(&self, pos: Pos) -> bool {
        let inside = |reach: i32| pos[0].abs() <= reach && pos[2].abs() <= reach;
        self.border.is_none_or(inside)
    }

    fn is_loaded(&self, pos: Pos) -> bool {
        pos[1] >= -64 && pos[1] < 320
    }

    fn loot_party(&self, id: i32) -> Option<magnetite_entity::loot::KillerGear> {
        self.party.iter().find(|g| g.entity.id == id).cloned()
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
        self.time
    }

    fn day_time(&self) -> i64 {
        self.time
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        (self.rand() >> 33) as i32 % bound.max(1)
    }

    fn next_float(&mut self) -> f32 {
        (self.rand() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn next_double(&mut self) -> f64 {
        (self.rand() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        if self.block_ticks.iter().any(|t| t.3 == pos && t.4 == block) {
            return;
        }
        self.order += 1;
        self.block_ticks.push((
            self.time + delay.max(0) as i64,
            priority,
            self.order,
            pos,
            block,
        ));
    }

    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        if self.fluid_ticks.iter().any(|t| t.3 == pos && t.4 == fluid) {
            return;
        }
        self.order += 1;
        self.fluid_ticks
            .push((self.time + delay.max(0) as i64, 0, self.order, pos, fluid));
    }

    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.block_ticks.iter().any(|t| t.3 == pos && t.4 == block)
    }

    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.events.push((event, pos, data));
    }

    fn block_event(&mut self, _pos: Pos, _block: u32, _b0: u8, _b1: u8) {}

    fn sound(&mut self, _pos: [f64; 3], sound: &str, _volume: f32, _pitch: f32) {
        self.sounds.push(sound.to_owned());
    }

    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack) {
        self.items.push((pos, item));
    }

    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.spawned.push((kind.to_owned(), pos, data));
    }

    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool {
        self.features.push((feature.to_owned(), pos));
        true
    }

    fn raw_brightness(&self, _pos: Pos) -> i32 {
        self.light
    }

    fn sky_light(&self, _pos: Pos) -> i32 {
        self.sky
    }

    fn is_raining_at(&self, _pos: Pos) -> bool {
        self.raining
    }

    fn dimension(&self) -> &str {
        self.dim.unwrap_or("minecraft:overworld")
    }

    fn rule(&self, name: &str) -> i32 {
        self.rules
            .get(name)
            .copied()
            .unwrap_or_else(|| crate::level::default_rule(name))
    }
}
