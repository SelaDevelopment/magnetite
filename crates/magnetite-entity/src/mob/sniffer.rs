// Sniffer scenting, sniffing, searching and digging, like vanilla Sniffer and SnifferAi.

use crate::entity::{Effect, Entity, Level};
use crate::math::{Vec3, mth};
use magnetite_data::entity_data::sniffer::{DATA_DROP_SEED_AT_TICK, DATA_STATE};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;

/// Calm and walking about.
pub const IDLING: i32 = 0;
/// Happy after digging.
pub const FEELING_HAPPY: i32 = 1;
/// Raising its nose.
pub const SCENTING: i32 = 2;
/// Sniffing the ground.
pub const SNIFFING: i32 = 3;
/// Walking to a spot it smelled.
pub const SEARCHING: i32 = 4;
pub const DIGGING: i32 = 5;
/// Getting up after digging.
pub const RISING: i32 = 6;

/// Ticks between successful digs, like vanilla SNIFFING_COOLDOWN_TICKS.
const SNIFF_COOLDOWN: i32 = 9600;
/// Ticks from the start of a dig until the seed drops.
const DROP_SEED_OFFSET: u32 = 120;
/// Explored spots it remembers besides the newest.
const EXPLORED_LIMIT: usize = 20;
/// Tempt range attribute of animals.
const TEMPT_RANGE: f64 = 10.0;
/// How much lower the box of a digging sniffer is, like DIGGING_BB_HEIGHT_OFFSET.
const DIGGING_HEIGHT_OFFSET: f32 = 0.4;
/// Eye height of a digging sniffer.
const DIGGING_EYE: f32 = 0.81;

/// Memories and running behaviours of a sniffer brain.
#[derive(Debug, Clone, Default)]
pub struct SnifferBrain {
    /// Spots dug before, newest first, with their dimension.
    pub explored: Vec<([i32; 3], u8)>,
    /// Ticks left before it may sniff again.
    pub sniff_cooldown: i32,
    sniffing_target: Option<[i32; 3]>,
    walk_target: Option<[i32; 3]>,
    digging: bool,
    happy: bool,
    running: Option<(Running, i32)>,
    tempted_by: Option<i32>,
    temptation_cooldown: i32,
    look: Option<(i32, i32)>,
}

// The behaviour that runs with the ticks it has left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Running {
    Scenting,
    Sniffing,
    Searching,
    Digging,
    Rising,
    Happy,
    Idle,
}

