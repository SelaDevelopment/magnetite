// An in memory world for redstone tests.

use crate::behaviour::behaviour;
use crate::level::{Level, PlayerFacts, Pos};
use crate::state::block_id;
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::{BTreeMap, HashMap, VecDeque};

struct Tick {
    pos: Pos,
    block: u32,
    due: i64,
    priority: i8,
    sub: i64,
}

/// An explosion by center, power, fire, damage type and shield.
pub type Blast = ([f64; 3], f32, bool, &'static str, Option<Pos>, (Pos, u32));

/// A small world that runs scheduled ticks, block events and block entity ticks.
#[derive(Default)]
pub struct TestLevel {
    blocks: HashMap<Pos, u32>,
    entities: BTreeMap<Pos, BlockEntity>,
    time: i64,
    rng: u64,
    ticks: Vec<Tick>,
    sub: i64,
    to_run: Vec<(Pos, u32)>,
    pub events: VecDeque<(Pos, u32, u8, u8)>,
    /// Entities spawned by blocks.
    pub spawned: Vec<(String, [f64; 3], Compound)>,
    /// Sounds played.
    pub sounds: Vec<String>,
    /// Game events emitted.
    pub vibes: Vec<magnetite_entity::gameevent::Emission>,
    /// Work sculk blocks asked the game for.
    pub sculk_calls: Vec<crate::sculk::SculkCall>,
    /// Entities in the world.
    pub mobs: Vec<crate::level::EntityRef>,
    /// Level events by id, position and data.
    pub level_events: Vec<(i32, Pos, i32)>,
    /// Game rules that differ from the defaults.
    pub rules: HashMap<String, i32>,
    /// Piston steps that would move entities.
    pub pushes: Vec<crate::level::PistonPush>,
    /// Explosions by center, power, fire, damage type, shield and lost block.
    pub explosions: Vec<Blast>,
    /// Fluid ticks asked for.
    pub fluid_ticks: Vec<Pos>,
    /// Entity uses asked for.
    pub uses: Vec<(Pos, crate::level::EntityUse)>,
    /// What entities answer to a use.
    pub use_answer: bool,
    /// Item drops.
    pub drops: Vec<ItemStack>,
    /// Dimension name.
    pub dim: Option<&'static str>,
    /// States items asked about.
    pub asked: Vec<(Pos, u32)>,
    /// Plugins refuse what items change.
    pub refuses: bool,
    /// Hives whose bees were let out.
    pub bee_releases: Vec<(Pos, crate::level::BeesOut)>,
    /// Neighbor update chain limit.
    pub neighbor_limit: Option<i32>,
    /// First skipped positions of chains that hit the limit.
    pub chain_cuts: Vec<Pos>,
    /// Contents of container entities by id.
    pub holds: Vec<(i32, Vec<ItemStack>)>,
    /// Results of command block minecarts by id.
    pub successes: Vec<(i32, i32)>,
    /// A cat sits on every block.
    pub cat: bool,
    /// Block ticks and block events are running.
    pub busy: bool,
    /// Statistics given to players.
    pub stats: Vec<(i32, &'static str)>,
    /// Entities that are players.
    pub players: Vec<i32>,
    /// Outline of every block. Empty for the one it collides with.
    pub shape: Vec<[f64; 6]>,
}

impl TestLevel {
    /// Empty world.
    pub fn new() -> Self {
        Self {
            rng: 0x1234_5678_9abc_def0,
            ..Self::default()
        }
    }

    /// Fills a stone floor under y one for a box of x and z.
    pub fn floor(&mut self, x: std::ops::RangeInclusive<i32>, z: std::ops::RangeInclusive<i32>) {
        let stone = crate::state::default_of("minecraft:stone");
        for xx in x {
            for zz in z.clone() {
                self.blocks.insert([xx, 0, zz], stone);
            }
        }
    }

    /// Sets a block like the setblock command.
    pub fn put_raw(&mut self, pos: Pos, name: &str, props: &[(&str, &str)]) {
        let info = magnetite_data::blocks::by_name(name).expect("block");
        let state = info.state_with(props).expect("state");
        crate::command_set_block(self, pos, state, false);
    }

    /// Places a block by name with properties through the vanilla set block.
    pub fn put(&mut self, pos: Pos, name: &str, props: &[(&str, &str)]) -> u32 {
        let info = magnetite_data::blocks::by_name(name).expect("block");
        let mut state = info.state_with(props).expect("state");
        if name == "redstone_wire" {
            let ctx = crate::PlaceContext {
                pos,
                clicked: pos,
                face: crate::Dir::Up,
                hit: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
                sneaking: false,
                replacing_clicked: false,
                item: ItemStack::empty(),
                player: None,
                dispensed: None,
            };
            state = behaviour(state)
                .placement_state(self, &ctx, state)
                .unwrap_or(state);
        }
        crate::set_block(self, pos, state, 3);
        let placed = self.block(pos);
        behaviour(placed).placed_by(self, placed, pos, None);
        placed
    }

    /// State name at a position.
    pub fn name(&self, pos: Pos) -> &'static str {
        crate::state::name(self.block(pos))
    }

    /// Property of the block at a position.
    pub fn prop(&self, pos: Pos, key: &str) -> Option<&'static str> {
        crate::state::prop(self.block(pos), key)
    }

    /// Integer property of the block at a position.
    pub fn int(&self, pos: Pos, key: &str) -> i32 {
        crate::state::int(self.block(pos), key)
    }

    /// Runs one game tick.
    pub fn tick(&mut self) {
        self.time += 1;
        let now = self.time;
        let mut due: Vec<Tick> = Vec::new();
        let mut keep = Vec::new();
        for t in self.ticks.drain(..) {
            if t.due <= now {
                due.push(t);
            } else {
                keep.push(t);
            }
        }
        self.ticks = keep;
        due.sort_by_key(|t| (t.due, t.priority, t.sub));
        self.to_run = due.iter().map(|t| (t.pos, t.block)).collect();
        for t in due {
            self.to_run.remove(0);
            let s = self.block(t.pos);
            if block_id(s) == t.block {
                behaviour(s).tick(self, s, t.pos);
            }
        }
        while let Some((pos, block, b0, b1)) = self.events.pop_front() {
            let s = self.block(pos);
            if block_id(s) == block {
                behaviour(s).triggered_event(self, s, pos, b0, b1);
            }
        }
        let positions: Vec<(Pos, String)> = self
            .entities
            .iter()
            .map(|(p, be)| (*p, be.kind.clone()))
            .collect();
        for (p, kind) in positions {
            super::tick_block_entity(self, p, &kind);
        }
    }

    /// Runs several game ticks.
    pub fn run(&mut self, n: i32) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// First number of every block event that waits.
    pub fn waiting_events(&self) -> Vec<u8> {
        self.events.iter().map(|e| e.2).collect()
    }

    /// Moves the clock on without any ticks.
    pub fn wait(&mut self) {
        self.time += 1;
    }
}

