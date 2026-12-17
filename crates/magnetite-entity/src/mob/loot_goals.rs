// Goals of mobs that walk to items.

use super::equip::MAINHAND;
use super::goals::{LOOK, MOVE, reduced};
use super::nav;
use super::sulfur::item_in_tag;
use crate::Gone;
use crate::entity::{Effect, Entity, Level, SeenItem};
use crate::item_info;
use crate::math::{Vec3, mth};
use magnetite_data::entity_data::panda;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::TakeItemEntity;
use magnetite_protocol::types::{ItemStack, MetaValue};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Speed of animals on the way to an item.
const FETCH_SPEED: f64 = 1.2;
/// Speed of a raider on the way to a banner.
const BANNER_SPEED: f64 = 1.15;
/// How close a raider takes the banner.
const BANNER_REACH: f64 = 1.414;
/// Ticks a raider ignores a banner it cannot reach.
const BANNER_PAUSE: i64 = 600;
/// Ticks a fox holds food before it eats.
const FOX_WAIT: i32 = 600;
/// Flag bit of a sitting panda.
const PANDA_SITS: i8 = 8;
/// Flag bit of a rolling panda.
pub(super) const PANDA_ROLLS: i8 = 4;
/// Flag bit of a panda on its back.
pub(super) const PANDA_LIES: i8 = 16;
/// Gene of lazy pandas.
const LAZY: i8 = 1;

/// Goals that walk to items or play with them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LootGoal {
    /// A piglin admires an item or walks to one.
    Admire,
    /// A raider fetches the banner of a wave without a leader.
    Banner {
        /// The banner it walks to.
        banner: Option<i32>,
        /// Banners it cannot reach with the game time it tries again.
        given_up: Vec<(i32, i64)>,
    },
    /// A fox with an empty mouth walks to items.
    FoxSearch,
    /// A dolphin swims to items in the water.
    DolphinFetch {
        /// Tick it looks for items again.
        wait: u64,
    },
    /// A dolphin throws what it holds.
    DolphinPlay,
    /// A panda sits down to eat.
    PandaSit {
        /// Tick it looks for food again.
        wait: u64,
    },
}

/// The item goals of a type with their priority and flags.
pub(super) fn goals_for(name: &str) -> Vec<(i32, u8, LootGoal)> {
    match name {
        "piglin" => vec![(1, MOVE | LOOK, LootGoal::Admire)],
        "pillager" | "vindicator" | "evoker" | "witch" | "ravager" | "illusioner" => {
            let goal = LootGoal::Banner {
                banner: None,
                given_up: Vec::new(),
            };
            vec![(1, MOVE, goal)]
        }
        "fox" => vec![(11, MOVE, LootGoal::FoxSearch)],
        "dolphin" => vec![
            (4, MOVE, LootGoal::DolphinFetch { wait: 0 }),
            (8, 0, LootGoal::DolphinPlay),
        ],
        "panda" => vec![(7, MOVE, LootGoal::PandaSit { wait: 0 })],
        _ => Vec::new(),
    }
}

