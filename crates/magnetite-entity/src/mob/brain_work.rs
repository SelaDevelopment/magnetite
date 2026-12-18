// Villager activities, work at the workstation, farming, trading gossip, breeding and hiding.

use super::brain::*;
use super::brain_acts::Pick;
use super::brain_hero::{GIFT_IDLE, GIFT_MEET, GIFT_WORK};
use super::brain_show::{SHOW_IDLE, SHOW_MEET, SHOW_WORK};
use super::nav;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::entity_events::{Who, change_block};
use crate::math::Vec3;
use crate::sight::level_draw_or;
use magnetite_protocol::types::ItemStack;

const BLOCKS: i32 = 4;

impl<P> Entity<P> {
    pub(super) fn work(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let _ = self.walk_to_memory(b, level, now, JOB_SITE, (SPEED, 9, 100, 1200), fx);
        self.start_gift(b, level, now, GIFT_WORK);
        self.look_around(b, now, false);
        let farmer = self.profession() == "farmer";
        let list = [
            (Pick::WorkAtPoi, 7),
            (Pick::StrollAround, 2),
            (Pick::StrollTo, 5),
            (Pick::StrollList, 5),
            (Pick::Harvest, if farmer { 2 } else { 5 }),
            (Pick::Bonemeal, if farmer { 4 } else { 7 }),
        ];
        self.run_one(b, level, now, &list, (0, 0), fx);
        self.start_show_trades(b, level, now, SHOW_WORK);
        self.set_look_and_interact(b);
        b.update_schedule(level.day_time(), now, self.dim);
    }

    pub(super) fn play(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        self.look_around(b, now, true);
        self.play_tag(b, level);
        if b.babies.is_empty() {
            let list = [
                (Pick::MeetVillager, 2),
                (Pick::MeetCat, 1),
                (Pick::Stroll, 1),
                (Pick::WalkToLook, 1),
                (Pick::JumpOnBed, 2),
                (Pick::Nothing, 2),
            ];
            self.run_one(b, level, now, &list, (20, 40), fx);
        }
        b.update_schedule(level.day_time(), now, self.dim);
    }

    pub(super) fn rest(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let _ = self.walk_to_memory(b, level, now, HOME, (SPEED, 1, 150, 1200), fx);
        self.validate_poi(b, level, HOME, |n| n == "minecraft:home", fx);
        self.start_sleep(b, level, now, fx);
        if b.pois[HOME as usize].is_none() {
            let list = [
                (Pick::ClosestHome, 1),
                (Pick::Brownian, 4),
                (Pick::ClosestVillage, 2),
                (Pick::Nothing, 2),
            ];
            self.run_one(b, level, now, &list, (20, 40), fx);
        }
        self.look_around(b, now, false);
        b.update_schedule(level.day_time(), now, self.dim);
    }

    pub(super) fn meet(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let first = self.rng.next_bool();
        for i in 0..2 {
            let done = if (i == 0) == first {
                self.stroll_around(b, level, now, MEETING_POINT, 40, 3)
            } else {
                self.socialize(b, level)
            };
            if done {
                break;
            }
        }
        let _ = self.walk_to_memory(b, level, now, MEETING_POINT, (SPEED, 6, 100, 200), fx);
        self.start_gift(b, level, now, GIFT_MEET);
        self.validate_poi(b, level, MEETING_POINT, |n| n == "minecraft:meeting", fx);
        self.start_trade(b, level, now, fx);
        self.look_around(b, now, true);
        self.start_show_trades(b, level, now, SHOW_MEET);
        self.set_look_and_interact(b);
        b.update_schedule(level.day_time(), now, self.dim);
    }

    pub(super) fn idle(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let list = [
            (Pick::MeetVillager, 2),
            (Pick::Breed, 1),
            (Pick::MeetCat, 1),
            (Pick::Stroll, 1),
            (Pick::WalkToLook, 1),
            (Pick::JumpOnBed, 1),
            (Pick::Nothing, 1),
        ];
        self.run_one(b, level, now, &list, (30, 60), fx);
        self.start_gift(b, level, now, GIFT_IDLE);
        self.set_look_and_interact(b);
        self.start_show_trades(b, level, now, SHOW_IDLE);
        self.start_trade(b, level, now, fx);
        self.start_love(b, level, now, fx);
        self.look_around(b, now, true);
        b.update_schedule(level.day_time(), now, self.dim);
    }

    pub(super) fn panic(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let near_attacker = b
            .hurt_by
            .and_then(|a| level.living(a))
            .is_some_and(|p| p.pos.distance_sqr(self.pos) <= 36.0);
        if !b.hurt && b.hostile.is_none() && !near_attacker {
            b.hurt = false;
            b.hurt_by = None;
            b.update_schedule(level.day_time(), now, self.dim);
        }
        let from = [
            b.hostile.map(|h| h.1),
            b.hurt_by.and_then(|a| level.living(a)).map(|p| p.pos),
        ];
        for avoid in from.into_iter().flatten() {
            if b.walk.is_some() || avoid.distance_sqr(self.pos) >= 36.0 {
                continue;
            }
            for _ in 0..10 {
                if let Some(p) = self.pos_away(level, 16, 7, avoid) {
                    b.set_walk(Track::Point(p), SPEED * 1.5, 0);
                    break;
                }
            }
        }
        self.village_stroll(b, level, SPEED * 1.5, 2, 2);
        self.look_around(b, now, false);
    }

