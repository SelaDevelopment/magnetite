// Piglins and the items they want, with admiring, bartering, eating and their inventory.

use super::equip::{MAINHAND, OFFHAND};
use super::sulfur::item_in_tag;
use super::zombie_targets::sees;
use crate::entity::{Effect, Entity, Level};
use crate::item_info::{self, item_name};
use crate::math::Vec3;
use magnetite_nbt::Tag;
use magnetite_protocol::Packet;
use magnetite_protocol::types::ItemStack;
use std::sync::Arc;

/// Ticks a piglin admires an item.
const ADMIRE: i32 = 119;
/// Ticks a piglin hit by a player cares for no gold.
const OFFENDED: i32 = 400;
/// Ticks until a piglin eats again.
const FULL: i32 = 200;
/// Ticks a piglin tries to reach an item, and stays away from items after that.
const PATIENCE: i32 = 200;
/// How far a piglin walks for an item.
const WALK: f64 = 9.0;
/// Ticks between two looks for items.
const LOOK_EVERY: u64 = 20;
/// Save key of the items a plugin added to the barter currency.
const BARTER_LIST: &str = "Bukkit.BarterList";
/// Save key of the items a plugin made piglins love.
const INTEREST_LIST: &str = "Bukkit.InterestList";

/// What a piglin remembers about items.
#[derive(Debug, Clone, Default)]
pub struct PiglinState {
    /// Ticks it still admires an item.
    pub admire: i32,
    // Ticks without interest in gold.
    offended: i32,
    // Ticks it does not walk to items.
    stays: i32,
    // Ticks it has tried to reach an item.
    tries: i32,
    // Ticks until it eats again.
    full: i32,
    // Where the nearest wanted item in sight is, with whether the piglin loves it.
    wanted: Option<(Vec3, bool)>,
    // Attacker of a hit it has not answered yet.
    struck: Option<i32>,
}

impl PiglinState {
    fn count_down(&mut self) {
        for t in [
            &mut self.admire,
            &mut self.offended,
            &mut self.stays,
            &mut self.full,
        ] {
            *t = (*t - 1).max(0);
        }
    }
}

impl<P> Entity<P> {
    fn piglin(&self) -> Option<&PiglinState> {
        self.mob()?.x.piglin.as_deref()
    }

    fn piglin_mut(&mut self) -> Option<&mut PiglinState> {
        self.mob_mut()?.x.piglin.as_deref_mut()
    }

    /// True while a piglin admires an item.
    pub fn admiring(&self) -> bool {
        self.piglin().is_some_and(|p| p.admire > 0)
    }

    // True when a plugin put the item in one of the saved item lists.
    fn listed(&self, key: &str, s: &ItemStack) -> bool {
        let Some(Tag::List(items)) = self.kept(key) else {
            return false;
        };
        let name = item_name(s.item);
        items.iter().any(|t| match t {
            Tag::String(n) => n.strip_prefix("minecraft:").unwrap_or(n) == name,
            _ => false,
        })
    }

    // True for items a piglin trades for.
    fn piglin_currency(&self, s: &ItemStack) -> bool {
        !s.is_empty() && (item_name(s.item) == "gold_ingot" || self.listed(BARTER_LIST, s))
    }

    /// True for items a piglin loves.
    pub(super) fn piglin_loves(&self, s: &ItemStack) -> bool {
        !s.is_empty()
            && (item_in_tag("piglin_loved", s.item)
                || self.listed(INTEREST_LIST, s)
                || self.listed(BARTER_LIST, s))
    }

    // True while the offhand has room for something it loves.
    fn free_for_gold(&self) -> bool {
        !self.piglin_loves(&self.equipment(OFFHAND))
    }

    /// True when a piglin would take an item from the floor.
    pub(super) fn piglin_wants(&self, s: &ItemStack) -> bool {
        let (Some(m), Some(p)) = (self.mob(), self.piglin()) else {
            return false;
        };
        let tag = |t: &str| item_in_tag(t, s.item);
        if self.is_young() && tag("ignored_by_piglin_babies")
            || tag("piglin_repellents")
            || p.offended > 0 && m.x.target.is_some()
        {
            return false;
        }
        if self.piglin_currency(s) {
            return self.free_for_gold();
        }
        let space = self.carries_more(s);
        if item_name(s.item) == "gold_nugget" {
            space
        } else if tag("piglin_food") {
            p.full == 0 && space
        } else if self.piglin_loves(s) {
            self.free_for_gold() && space
        } else {
            self.would_replace(s)
        }
    }