impl LootGoal {
    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            LootGoal::Admire => "piglin_admire_item",
            LootGoal::Banner { .. } => "raider_obtain_raid_leader_banner",
            LootGoal::FoxSearch => "fox_search_for_items",
            LootGoal::DolphinFetch { .. } => "dolphin_move_to_item",
            LootGoal::DolphinPlay => "dolphin_play_with_items",
            LootGoal::PandaSit { .. } => "panda_sit",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            LootGoal::Admire => "PiglinAdmireItemGoal",
            LootGoal::Banner { .. } => "ObtainRaidLeaderBannerGoal",
            LootGoal::FoxSearch => "FoxSearchForItemsGoal",
            LootGoal::DolphinFetch { .. } => "MoveToItemGoal",
            LootGoal::DolphinPlay => "PlayWithItemsGoal",
            LootGoal::PandaSit { .. } => "PandaSitGoal",
        }
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            LootGoal::Admire => e.admiring(),
            LootGoal::Banner { banner, given_up } => find_banner(e, level, banner, given_up),
            LootGoal::FoxSearch => {
                e.equipment(MAINHAND).is_empty()
                    && e.m().x.target.is_none()
                    && e.m().last_hurt_by.is_none()
                    && e.rng.next_int(reduced(10)) == 0
                    && nearest(e, level, 8.0, |i| !i.waits).is_some()
            }
            LootGoal::DolphinFetch { wait } => {
                level.tick() >= *wait && nearest(e, level, 8.0, swims_free).is_some()
            }
            LootGoal::DolphinPlay => !e.equipment(MAINHAND).is_empty(),
            LootGoal::PandaSit { wait } => {
                level.tick() >= *wait
                    && !e.is_young()
                    && !e.in_water
                    && e.panda_can_act()
                    && !e.panda_sad()
                    && (!e.equipment(MAINHAND).is_empty()
                        || nearest(e, level, 6.0, panda_food).is_some())
            }
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            LootGoal::Banner { banner, .. } => {
                let there = banner.is_some_and(|id| level.seen_item(id).is_some());
                there && !e.m().nav.is_done() && wants_lead(e)
            }
            LootGoal::PandaSit { .. } => {
                !e.in_water
                    && (e.panda_lazy() || e.rng.next_int(reduced(600)) != 1)
                    && e.rng.next_int(reduced(2000)) != 1
            }
            _ => self.can_use(e, level),
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            LootGoal::Admire => e.m().nav.stop(),
            LootGoal::Banner { .. } | LootGoal::DolphinPlay => {}
            LootGoal::FoxSearch => walk_to(e, level, |i| !i.waits),
            LootGoal::DolphinFetch { wait } => {
                *wait = 0;
                if let Some(i) = nearest(e, level, 8.0, swims_free) {
                    e.m().x.fly_to = Some(i.pos);
                    e.play_sound("minecraft:entity.dolphin.play", 1.0, 1.0, fx);
                }
            }
            LootGoal::PandaSit { wait } => {
                *wait = 0;
                if e.equipment(MAINHAND).is_empty() {
                    walk_to(e, level, panda_food);
                } else {
                    e.panda_sit_down();
                }
            }
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            LootGoal::Admire => {
                if let Some(at) = e.admired_item() {
                    e.m().look.set_look_at(at);
                    nav::move_to(e, level, at, 1.0);
                } else {
                    e.m().nav.stop();
                }
            }
            LootGoal::Banner { banner, .. } => {
                if let Some(id) = *banner {
                    take_banner(e, level, id, fx);
                }
            }
            LootGoal::FoxSearch => walk_to(e, level, |i| !i.waits),
            LootGoal::DolphinFetch { .. } => {
                if let Some(i) = nearest(e, level, 8.0, swims_free) {
                    e.m().x.fly_to = Some(i.pos);
                }
            }
            LootGoal::DolphinPlay => {
                e.dolphin_throw(fx);
            }
            LootGoal::PandaSit { .. } => {
                if !e.panda_sits() && !e.equipment(MAINHAND).is_empty() {
                    e.panda_sit_down();
                }
            }
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            LootGoal::Admire | LootGoal::FoxSearch => {}
            LootGoal::Banner { banner, .. } => *banner = None,
            LootGoal::DolphinFetch { wait } => {
                e.m().x.fly_to = None;
                if e.dolphin_throw(fx) {
                    *wait = level.tick() + e.rng.next_int(100) as u64;
                }
            }
            LootGoal::DolphinPlay => {
                e.dolphin_throw(fx);
            }
            LootGoal::PandaSit { wait } => {
                let held = e.equipment(MAINHAND);
                if !held.is_empty() {
                    e.drop_here(held, fx);
                    e.set_equipment(MAINHAND, ItemStack::empty());
                    let span = if e.panda_lazy() { 50 } else { 150 };
                    let seconds = e.rng.next_int(span) + 10;
                    *wait = level.tick() + seconds as u64 * 20;
                }
                e.panda_set_sitting(false);
            }
        }
    }
}

fn swims_free(i: &SeenItem) -> bool {
    !i.waits && i.in_water
}

fn panda_food(i: &SeenItem) -> bool {
    !i.waits && item_in_tag("panda_eats_from_ground", i.stack.item)
}

// The first item around the mob that passes a check.
fn nearest<P>(
    e: &Entity<P>,
    level: &impl Level,
    range: f64,
    wanted: impl Fn(&SeenItem) -> bool,
) -> Option<SeenItem> {
    let mut found = Vec::new();
    level.items_near(&e.bbox().inflate(range, range, range), &mut found);
    found
        .into_iter()
        .filter_map(|(id, ..)| level.seen_item(id))
        .find(wanted)
}

fn walk_to<P>(e: &mut Entity<P>, level: &impl Level, wanted: impl Fn(&SeenItem) -> bool) {
    if let Some(i) = nearest(e, level, 8.0, wanted) {
        nav::move_to(e, level, i.pos, FETCH_SPEED);
    }
}

// True for a raider whose wave has no leader and that may lead it.
fn wants_lead<P>(e: &mut Entity<P>) -> bool {
    e.m().x.leaderless && !e.wears_banner()
}

