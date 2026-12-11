// Copper golems that carry items between chests, weather into statues and get waxed or scraped.

use super::equip::MAINHAND;
use crate::entity::{ContainerFacts, Effect, Entity, GameOp, Level};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::entity_data::copper_golem::{COPPER_GOLEM_STATE, DATA_WEATHER_STATE};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Standing about.
pub const IDLE: i32 = 0;
/// Taking items from a chest.
pub const GETTING_ITEM: i32 = 1;
/// Finding a chest empty.
pub const GETTING_NO_ITEM: i32 = 2;
/// Putting items in a chest.
pub const DROPPING_ITEM: i32 = 3;
/// Finding no room in a chest.
pub const DROPPING_NO_ITEM: i32 = 4;

/// The next weathering tick of a waxed golem.
pub const WAXED: i64 = -2;
/// The next weathering tick before it is rolled.
pub const UNSET: i64 = -1;
const WEATHERING_FROM: i64 = 504_000;
const WEATHERING_TO: i64 = 552_000;
const TURN_TO_STATUE_CHANCE: f32 = 0.0058;
const SEARCH_H: i32 = 32;
const SEARCH_V: i32 = 8;
const MEMORY_TICKS: u64 = 6000;
const NO_TARGET_COOLDOWN: i32 = 140;
const INTERACTION_TICKS: i32 = 60;