fn block_of(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

impl<P> Entity<P> {
    pub fn sniffer_brain(&self) -> Option<&SnifferBrain> {
        match self.mob()?.x.behaviour.as_deref()? {
            super::kinds::Behaviour::Sniffer(b) => Some(b),
            _ => None,
        }
    }

    fn sniffer(&mut self) -> &mut SnifferBrain {
        let m = self.m();
        if !matches!(
            m.x.behaviour.as_deref(),
            Some(super::kinds::Behaviour::Sniffer(_))
        ) {
            m.x.behaviour = Some(Box::new(super::kinds::Behaviour::Sniffer(Box::default())));
        }
        match m.x.behaviour.as_deref_mut() {
            Some(super::kinds::Behaviour::Sniffer(b)) => b,
            _ => unreachable!("sniffer brain was just set"),
        }
    }

    /// Synched sniffer state.
    pub fn sniffer_state(&self) -> i32 {
        match self.meta.get(DATA_STATE.index) {
            Some(MetaValue::SnifferState(s)) => *s,
            _ => IDLING,
        }
    }

    /// Dimensions of a sniffer, lower while digging and halved for babies like vanilla.
    pub fn sniffer_dims(&self) -> (f32, f32, f32) {
        let (h, eye) = if self.sniffer_state() == DIGGING {
            (self.kind.height - DIGGING_HEIGHT_OFFSET, DIGGING_EYE)
        } else {
            (self.kind.height, self.kind.eye_height)
        };
        let s = if self.mob().is_some_and(|m| m.x.age < 0) {
            0.5
        } else {
            1.0
        };
        (self.kind.width * s, h * s, eye * s)
    }

    // Switches the state with its sound, like vanilla transitionTo.
    fn sniffer_transition(&mut self, state: i32, fx: &mut Vec<Effect>) {
        match state {
            FEELING_HAPPY => self.play_sound("minecraft:entity.sniffer.happy", 1.0, 1.0, fx),
            SCENTING => {
                let pitch = if self.m().x.age < 0 { 1.3 } else { 1.0 };
                self.play_sound("minecraft:entity.sniffer.scenting", 1.0, pitch, fx);
            }
            SNIFFING => self.play_sound("minecraft:entity.sniffer.sniffing", 1.0, 1.0, fx),
            DIGGING => {
                let at = self.age as i32 + DROP_SEED_OFFSET as i32;
                self.meta
                    .set(DATA_DROP_SEED_AT_TICK.index, MetaValue::Int(at));
                self.broadcast_event(63, fx);
            }
            RISING => self.play_sound("minecraft:entity.sniffer.digging_stop", 1.0, 1.0, fx),
            _ => {}
        }
        self.meta
            .set(DATA_STATE.index, MetaValue::SnifferState(state));
    }

    // Forgets digging and the sniffed spot, like vanilla resetSniffing.
    fn reset_sniffing(&mut self, fx: &mut Vec<Effect>) {
        let b = self.sniffer();
        b.digging = false;
        b.sniffing_target = None;
        b.walk_target = None;
        b.running = None;
        self.sniffer_transition(IDLING, fx);
    }

    fn sniffer_panicking(&mut self) -> bool {
        self.m().goals.panicking()
    }

    fn sniffer_tempted(&mut self) -> bool {
        self.sniffer().tempted_by.is_some()
    }

    fn in_love(&self) -> bool {
        self.mob().is_some_and(|m| m.x.love > 0)
    }

    /// True when it may sniff, like vanilla canSniff.
    fn can_sniff(&mut self) -> bool {
        !self.sniffer_tempted()
            && !self.sniffer_panicking()
            && !self.in_water
            && !self.in_love()
            && self.on_ground
            && self.vehicle.is_none()
            && self.leash.is_none()
    }

    // The block in front of its nose, like vanilla getHeadBlock.
    fn head_block(&self) -> [i32; 3] {
        let r = f64::from(self.yaw * mth::DEG_TO_RAD);
        let x = self.pos.x - r.sin() * 2.25;
        let z = self.pos.z + r.cos() * 2.25;
        [
            mth::floor(x),
            mth::floor(self.pos.y + 0.200_000_002_980_232_24),
            mth::floor(z),
        ]
    }

    // A diggable block it has not dug and can walk to, like vanilla canDig of a position.
    fn diggable(&self, level: &impl Level, p: [i32; 3]) -> bool {
        super::control::in_block_tag(
            level.block(p[0], p[1], p[2]),
            "minecraft:sniffer_diggable_block",
        ) && !self
            .sniffer_brain()
            .is_some_and(|b| b.explored.iter().any(|(e, d)| *e == p && *d == self.dim))
            && super::nav::reaches_from(
                level,
                block_of(self.pos),
                [p[0], p[1] + 1, p[2]],
                2,
                24.0,
                1,
            )
    }

    /// True when it may dig where its nose is, like vanilla canDig.
    fn can_dig(&mut self, level: &impl Level) -> bool {
        let head = self.head_block();
        !self.sniffer_panicking()
            && !self.sniffer_tempted()
            && self.m().x.age >= 0
            && !self.in_water
            && self.on_ground
            && self.vehicle.is_none()
            && self.diggable(level, [head[0], head[1] - 1, head[2]])
    }

    /// True when a sniffer may dig where its nose is, like vanilla canDig. False for other mobs.
    pub fn sniffer_can_dig(&mut self, level: &impl Level) -> bool {
        self.kind.name == "minecraft:sniffer" && self.mob().is_some() && self.can_dig(level)
    }

    /// A spot near by a sniffer may dig, like vanilla calculateDigPosition. None for other mobs.
    pub fn sniffer_dig_spot(&mut self, level: &impl Level) -> Option<[i32; 3]> {
        if self.kind.name != "minecraft:sniffer" || self.mob().is_none() {
            return None;
        }
        self.dig_position(level)
    }

    // A dig spot near by, like vanilla calculateDigPosition.
    fn dig_position(&mut self, level: &impl Level) -> Option<[i32; 3]> {
        for idx in 0..5 {
            let Some(p) = super::nav::random_pos(self, level, 10 + 2 * idx, 3, true) else {
                continue;
            };
            let b = block_of(p);
            let below = [b[0], b[1] - 1, b[2]];
            if self.diggable(level, below) {
                return Some(below);
            }
        }
        None
    }

    fn remember_explored(&mut self) {
        let here = self.on_pos(0.2);
        let dim = self.dim;
        let b = self.sniffer();
        b.explored.truncate(EXPLORED_LIMIT);
        b.explored.insert(0, (here, dim));
    }

    // Stops the running behaviour, like the stop of each vanilla behaviour.
    fn stop_running(&mut self, timed_out: bool, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some((run, _)) = self.sniffer().running.take() else {
            return;
        };
        match run {
            Running::Scenting | Running::Idle => {
                if run == Running::Scenting {
                    self.sniffer_transition(IDLING, fx);
                }
            }
            Running::Sniffing => {
                self.sniffer_transition(IDLING, fx);
                if timed_out && let Some(p) = self.dig_position(level) {
                    let b = self.sniffer();
                    b.sniffing_target = Some(p);
                    b.walk_target = Some(p);
                    let to = Vec3::new(
                        f64::from(p[0]) + 0.5,
                        f64::from(p[1]) + 1.0,
                        f64::from(p[2]) + 0.5,
                    );
                    super::nav::move_to(self, level, to, 1.25);
                }
            }
            Running::Searching => {
                if self.can_dig(level) && self.can_sniff() {
                    self.sniffer().digging = true;
                }
                let b = self.sniffer();
                b.walk_target = None;
                b.sniffing_target = None;
                self.m().nav.stop();
            }
            Running::Digging => {
                if timed_out {
                    self.sniffer().sniff_cooldown = SNIFF_COOLDOWN;
                } else {
                    self.reset_sniffing(fx);
                }
            }
            Running::Rising => {
                self.sniffer_transition(IDLING, fx);
                if timed_out {
                    self.remember_explored();
                }
                let b = self.sniffer();
                b.digging = false;
                b.happy = true;
            }
            Running::Happy => {
                self.sniffer_transition(IDLING, fx);
                self.sniffer().happy = false;
            }
        }
    }

    fn start_running(&mut self, run: Running, min: i32, max: i32, fx: &mut Vec<Effect>) {
        let ticks = min + self.rng.next_int(max - min + 1);
        self.sniffer().running = Some((run, ticks));
        match run {
            Running::Scenting => self.sniffer_transition(SCENTING, fx),
            Running::Sniffing => self.sniffer_transition(SNIFFING, fx),
            Running::Searching => self.sniffer_transition(SEARCHING, fx),
            Running::Digging => self.sniffer_transition(DIGGING, fx),
            Running::Rising => self.sniffer_transition(RISING, fx),
            Running::Happy => self.sniffer_transition(FEELING_HAPPY, fx),
            Running::Idle => {}
        }
    }

    /// One tick of the sniffer brain, true when it keeps the other goals from moving it.
    pub(crate) fn sniffer_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        {
            let b = self.sniffer();
            if b.sniff_cooldown > 0 {
                b.sniff_cooldown -= 1;
            }
            if b.temptation_cooldown > 0 {
                b.temptation_cooldown -= 1;
            }
        }
        // Panic and love reset the sniffing, like AnimalPanic and AnimalMakeLove in SnifferAi.
        if self.sniffer_panicking() || self.in_love() && self.m().x.age == 0 {
            if self.sniffer().running.is_some()
                || self.sniffer().digging
                || self.sniffer().sniffing_target.is_some()
            {
                self.reset_sniffing(fx);
            }
            return false;
        }
        self.sniffer_temptation(level, fx);
        if self.sniffer_tempted() {
            return true;
        }
        self.sniffer_look(level);
        // The walk target is gone once it arrives, like MoveToTargetSink.
        if self.sniffer().walk_target.is_some() && self.m().nav.is_done() {
            self.sniffer().walk_target = None;
        }
        // Tick the running behaviour down.
        if let Some((run, left)) = self.sniffer().running {
            let still = match run {
                Running::Searching => {
                    let b = self.sniffer();
                    let same = b.walk_target.is_some() && b.walk_target == b.sniffing_target;
                    if !self.can_sniff() {
                        self.sniffer_transition(IDLING, fx);
                        false
                    } else {
                        same
                    }
                }
                Running::Digging => {
                    self.sniffer().digging && self.can_dig(level) && !self.in_love()
                }
                Running::Rising => self.sniffer().digging,
                Running::Sniffing => self.can_sniff(),
                _ => true,
            };
            if !still {
                self.stop_running(false, level, fx);
            } else if left <= 1 {
                self.stop_running(true, level, fx);
            } else {
                self.sniffer().running = Some((run, left - 1));
                return run != Running::Idle && run != Running::Scenting;
            }
        }
        self.sniffer_activity(level, fx)
    }

    // Picks the next behaviour of the dig, sniff or idle activity, like updateActivity.
    fn sniffer_activity(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let (digging, walk, target, cooldown, happy) = {
            let b = self.sniffer();
            (
                b.digging,
                b.walk_target.is_some(),
                b.sniffing_target.is_some(),
                b.sniff_cooldown > 0,
                b.happy,
            )
        };
        if digging && !walk {
            if cooldown {
                self.start_running(Running::Rising, 40, 40, fx);
            } else if self.can_sniff() {
                self.start_running(Running::Digging, 160, 180, fx);
            }
            return true;
        }
        if target && walk {
            if self.can_sniff() {
                self.start_running(Running::Searching, 600, 600, fx);
            }
            return true;
        }
        if digging {
            return true;
        }
        if happy {
            self.start_running(Running::Happy, 40, 100, fx);
            return true;
        }
        // Run one of the idle choices by weight, like the vanilla RunOne, not while walking.
        if !self.m().nav.is_done() {
            return false;
        }
        let roll = self.rng.next_int(8);
        match roll {
            0 if !target => {
                self.start_running(Running::Scenting, 40, 80, fx);
                true
            }
            1 if !walk && !target && !cooldown && self.m().x.age >= 0 && self.can_sniff() => {
                self.start_running(Running::Sniffing, 40, 80, fx);
                true
            }
            2 | 3 => {
                self.start_running(Running::Idle, 5, 20, fx);
                false
            }
            4 => {
                if let Some(to) = super::nav::random_pos(self, level, 10, 7, true) {
                    super::nav::move_to(self, level, to, 1.0);
                }
                false
            }
            5 => {
                if let Some(p) = level
                    .nearest_player(self.pos, 6.0)
                    .filter(|p| !level.spectator(p.id))
                {
                    let ticks = 45 + self.rng.next_int(46);
                    self.sniffer().look = Some((p.id, ticks));
                }
                false
            }
            _ => {
                // Walk toward what it looks at, stopping three blocks short.
                let look = self.sniffer().look.and_then(|(id, _)| level.player(id));
                if let Some(p) = look
                    && self.pos.distance_sqr(p.pos) > 9.0
                {
                    super::nav::move_to(self, level, p.pos, 1.0);
                }
                false
            }
        }
    }

    // Keeps looking at the look target for a while, like LookAtTargetSink.
    fn sniffer_look(&mut self, level: &impl Level) {
        let Some((id, left)) = self.sniffer().look else {
            return;
        };
        match level.player(id).filter(|_| left > 0) {
            Some(p) => {
                self.sniffer().look = Some((id, left - 1));
                let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                self.m().look.set_look_at(eye);
            }
            None => self.sniffer().look = None,
        }
    }

    // Follows a player holding torchflower seeds, like FollowTemptation.
    fn sniffer_temptation(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.sniffer().temptation_cooldown > 0 {
            return;
        }
        let lure = level
            .nearest_player(self.pos, TEMPT_RANGE)
            .filter(|p| !level.spectator(p.id))
            .filter(|p| {
                level.holds(p.id, &|item| {
                    super::sulfur::item_in_tag("minecraft:sniffer_food", item)
                })
            });
        match lure {
            Some(p) => {
                if self.sniffer().tempted_by.is_none() {
                    self.reset_sniffing(fx);
                }
                self.sniffer().tempted_by = Some(p.id);
                let close = if self.m().x.age < 0 { 2.5 } else { 3.5 };
                let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                self.m().look.set_look_at(eye);
                if self.pos.distance_sqr(p.pos) < close * close {
                    self.m().nav.stop();
                } else if self.m().nav.is_done() || self.age.is_multiple_of(10) {
                    super::nav::move_to(self, level, p.pos, 1.25);
                }
            }
            None => {
                let b = self.sniffer();
                if b.tempted_by.take().is_some() {
                    b.temptation_cooldown = 100;
                    self.m().nav.stop();
                }
            }
        }
    }

    /// Digging work of the vanilla Sniffer tick, game events at the nose and the dropped seed.
    pub(crate) fn sniffer_tick(&mut self, fx: &mut Vec<Effect>) {
        if self.sniffer_state() != DIGGING {
            return;
        }
        let head = self.head_block();
        if self.age.is_multiple_of(10) {
            let at = crate::gameevent::center(head);
            self.game_event_at(crate::gameevent::GameEvent::EntityAction, at, None, fx);
        }
        let drop_at = match self.meta.get(DATA_DROP_SEED_AT_TICK.index) {
            Some(MetaValue::Int(t)) => *t,
            _ => -1,
        };
        if drop_at != self.age as i32 {
            return;
        }
        let this = self.loot_entity();
        let ctx = crate::loot::LootContext {
            this: Some(&this),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        let at = Vec3::new(f64::from(head[0]), f64::from(head[1]), f64::from(head[2]));
        for stack in crate::loot::roll_loot("gameplay/sniffer_digging", &ctx, &mut self.rng) {
            let it = crate::item::new_item(0, at, stack, None, 10, crate::entity::entity_rng());
            self.drop_by(it, fx);
        }
        self.play_sound("minecraft:entity.sniffer.drop_seed", 1.0, 1.0, fx);
    }

    /// The sniffer is idle when it dies, like vanilla die.
    pub(crate) fn sniffer_died(&mut self) {
        if self.sniffer_brain().is_some() {
            self.meta
                .set(DATA_STATE.index, MetaValue::SnifferState(IDLING));
        }
    }

    /// True while digging or searching, when it makes no idle sound.
    pub(crate) fn sniffer_quiet(&self) -> bool {
        matches!(self.sniffer_state(), DIGGING | SEARCHING) && self.sniffer_brain().is_some()
    }

    /// True in a state where it may breed, like vanilla canMate.
    pub fn sniffer_can_mate(&self) -> bool {
        matches!(self.sniffer_state(), IDLING | SCENTING | FEELING_HAPPY)
    }

    /// Writes the explored spots and the sniff cooldown as brain memories.
    pub(crate) fn save_sniffer(&self, tag: &mut Compound) {
        let Some(b) = self.sniffer_brain() else {
            return;
        };
        let mut mem = Compound::new();
        if !b.explored.is_empty() {
            let list = b
                .explored
                .iter()
                .map(|(p, d)| {
                    let mut c = Compound::new();
                    c.insert(
                        "dimension".into(),
                        Tag::String(magnetite_data::dims::key_of(*d).into()),
                    );
                    c.insert("pos".into(), Tag::IntArray(p.to_vec()));
                    Tag::Compound(c)
                })
                .collect();
            let mut v = Compound::new();
            v.insert("value".into(), Tag::List(list));
            mem.insert(
                "minecraft:sniffer_explored_positions".into(),
                Tag::Compound(v),
            );
        }
        if b.sniff_cooldown > 0 {
            let mut v = Compound::new();
            v.insert("value".into(), Tag::Compound(Compound::new()));
            v.insert("ttl".into(), Tag::Long(i64::from(b.sniff_cooldown)));
            mem.insert("minecraft:sniff_cooldown".into(), Tag::Compound(v));
        }
        let mut brain = Compound::new();
        brain.insert("memories".into(), Tag::Compound(mem));
        tag.insert("Brain".into(), Tag::Compound(brain));
    }

    /// Reads what save_sniffer wrote.
    pub(crate) fn load_sniffer(&mut self, tag: &Compound) {
        let Some(mem) = tag
            .get("Brain")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("memories"))
            .and_then(Tag::as_compound)
        else {
            return;
        };
        let explored: Vec<([i32; 3], u8)> = match mem
            .get("minecraft:sniffer_explored_positions")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("value"))
        {
            Some(Tag::List(l)) => l
                .iter()
                .filter_map(Tag::as_compound)
                .filter_map(|c| {
                    let d = c
                        .get("dimension")
                        .and_then(Tag::as_str)
                        .and_then(magnetite_data::dims::id_of)?;
                    match c.get("pos") {
                        Some(Tag::IntArray(a)) if a.len() == 3 => Some(([a[0], a[1], a[2]], d)),
                        _ => None,
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        let cooldown = mem
            .get("minecraft:sniff_cooldown")
            .and_then(Tag::as_compound)
            .and_then(|c| c.get("ttl"))
            .and_then(Tag::as_i64)
            .unwrap_or(0) as i32;
        let b = self.sniffer();
        b.explored = explored;
        b.sniff_cooldown = cooldown.max(0);
    }
}

#[cfg(test)]
#[path = "sniffer_tests.rs"]
mod tests;
