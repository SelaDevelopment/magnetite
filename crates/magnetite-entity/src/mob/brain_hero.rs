// Villagers following their trading player, hero gifts, raid status and raid celebrations.

use super::brain::*;
use crate::entity::{Effect, Entity, Level, RaidFacts};
use crate::math::{Aabb, Vec3, mth};
use crate::sight::level_draw_or;
use magnetite_data::blocks::{Fluid, fluid, is_solid};
use magnetite_protocol::types::{
    ComponentPatch, ComponentValue, FireworkExplosion, Fireworks, ItemStack, TypedComponent,
};

/// Gift behaviour of the work activity.
pub(crate) const GIFT_WORK: usize = 0;
/// Gift behaviour of the meet activity.
pub(crate) const GIFT_MEET: usize = 1;
/// Gift behaviour of the idle activity.
pub(crate) const GIFT_IDLE: usize = 2;

// Ticks before the first gift, like GiveGiftToHero.
const FIRST_GIFT: i32 = 600;
// Shortest wait between gifts.
const MIN_GIFT_WAIT: i32 = 600;
// Spread of the wait between gifts, the longest wait is the two added.
const GIFT_SPREAD: i32 = 6000;
// Ticks a gift run lasts at most.
const GIFT_RUN: i64 = 100;
// Ticks the head turns before the throw.
const HEAD_TURN: i64 = 20;
// Ticks a celebration lasts at most.
const CELEBRATION: i64 = 600;
// Professions with their own gift table, the rest give the unemployed gift.
const GIFTS: [&str; 13] = [
    "armorer",
    "butcher",
    "cartographer",
    "cleric",
    "farmer",
    "fisherman",
    "fletcher",
    "leatherworker",
    "librarian",
    "mason",
    "shepherd",
    "toolsmith",
    "weaponsmith",
];
// Firework colors of the dye colors in vanilla order.
const FIREWORK_COLORS: [i32; 16] = [
    0xF0F0F0, 0xEB8844, 0xC354CD, 0x6689D3, 0xDECF2A, 0x41CD34, 0xD88198, 0x434343, 0xABABAB,
    0x287697, 0x7B2FBE, 0x253192, 0x51301A, 0x3B511A, 0xB3312C, 0x1E1B1B,
];
// Burst shape of a firework explosion.
const BURST: i32 = 4;

/// One GiveGiftToHero behaviour, the work, meet and idle activities each own one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gift {
    /// Ticks a hero must be seen before the next gift.
    pub next: i32,
    /// Start and end time while running.
    pub run: Option<(i64, i64)>,
    /// The gift of this run was thrown.
    pub given: bool,
}

impl Default for Gift {
    fn default() -> Self {
        Self {
            next: FIRST_GIFT,
            run: None,
            given: false,
        }
    }
}

/// A running CelebrateVillagersSurvivedRaid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Celebration {
    /// Time it times out.
    pub end: i64,
    /// Where it started, which finds the same raid again.
    pub at: [i32; 3],
}

/// Gift loot table of a villager, like GiveGiftToHero getLootTableToThrow.
pub(crate) fn gift_table(baby: bool, profession: &str) -> String {
    let p = profession.strip_prefix("minecraft:").unwrap_or(profession);
    let name = if baby {
        "baby"
    } else if GIFTS.contains(&p) {
        p
    } else {
        "unemployed"
    };
    format!("gameplay/hero_of_the_village/{name}_gift")
}

/// A firework rocket with one burst of a color, like CelebrateVillagersSurvivedRaid getFirework.
pub(crate) fn celebration_rocket(color: usize, flight: i32) -> ItemStack {
    let mut rocket = ItemStack::new(item_id("firework_rocket"), 1);
    if let Some(kind) = magnetite_data::registries::DATA_COMPONENT_TYPE.id("fireworks") {
        rocket.components = ComponentPatch {
            added: vec![TypedComponent {
                kind: kind as i32,
                value: ComponentValue::Fireworks(Fireworks {
                    flight_duration: flight,
                    explosions: vec![FireworkExplosion {
                        shape: BURST,
                        colors: vec![FIREWORK_COLORS[color.min(15)]],
                        fade_colors: Vec::new(),
                        has_trail: false,
                        has_twinkle: false,
                    }],
                }),
            }],
            removed: Vec::new(),
        };
    }
    rocket
}