// Looks for a captain banner it can walk to and sets out.
fn find_banner<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    banner: &mut Option<i32>,
    given_up: &mut Vec<(i32, i64)>,
) -> bool {
    if !wants_lead(e) {
        return false;
    }
    let now = level.game_time();
    given_up.retain(|(_, until)| *until > now);
    let range = e.m().follow_range;
    let mut found = Vec::new();
    level.items_near(&e.bbox().inflate(range, 8.0, range), &mut found);
    for (id, ..) in found {
        let Some(i) = level.seen_item(id).filter(|i| !i.waits) else {
            continue;
        };
        if e.plan_banner(&i.stack).is_none() || given_up.iter().any(|(g, _)| *g == id) {
            continue;
        }
        let at = [
            mth::floor(i.pos.x),
            mth::floor(i.pos.y),
            mth::floor(i.pos.z),
        ];
        let way = nav::plan_for(e, level, at, Some(id), 1);
        if let Some(path) = way.filter(|w| w.reached) {
            nav::follow_path(e, level, path, BANNER_SPEED);
            *banner = Some(id);
            return true;
        }
        given_up.push((id, now + BANNER_PAUSE));
    }
    false
}

// Puts on the banner once it is within reach.
fn take_banner<P>(e: &mut Entity<P>, level: &impl Level, id: i32, fx: &mut Vec<Effect>) {
    let Some(i) = level.seen_item(id) else {
        return;
    };
    if i.pos.distance_sqr(e.pos) >= BANNER_REACH * BANNER_REACH {
        return;
    }
    let Some(plan) = e.plan_banner(&i.stack) else {
        return;
    };
    if e.pickup_cancelled_of((id, i.pos), &i.stack, plan.left) {
        return;
    }
    e.take_pickup(&plan, &i.stack, level, fx);
    let take = TakeItemEntity {
        item_id: id,
        collector_id: e.id,
        amount: plan.taken,
    };
    fx.push(Effect::Tracking {
        id,
        packet: Arc::new(take.to_bytes()),
    });
    fx.push(Effect::Remove(id, Gone::Pickup));
}

impl<P> Entity<P> {
    /// One tick of a fox with an item in its mouth.
    pub(super) fn fox_tick(&mut self, fx: &mut Vec<Effect>) {
        let eaten = self.m().x.eaten + 1;
        self.m().x.eaten = eaten;
        let held = self.equipment(MAINHAND);
        let busy = self.m().x.target.is_some() || self.fox_flag(super::fox::SLEEPS);
        if busy || !self.on_ground || !super::pickup::edible(&held) {
            return;
        }
        if eaten > FOX_WAIT {
            self.set_equipment(MAINHAND, leftover(held));
            self.m().x.eaten = 0;
        } else if eaten > FOX_WAIT - 40 && self.rng.next_float() < 0.1 {
            self.play_sound("minecraft:entity.fox.eat", 1.0, 1.0, fx);
            self.broadcast_event(45, fx);
        }
    }

    // A dolphin throws what it holds ahead.
    fn dolphin_throw(&mut self, fx: &mut Vec<Effect>) -> bool {
        let held = self.equipment(MAINHAND);
        if held.is_empty() {
            return false;
        }
        self.set_equipment(MAINHAND, ItemStack::empty());
        let at = self.pos + Vec3::new(0.0, self.eye_height() - 0.30000001192092896, 0.0);
        let look = mth::view_vector(self.yaw, self.pitch);
        let turn = self.rng.next_float() * TAU;
        let spread = 0.02 * self.rng.next_float();
        let vel = Vec3::new(
            look.x * 0.3 + f64::from(turn.cos() * spread),
            -look.y * 0.3 * 1.5,
            look.z * 0.3 + f64::from(turn.sin() * spread),
        );
        let rng = crate::entity::entity_rng();
        let mut it = crate::item::new_item(0, at, held, Some(vel), 40, rng);
        if let Some(d) = it.item_mut() {
            d.thrower = Some(self.uuid);
        }
        self.drop_by(it, fx);
        true
    }