    pub(super) fn pre_raid(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        if let Some(bell) = b.poi(MEETING_POINT, self.dim)
            && level_draw_or(level, &mut b.level_rng, |r| r.next_float()) > 0.95
            && dist_sqr(bell, self.my_pos()) < 9
            && magnetite_data::blocks::block_of_state(level.block(bell[0], bell[1], bell[2]))
                .is_some_and(|k| k.name == "minecraft:bell")
        {
            fx.push(Effect::Game(GameOp::RingBell {
                pos: bell,
                by: self.id,
            }));
        }
        let r = &mut b.level_rng;
        let order = if r.next_float().powf(1.0 / 6.0) > r.next_float().powf(0.5) {
            [0, 1]
        } else {
            [1, 0]
        };
        for i in order {
            let done = if i == 0 {
                self.walk_to_memory(b, level, now, MEETING_POINT, (SPEED * 1.5, 2, 150, 200), fx)
            } else {
                self.village_stroll(b, level, SPEED * 1.5, 10, 7)
            };
            if done {
                break;
            }
        }
        self.look_around(b, now, false);
        self.reset_raid(b, level, now);
    }

    pub(super) fn raid(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let raid = level.raid_at(self.my_pos());
        if raid.is_some_and(|r| r.victory) {
            // The gate shuffles with a random of its own.
            let r = &mut b.level_rng;
            let order = if r.next_float().powf(0.2) > r.next_float().powf(0.5) {
                [0, 1]
            } else {
                [1, 0]
            };
            for i in order {
                let done = if i == 0 {
                    self.sky_spot(b, level)
                } else {
                    self.village_stroll(b, level, SPEED * 1.1, 10, 7)
                };
                if done {
                    break;
                }
            }
        }
        self.start_celebration(b, level, now, raid);
        if raid.is_some_and(|r| r.active && !r.victory && !r.loss) {
            self.locate_hiding(b, level, 24, SPEED * 1.4, 1);
        }
        self.look_around(b, now, false);
        self.reset_raid(b, level, now);
    }

    pub(super) fn hide(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        if let (Some(hiding), Some(bell)) = (b.hiding, b.heard_bell) {
            let timed_out = bell + 300 <= now;
            if b.hidden_ticks <= 300 && !timed_out {
                if dist_sqr(hiding, self.my_pos()) < 9 {
                    b.hidden_ticks += 1;
                }
            } else {
                b.heard_bell = None;
                b.hiding = None;
                b.update_schedule(level.day_time(), now, self.dim);
                b.hidden_ticks = 0;
            }
        }
        self.locate_hiding(b, level, 32, SPEED * 1.25, 2);
        self.look_around(b, now, false);
    }

    pub(super) fn my_pos(&self) -> [i32; 3] {
        block_of(self.pos)
    }

    // Goes back to the schedule once the raid is gone.
    pub(super) fn reset_raid(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        if level_draw_or(level, &mut b.level_rng, |r| r.next_int(20)) != 0 {
            return;
        }
        let raid = level.raid_at(self.my_pos());
        if raid.is_none_or(|r| r.stopped || r.loss) {
            b.default_activity = Activity::Idle;
            b.update_schedule(level.day_time(), now, self.dim);
        }
    }

    // Walks to a spot under the open sky.
    pub(super) fn sky_spot(&mut self, b: &mut VillagerBrain, level: &impl Level) -> bool {
        let me = self.my_pos();
        if b.walk.is_some() || level.sees_sky(me[0], me[1], me[2]) {
            return false;
        }
        for _ in 0..10 {
            let p = [
                me[0] + self.rng.next_int(20) - 10,
                me[1] + self.rng.next_int(6) - 3,
                me[2] + self.rng.next_int(20) - 10,
            ];
            if self.no_blocks_above(level, p) {
                b.set_walk(Track::Point(bottom_center(p)), SPEED, 0);
                break;
            }
        }
        true
    }

    // Picks a bed to hide at and walks there.
    pub(super) fn locate_hiding(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        radius: i32,
        speed: f32,
        close: i32,
    ) {
        if b.walk.is_some() {
            return;
        }
        let me = self.my_pos();
        let mut hits = Vec::new();
        level.pois_near(me, close + 1, &mut hits);
        let mut found = hits
            .iter()
            .find(|h| {
                h.kind.name == "minecraft:home" && near_center(h.pos, self.pos, f64::from(close))
            })
            .map(|h| h.pos);
        if found.is_none() {
            hits.clear();
            level.pois_near(me, radius, &mut hits);
            hits.retain(|h| h.kind.name == "minecraft:home");
            if !hits.is_empty() {
                found = Some(hits[self.rng.next_int(hits.len() as i32) as usize].pos);
            }
        }
        let Some(pos) = found.or_else(|| b.poi(HOME, self.dim)) else {
            return;
        };
        b.look = None;
        b.breed = None;
        b.interaction = None;
        b.hiding = Some(pos);
        if !near_center(pos, self.pos, f64::from(close)) {
            b.set_walk(Track::Block(pos), speed, close);
        }
    }