impl<P> Entity<P> {
    // The nearest player in sight within the follow range, like PlayerSensor.
    pub(super) fn sense_players(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        let range = self.m().follow_range;
        let mut found = Vec::new();
        level.entities_near(
            &Aabb::new(self.pos, self.pos).inflate(range, range, range),
            &mut found,
        );
        let me = self.pos;
        found.retain(|n| {
            n.is_player
                && n.alive
                && n.pos.distance_sqr(me) < range * range
                && !level.spectator(n.id)
        });
        found.sort_by(|x, y| x.pos.distance_sqr(me).total_cmp(&y.pos.distance_sqr(me)));
        let eye = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let player_eye = crate::entity::player_type().eye_height as f64;
        let me_kind = self.kind.id;
        // The nearest player in plain sight, a sneaking or invisible one only up close.
        b.nearest_player = found
            .iter()
            .find(|n| {
                let seen = (range * level.visibility(n.id, me_kind)).max(2.0);
                n.pos.distance_sqr(me) <= seen * seen
                    && self
                        .clip(level, eye, n.pos + Vec3::new(0.0, player_eye, 0.0))
                        .is_none()
            })
            .map(|n| n.id);
    }

    // Walks after and looks at the trading player, like LookAndFollowTradingPlayerSink.
    pub(super) fn follow_trader(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        let hurt = self.mob().is_some_and(|m| m.hurt_time > 0);
        let calm = self.is_alive() && !self.in_water && !hurt;
        let me = self.pos;
        let follow = self
            .trading_player()
            .and_then(|p| level.player(p))
            .filter(|p| calm && p.pos.distance_sqr(me) <= 16.0);
        match follow {
            Some(p) => {
                b.set_walk(Track::Mob(p.id), SPEED, 2);
                b.look = Some(Track::Mob(p.id));
                b.trade_follow = true;
            }
            None if b.trade_follow => {
                b.trade_follow = false;
                b.walk = None;
                b.look = None;
            }
            None => {}
        }
    }

    // Raids nearby set the default activity, like SetRaidStatus.
    pub(super) fn set_raid_status(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        if level_draw_or(level, &mut b.level_rng, |r| r.next_int(20)) != 0 {
            return;
        }
        if let Some(r) = level.raid_at(self.my_block()) {
            let a = if r.started && !r.between_waves {
                Activity::Raid
            } else {
                Activity::PreRaid
            };
            b.default_activity = a;
            b.set_activity(a, self.dim);
        }
    }

    // The nearest visible player when it has the hero effect.
    fn hero(&self, b: &VillagerBrain, level: &impl Level) -> Option<i32> {
        b.nearest_player
            .filter(|&p| level.has_effect(p, "hero_of_the_village"))
    }

    // Starts walking to a hero to give a gift, like GiveGiftToHero tryStart.
    pub(super) fn start_gift(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        which: usize,
    ) {
        if b.gifts[which].run.is_some() || b.nearest_player.is_none() {
            return;
        }
        let Some(hero) = self.hero(b, level) else {
            return;
        };
        let g = &mut b.gifts[which];
        if g.next > 0 {
            // The wait counts down only while a hero is in sight.
            g.next -= 1;
            return;
        }
        let spare = level_draw_or(level, &mut b.level_rng, |r| r.next_int(1));
        let g = &mut b.gifts[which];
        g.run = Some((now, now + GIFT_RUN + i64::from(spare)));
        g.given = false;
        b.interaction = Some(hero);
        b.look = Some(Track::Mob(hero));
    }

    // Ticks the running gift behaviours, like GiveGiftToHero tick and stop.
    pub(super) fn tick_gifts(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        for which in 0..b.gifts.len() {
            let Some((start, end)) = b.gifts[which].run else {
                continue;
            };
            let hero = self.hero(b, level);
            let hero_pos = hero.and_then(|h| level.player(h)).map(|p| p.pos);
            let (Some(hero), Some(at), false, false) =
                (hero, hero_pos, now > end, b.gifts[which].given)
            else {
                let g = &mut b.gifts[which];
                g.run = None;
                g.next = MIN_GIFT_WAIT
                    + level_draw_or(level, &mut b.level_rng, |r| r.next_int(GIFT_SPREAD + 1));
                b.interaction = None;
                b.walk = None;
                b.look = None;
                continue;
            };
            b.look = Some(Track::Mob(hero));
            if dist_sqr(block_of(at), self.my_block()) < 25 {
                if now - start > HEAD_TURN {
                    self.throw_gift(b, level, at, fx);
                    b.gifts[which].given = true;
                }
            } else {
                b.walk_and_look(Track::Mob(hero), SPEED, 5);
            }
        }
    }