impl Level for TestLevel {
    fn refuses_item(&mut self, _: (i32, u8), _: &ItemStack, _: Pos, at: Pos, state: u32) -> bool {
        self.asked.push((at, state));
        self.refuses
    }
    fn block(&self, pos: Pos) -> u32 {
        self.blocks.get(&pos).copied().unwrap_or(0)
    }

    fn write(&mut self, pos: Pos, state: u32) -> Option<u32> {
        let old = self.blocks.insert(pos, state).unwrap_or(0);
        Some(old)
    }

    fn is_loaded(&self, pos: Pos) -> bool {
        (-64..320).contains(&pos[1])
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

    fn handling_tick(&self) -> bool {
        self.busy
    }

    fn max_chained_neighbor_updates(&self) -> i32 {
        self.neighbor_limit.unwrap_or(1_000_000)
    }

    fn neighbor_chain_cut(&mut self, first_skipped: Pos) {
        self.chain_cuts.push(first_skipped);
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        (self.next_double() * bound as f64) as i32
    }

    fn next_float(&mut self) -> f32 {
        self.next_double() as f32
    }

    fn next_double(&mut self) -> f64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        if self.has_scheduled_tick(pos, block) {
            return;
        }
        self.sub += 1;
        self.ticks.push(Tick {
            pos,
            block,
            due: self.time + delay as i64,
            priority,
            sub: self.sub,
        });
    }