    // Starts talking with a villager near the bell.
    pub(super) fn socialize(&mut self, b: &mut VillagerBrain, _level: &impl Level) -> bool {
        let Some(bell) = b.poi(MEETING_POINT, self.dim) else {
            return false;
        };
        if b.interaction.is_some()
            || self.rng.next_int(100) != 0
            || !near_center(bell, self.pos, 4.0)
        {
            return false;
        }
        let v = kinds().villager;
        if !b.near.iter().any(|s| s.visible && s.kind == v) {
            return false;
        }
        let me = self.pos;
        if let Some(s) = b
            .near
            .iter()
            .find(|s| s.visible && s.kind == v && s.pos.distance_sqr(me) <= 32.0)
        {
            b.interaction = Some(s.id);
            b.look = Some(Track::Mob(s.id));
            b.set_walk(Track::Mob(s.id), 0.3, 1);
        }
        true
    }

    // Babies chase each other.
    pub(super) fn play_tag(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        if b.babies.is_empty() || b.walk.is_some() || self.rng.next_int(10) != 0 {
            return;
        }
        let me = self.id;
        let friends: Vec<(i32, Option<i32>)> = b
            .babies
            .iter()
            .filter(|&&id| id != me)
            .map(|&id| (id, level.villager(id).and_then(|f| f.interaction)))
            .collect();
        if friends.iter().any(|(_, t)| *t == Some(me)) {
            for _ in 0..10 {
                if let Some(p) = self.land_pos(level, 20, 8) {
                    let mut villages = Vec::new();
                    let s = block_of(p);
                    let s = [s[0] >> 4, s[1] >> 4, s[2] >> 4];
                    level.village_sections(s, 1, &mut villages);
                    if !villages.is_empty() {
                        b.set_walk(Track::Point(p), 0.6, 0);
                        break;
                    }
                }
            }
            return;
        }
        let mut counts: Vec<(i32, i32)> = Vec::new();
        for (_, t) in &friends {
            if let Some(t) = t {
                match counts.iter_mut().find(|(k, _)| k == t) {
                    Some(c) => c.1 += 1,
                    None => counts.push((*t, 1)),
                }
            }
        }
        counts.sort_by_key(|c| c.1);
        let chased = counts.iter().find(|c| c.1 > 0 && c.1 <= 5).map(|c| c.0);
        let Some(kid) = chased.or(friends.first().map(|f| f.0)) else {
            return;
        };
        b.interaction = Some(kid);
        b.look = Some(Track::Mob(kid));
        b.set_walk(Track::Mob(kid), 0.6, 1);
    }

    // Starts work at the workstation.
    pub(super) fn start_work(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Some(job) = b.pois[JOB_SITE as usize] else {
            return false;
        };
        if now - b.work_last_check < 300 || self.rng.next_int(2) != 0 {
            return false;
        }
        b.work_last_check = now;
        if job.dim != self.dim || !near_center(job.pos, self.pos, 1.73) {
            return false;
        }
        b.last_worked = Some(now);
        b.look = Some(Track::Block(job.pos));
        let prof = self.profession().to_owned();
        if !matches!(prof.as_str(), "none" | "nitwit") {
            let pitch = self.voice_pitch();
            self.play_sound(
                &format!("minecraft:entity.villager.work_{prof}"),
                1.0,
                pitch,
                fx,
            );
        }
        if prof == "farmer" {
            let state = level.block(job.pos[0], job.pos[1], job.pos[2]);
            if magnetite_data::blocks::block_of_state(state)
                .is_some_and(|k| k.name == "minecraft:composter")
            {
                self.make_bread(b, fx);
                self.compost(b, job.pos, state, fx);
            }
        }
        if self.should_restock(b, level, now) {
            self.restock(b, now);
        }
        b.child = Some((Child::WorkAtPoi, now + 60));
        true
    }

    // Bakes wheat into bread.
    pub(super) fn make_bread(&mut self, b: &mut VillagerBrain, fx: &mut Vec<Effect>) {
        let (bread, wheat) = (item_id("bread"), item_id("wheat"));
        if b.count(bread) > 36 {
            return;
        }
        let make = (b.count(wheat) / 3).min(3);
        if make == 0 {
            return;
        }
        b.remove_item(wheat, make * 3);
        let left = b.add_item(ItemStack::new(bread, make));
        if !left.is_empty() {
            let at = self.pos + Vec3::new(0.0, 0.5, 0.0);
            let it = crate::item::new_item(0, at, left, None, 10, crate::entity::entity_rng());
            self.drop_by(it, fx);
        }
    }

