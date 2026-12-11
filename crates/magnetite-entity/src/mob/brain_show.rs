// Villagers turn to a close player and show trades for the held item like ShowTradesToPlayer.

use super::brain::{Track, VillagerBrain};
use super::equip::MAINHAND;
use crate::entity::{Entity, Level, player_type};
use crate::sight::level_draw_or;
use magnetite_protocol::types::ItemStack;

/// Slot of the show behaviour of the work activity.
pub(crate) const SHOW_WORK: usize = 0;
/// Slot of the show behaviour of the meet activity.
pub(crate) const SHOW_MEET: usize = 1;
/// Slot of the show behaviour of the idle activity.
pub(crate) const SHOW_IDLE: usize = 2;
/// Shortest run of the show behaviour.
const SHOW_MIN: i32 = 400;
/// Longest run of the show behaviour.
const SHOW_MAX: i32 = 1600;
/// Ticks the villager keeps looking without anything to show, like STARTING_LOOK_TIME.
const START_LOOK: i32 = 40;
/// Ticks the villager keeps looking while it shows trades, like MAX_LOOK_TIME.
const MAX_LOOK: i32 = 900;
/// Ticks each shown trade stays up.
const CYCLE: i32 = 40;
/// Drop chance of a hand item, like the vanilla default.
const HAND_DROP: f32 = 0.085;

/// A running ShowTradesToPlayer behaviour.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShowTrades {
    end: i64,
    player_item: Option<i32>,
    display: Vec<ItemStack>,
    cycle: i32,
    index: usize,
    look_time: i32,
}

impl<P> Entity<P> {
    /// Makes the closest player in sight within four blocks the interaction target.
    pub(super) fn set_look_and_interact(&mut self, b: &mut VillagerBrain) {
        if b.interaction.is_some() {
            return;
        }
        let player = player_type().id;
        let me = self.pos;
        if let Some(s) = b
            .near
            .iter()
            .find(|s| s.visible && s.kind == player && s.pos.distance_sqr(me) <= 16.0)
        {
            b.interaction = Some(s.id);
            b.look = Some(Track::Mob(s.id));
        }
    }

    // The interaction target when it is a live player close by, like checkExtraStartConditions.
    fn show_target(&self, b: &VillagerBrain, level: &impl Level) -> Option<i32> {
        let target = b.interaction?;
        let p = level.player(target)?;
        let close = p.pos.distance_sqr(self.pos) <= 17.0;
        (self.is_alive() && !b.baby && close).then_some(target)
    }

    /// Starts showing trades to the interaction target, like ShowTradesToPlayer tryStart.
    pub(super) fn start_show_trades(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        which: usize,
    ) {
        if b.shows[which].is_some() {
            return;
        }
        let Some(target) = self.show_target(b, level) else {
            return;
        };
        let span = SHOW_MIN
            + level_draw_or(level, &mut b.level_rng, |r| {
                r.next_int(SHOW_MAX + 1 - SHOW_MIN)
            });
        b.shows[which] = Some(ShowTrades {
            end: now + i64::from(span),
            look_time: START_LOOK,
            ..Default::default()
        });
        b.look = Some(Track::Mob(target));
    }

    /// Ticks or stops the running show behaviours, like ShowTradesToPlayer tickOrStop.
    pub(super) fn tick_show_trades(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        for which in 0..b.shows.len() {
            let Some(mut st) = b.shows[which].take() else {
                continue;
            };
            let target = self.show_target(b, level).filter(|_| st.look_time > 0);
            let Some(target) = target.filter(|_| now <= st.end) else {
                self.stop_show(b);
                continue;
            };
            b.look = Some(Track::Mob(target));
            self.find_shown(&mut st, level.main_hand(target).unwrap_or(0));
            if st.display.is_empty() {
                self.hold_shown(ItemStack::empty(), HAND_DROP);
                st.look_time = st.look_time.min(START_LOOK);
            } else if st.display.len() >= 2 {
                st.cycle += 1;
                if st.cycle >= CYCLE {
                    st.index += 1;
                    st.cycle = 0;
                    if st.index > st.display.len() - 1 {
                        st.index = 0;
                    }
                    self.hold_shown(st.display[st.index].clone(), 0.0);
                }
            }
            st.look_time -= 1;
            b.shows[which] = Some(st);
        }
    }

    /// Stops every running show behaviour, as a brain refresh does.
    pub(super) fn stop_show_trades(&mut self, b: &mut VillagerBrain) {
        for which in 0..b.shows.len() {
            if b.shows[which].take().is_some() {
                self.stop_show(b);
            }
        }
    }

    // Forgets the player and puts the item away, like ShowTradesToPlayer stop.
    fn stop_show(&mut self, b: &mut VillagerBrain) {
        b.interaction = None;
        self.hold_shown(ItemStack::empty(), HAND_DROP);
    }

    // Holds a shown item, which does not drop, like displayAsHeldItem and clearHeldItem.
    fn hold_shown(&mut self, stack: ItemStack, drop: f32) {
        let Some(m) = self.mob_mut() else {
            return;
        };
        m.x.equip.drop[MAINHAND] = drop;
        // Only a change goes out to the trackers.
        if m.x.equip.slots[MAINHAND] != stack {
            self.set_equipment(MAINHAND, stack);
        }
    }

    // Trades paid with the item in the player hand, picked again when it changes.
    fn find_shown(&mut self, st: &mut ShowTrades, held: i32) {
        if st.player_item == Some(held) {
            return;
        }
        st.player_item = Some(held);
        st.display.clear();
        if held == 0 {
            return;
        }
        if let Some(t) = self.mob().and_then(|m| m.x.trading.as_deref()) {
            st.display = t
                .offers
                .iter()
                .filter(|o| o.uses < o.max_uses)
                .filter(|o| {
                    o.cost_a.item == held || o.cost_b.as_ref().is_some_and(|c| c.item == held)
                })
                .map(|o| o.result.clone())
                .collect();
        }
        if let Some(first) = st.display.first().cloned() {
            st.look_time = MAX_LOOK;
            self.hold_shown(first, 0.0);
        }
    }
}