    fn schedule_fluid_tick(&mut self, pos: Pos, _fluid: u32, _delay: i32) {
        self.fluid_ticks.push(pos);
    }

    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.ticks.iter().any(|t| t.pos == pos && t.block == block)
    }

    fn award_stat(&mut self, player: i32, stat: &'static str) {
        self.stats.push((player, stat));
    }

    fn player_facts(&self, id: i32) -> Option<PlayerFacts> {
        self.players.contains(&id).then(PlayerFacts::default)
    }

    fn level_event(&mut self, event: i32, pos: Pos, data: i32) {
        self.level_events.push((event, pos, data));
    }

    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8) {
        self.events.push_back((pos, block, b0, b1));
    }

    fn sound(&mut self, _pos: [f64; 3], sound: &str, _volume: f32, _pitch: f32) {
        self.sounds.push(sound.to_owned());
    }

    fn spawn_item(&mut self, _pos: [f64; 3], item: ItemStack) {
        self.drops.push(item);
    }

    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: Compound) {
        self.spawned.push((kind.to_owned(), pos, data));
    }

    fn place_feature(&mut self, _feature: &str, _pos: Pos) -> bool {
        false
    }

    fn raw_brightness(&self, _pos: Pos) -> i32 {
        0
    }

    fn is_raining_at(&self, _pos: Pos) -> bool {
        false
    }

    fn will_tick_this_tick(&self, pos: Pos, block: u32) -> bool {
        self.to_run.contains(&(pos, block))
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

    fn release_bees(&mut self, pos: Pos, out: crate::level::BeesOut) {
        self.bee_releases.push((pos, out));
    }

    fn piston_push(&mut self, push: crate::level::PistonPush) {
        self.pushes.push(push);
    }

    fn game_event(&mut self, e: magnetite_entity::gameevent::Emission) {
        self.vibes.push(e);
    }

    fn sculk(&mut self, call: crate::sculk::SculkCall) {
        self.sculk_calls.push(call);
    }

    fn entity_to_use_on(
        &self,
        _pos: Pos,
        _item: &ItemStack,
        _how: crate::level::EntityUse,
    ) -> Option<i32> {
        self.use_answer.then_some(1)
    }

    fn use_on_entity(
        &mut self,
        _from: Pos,
        pos: Pos,
        _item: &ItemStack,
        how: crate::level::EntityUse,
    ) -> bool {
        self.uses.push((pos, how));
        self.use_answer
    }

    fn explode(
        &mut self,
        at: [f64; 3],
        power: f32,
        fire: bool,
        damage: &'static str,
        shield: Option<Pos>,
        gone: (Pos, u32),
    ) {
        self.explosions
            .push((at, power, fire, damage, shield, gone));
    }

    fn cat_sits_in(&self, _min: [f64; 3], _max: [f64; 3]) -> bool {
        self.cat
    }

    fn cart_success(&self, id: i32) -> i32 {
        let cart = self.successes.iter().find(|s| s.0 == id);
        cart.map_or(0, |s| s.1)
    }

    fn container_entities_in_box(
        &self,
        min: [f64; 3],
        max: [f64; 3],
    ) -> Vec<(i32, Vec<ItemStack>)> {
        let near = self.entities_in_box(min, max);
        let holds = self.holds.iter();
        holds
            .filter(|h| near.iter().any(|e| e.id == h.0))
            .cloned()
            .collect()
    }

    fn outline(&self, state: u32, _pos: Pos) -> Vec<[f64; 6]> {
        match self.shape.is_empty() {
            true => magnetite_data::blocks::collision_boxes(state).to_vec(),
            false => self.shape.clone(),
        }
    }

    fn entities_in_box(&self, min: [f64; 3], max: [f64; 3]) -> Vec<crate::level::EntityRef> {
        self.mobs
            .iter()
            .filter(|e| (0..3).all(|i| e.pos[i] >= min[i] - 0.3 && e.pos[i] <= max[i] + 0.3))
            .cloned()
            .collect()
    }
}