    // Feeds spare seeds to the composter.
    pub(super) fn compost(
        &mut self,
        b: &mut VillagerBrain,
        pos: [i32; 3],
        state: u32,
        fx: &mut Vec<Effect>,
    ) {
        let level_of = |s: u32| -> i32 {
            crate::ext::prop(s, "level")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        };
        let with_level = |s: u32, l: i32| -> u32 {
            magnetite_data::blocks::block_of_state(s)
                .and_then(|k| k.state_with(&[("level", &l.to_string())]))
                .unwrap_or(s)
        };
        let original = state;
        let mut start = state;
        let emptied = with_level(state, 0);
        if level_of(state) == 8 && !change_block(Who::of(self), pos, emptied) {
            let off = Vec3::new(
                (self.rng.next_float() as f64 - 0.5) * 0.7,
                0.0,
                (self.rng.next_float() as f64 - 0.5) * 0.7,
            );
            let at = Vec3::new(
                pos[0] as f64 + 0.5,
                pos[1] as f64 + 1.01,
                pos[2] as f64 + 0.5,
            ) + off;
            let meal = ItemStack::new(item_id("bone_meal"), 1);
            let it = crate::item::new_item(
                0,
                at,
                meal,
                Some(Vec3::ZERO),
                10,
                crate::entity::entity_rng(),
            );
            fx.push(Effect::Spawn(Box::new(it)));
            let seed = self.rng.next_long();
            if let Some(packet) = crate::sound::sound_packet(
                "minecraft:block.composter.empty",
                BLOCKS,
                center(pos),
                1.0,
                1.0,
                seed,
            ) {
                fx.push(Effect::Sound {
                    pos: center(pos),
                    packet,
                });
            }
            start = emptied;
        }
        let compostable = [item_id("wheat_seeds"), item_id("beetroot_seeds")];
        let mut seen = [0; 2];
        let mut budget = 20;
        let mut cur = start;
        'slots: for i in (0..b.inventory.len()).rev() {
            if budget <= 0 {
                break;
            }
            let s = b.inventory[i].clone();
            let Some(k) = compostable
                .iter()
                .position(|&c| c == s.item && !s.is_empty())
            else {
                continue;
            };
            seen[k] += s.count;
            let use_n = (seen[k] - 10).min(budget).min(s.count);
            if use_n <= 0 {
                continue;
            }
            budget -= use_n;
            for _ in 0..use_n {
                let l = level_of(cur);
                if l >= 7 {
                    break 'slots;
                }
                let add = l == 0 || self.rng.next_double() < 0.3;
                let mut one = b.inventory[i].clone();
                one.count = 1;
                let asked = crate::entity_hooks::compost(pos, &one, i32::from(add), Some(self.id));
                let next = asked.map(|n| {
                    if n > 0 {
                        with_level(cur, (l + n).min(7))
                    } else {
                        cur
                    }
                });
                let Some(next) = next.filter(|&s| s == cur || !change_block(Who::of(self), pos, s))
                else {
                    continue;
                };
                b.inventory[i].count -= 1;
                if b.inventory[i].count <= 0 {
                    b.inventory[i] = ItemStack::empty();
                }
                cur = next;
                if level_of(cur) == 7 {
                    break 'slots;
                }
            }
        }
        if cur != original {
            fx.push(Effect::Game(GameOp::SetBlock {
                pos,
                from: original,
                to: cur,
            }));
        }
        fx.push(Effect::Game(GameOp::LevelEvent {
            event: 1500,
            pos,
            data: i32::from(cur != start),
        }));
    }

    // Day and half day restock rules.
    pub(super) fn should_restock(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
    ) -> bool {
        let day = level.day_time().div_euclid(24000);
        let mut new_day = now > b.last_restock + 12000;
        new_day |= b.last_restock_day > 0 && day > b.last_restock_day;
        b.last_restock_day = day;
        if new_day {
            let missed = (2 - b.restocks_today).max(0);
            self.make_offers();
            if missed > 0 {
                self.replenish_offers();
            }
            for _ in 0..missed {
                self.update_demand();
            }
            b.last_restock = now;
            b.restocks_today = 0;
            self.offers_changed();
        }
        let allowed = b.restocks_today == 0 || b.restocks_today < 2 && now > b.last_restock + 2400;
        if !allowed {
            return false;
        }
        self.make_offers();
        let t = self.mob().and_then(|m| m.x.trading.as_deref());
        t.is_some_and(|t| t.offers.iter().any(|o| o.uses > 0))
    }

    /// Moves the demand of every offer by how often it was used.
    pub fn update_demand(&mut self) {
        self.make_offers();
        if let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
            for o in &mut t.offers {
                o.demand += o.uses - (o.max_uses - o.uses);
            }
        }
    }

    // Refills the offers.
    pub(super) fn restock(&mut self, b: &mut VillagerBrain, now: i64) {
        self.update_demand();
        self.replenish_offers();
        b.last_restock = now;
        b.restocks_today += 1;
        self.offers_changed();
    }

    // Resets the uses of every offer a replenish event allows.
    fn replenish_offers(&mut self) {
        let listening = crate::life_events::listening_trade();
        let me = crate::entity_events::Who::of(self);
        let Some(t) = self.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) else {
            return;
        };
        for o in &mut t.offers {
            if listening {
                match crate::life_events::replenish_trade(me, o) {
                    Some(n) => *o = n,
                    None => continue,
                }
            }
            o.uses = 0;
            o.out_of_stock = false;
        }
    }

    // Picks grown crops or empty farmland around the farmer.
    pub(super) fn start_harvest(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
    ) -> bool {
        if b.walk.is_some() || b.look.is_some() || b.secondary.is_empty() || !level.mob_griefing() {
            return false;
        }
        if self.profession() != "farmer" {
            return false;
        }
        let me = self.my_pos();
        let mut spots = Vec::new();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let p = [me[0] + x, me[1] + y, me[2] + z];
                    if farm_spot(level, p) {
                        spots.push(p);
                    }
                }
            }
        }
        if spots.is_empty() {
            return false;
        }
        let target = spots[self.rng.next_int(spots.len() as i32) as usize];
        if now > b.harvest_next {
            b.walk_and_look(Track::Block(target), SPEED, 1);
        }
        b.child = Some((
            Child::Harvest {
                target: Some(target),
                spots,
                worked: 0,
            },
            now + 60,
        ));
        true
    }

    pub(super) fn tick_harvest(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        child: &mut Child,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Child::Harvest {
            target,
            spots,
            worked,
        } = child
        else {
            return false;
        };
        if *worked >= 200 {
            return false;
        }
        if target.is_some_and(|t| !near_center(t, self.pos, 1.0)) {
            return true;
        }
        if let Some(t) = *target
            && now > b.harvest_next
        {
            let state = level.block(t[0], t[1], t[2]);
            let below = level.block(t[0], t[1] - 1, t[2]);
            let crop = crop_age(state);
            if crop.is_some_and(|(age, max, _)| age >= max)
                && !crate::entity_events::change_block(
                    crate::entity_events::Who::of(self),
                    t,
                    magnetite_data::blocks::default_state("minecraft:air").unwrap_or(0),
                )
            {
                fx.push(Effect::Game(GameOp::Harvest {
                    pos: t,
                    by: self.id,
                }));
            }
            if magnetite_data::blocks::is_air_state(state) && is_farmland(below) {
                self.plant(b, t, state, fx);
            }
            if crop.is_some_and(|(age, max, _)| age < max) {
                spots.retain(|p| *p != t);
                *target = if spots.is_empty() {
                    None
                } else {
                    Some(spots[self.rng.next_int(spots.len() as i32) as usize])
                };
                if let Some(n) = *target {
                    b.harvest_next = now + 20;
                    b.walk_and_look(Track::Block(n), SPEED, 1);
                }
            }
        }
        *worked += 1;
        true
    }

    // Plants the first seed it carries.
    pub(super) fn plant(
        &mut self,
        b: &mut VillagerBrain,
        at: [i32; 3],
        air: u32,
        fx: &mut Vec<Effect>,
    ) {
        for i in 0..b.inventory.len() {
            let s = &b.inventory[i];
            if s.is_empty() || !is_seed(s.item) {
                continue;
            }
            let Some(block) = crop_of_seed(crate::item_info::item_name(s.item)) else {
                continue;
            };
            let Some(state) = magnetite_data::blocks::default_state(block) else {
                continue;
            };
            // A seed plugins forbid stays in the inventory and the next one gets its turn.
            if crate::entity_events::change_block(crate::entity_events::Who::of(self), at, state) {
                continue;
            }
            fx.push(Effect::Game(GameOp::SetBlock {
                pos: at,
                from: air,
                to: state,
            }));
            let seed = self.rng.next_long();
            if let Some(packet) = crate::sound::sound_packet(
                "minecraft:item.crop.plant",
                BLOCKS,
                bottom_center(at),
                1.0,
                1.0,
                seed,
            ) {
                fx.push(Effect::Sound {
                    pos: bottom_center(at),
                    packet,
                });
            }
            self.game_event_at(
                crate::gameevent::GameEvent::BlockPlace,
                crate::gameevent::center(at),
                None,
                fx,
            );
            b.inventory[i].count -= 1;
            if b.inventory[i].count <= 0 {
                b.inventory[i] = ItemStack::empty();
            }
            return;
        }
    }

    // Starts fertilizing a crop.
    pub(super) fn start_bonemeal(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
    ) -> bool {
        if b.walk.is_some() || b.look.is_some() || !self.age.is_multiple_of(10) {
            return false;
        }
        if b.bonemeal_last != 0 && b.bonemeal_last + 160 > self.age {
            return false;
        }
        if b.count(item_id("bone_meal")) <= 0 {
            return false;
        }
        let Some(target) = self.pick_crop(level) else {
            return false;
        };
        b.walk_and_look(Track::Block(target), SPEED, 1);
        b.child = Some((
            Child::Bonemeal {
                target: Some(target),
                next: now,
                worked: 0,
            },
            now + 60,
        ));
        true
    }

    pub(super) fn pick_crop(&mut self, level: &impl Level) -> Option<[i32; 3]> {
        let me = self.my_pos();
        let mut result = None;
        let mut count = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let p = [me[0] + x, me[1] + y, me[2] + z];
                    if crop_age(level.block(p[0], p[1], p[2])).is_some_and(|(a, m, _)| a < m) {
                        count += 1;
                        if self.rng.next_int(count) == 0 {
                            result = Some(p);
                        }
                    }
                }
            }
        }
        result
    }

    pub(super) fn tick_bonemeal(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        child: &mut Child,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Child::Bonemeal {
            target,
            next,
            worked,
        } = child
        else {
            return false;
        };
        let Some(t) = *target else {
            return false;
        };
        if *worked >= 80 {
            return false;
        }
        if now < *next || !near_center(t, self.pos, 1.0) {
            return true;
        }
        let meal = item_id("bone_meal");
        let state = level.block(t[0], t[1], t[2]);
        if b.count(meal) > 0
            && let Some((age, max, name)) = crop_age(state)
            && age < max
        {
            let grow = match name {
                "beetroots" => self.rng.int_between(2, 5) / 3,
                "torchflower_crop" => 1,
                _ => self.rng.int_between(2, 5),
            };
            let new_age = (age + grow).min(max);
            if let Some(to) = magnetite_data::blocks::block_of_state(state)
                .and_then(|k| k.state_with(&[("age", &new_age.to_string())]))
            {
                fx.push(Effect::Game(GameOp::SetBlock {
                    pos: t,
                    from: state,
                    to,
                }));
            }
            b.remove_item(meal, 1);
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: 1505,
                pos: t,
                data: 15,
            }));
            *target = self.pick_crop(level);
            if let Some(n) = *target {
                b.walk_and_look(Track::Block(n), SPEED, 1);
            }
            *next = now + 40;
        }
        *worked += 1;
        true
    }

    // A baby walks to a bed to bounce on it.
    pub(super) fn start_jump(&mut self, b: &mut VillagerBrain, _level: &impl Level) -> bool {
        let Some(bed) = b.nearest_bed else {
            return false;
        };
        if b.walk.is_some() || !b.baby {
            return false;
        }
        let jumps = 3 + self.rng.next_int(4);
        b.set_walk(Track::Block(bed), SPEED, 0);
        b.child = Some((
            Child::JumpOnBed {
                bed,
                reach_left: 100,
                jumps,
                cooldown: 0,
            },
            i64::MAX,
        ));
        true
    }

    pub(super) fn tick_jump(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        bed: [i32; 3],
        reach_left: &mut i32,
        jumps: &mut i32,
        cooldown: &mut i32,
    ) -> bool {
        let jumpable = |p: [i32; 3]| {
            super::control::in_block_tag(
                level.block(p[0], p[1], p[2]),
                "minecraft:villager_babies_can_jump_on_bed",
            )
        };
        let me = self.my_pos();
        let on_or_over = jumpable(me) || jumpable([me[0], me[1] - 1, me[2]]);
        if !b.baby || !jumpable(bed) || !on_or_over && *reach_left <= 0 || on_or_over && *jumps <= 0
        {
            return false;
        }
        if !on_or_over {
            *reach_left -= 1;
        } else if *cooldown > 0 {
            *cooldown -= 1;
        } else if jumpable(me) {
            self.m().jump_requested = true;
            *jumps -= 1;
            *cooldown = 5;
        }
        true
    }

    // Walks toward the nearest bed it can reach.
    pub(super) fn closest_home(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
    ) -> bool {
        if b.walk.is_some() || b.pois[HOME as usize].is_some() || now - b.home_search.0 < 20 {
            return false;
        }
        let me = self.my_pos();
        let mut hits = Vec::new();
        level.pois_near(me, 48, &mut hits);
        hits.retain(|h| h.kind.name == "minecraft:home");
        hits.sort_by_key(|h| dist_sqr(h.pos, me));
        let Some(closest) = hits.first() else {
            return false;
        };
        if dist_sqr(closest.pos, me) <= 4 {
            return false;
        }
        let last = now + i64::from(self.rng.next_int(20));
        b.home_search.0 = last;
        let mut tried = 0;
        let mut targets = Vec::new();
        for h in &hits {
            if b.home_search.1.iter().any(|(p, _)| *p == h.pos) {
                continue;
            }
            tried += 1;
            if tried >= 5 {
                break;
            }
            b.home_search.1.push((h.pos, last + 40));
            targets.push(h.pos);
        }
        if targets.is_empty() {
            return true;
        }
        let hit = nav::plan_any(self, level, &targets, 1).and_then(|(_, hit)| hit);
        match hit {
            Some(i) => b.set_walk(Track::Block(targets[i]), SPEED, 1),
            None if tried < 5 => b.home_search.1.retain(|(_, t)| *t >= last),
            None => {}
        }
        true
    }

    // Shuffles about under a roof.
    pub(super) fn brownian(&mut self, b: &mut VillagerBrain, level: &impl Level) -> bool {
        let me = self.my_pos();
        if b.walk.is_some() || level.sees_sky(me[0], me[1], me[2]) {
            return false;
        }
        let mut spots = Vec::new();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    spots.push([me[0] + x, me[1] + y, me[2] + z]);
                }
            }
        }
        for i in (1..spots.len()).rev() {
            let j = self.rng.next_int(i as i32 + 1) as usize;
            spots.swap(i, j);
        }
        let found = spots.into_iter().find(|p| {
            !level.sees_sky(p[0], p[1], p[2])
                && magnetite_data::blocks::is_solid(level.block(p[0], p[1] - 1, p[2]))
                && magnetite_data::blocks::collision_boxes(level.block(p[0], p[1], p[2])).is_empty()
        });
        if let Some(p) = found {
            b.set_walk(Track::Block(p), SPEED, 0);
        }
        true
    }

    // Heads for the nearest village sections.
    pub(super) fn closest_village(&mut self, b: &mut VillagerBrain, level: &impl Level) -> bool {
        if b.walk.is_some() {
            return false;
        }
        let me = self.my_pos();
        let sec = |p: [i32; 3]| [p[0] >> 4, p[1] >> 4, p[2] >> 4];
        let mut villages = Vec::new();
        level.village_sections(sec(me), 8, &mut villages);
        let dist = |s: [i32; 3]| {
            villages
                .iter()
                .map(|v| (0..3).map(|i| (v[i] - s[i]).abs()).max().unwrap_or(0))
                .min()
                .unwrap_or(6)
                .min(6)
        };
        let here = dist(sec(me));
        if here <= 1 {
            return false;
        }
        let mut target = None;
        for _ in 0..5 {
            if let Some(p) = self.land_pos(level, 15, 7) {
                let d = dist(sec(block_of(p)));
                if d < here {
                    target = Some(p);
                    break;
                }
                if d == here {
                    target = Some(p);
                }
            }
        }
        if let Some(p) = target {
            b.set_walk(Track::Point(p), SPEED, 4);
        }
        true
    }

    // Starts trading gossip and food with the villager it meets.
    pub(super) fn start_trade(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        if b.trade.is_some() {
            return;
        }
        let Some(target) = b.interaction else {
            return;
        };
        if !self.valid_villager(b, level, target) {
            return;
        }
        self.lock_gaze(b, target, fx);
        let mine = self.profession() == "farmer";
        let theirs = level
            .villager(target)
            .is_some_and(|f| f.profession == "farmer");
        let items = if theirs && !mine {
            ["wheat", "wheat_seeds", "beetroot_seeds", "bone_meal"]
                .iter()
                .map(|n| item_id(n))
                .collect()
        } else {
            Vec::new()
        };
        b.trade = Some((items, now + 60));
    }

    pub(super) fn valid_villager(&self, b: &VillagerBrain, level: &impl Level, id: i32) -> bool {
        level.kind_of(id) == Some(kinds().villager)
            && level.living(id).is_some()
            && b.near.iter().any(|s| s.id == id && s.visible)
    }

    // Both villagers walk to and look at each other.
    pub(super) fn lock_gaze(&mut self, b: &mut VillagerBrain, target: i32, fx: &mut Vec<Effect>) {
        b.walk_and_look(Track::Mob(target), SPEED, 2);
        fx.push(Effect::Game(GameOp::VillagerNote {
            villager: target,
            note: Note::Meet(self.id),
        }));
    }

    pub(super) fn tick_trade(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let Some((items, end)) = b.trade.take() else {
            return;
        };
        let target = b.interaction;
        let Some(t) = target.filter(|&t| now <= end && self.valid_villager(b, level, t)) else {
            b.interaction = None;
            return;
        };
        let Some(other) = level.living(t) else {
            b.interaction = None;
            return;
        };
        if other.pos.distance_sqr(self.pos) <= 5.0 {
            self.lock_gaze(b, t, fx);
            fx.push(Effect::Game(GameOp::VillagerGossip {
                villager: self.id,
                target: t,
            }));
            let farmer = self.profession() == "farmer";
            let wants = level.villager(t).is_some_and(|f| f.wants_more_food);
            if b.food_points() >= 24 && (farmer || wants) {
                self.throw_half(b, other.pos, |s| villager_food(s) > 0, fx);
            }
            let wheat = item_id("wheat");
            if farmer && b.count(wheat) > 32 {
                self.throw_half(b, other.pos, |s| s.item == wheat, fx);
            }
            if !items.is_empty()
                && b.inventory
                    .iter()
                    .any(|s| !s.is_empty() && items.contains(&s.item))
            {
                self.throw_half(b, other.pos, |s| items.contains(&s.item), fx);
            }
        }
        b.trade = Some((items, end));
    }

    // Throws part of a stack toward a point.
    pub(super) fn throw_half(
        &mut self,
        b: &mut VillagerBrain,
        to: Vec3,
        want: impl Fn(&ItemStack) -> bool,
        fx: &mut Vec<Effect>,
    ) {
        for i in 0..b.inventory.len() {
            let s = &b.inventory[i];
            if s.is_empty() || !want(s) {
                continue;
            }
            let max = magnetite_data::items::max_stack_size(s.item);
            let n = if s.count > max / 2 {
                s.count / 2
            } else if s.count > 24 {
                s.count - 24
            } else {
                continue;
            };
            let mut thrown = s.clone();
            thrown.count = n;
            b.inventory[i].count -= n;
            if b.inventory[i].count <= 0 {
                b.inventory[i] = ItemStack::empty();
            }
            let from = Vec3::new(self.pos.x, self.pos.y + self.eye_height() - 0.3, self.pos.z);
            let vel = (to - self.pos).normalize() * 0.30000001192092896;
            let mut it =
                crate::item::new_item(0, from, thrown, Some(vel), 10, crate::entity::entity_rng());
            if let Some(d) = it.item_mut() {
                d.thrower = Some(self.uuid);
            }
            self.drop_by(it, fx);
            return;
        }
    }

    // Starts courting the breed target.
    pub(super) fn start_love(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        if b.love.is_some() || !self.breeding_possible(b, level) {
            return;
        }
        let Some(target) = b.breed else {
            return;
        };
        self.lock_gaze(b, target, fx);
        self.broadcast_event(18, fx);
        broadcast_for(target, 18, fx);
        let birth = now + 275 + i64::from(self.rng.next_int(50));
        b.love = Some((birth, now + 350));
    }

    pub(super) fn breeding_possible(&self, b: &VillagerBrain, level: &impl Level) -> bool {
        let Some(t) = b.breed else {
            return false;
        };
        self.valid_villager(b, level, t)
            && b.food + b.food_points() >= 12
            && b.sleeping.is_none()
            && self.mob().is_some_and(|m| m.x.age == 0)
            && level.villager(t).is_some_and(|f| f.can_breed)
    }

    pub(super) fn tick_love(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let Some((birth, end)) = b.love else {
            return;
        };
        if now > birth || now > end || !self.breeding_possible(b, level) {
            b.love = None;
            b.breed = None;
            return;
        }
        let Some(t) = b.breed else {
            return;
        };
        let Some(other) = level.living(t) else {
            return;
        };
        if other.pos.distance_sqr(self.pos) > 5.0 {
            return;
        }
        self.lock_gaze(b, t, fx);
        if now >= birth {
            let bed = self.free_bed(level);
            fx.push(Effect::Game(GameOp::VillagerBreed {
                a: self.id,
                b: t,
                bed,
            }));
        } else if self.rng.next_int(35) == 0 {
            broadcast_for(t, 12, fx);
            self.broadcast_event(12, fx);
        }
    }

    // The nearest free bed this villager can walk to.
    pub(super) fn free_bed(&mut self, level: &impl Level) -> Option<[i32; 3]> {
        let me = self.my_pos();
        let mut hits = Vec::new();
        level.pois_near(me, 48, &mut hits);
        hits.retain(|h| h.kind.name == "minecraft:home" && h.free > 0);
        hits.sort_by_key(|h| dist_sqr(h.pos, me));
        hits.iter()
            .take(5)
            .map(|h| h.pos)
            .find(|&p| nav::plan(self, level, p, 1).is_some_and(|w| w.reached))
    }

    // Lies down in the claimed bed at night.
    pub(super) fn start_sleep(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        if b.sleep_running || self.vehicle.is_some() {
            return;
        }
        let Some(home) = b.poi(HOME, self.dim) else {
            return;
        };
        if let Some(w) = b.last_woken {
            let since = level.game_time() - w;
            if since > 0 && since < 100 {
                return;
            }
        }
        let state = level.block(home[0], home[1], home[2]);
        if !near_center(home, self.pos, 2.0) || bed_free(state) != Some(true) {
            return;
        }
        b.sleep_running = true;
        if now > b.sleep_next {
            self.close_doors(b, level, None, None, fx);
            if self.start_sleeping(b, level, home, fx) {
                b.last_slept = Some(now);
            }
            b.walk = None;
            b.cant_reach_since = None;
        }
    }

    pub(super) fn tick_sleep(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        if !b.sleep_running {
            return;
        }
        let keep = b.poi(HOME, self.dim).is_some_and(|bed| {
            b.activity == Activity::Rest
                && self.pos.y > bed[1] as f64 + 0.4
                && near_center(bed, self.pos, 1.14)
        });
        if !keep {
            b.sleep_running = false;
            if b.sleeping.is_some() {
                self.stop_sleeping(b, level, now, fx);
                b.sleep_next = now + 40;
            }
        }
    }
}