    /// A piglin does what it wants with an item it took.
    pub(super) fn piglin_takes(
        &mut self,
        item: ItemStack,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        self.m().nav.stop();
        let eats =
            item_in_tag("piglin_food", item.item) && self.piglin().is_some_and(|p| p.full == 0);
        if self.piglin_loves(&item) {
            self.admire_item(item, fx);
        } else if eats {
            if let Some(p) = self.piglin_mut() {
                p.full = FULL;
            }
        } else if !self.equip_if_possible(&item, fx) {
            self.stow(item, level, fx);
        }
    }

    /// True when a piglin takes an item a player holds out.
    pub fn takes_gold(&self, held: &ItemStack) -> bool {
        let willing = self
            .piglin()
            .is_some_and(|p| p.admire == 0 && p.offended == 0);
        willing && !self.is_young() && self.piglin_currency(held)
    }

    /// A piglin holds an item in its offhand and admires it.
    pub fn admire_item(&mut self, item: ItemStack, fx: &mut Vec<Effect>) {
        let old = self.equipment(OFFHAND);
        self.drop_here(old, fx);
        // Only the gold it trades away does not keep it in the world.
        if item_name(item.item) != "gold_ingot" {
            self.m().x.persistent = true;
        }
        self.hold(OFFHAND, item);
        self.m().nav.stop();
        self.start_admiring(fx);
    }

    fn start_admiring(&mut self, fx: &mut Vec<Effect>) {
        let Some(p) = self.piglin_mut() else {
            return;
        };
        p.tries = 0;
        let began = p.admire == 0;
        p.admire = ADMIRE;
        if began {
            let pitch = self.voice_pitch();
            self.play_sound("minecraft:entity.piglin.admiring_item", 1.0, pitch, fx);
        }
    }

    /// Remembers who hit a piglin until its next tick.
    pub(super) fn piglin_struck(&mut self, by: Option<i32>) {
        if let Some(p) = self.piglin_mut()
            && by.is_some()
        {
            p.struck = by;
        }
    }

    // A hit by anyone but a piglin ends the admiring without a trade.
    fn answer_hit(&mut self, by: i32, level: &impl Level, fx: &mut Vec<Effect>) {
        let player = level.player(by).is_some();
        let kin = level.kind_of(by) == Some(self.kind.id);
        if kin || !player && level.living(by).is_none() {
            return;
        }
        if !self.equipment(OFFHAND).is_empty() {
            self.let_go(false, level, fx);
        }
        if let Some(p) = self.piglin_mut() {
            p.admire = 0;
            if player {
                p.offended = OFFENDED;
            }
        }
    }