    pub(super) fn panda_flags(&self) -> i8 {
        match self.meta.get(panda::DATA_ID_FLAGS.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    /// True for a panda that does nothing else.
    pub(super) fn panda_can_act(&self) -> bool {
        self.panda_flags() & (PANDA_ROLLS | PANDA_SITS | PANDA_LIES) == 0 && self.panda_bites() == 0
    }

    /// True with bamboo around. A panda in love without it shakes its head.
    pub(super) fn panda_finds_bamboo(&mut self, level: &impl Level) -> bool {
        let sad = panda::UNHAPPY_COUNTER.index;
        if matches!(self.meta.get(sad), Some(MetaValue::Int(n)) if *n > 0) {
            return false;
        }
        let at = self.block_pos();
        let found = (0..3).any(|y| {
            (-7..=7).any(|x| {
                (-7..=7).any(|z| {
                    let s = level.block(at[0] + x, at[1] + y, at[2] + z);
                    magnetite_data::blocks::block_of_state(s)
                        .is_some_and(|b| b.name == "minecraft:bamboo")
                })
            })
        });
        if !found && self.m().x.sulks_until <= self.age {
            self.m().x.sulks_until = self.age + 600;
            self.meta.set(sad, MetaValue::Int(32));
        }
        found
    }

    // True while a panda shakes its head.
    fn panda_sad(&self) -> bool {
        let sad = self.meta.get(panda::UNHAPPY_COUNTER.index);
        matches!(sad, Some(MetaValue::Int(n)) if *n > 0)
    }

    // A sad panda makes a sound and calms down.
    fn panda_sulk(&mut self, fx: &mut Vec<Effect>) {
        let at = panda::UNHAPPY_COUNTER.index;
        let Some(MetaValue::Int(left)) = self.meta.get(at).cloned() else {
            return;
        };
        if left <= 0 {
            return;
        }
        if matches!(left, 29 | 14) {
            self.play_sound("minecraft:entity.panda.cant_breed", 1.0, 1.0, fx);
        }
        self.meta.set(at, MetaValue::Int(left - 1));
    }

    pub(super) fn panda_sits(&self) -> bool {
        self.panda_flags() & PANDA_SITS != 0
    }

    pub(super) fn panda_set_sitting(&mut self, on: bool) {
        if self.panda_sits() == on || crate::body_hooks::sit(self, on) {
            return;
        }
        let flags = self.panda_flags() & !PANDA_SITS | if on { PANDA_SITS } else { 0 };
        self.meta
            .set(panda::DATA_ID_FLAGS.index, MetaValue::Byte(flags));
    }

    pub(super) fn panda_sit_down(&mut self) {
        if !self.in_water {
            let m = self.m();
            m.zza = 0.0;
            m.nav.stop();
            self.panda_set_sitting(true);
        }
    }

    pub(super) fn panda_lazy(&self) -> bool {
        matches!(
            self.meta.get(panda::MAIN_GENE_ID.index),
            Some(MetaValue::Byte(LAZY))
        )
    }

    // Ticks a panda has been eating.
    pub(super) fn panda_bites(&self) -> i32 {
        match self.meta.get(panda::EAT_COUNTER.index) {
            Some(MetaValue::Int(n)) => *n,
            _ => 0,
        }
    }

    pub(super) fn panda_set_bites(&mut self, n: i32) {
        self.meta.set(panda::EAT_COUNTER.index, MetaValue::Int(n));
    }

    /// One tick of a panda that may be eating.
    pub(super) fn panda_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.panda_stir(level, fx);
        self.panda_sulk(fx);
        let (sits, held) = (self.panda_sits(), self.equipment(MAINHAND));
        let mut bites = self.panda_bites();
        let hungry = sits && !held.is_empty() && !self.panda_scared(level);
        if bites == 0 && hungry && self.rng.next_int(80) == 1 {
            bites = 1;
        } else if bites > 0 && (held.is_empty() || !sits) {
            bites = 0;
        }
        if bites > 0 {
            if bites % 5 == 0 {
                let volume = 0.5 + 0.5 * self.rng.next_int(2) as f32;
                let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
                self.play_sound("minecraft:entity.panda.eat", volume, pitch, fx);
            }
            if bites > 80 && self.rng.next_int(20) == 1 {
                if bites > 100 && item_in_tag("panda_eats_from_ground", held.item) {
                    self.set_equipment(MAINHAND, ItemStack::empty());
                    self.game_event(crate::gameevent::GameEvent::Eat, fx);
                    self.panda_set_sitting(false);
                }
                bites = 0;
            } else {
                bites += 1;
            }
        }
        if bites != self.panda_bites() {
            self.panda_set_bites(bites);
        }
    }
}

// What stays of a stack after one of it was eaten.
fn leftover(mut s: ItemStack) -> ItemStack {
    let rest = item_info::remainder(&s);
    s.count -= 1;
    if s.count > 0 {
        s
    } else {
        rest.unwrap_or_else(ItemStack::empty)
    }
}

#[cfg(test)]
#[path = "loot_goals_tests.rs"]
mod tests;