/// Chest work of a copper golem the game carries out in the commit phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobWork {
    /// A golem opens or closes the lid of a chest it works at.
    ChestLid {
        /// Golem id.
        golem: i32,
        /// Chest position.
        pos: [i32; 3],
        /// Opens when true.
        open: bool,
    },
    /// A golem takes up to sixteen items of the first stack of a chest.
    ChestTake {
        /// Golem id.
        golem: i32,
        /// Chest position.
        pos: [i32; 3],
    },
    /// A golem puts its held items into a chest.
    ChestPut {
        /// Golem id.
        golem: i32,
        /// Chest position.
        pos: [i32; 3],
    },
    /// A fully oxidized golem turns into a statue block where it stands.
    Statue {
        /// Golem id.
        golem: i32,
        /// Pose index.
        pose: u8,
        /// Horizontal facing as a yaw step, zero south, one west, two north and three east.
        facing: u8,
    },
    /// An iron golem gives the poppy it offered to a copper golem without one.
    GiftFlower {
        /// Iron golem id.
        golem: i32,
        /// Copper golem id.
        target: i32,
    },
    /// A trap skeleton horse calls down its riders.
    SkeletonTrap {
        /// Horse id.
        horse: i32,
    },
    /// A quad leashed entity tells its happy ghast holder it holds a lead.
    LeashHeld {
        /// Holder id.
        holder: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Travelling,
    Queuing,
    Interacting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Interaction {
    Take,
    TakeNone,
    Put,
    PutNone,
}

/// Weathering, chest work and memories of a copper golem.
#[derive(Debug, Clone)]
pub struct GolemState {
    /// Game time of the next oxidation step, minus one unset and minus two waxed.
    pub next_weather_age: i64,
    /// Ticks before it looks for chests again.
    pub transport_cooldown: i32,
    /// Chest it works at, with the lid it holds open.
    pub opened: Option<[i32; 3]>,
    target: Option<[i32; 3]>,
    phase: Phase,
    interaction: Option<Interaction>,
    ticks: i32,
    visited: Vec<[i32; 3]>,
    unreachable: Vec<[i32; 3]>,
    memory_until: u64,
    idle: i32,
}

impl Default for GolemState {
    fn default() -> Self {
        Self {
            next_weather_age: UNSET,
            transport_cooldown: 0,
            opened: None,
            target: None,
            phase: Phase::Travelling,
            interaction: None,
            ticks: 0,
            visited: Vec::new(),
            unreachable: Vec::new(),
            memory_until: 0,
            idle: 0,
        }
    }
}

impl GolemState {
    pub(crate) fn new(rng: &mut crate::math::Rng) -> Self {
        Self {
            transport_cooldown: 60 + rng.next_int(40),
            ..Self::default()
        }
    }
}

/// Copper chests a golem takes items from.
pub fn is_source(state: u32) -> bool {
    super::control::in_block_tag(state, "minecraft:copper_chests")
}

/// Plain and trapped chests a golem fills.
pub fn is_destination(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .is_some_and(|b| matches!(b.name, "minecraft:chest" | "minecraft:trapped_chest"))
}

/// Items a golem takes from the first stack of a container, at most sixteen.
pub fn take_from(items: &mut [ItemStack]) -> ItemStack {
    for s in items.iter_mut() {
        if !s.is_empty() {
            let n = s.count.min(16);
            let mut out = s.clone();
            out.count = n;
            s.count -= n;
            if s.count <= 0 {
                *s = ItemStack::empty();
            }
            return out;
        }
    }
    ItemStack::empty()
}

/// Puts a held stack into a container like vanilla addItemsToContainer, returning what is left.
pub fn put_into(items: &mut [ItemStack], held: ItemStack) -> ItemStack {
    let mut held = held;
    for s in items.iter_mut() {
        if s.is_empty() {
            *s = held;
            return ItemStack::empty();
        }
        let max = magnetite_data::items::max_stack_size(s.item) as i32;
        if s.item == held.item && s.components == held.components && s.count < max {
            let room = max - s.count;
            let add = room.min(held.count);
            s.count += add;
            held.count -= room;
            if held.count <= 0 {
                return ItemStack::empty();
            }
        }
    }
    held
}

impl<P> Entity<P> {
    /// Copper golem state.
    pub fn golem_state(&self) -> Option<&GolemState> {
        match self.mob()?.x.behaviour.as_deref()? {
            super::kinds::Behaviour::CopperGolem(g) => Some(g),
            _ => None,
        }
    }

    fn golem(&mut self) -> &mut GolemState {
        let m = self.m();
        if !matches!(
            m.x.behaviour.as_deref(),
            Some(super::kinds::Behaviour::CopperGolem(_))
        ) {
            m.x.behaviour = Some(Box::new(super::kinds::Behaviour::CopperGolem(
                Box::default(),
            )));
        }
        match m.x.behaviour.as_deref_mut() {
            Some(super::kinds::Behaviour::CopperGolem(g)) => g,
            _ => unreachable!("golem state was just set"),
        }
    }

    /// Oxidation stage of a copper golem, zero unaffected to three oxidized.
    pub fn golem_weather(&self) -> i32 {
        match self.meta.get(DATA_WEATHER_STATE.index) {
            Some(MetaValue::WeatheringCopperState(s)) => *s,
            _ => 0,
        }
    }

    /// Sets the oxidation stage of a copper golem.
    pub fn set_golem_weather(&mut self, stage: i32) {
        self.meta.set(
            DATA_WEATHER_STATE.index,
            MetaValue::WeatheringCopperState(stage.clamp(0, 3)),
        );
    }

    /// Synched work state of a copper golem.
    pub fn golem_work_state(&self) -> i32 {
        match self.meta.get(COPPER_GOLEM_STATE.index) {
            Some(MetaValue::CopperGolemState(s)) => *s,
            _ => IDLE,
        }
    }

    fn set_golem_work_state(&mut self, state: i32) {
        if self.golem_work_state() != state {
            self.meta
                .set(COPPER_GOLEM_STATE.index, MetaValue::CopperGolemState(state));
        }
    }

    /// True for a waxed copper golem.
    pub fn golem_waxed(&self) -> bool {
        self.golem_state()
            .is_some_and(|g| g.next_weather_age == WAXED)
    }

    /// Waxes or unwaxes the golem, false when it already was so, like the honeycomb and axe uses.
    pub fn set_golem_waxed(&mut self, waxed: bool) -> bool {
        if self.golem_waxed() == waxed {
            return false;
        }
        self.golem().next_weather_age = if waxed { WAXED } else { UNSET };
        true
    }

    /// One oxidation stage back, from an axe or lightning, false when unaffected.
    pub fn scrape_golem(&mut self) -> bool {
        let stage = self.golem_weather();
        if stage == 0 {
            return false;
        }
        self.golem().next_weather_age = UNSET;
        self.set_golem_weather(stage - 1);
        true
    }

    /// Sound names of a copper golem by its oxidation, like CopperGolemOxidationLevels.
    pub(crate) fn golem_voice(&self, name: &str) -> Option<String> {
        let rest = name.strip_prefix("minecraft:entity.copper_golem.")?;
        let stage = match self.golem_weather() {
            2 => "copper_golem_weathered",
            3 => "copper_golem_oxidized",
            _ => return None,
        };
        Some(format!("minecraft:entity.{stage}.{rest}"))
    }

    /// Oxidation over time and the statue it becomes, like vanilla updateWeathering.
    pub(crate) fn golem_weathering(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let next = self.golem().next_weather_age;
        if next == WAXED {
            return;
        }
        let now = level.game_time();
        let roll = |e: &mut Self| {
            WEATHERING_FROM
                + i64::from(e.rng.next_int((WEATHERING_TO - WEATHERING_FROM + 1) as i32))
        };
        if next == UNSET {
            let r = roll(self);
            self.golem().next_weather_age = now + r;
            return;
        }
        let stage = self.golem_weather();
        let oxidized = stage == 3;
        if now >= next && !oxidized {
            self.set_golem_weather(stage + 1);
            self.golem().next_weather_age = if stage + 1 == 3 { 0 } else { next + roll(self) };
        }
        if oxidized && self.can_turn_to_statue(level) {
            let pose = self.rng.next_int(4) as u8;
            let facing = (mth::floor(f64::from(self.yaw) / 90.0 + 0.5) & 3) as u8;
            fx.push(Effect::Game(GameOp::MobWork(MobWork::Statue {
                golem: self.id,
                pose,
                facing,
            })));
        }
    }

    fn can_turn_to_statue(&mut self, level: &impl Level) -> bool {
        let p = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let chance = match level.level_rng() {
            Some(r) => r.borrow_mut().next_float(),
            None => self.rng.next_float(),
        };
        magnetite_data::blocks::is_air_state(level.block(p[0], p[1], p[2]))
            && chance <= TURN_TO_STATUE_CHANCE
    }

    /// The golem goes back to idle when hurt, like vanilla actuallyHurt.
    pub(crate) fn golem_hurt(&mut self) {
        if self.golem_state().is_some() {
            self.set_golem_work_state(IDLE);
        }
    }

    fn holding(&self) -> ItemStack {
        self.equipment(MAINHAND)
    }

    fn picking_up(&self) -> bool {
        self.holding().is_empty()
    }

    fn wanted(&self, state: u32) -> bool {
        if self.picking_up() {
            is_source(state)
        } else {
            is_destination(state)
        }
    }

    // The chest box grown by a distance meets the golem box, like isWithinTargetDistance.
    fn within(&self, level: &impl Level, target: [i32; 3], distance: f64) -> bool {
        let state = level.block(target[0], target[1], target[2]);
        let boxes = magnetite_data::blocks::collision_boxes(state);
        let shape = boxes
            .iter()
            .map(|b| Aabb::new(Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5])))
            .reduce(|a, b| {
                Aabb::new(
                    Vec3::new(
                        a.min.x.min(b.min.x),
                        a.min.y.min(b.min.y),
                        a.min.z.min(b.min.z),
                    ),
                    Vec3::new(
                        a.max.x.max(b.max.x),
                        a.max.y.max(b.max.y),
                        a.max.z.max(b.max.z),
                    ),
                )
            })
            .unwrap_or(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)));
        let at = Vec3::new(
            f64::from(target[0]),
            f64::from(target[1]),
            f64::from(target[2]),
        );
        shape
            .inflate(distance, 0.5, distance)
            .move_by(at)
            .intersects(&self.bbox())
    }

    fn interaction_range(&mut self) -> f64 {
        if self.m().nav.is_done() { 1.0 } else { 0.5 }
    }

    fn stop_in_place(&mut self) {
        let m = self.m();
        m.nav.stop();
        m.xxa = 0.0;
        m.zza = 0.0;
        m.speed = 0.0;
        self.vel = Vec3::new(0.0, self.vel.y, 0.0);
    }

    fn walk_to_target(&mut self, level: &impl Level) -> bool {
        let Some(t) = self.golem().target else {
            return false;
        };
        let to = Vec3::new(
            f64::from(t[0]) + 0.5,
            f64::from(t[1]),
            f64::from(t[2]) + 0.5,
        );
        self.m().look.set_look_at(Vec3::new(to.x, to.y + 0.5, to.z));
        if !self.m().nav.is_done() {
            return true;
        }
        super::nav::move_to(self, level, to, 1.0)
    }

    // Back to walking, like onStartTravelling with the CopperGolemAi travel callback.
    fn start_travelling(&mut self) {
        let g = self.golem();
        g.opened = None;
        g.phase = Phase::Travelling;
        g.interaction = None;
        g.ticks = 0;
        self.set_golem_work_state(IDLE);
    }

    fn stop_targeting(&mut self) {
        let g = self.golem();
        g.ticks = 0;
        g.target = None;
        self.m().nav.stop();
    }

    fn clear_memories(&mut self) {
        self.stop_targeting();
        let g = self.golem();
        g.visited.clear();
        g.unreachable.clear();
    }

    fn cool_down(&mut self) {
        self.stop_targeting();
        let g = self.golem();
        g.transport_cooldown = NO_TARGET_COOLDOWN;
        g.visited.clear();
        g.unreachable.clear();
    }

    fn remember(&mut self, pos: [i32; 3], now: u64) {
        let g = self.golem();
        if !g.visited.contains(&pos) {
            g.visited.push(pos);
        }
        if g.visited.len() > 10 {
            self.cool_down();
        } else {
            self.golem().memory_until = now + MEMORY_TICKS;
        }
    }

    fn mark_unreachable(&mut self, pos: [i32; 3], now: u64) {
        let g = self.golem();
        g.visited.retain(|p| *p != pos);
        if !g.unreachable.contains(&pos) {
            g.unreachable.push(pos);
        }
        if g.unreachable.len() > 50 {
            self.cool_down();
        } else {
            self.golem().memory_until = now + MEMORY_TICKS;
        }
    }

    // The nearest wanted chest it has not tried, like getTransportTarget.
    fn find_target(&mut self, level: &impl Level) -> Option<[i32; 3]> {
        let here = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let (h, v) = if self.vehicle.is_some() {
            (1, 1)
        } else {
            (SEARCH_H, SEARCH_V)
        };
        let mut list = Vec::new();
        level.containers_near(here, h, v, &mut list);
        let g = self.golem_state()?;
        let tried = |p: &[i32; 3]| g.visited.contains(p) || g.unreachable.contains(p);
        let mut best: Option<([i32; 3], f64)> = None;
        for c in &list {
            let d = Vec3::new(
                f64::from(c.pos[0]) + 0.5,
                f64::from(c.pos[1]) + 0.5,
                f64::from(c.pos[2]) + 0.5,
            )
            .distance_sqr(self.pos);
            if best.is_some_and(|(_, b)| d >= b) {
                continue;
            }
            let inside = (0..3).all(|i| {
                let r = if i == 1 { v } else { h };
                c.pos[i] >= here[i] - r && c.pos[i] <= here[i] + r
            });
            if !inside || !self.wanted(c.state) || c.locked {
                continue;
            }
            if tried(&c.pos) || c.other.is_some_and(|o| tried(&o)) {
                continue;
            }
            best = Some((c.pos, d));
        }
        best.map(|(p, _)| p)
    }

    fn target_facts(&self, level: &impl Level) -> Option<ContainerFacts> {
        let t = self.golem_state()?.target?;
        level.container_at(t)
    }

    // The target is still a free chest of the wanted kind, like hasValidTarget.
    fn target_valid(&mut self, level: &impl Level) -> bool {
        let Some(t) = self.golem().target else {
            return false;
        };
        let Some(facts) = self.target_facts(level) else {
            return false;
        };
        if !self.wanted(facts.state) || facts.blocked {
            return false;
        }
        if self.golem().phase != Phase::Travelling {
            return true;
        }
        let range = self.interaction_range();
        if self.within(level, t, range) || self.walk_to_target(level) {
            return true;
        }
        let now = level.tick();
        self.mark_unreachable(t, now);
        false
    }

    fn another_interacting(&self, level: &impl Level) -> bool {
        self.target_facts(level).is_some_and(|f| f.viewers > 0)
    }

    // Which of the four reached interactions applies, like doReachedTargetInteraction.
    fn interaction_for(&self, facts: &ContainerFacts) -> Interaction {
        let empty = facts.items.iter().all(ItemStack::is_empty);
        if self.picking_up() {
            if empty {
                Interaction::TakeNone
            } else {
                Interaction::Take
            }
        } else {
            let held = self.holding();
            if empty
                || facts
                    .items
                    .iter()
                    .any(|s| !s.is_empty() && s.item == held.item)
            {
                Interaction::Put
            } else {
                Interaction::PutNone
            }
        }
    }

    // Lid, state and sound during an interaction, like onReachedTargetInteraction.
    fn interaction_tick(&mut self, target: [i32; 3], fx: &mut Vec<Effect>) {
        let Some(i) = self.golem().interaction else {
            return;
        };
        let ticks = self.golem().ticks;
        let (state, sound) = match i {
            Interaction::Take => (GETTING_ITEM, "minecraft:entity.copper_golem.no_item_get"),
            Interaction::TakeNone => (
                GETTING_NO_ITEM,
                "minecraft:entity.copper_golem.no_item_no_get",
            ),
            Interaction::Put => (DROPPING_ITEM, "minecraft:entity.copper_golem.item_drop"),
            Interaction::PutNone => (
                DROPPING_NO_ITEM,
                "minecraft:entity.copper_golem.item_no_drop",
            ),
        };
        if ticks == 1 {
            fx.push(Effect::Game(GameOp::MobWork(MobWork::ChestLid {
                golem: self.id,
                pos: target,
                open: true,
            })));
            self.golem().opened = Some(target);
            self.set_golem_work_state(state);
        }
        if ticks == 9 {
            self.play_sound(sound, 1.0, 1.0, fx);
        }
        if ticks == INTERACTION_TICKS {
            fx.push(Effect::Game(GameOp::MobWork(MobWork::ChestLid {
                golem: self.id,
                pos: target,
                open: false,
            })));
            self.golem().opened = None;
        }
    }

    // Closes a lid the golem still holds open.
    fn release_lid(&mut self, fx: &mut Vec<Effect>) {
        if let Some(pos) = self.golem_state().and_then(|g| g.opened) {
            fx.push(Effect::Game(GameOp::MobWork(MobWork::ChestLid {
                golem: self.id,
                pos,
                open: false,
            })));
        }
    }

    // One tick of the transport behaviour, like TransportItemsBetweenContainers tick.
    fn transport_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let now = level.tick();
        if self.golem().memory_until != 0 && now >= self.golem().memory_until {
            let g = self.golem();
            g.visited.clear();
            g.unreachable.clear();
            g.memory_until = 0;
        }
        if !self.target_valid(level) {
            self.release_lid(fx);
            self.stop_targeting();
            match self.find_target(level) {
                Some(t) => {
                    self.golem().target = Some(t);
                    self.start_travelling();
                    self.remember(t, now);
                }
                None => self.cool_down(),
            }
            return;
        }
        let Some(t) = self.golem().target else {
            self.start_travelling();
            return;
        };
        if self.golem().phase == Phase::Queuing && !self.another_interacting(level) {
            self.golem().phase = Phase::Travelling;
            self.walk_to_target(level);
        }
        if self.golem().phase == Phase::Travelling {
            let range = self.interaction_range();
            if self.within(level, t, 3.0) && self.another_interacting(level) {
                self.stop_in_place();
                self.golem().phase = Phase::Queuing;
            } else if self.within(level, t, range) {
                if let Some(facts) = self.target_facts(level) {
                    let i = self.interaction_for(&facts);
                    self.golem().interaction = Some(i);
                }
                self.golem().phase = Phase::Interacting;
            } else {
                self.walk_to_target(level);
            }
        }
        if self.golem().phase == Phase::Interacting {
            if !self.within(level, t, 2.0) {
                self.start_travelling();
                return;
            }
            self.golem().ticks += 1;
            let c = Vec3::new(
                f64::from(t[0]) + 0.5,
                f64::from(t[1]) + 0.5,
                f64::from(t[2]) + 0.5,
            );
            self.m().look.set_look_at(c);
            self.stop_in_place();
            self.interaction_tick(t, fx);
            if self.golem().ticks >= INTERACTION_TICKS {
                self.finish_interaction(level, t, fx);
                self.start_travelling();
            }
        }
    }

    // Moves the items after a full interaction, like the success and failure callbacks.
    fn finish_interaction(&mut self, level: &impl Level, t: [i32; 3], fx: &mut Vec<Effect>) {
        let Some(facts) = level.container_at(t) else {
            self.stop_targeting();
            return;
        };
        match self.interaction_for(&facts) {
            Interaction::Take => {
                fx.push(Effect::Game(GameOp::MobWork(MobWork::ChestTake {
                    golem: self.id,
                    pos: t,
                })));
                self.clear_memories();
            }
            Interaction::Put => {
                let mut items = facts.items.clone();
                let left = put_into(&mut items, self.holding());
                fx.push(Effect::Game(GameOp::MobWork(MobWork::ChestPut {
                    golem: self.id,
                    pos: t,
                })));
                if left.is_empty() {
                    self.clear_memories();
                } else {
                    self.stop_targeting();
                }
            }
            Interaction::TakeNone | Interaction::PutNone => self.stop_targeting(),
        }
    }

    /// One tick of the copper golem brain, true when the transport keeps it busy.
    pub(crate) fn copper_golem_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let panicking = self.m().goals.panicking();
        let cooldown = self.golem().transport_cooldown;
        if cooldown > 0 {
            self.golem().transport_cooldown = cooldown - 1;
        }
        // The transport behaviour runs without cooldown, panic or leash.
        let can_run = cooldown <= 0 && !panicking && self.leash.is_none();
        if can_run {
            self.transport_tick(level, fx);
            return true;
        }
        if self.golem().target.is_some() || self.golem().opened.is_some() {
            self.release_lid(fx);
            self.start_travelling();
            self.golem().target = None;
        }
        if panicking {
            return false;
        }
        // A short stroll or a rest while the transport cools down.
        let idle = self.golem().idle;
        if idle > 0 {
            self.golem().idle = idle - 1;
            return false;
        }
        if !self.m().nav.is_done() {
            return false;
        }
        if self.rng.next_bool() {
            if let Some(to) = super::nav::random_pos(self, level, 2, 2, true) {
                super::nav::move_to(self, level, to, 1.0);
            }
        } else {
            let wait = 30 + self.rng.next_int(31);
            self.golem().idle = wait;
        }
        false
    }

    /// Writes the next weathering tick, like vanilla addAdditionalSaveData.
    pub(crate) fn save_golem(&self, tag: &mut Compound) {
        if let Some(g) = self.golem_state() {
            tag.insert("next_weather_age".into(), Tag::Long(g.next_weather_age));
        }
    }

    /// Reads what save_golem wrote.
    pub(crate) fn load_golem(&mut self, tag: &Compound) {
        let next = tag
            .get("next_weather_age")
            .and_then(Tag::as_i64)
            .unwrap_or(UNSET);
        self.golem().next_weather_age = next;
    }
}