fn broadcast_for(id: i32, event: i8, fx: &mut Vec<Effect>) {
    use magnetite_protocol::Packet;
    fx.push(Effect::Tracking {
        id,
        packet: std::sync::Arc::new(
            magnetite_protocol::packets::play::EntityEvent {
                entity_id: id,
                event,
            }
            .to_bytes(),
        ),
    });
}

fn crop_age(state: u32) -> Option<(i32, i32, &'static str)> {
    let b = magnetite_data::blocks::block_of_state(state)?;
    let name = b.name.strip_prefix("minecraft:").unwrap_or(b.name);
    if !matches!(
        name,
        "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop"
    ) {
        return None;
    }
    let (_, vals) = b.properties.iter().find(|(n, _)| *n == "age")?;
    let age = crate::ext::prop(state, "age")?.parse().ok()?;
    Some((age, vals.len() as i32 - 1, name))
}

pub(super) fn is_farmland(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state).is_some_and(|b| b.name == "minecraft:farmland")
}

// A grown crop or air over farmland.
fn farm_spot(level: &impl Level, p: [i32; 3]) -> bool {
    let state = level.block(p[0], p[1], p[2]);
    crop_age(state).is_some_and(|(a, m, _)| a >= m)
        || magnetite_data::blocks::is_air_state(state)
            && is_farmland(level.block(p[0], p[1] - 1, p[2]))
}

fn crop_of_seed(item: &str) -> Option<&'static str> {
    Some(match item {
        "wheat_seeds" => "wheat",
        "potato" => "potatoes",
        "carrot" => "carrots",
        "beetroot_seeds" => "beetroots",
        "torchflower_seeds" => "torchflower_crop",
        "pitcher_pod" => "pitcher_crop",
        _ => return None,
    })
}