    // Throws the gift of its profession at a point, like GiveGiftToHero throwGift.
    fn throw_gift(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        to: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        let table = gift_table(b.baby, self.profession());
        let this = self.loot_entity();
        let ctx = crate::loot::LootContext {
            this: Some(&this),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        // The level rolls the gift, so the villager random stays untouched.
        let gifts = level_draw_or(level, &mut b.level_rng, |r| {
            crate::loot::roll_loot(&table, &ctx, r)
        });
        for stack in gifts {
            self.throw_item(stack, to, fx);
        }
    }

    // Throws a stack from the hand toward a point, like BehaviorUtils throwItem.
    pub(super) fn throw_item(&mut self, stack: ItemStack, to: Vec3, fx: &mut Vec<Effect>) {
        let from = Vec3::new(
            self.pos.x,
            self.pos.y + self.eye_height() - 0.30000001192092896,
            self.pos.z,
        );
        let vel = (to - self.pos).normalize() * 0.30000001192092896;
        let mut it =
            crate::item::new_item(0, from, stack, Some(vel), 10, crate::entity::entity_rng());
        if let Some(d) = it.item_mut() {
            d.thrower = Some(self.uuid);
        }
        self.drop_by(it, fx);
    }

    // Open sky and nothing that stops motion above the feet, like hasNoBlocksAbove.
    pub(super) fn no_blocks_above(&self, level: &impl Level, p: [i32; 3]) -> bool {
        if !level.sees_sky(p[0], p[1], p[2]) {
            return false;
        }
        let (min_y, max_y) = magnetite_data::dims::y_range(self.dim);
        let top = max_y + 1;
        let from = mth::floor(self.pos.y).max(min_y);
        (from..top).all(|y| {
            let s = level.block(p[0], y, p[2]);
            !is_solid(s) && fluid(s) == Fluid::None
        })
    }

    // Starts celebrating a won raid under the open sky, like CelebrateVillagersSurvivedRaid.
    pub(super) fn start_celebration(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        raid: Option<RaidFacts>,
    ) {
        let at = self.my_block();
        if b.celebrate.is_some()
            || !raid.is_some_and(|r| r.victory)
            || !self.no_blocks_above(level, at)
        {
            return;
        }
        let end = now
            + CELEBRATION
            + i64::from(level_draw_or(level, &mut b.level_rng, |r| r.next_int(1)));
        b.celebrate = Some(Celebration { end, at });
    }

    // Cheers and shoots fireworks until the raid stops, like CelebrateVillagersSurvivedRaid tick.
    pub(super) fn tick_celebration(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let Some(c) = b.celebrate else {
            return;
        };
        let stopped = level.raid_at(c.at).is_none_or(|r| r.stopped);
        if now > c.end || stopped {
            b.celebrate = None;
            b.update_schedule(level.day_time(), now, self.dim);
            return;
        }
        if self.rng.next_int(100) == 0 {
            let base = if b.baby { 1.5 } else { 1.0 };
            let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + base;
            self.play_sound("minecraft:entity.villager.celebrate", 1.0, pitch, fx);
        }
        if self.rng.next_int(200) == 0 && self.no_blocks_above(level, self.my_block()) {
            let color = self.rng.next_int(16) as usize;
            let flight = self.rng.next_int(3);
            let at = Vec3::new(self.pos.x, self.pos.y + self.eye_height(), self.pos.z);
            let rocket = crate::firework::new_firework(
                0,
                celebration_rocket(color, flight),
                at,
                Some(self.id),
                false,
                None,
                None,
                crate::entity::entity_rng(),
            );
            fx.push(Effect::Spawn(Box::new(rocket)));
        }
    }
}