    /// One tick of what a piglin does about items, before its goals.
    pub(super) fn piglin_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(p) = self.piglin_mut() else {
            return;
        };
        p.count_down();
        if let Some(by) = p.struck.take() {
            self.answer_hit(by, level, fx);
        }
        if (level.tick() + self.id as u64).is_multiple_of(LOOK_EVERY) {
            let seen = self.wanted_item(level);
            if let Some(p) = self.piglin_mut() {
                p.wanted = seen;
            }
        }
        let held = self.equipment(OFFHAND);
        if !self.admiring() && !held.is_empty() && !blocks(&held) {
            self.let_go(true, level, fx);
        }
        let near = self
            .piglin()
            .and_then(|p| p.wanted)
            .filter(|(at, _)| at.distance_sqr(self.pos) < WALK * WALK);
        let Some(p) = self.piglin_mut() else {
            return;
        };
        if p.admire == 0 {
            if p.offended == 0 && p.stays == 0 && near.is_some_and(|(_, loved)| loved) {
                self.start_admiring(fx);
            }
            return;
        }
        if !held.is_empty() {
            return;
        }
        // It gives up on an item that is gone or takes too long to reach.
        if near.is_none() {
            p.admire = 0;
        } else if p.tries > PATIENCE {
            (p.admire, p.tries, p.stays) = (0, 0, PATIENCE);
        } else {
            p.tries += 1;
        }
    }

    // The nearest item in sight a piglin would take.
    fn wanted_item(&self, level: &impl Level) -> Option<(Vec3, bool)> {
        if !self.mob()?.x.equip.pickup || !level.mob_griefing() {
            return None;
        }
        let mut found = Vec::new();
        level.items_near(&self.bbox().inflate(32.0, 16.0, 32.0), &mut found);
        found.sort_by(|a, b| {
            let far = |p: Vec3| p.distance_sqr(self.pos);
            far(a.1).total_cmp(&far(b.1))
        });
        let eye = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        found.into_iter().find_map(|(id, pos, _)| {
            let stack = level.item_stack(id)?;
            let seen = pos.distance_sqr(self.pos) < 32.0 * 32.0
                && self.piglin_wants(&stack)
                && self
                    .clip(level, eye, pos + Vec3::new(0.0, 0.2, 0.0))
                    .is_none();
            seen.then(|| (pos, self.piglin_loves(&stack)))
        })
    }

    /// Where an admiring piglin with a free offhand walks.
    pub(super) fn admired_item(&self) -> Option<Vec3> {
        if !self.admiring() || !self.free_for_gold() {
            return None;
        }
        let (at, _) = self.piglin()?.wanted?;
        (at.distance_sqr(self.pos) < WALK * WALK).then_some(at)
    }

    // Empties the offhand. Adults trade gold, the rest is worn or stowed.
    fn let_go(&mut self, barter: bool, level: &impl Level, fx: &mut Vec<Effect>) {
        let held = self.equipment(OFFHAND);
        self.set_equipment(OFFHAND, ItemStack::empty());
        if !self.is_young() {
            if self.piglin_currency(&held) {
                if barter {
                    self.barter(&held, level, fx);
                }
            } else if !self.equip_if_possible(&held, fx) {
                self.stow(held, level, fx);
            }
            return;
        }
        if self.equip_if_possible(&held, fx) {
            return;
        }
        let main = self.equipment(MAINHAND);
        if self.piglin_loves(&main) {
            self.stow(main, level, fx);
        } else {
            self.throw_to_player(vec![main], level, fx);
        }
        self.hold(MAINHAND, held);
        self.m().x.persistent = true;
    }

    fn barter(&mut self, gold: &ItemStack, level: &impl Level, fx: &mut Vec<Effect>) {
        let this = self.loot_entity();
        let ctx = crate::loot::LootContext {
            this: Some(&this),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        let goods = crate::loot::roll_loot("gameplay/piglin_bartering", &ctx, &mut self.rng);
        if let Some(goods) = self.barter_outcome(gold, goods) {
            self.throw_to_player(goods, level, fx);
        }
    }

    // Puts an item in the inventory and throws what does not fit.
    fn stow(&mut self, item: ItemStack, level: &impl Level, fx: &mut Vec<Effect>) {
        let left = self.carry_more(item);
        self.throw_around(vec![left], level, fx);
    }

    // Throws items to the nearest player in sight, or anywhere without one.
    fn throw_to_player(&mut self, items: Vec<ItemStack>, level: &impl Level, fx: &mut Vec<Effect>) {
        let range = self.m().follow_range;
        let player = level
            .nearest_player(self.pos, range)
            .filter(|p| sees(self, level, p));
        match player {
            Some(p) => self.throw_all(items, p.pos, fx),
            None => self.throw_around(items, level, fx),
        }
    }

    fn throw_around(&mut self, items: Vec<ItemStack>, level: &impl Level, fx: &mut Vec<Effect>) {
        let to = super::nav::random_pos(self, level, 4, 2, true).unwrap_or(self.pos);
        self.throw_all(items, to, fx);
    }

    fn throw_all(&mut self, items: Vec<ItemStack>, to: Vec3, fx: &mut Vec<Effect>) {
        if items.is_empty() {
            return;
        }
        let swing = item_info::swing_packet(self.id, 1, &ItemStack::empty(), false);
        fx.push(Effect::Tracking {
            id: self.id,
            packet: Arc::new(swing.to_bytes()),
        });
        for item in items.into_iter().filter(|i| !i.is_empty()) {
            self.throw_item(item, to + Vec3::new(0.0, 1.0, 0.0), fx);
        }
    }

    /// What a piglin about to zombify drops, the item it admires and its inventory.
    pub fn piglin_gives_up(&mut self) -> Vec<ItemStack> {
        let mut out = Vec::new();
        if self.admiring() {
            out.push(self.equipment(OFFHAND));
            self.set_equipment(OFFHAND, ItemStack::empty());
        }
        self.drop_carried(&mut out);
        out.retain(|s| !s.is_empty());
        out
    }
}

// True for shields, which a piglin keeps in its offhand.
fn blocks(s: &ItemStack) -> bool {
    let n = "blocks_attacks";
    item_info::patched(s, n).is_some() || item_info::default_component(s, n).is_some()
}

#[cfg(test)]
#[path = "piglin_tests.rs"]
mod tests;
