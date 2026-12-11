// Villager sensors and behaviours by activity, like vanilla VillagerGoalPackages.

use super::brain::*;
use super::brain_work::is_farmland;
use super::nav;
use crate::entity::{Effect, Entity, GameOp, Level, PoiHit};
use crate::math::{Aabb, Vec3, mth};
use crate::physics::clip_blocks;
use magnetite_protocol::types::ItemStack;

/// Half pi as the float vanilla passes for direction cones.
pub(super) const HALF_PI: f64 = 1.5707963705062866;
// Square root of two as the float of vanilla Mth.
const SQRT_OF_TWO: f64 = 1.4142135381698608;

// Look target choices of the look run one groups.
#[derive(Clone, Copy)]
enum LookAt {
    Kind(u32),
    Category(&'static str),
    Nothing,
}

// Children of the activity run one groups, picked by weight.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    WorkAtPoi,
    StrollAround,
    StrollTo,
    StrollList,
    Harvest,
    Bonemeal,
    MeetVillager,
    Breed,
    MeetCat,
    Stroll,
    WalkToLook,
    JumpOnBed,
    Nothing,
    ClosestHome,
    Brownian,
    ClosestVillage,
}

// Orders entries by weight like vanilla ShufflingList shuffle.
fn shuffled<T: Copy>(rng: &mut crate::math::Rng, list: &[(T, i32)]) -> Vec<T> {
    let mut keyed: Vec<(f64, T)> = list
        .iter()
        .map(|&(t, w)| (-(rng.next_float() as f64).powf(1.0 / w as f64), t))
        .collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    keyed.into_iter().map(|(_, t)| t).collect()
}

pub(super) fn solid_render(level: &impl Level, p: [i32; 3]) -> bool {
    magnetite_data::blocks::is_solid_render(level.block(p[0], p[1], p[2]))
}

// Blocks a path avoids, like a non zero pathfinding malus.
pub(super) fn has_malus(level: &impl Level, p: [i32; 3]) -> bool {
    let s = level.block(p[0], p[1], p[2]);
    !magnetite_data::blocks::collision_boxes(s).is_empty()
        || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
        || magnetite_data::blocks::block_of_state(s).is_some_and(|b| {
            matches!(
                b.name,
                "minecraft:fire" | "minecraft:soul_fire" | "minecraft:cactus"
            )
        })
}

pub(super) fn in_world(dim: u8, p: [i32; 3]) -> bool {
    let (min_y, max_y) = magnetite_data::dims::y_range(dim);
    (min_y..=max_y).contains(&p[1])
}

// Section coordinates of a block.
fn section(p: [i32; 3]) -> [i32; 3] {
    [p[0] >> 4, p[1] >> 4, p[2] >> 4]
}

// Sections to the nearest occupied village section, six when none is close.
fn village_dist(list: &[[i32; 3]], s: [i32; 3]) -> i32 {
    list.iter()
        .map(|v| (0..3).map(|i| (v[i] - s[i]).abs()).max().unwrap_or(0))
        .min()
        .unwrap_or(6)
        .min(6)
}

impl<P> Entity<P> {
    /// One brain tick of a villager, like vanilla Villager customServerAiStep.
    pub(crate) fn villager_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(mut b) = self.m().x.villager.take() else {
            return;
        };
        self.brain_tick(&mut b, level, fx);
        self.m().x.villager = Some(b);
    }

    pub(super) fn my_block(&self) -> [i32; 3] {
        block_of(self.pos)
    }

    pub(super) fn brain_tick(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let now = level.game_time();
        // A sleeper whose bed is gone gets up, like LivingEntity checkBedExists.
        let bed_gone = b
            .sleeping
            .is_some_and(|p| bed_free(level.block(p[0], p[1], p[2])).is_none());
        if b.wake || bed_gone {
            self.stop_sleeping(b, level, now, fx);
        }
        let baby = self.m().x.age < 0;
        if baby != b.baby {
            b.baby = baby;
            self.refresh_brain(b, level, now, fx);
        }
        if b.golem_seen > 0 {
            b.golem_seen -= 1;
        }
        self.sense(b, level, now);
        self.core(b, level, now, fx);
        match b.activity {
            Activity::Work => self.work(b, level, now, fx),
            Activity::Play => self.play(b, level, now, fx),
            Activity::Rest => self.rest(b, level, now, fx),
            Activity::Meet => self.meet(b, level, now, fx),
            Activity::Idle => self.idle(b, level, now, fx),
            Activity::Panic => self.panic(b, level, now),
            Activity::PreRaid => self.pre_raid(b, level, now, fx),
            Activity::Raid => self.raid(b, level, now),
            Activity::Hide => self.hide(b, level, now),
        }
        self.tick_celebration(b, level, now, fx);
        self.tick_child(b, level, now, fx);
        self.tick_gifts(b, level, now, fx);
        self.tick_show_trades(b, level, now);
        self.tick_trade(b, level, now, fx);
        self.tick_love(b, level, now, fx);
        self.tick_sleep(b, level, now, fx);
        self.tick_sink(b, level, now);
        if self.rng.next_int(100) == 0
            && level
                .raid_at(self.my_block())
                .is_some_and(|r| r.active && !r.victory && !r.loss)
        {
            self.broadcast_event(42, fx);
        }
    }

    // Stops every running behaviour and picks the scheduled activity, like refreshBrain.
    pub(crate) fn refresh_brain(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        self.stop_sink(b);
        if b.sleeping.is_some() {
            self.stop_sleeping(b, level, now, fx);
        }
        b.sleep_running = false;
        self.stop_child(b, now);
        if b.go_job_end.take().is_some() {
            self.release_slot(b, level, POTENTIAL_JOB_SITE, fx);
        }
        if b.trade.take().is_some() {
            b.interaction = None;
        }
        if b.love.take().is_some() {
            b.breed = None;
        }
        // A new brain has fresh gift timers and no running celebration, like refreshBrain.
        if b.gifts.iter().any(|g| g.run.is_some()) {
            b.interaction = None;
        }
        b.gifts = Default::default();
        self.stop_show_trades(b);
        b.celebrate = None;
        b.trade_follow = false;
        b.panicking = false;
        b.look = None;
        b.look_end = 0;
        b.default_activity = Activity::Idle;
        b.last_schedule = i64::MIN / 2;
        b.update_schedule(level.day_time(), now, self.dim);
    }

    // Gives back a claimed point when it still has the remembered type, like releasePoi.
    pub(super) fn release_slot(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        slot: u8,
        fx: &mut Vec<Effect>,
    ) {
        let prof = self.profession().to_owned();
        let Some(g) = b.pois[slot as usize].take() else {
            return;
        };
        if g.dim != self.dim {
            return;
        }
        if let Some(hit) = level.poi_at(g.pos) {
            let name = hit.kind.name.as_str();
            let matches = match slot {
                HOME => name == "minecraft:home",
                JOB_SITE => holds_job(&prof, name),
                POTENTIAL_JOB_SITE => can_acquire("none", name),
                _ => name == "minecraft:meeting",
            };
            if matches {
                fx.push(Effect::Game(GameOp::PoiRelease { pos: g.pos }));
            }
        }
    }

    // Sensors, each on its own scan rate.
    pub(super) fn sense(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let mut due = [false; 9];
        for (i, d) in due.iter_mut().enumerate() {
            b.timers[i] -= 1;
            if b.timers[i] <= 0 {
                b.timers[i] = RATES[i];
                *d = true;
            }
        }
        if due[S_LIVING] {
            self.sense_living(b, level);
        }
        if due[S_PLAYERS] {
            self.sense_players(b, level);
        }
        if due[S_ITEMS] {
            self.sense_items(b, level);
        }
        if due[S_BED] && b.baby {
            self.sense_bed(b, level, now);
        }
        if due[S_HURT] {
            let tick = level.tick();
            let m = self.m();
            let recent = m
                .last_damage
                .filter(|(_, at)| tick.saturating_sub(*at) <= 40);
            b.hurt = recent.is_some();
            if let Some(a) = recent.and_then(|(src, _)| src.attacker)
                && level.living(a).is_some()
            {
                b.hurt_by = Some(a);
            }
            if b.hurt_by.is_some_and(|a| level.living(a).is_none()) {
                b.hurt_by = None;
            }
        }
        if due[S_HOSTILES] {
            b.hostile = b
                .near
                .iter()
                .filter(|s| s.visible)
                .find(|s| {
                    hostile_range(s.kind).is_some_and(|r| s.pos.distance_sqr(self.pos) <= r * r)
                })
                .map(|s| (s.id, s.pos));
        }
        if due[S_BABIES] {
            let v = kinds().villager;
            b.babies = b
                .near
                .iter()
                .filter(|s| s.visible && s.kind == v && !s.adult)
                .map(|s| s.id)
                .collect();
        }
        if due[S_SECONDARY] {
            b.secondary.clear();
            if self.profession() == "farmer" {
                let c = self.my_block();
                for x in -4..=4 {
                    for y in -2..=2 {
                        for z in -4..=4 {
                            let p = [c[0] + x, c[1] + y, c[2] + z];
                            if is_farmland(level.block(p[0], p[1], p[2])) {
                                b.secondary.push(p);
                            }
                        }
                    }
                }
            }
        }
        if due[S_GOLEM] && b.near.iter().any(|s| s.kind == kinds().golem) {
            b.golem_seen = 599;
        }
    }

    // Living entities within the follow range, nearest first, like NearestLivingEntitySensor.
    pub(super) fn sense_living(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        let range = self.m().follow_range;
        let area = self.bbox().inflate(range, range, range);
        let mut found = Vec::new();
        level.entities_near(&area, &mut found);
        let eye = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        b.near.clear();
        for n in found {
            if n.id == self.id || !n.alive || !crate::entity::is_living_kind(n.kind) {
                continue;
            }
            let Some(info) = magnetite_data::entities::by_id(n.kind) else {
                continue;
            };
            if !Aabb::of_entity(n.pos, info.width, info.height).intersects(&area) {
                continue;
            }
            let d2 = n.pos.distance_sqr(self.pos);
            let to = n.pos + Vec3::new(0.0, info.eye_height as f64, 0.0);
            // Sneaking or invisible targets are seen closer. Spectators are seen by no one.
            let seen = (range * level.visibility(n.id, self.kind.id)).max(2.0);
            let visible = d2 <= seen * seen
                && !(n.is_player && level.spectator(n.id))
                && clip_blocks(level, eye, to).is_none();
            b.near.push(Seen {
                id: n.id,
                kind: n.kind,
                pos: n.pos,
                visible,
                adult: n.adult,
            });
        }
        let me = self.pos;
        b.near
            .sort_by(|x, y| x.pos.distance_sqr(me).total_cmp(&y.pos.distance_sqr(me)));
    }

    /// True when a villager wants an item, like vanilla Villager wantsToPickUp.
    pub fn villager_wants(&self, stack: &ItemStack) -> bool {
        let Some(b) = self.villager_brain() else {
            return false;
        };
        let name = crate::item_info::item_name(stack.item);
        let requested = self.profession() == "farmer"
            && matches!(
                name,
                "wheat" | "wheat_seeds" | "beetroot_seeds" | "bone_meal"
            );
        let tagged = magnetite_data::network::tags()
            .get("minecraft:item")
            .and_then(|t| t.get("minecraft:villager_picks_up"))
            .is_some_and(|ids| ids.contains(&stack.item));
        (tagged || villager_food(stack) > 0 || requested) && b.can_add(stack)
    }

    /// Takes an item a villager touches into its inventory, the count taken.
    pub fn villager_pick_up(&mut self, stack: &ItemStack) -> i32 {
        if !self.villager_wants(stack) {
            return 0;
        }
        let Some(b) = self.villager_brain_mut() else {
            return 0;
        };
        let left = b.add_item(stack.clone());
        stack.count - left.count.max(0)
    }

    // Nearest wanted item in sight, like NearestItemSensor.
    pub(super) fn sense_items(&mut self, b: &mut VillagerBrain, level: &impl Level) {
        let mut items = Vec::new();
        level.items_near(&self.bbox().inflate(32.0, 16.0, 32.0), &mut items);
        let me = self.pos;
        items.sort_by(|x, y| x.1.distance_sqr(me).total_cmp(&y.1.distance_sqr(me)));
        let eye = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        b.wanted_item = None;
        for (id, pos, item) in items {
            if pos.distance_sqr(me) >= 1024.0 {
                continue;
            }
            let stack = ItemStack::new(item, 1);
            let name = crate::item_info::item_name(item);
            let requested = self.profession() == "farmer"
                && matches!(
                    name,
                    "wheat" | "wheat_seeds" | "beetroot_seeds" | "bone_meal"
                );
            let tagged = magnetite_data::network::tags()
                .get("minecraft:item")
                .and_then(|t| t.get("minecraft:villager_picks_up"))
                .is_some_and(|ids| ids.contains(&item));
            if !(tagged || villager_food(&stack) > 0 || requested) || !b.can_add(&stack) {
                continue;
            }
            let to = pos + Vec3::new(0.0, 0.2125, 0.0);
            if clip_blocks(level, eye, to).is_none() {
                b.wanted_item = Some((id, pos));
                break;
            }
        }
    }

    // Closest reachable bed for a baby, like NearestBedSensor.
    pub(super) fn sense_bed(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let last = now + i64::from(self.rng.next_int(20));
        let mut hits = Vec::new();
        level.pois_near(self.my_block(), SCAN_RANGE, &mut hits);
        let mut tried = 0;
        let mut targets = Vec::new();
        for h in hits.iter().filter(|h| h.kind.name == "minecraft:home") {
            if b.bed_search.1.iter().any(|(p, _)| *p == h.pos) {
                continue;
            }
            tried += 1;
            if tried >= 5 {
                break;
            }
            b.bed_search.1.push((h.pos, last + 40));
            targets.push(h.pos);
        }
        if targets.is_empty() {
            return;
        }
        let (_, hit) = nav::plan_multi(self, level, &targets, PATH_RANGE, 1);
        match hit {
            Some(i) => b.nearest_bed = Some(targets[i]),
            None if tried < 5 => b.bed_search.1.retain(|(_, t)| *t >= last),
            None => {}
        }
    }

    // Position a track points at now, an entity by its feet.
    pub(super) fn track_pos(&self, level: &impl Level, t: Track) -> Option<Vec3> {
        match t {
            Track::Block(p) => Some(bottom_center(p)),
            Track::Point(v) => Some(v),
            Track::Mob(id) => level.living(id).map(|p| p.pos),
        }
    }

    pub(super) fn track_block(&self, level: &impl Level, t: Track) -> Option<[i32; 3]> {
        match t {
            Track::Block(p) => Some(p),
            _ => self.track_pos(level, t).map(block_of),
        }
    }

    // The core activity, run every tick in vanilla priority order.
    pub(super) fn core(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let dim = self.dim;
        if (self.in_water && self.water_height > self.fluid_jump_threshold() || self.in_lava)
            && self.rng.next_float() < 0.8
        {
            self.m().jump_requested = true;
        }
        self.interact_with_doors(b, level, fx);
        self.look_sink(b, level, now);
        self.panic_trigger(b, now, fx);
        if b.activity != Activity::Rest && b.sleeping.is_some() {
            self.stop_sleeping(b, level, now, fx);
        }
        if b.heard_bell.is_some() && level.raid_at(self.my_block()).is_none() {
            b.set_activity(Activity::Hide, dim);
        }
        self.set_raid_status(b, level);
        let prof = self.profession().to_owned();
        self.validate_poi(b, level, JOB_SITE, |n| holds_job(&prof, n), fx);
        self.validate_poi(b, level, POTENTIAL_JOB_SITE, |n| can_acquire(&prof, n), fx);
        self.competitor_scan(b, level, fx);
        self.follow_trader(b, level);
        if b.walk.is_none()
            && let Some((id, pos)) = b.wanted_item
            && pos.distance_sqr(self.pos) < 16.0
        {
            b.look = Some(Track::Mob(id));
            b.set_walk(Track::Mob(id), SPEED, 0);
        }
        let adult = !b.baby;
        if adult && b.pois[POTENTIAL_JOB_SITE as usize].is_none() && b.pois[1].is_none() {
            self.acquire_poi(b, level, now, 0, fx);
        }
        self.go_to_job(b, level, now, fx);
        self.yield_job(b, level, fx);
        if b.pois[HOME as usize].is_none() {
            self.acquire_poi(b, level, now, 1, fx);
        }
        if adult && b.pois[MEETING_POINT as usize].is_none() {
            self.acquire_poi(b, level, now, 2, fx);
        }
        if let Some(pot) = b.poi(POTENTIAL_JOB_SITE, dim)
            && near_center(pot, self.pos, 2.0)
        {
            b.pois[POTENTIAL_JOB_SITE as usize] = None;
            b.pois[JOB_SITE as usize] = Some(GlobalPos { dim, pos: pot });
            self.broadcast_event(14, fx);
            if self.profession() == "none"
                && let Some(p) = level.poi_at(pot).and_then(|h| profession_for(&h.kind.name))
            {
                self.set_profession(p);
                self.refresh_brain(b, level, now, fx);
            }
        }
        if b.pois[JOB_SITE as usize].is_none() {
            let level_ok = self
                .mob()
                .and_then(|m| m.x.trading.as_deref())
                .is_some_and(|t| t.xp == 0 && t.level <= 1);
            if !matches!(self.profession(), "none" | "nitwit") && level_ok {
                self.set_profession("none");
                self.refresh_brain(b, level, now, fx);
            }
        }
    }

    // Opens doors on the path and shuts the ones passed, like InteractWithDoor.
    pub(super) fn interact_with_doors(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        if !b.sink.running {
            return;
        }
        let Some((from, to)) = self.m().nav.moving() else {
            return;
        };
        if b.door_check.0 == Some(to) {
            b.door_check.1 = 20;
        } else {
            b.door_check.1 -= 1;
            if b.door_check.1 > 0 {
                return;
            }
        }
        b.door_check.0 = Some(to);
        for (p, always) in [(from, true), (to, false)] {
            let s = level.block(p[0], p[1], p[2]);
            if !nav::mob_door(s) || crate::ext::prop(s, "open").is_none() {
                continue;
            }
            let open = crate::ext::prop(s, "open") == Some("true");
            if !open {
                fx.push(Effect::Game(GameOp::DoorOpen { pos: p, open: true }));
            }
            if (always || !open) && !b.doors.contains(&p) {
                b.doors.push(p);
            }
        }
        self.close_doors(b, level, Some(from), Some(to), fx);
    }

    // Shuts remembered doors left behind, like closeDoorsThatIHaveOpenedOrPassedThrough.
    pub(super) fn close_doors(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        from: Option<[i32; 3]>,
        to: Option<[i32; 3]>,
        fx: &mut Vec<Effect>,
    ) {
        let doors = std::mem::take(&mut b.doors);
        for d in doors {
            if Some(d) == from || Some(d) == to {
                b.doors.push(d);
                continue;
            }
            if !near_center(d, self.pos, 3.0) {
                continue;
            }
            let s = level.block(d[0], d[1], d[2]);
            if !nav::mob_door(s) || crate::ext::prop(s, "open") != Some("true") {
                continue;
            }
            let v = kinds().villager;
            let coming = b.near.iter().any(|n| {
                n.kind == v
                    && near_center(d, n.pos, 2.0)
                    && level
                        .villager(n.id)
                        .and_then(|f| f.moving)
                        .is_some_and(|(a, c)| a == d || c == d)
            });
            if !coming {
                fx.push(Effect::Game(GameOp::DoorOpen {
                    pos: d,
                    open: false,
                }));
            }
        }
    }

    // Looks at the look target until it times out, like LookAtTargetSink.
    pub(super) fn look_sink(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let Some(t) = b.look else {
            b.look_end = 0;
            return;
        };
        let visible = match t {
            Track::Mob(id) => b.near.iter().any(|s| s.id == id && s.visible),
            _ => true,
        };
        if b.look_end == 0 {
            b.look_end = now + 45 + i64::from(self.rng.next_int(46));
        } else if now > b.look_end || !visible {
            b.look = None;
            b.look_end = 0;
            return;
        }
        let at = match t {
            Track::Mob(id) => level
                .living(id)
                .map(|p| p.pos + Vec3::new(0.0, p.eye_height, 0.0)),
            Track::Block(p) => Some(center(p)),
            Track::Point(v) => Some(v),
        };
        if let Some(at) = at {
            self.m().look.set_look_at(at);
        }
    }

    // Starts panicking when hurt or near a hostile, like VillagerPanicTrigger.
    pub(super) fn panic_trigger(&mut self, b: &mut VillagerBrain, now: i64, fx: &mut Vec<Effect>) {
        let scared = b.hurt || b.hostile.is_some();
        if !b.panicking {
            if scared {
                if b.activity != Activity::Panic {
                    b.walk = None;
                    b.look = None;
                    b.breed = None;
                    b.interaction = None;
                }
                b.set_activity(Activity::Panic, self.dim);
                b.panicking = true;
                b.panic_end = now + 60;
            }
        } else if !scared || now > b.panic_end {
            // The trigger lasts sixty ticks and starts over while the danger stays.
            b.panicking = false;
        } else if now % 100 == 0 {
            fx.push(Effect::Game(GameOp::SummonGolem {
                villager: self.id,
                needed: 3,
            }));
        }
    }

    // Forgets a claimed point that changed type or a bed someone else took, like ValidateNearbyPoi.
    pub(super) fn validate_poi(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        slot: u8,
        wanted: impl Fn(&str) -> bool,
        fx: &mut Vec<Effect>,
    ) {
        let Some(pos) = b.poi(slot, self.dim) else {
            return;
        };
        if !near_center(pos, self.pos, 16.0) {
            return;
        }
        match level.poi_at(pos) {
            Some(h) if wanted(&h.kind.name) => {
                let state = level.block(pos[0], pos[1], pos[2]);
                // A bed it left this tick still shows taken until the commit phase.
                let just_woke = b.last_woken == Some(level.game_time());
                if bed_free(state) == Some(false) && b.sleeping.is_none() && !just_woke {
                    b.pois[slot as usize] = None;
                    if !self.villager_sleeps_at(level, pos) {
                        fx.push(Effect::Game(GameOp::PoiRelease { pos }));
                    }
                }
            }
            _ => b.pois[slot as usize] = None,
        }
    }

    // True when a villager sleeps in the bed at a block.
    pub(super) fn villager_sleeps_at(&self, level: &impl Level, pos: [i32; 3]) -> bool {
        let area = Aabb::new(
            Vec3::new(pos[0] as f64, pos[1] as f64, pos[2] as f64),
            Vec3::new(
                pos[0] as f64 + 1.0,
                pos[1] as f64 + 1.0,
                pos[2] as f64 + 1.0,
            ),
        );
        let mut found = Vec::new();
        level.entities_near(&area, &mut found);
        found.iter().any(|n| {
            n.kind == kinds().villager
                && n.id != self.id
                && block_of(n.pos) == pos
                && level.villager(n.id).is_some_and(|f| f.sleeping)
        })
    }

    // The villager with more experience keeps a shared workstation, like PoiCompetitorScan.
    pub(super) fn competitor_scan(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let Some(job) = b.poi(JOB_SITE, self.dim) else {
            return;
        };
        let Some(hit) = level.poi_at(job) else {
            return;
        };
        let my_xp = self
            .mob()
            .and_then(|m| m.x.trading.as_deref())
            .map_or(0, |t| t.xp);
        let mut winner = (self.id, my_xp);
        let v = kinds().villager;
        let others: Vec<i32> = b
            .near
            .iter()
            .filter(|s| s.kind == v && s.id != self.id)
            .map(|s| s.id)
            .collect();
        for id in others {
            let Some(f) = level.villager(id) else {
                continue;
            };
            if f.job_site != Some(job) || !holds_job(f.profession, &hit.kind.name) {
                continue;
            }
            let loser = if winner.1 > f.xp {
                id
            } else {
                let l = winner.0;
                winner = (id, f.xp);
                l
            };
            if loser == self.id {
                b.pois[JOB_SITE as usize] = None;
            } else {
                fx.push(Effect::Game(GameOp::VillagerNote {
                    villager: loser,
                    note: Note::LoseJobSite,
                }));
            }
        }
    }

    // Finds and claims a free point of interest it can walk to, like AcquirePoi.
    pub(super) fn acquire_poi(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        which: usize,
        fx: &mut Vec<Effect>,
    ) {
        if b.acquire[which].next_start == 0 {
            b.acquire[which].next_start = now + i64::from(self.rng.next_int(20));
            return;
        }
        if now < b.acquire[which].next_start {
            return;
        }
        b.acquire[which].next_start = now + 20 + i64::from(self.rng.next_int(20));
        b.acquire[which].retries.retain(|r| now - r.previous < 400);
        let prof = self.profession().to_owned();
        let mut hits = Vec::new();
        level.pois_near(self.my_block(), SCAN_RANGE, &mut hits);
        let me = self.my_block();
        hits.retain(|h| h.free > 0);
        hits.sort_by_key(|h| dist_sqr(h.pos, me));
        let mut chosen: Vec<PoiHit> = Vec::new();
        for h in hits {
            if chosen.len() >= 5 {
                break;
            }
            let name = h.kind.name.as_str();
            let ok = match which {
                0 => can_acquire(&prof, name),
                1 => name == "minecraft:home",
                _ => name == "minecraft:meeting",
            };
            if !ok {
                continue;
            }
            if let Some(r) = b.acquire[which].retries.iter_mut().find(|r| r.pos == h.pos) {
                if now < r.next {
                    continue;
                }
                r.mark(&mut self.rng, now);
            }
            chosen.push(h);
        }
        if which == 1 {
            chosen.retain(|h| bed_free(level.block(h.pos[0], h.pos[1], h.pos[2])) == Some(true));
        }
        if chosen.is_empty() {
            return;
        }
        let targets: Vec<[i32; 3]> = chosen.iter().map(|h| h.pos).collect();
        let reach = chosen
            .iter()
            .map(|h| h.kind.valid_range)
            .max()
            .unwrap_or(1)
            .max(1);
        let (_, hit) = nav::plan_multi(self, level, &targets, PATH_RANGE, reach);
        match hit {
            Some(i) => {
                let memory = match which {
                    0 => POTENTIAL_JOB_SITE,
                    1 => HOME,
                    _ => MEETING_POINT,
                };
                fx.push(Effect::Game(GameOp::PoiTake {
                    villager: self.id,
                    pos: targets[i],
                    memory,
                    event: which != 0,
                }));
                b.acquire[which].retries.clear();
            }
            None => {
                for p in targets {
                    if !b.acquire[which].retries.iter().any(|r| r.pos == p) {
                        let r = Retry::new(p, &mut self.rng, now);
                        b.acquire[which].retries.push(r);
                    }
                }
            }
        }
    }

    // Walks to the workstation it means to claim, like GoToPotentialJobSite.
    pub(super) fn go_to_job(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let potential = b.pois[POTENTIAL_JOB_SITE as usize];
        if b.go_job_end.is_none() {
            if potential.is_some()
                && matches!(b.activity, Activity::Idle | Activity::Work | Activity::Play)
            {
                b.go_job_end = Some(now + 1200);
            } else {
                return;
            }
        }
        let end = b.go_job_end.unwrap_or(now);
        match potential {
            Some(g) if now <= end => {
                b.walk_and_look(Track::Block(g.pos), SPEED, 1);
            }
            _ => {
                b.go_job_end = None;
                if let Some(g) = b.pois[POTENTIAL_JOB_SITE as usize].take()
                    && g.dim == self.dim
                    && level.poi_at(g.pos).is_some()
                {
                    fx.push(Effect::Game(GameOp::PoiRelease { pos: g.pos }));
                }
            }
        }
    }

    // An unemployed villager hands its workstation to one that needs it, like YieldJobSite.
    pub(super) fn yield_job(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        if b.baby || self.profession() != "none" || b.pois[JOB_SITE as usize].is_some() {
            return;
        }
        let Some(pos) = b.poi(POTENTIAL_JOB_SITE, self.dim) else {
            return;
        };
        let Some(hit) = level.poi_at(pos) else {
            return;
        };
        let v = kinds().villager;
        let others: Vec<(i32, Vec3)> = b
            .near
            .iter()
            .filter(|s| s.kind == v && s.id != self.id)
            .map(|s| (s.id, s.pos))
            .collect();
        let height = (self.kind.height as f64).ceil() as i32;
        for (id, at) in others {
            let Some(f) = level.villager(id) else {
                continue;
            };
            if f.potential_job_site.is_some() || !holds_job(f.profession, &hit.kind.name) {
                continue;
            }
            let wants = match f.job_site {
                Some(j) => j == pos,
                None => nav::reaches_from(
                    level,
                    block_of(at),
                    pos,
                    height,
                    PATH_RANGE,
                    hit.kind.valid_range,
                ),
            };
            if !wants {
                continue;
            }
            b.walk = None;
            b.look = None;
            b.pois[POTENTIAL_JOB_SITE as usize] = None;
            if f.job_site.is_none() {
                fx.push(Effect::Game(GameOp::VillagerNote {
                    villager: id,
                    note: Note::PotentialJob(pos),
                }));
            }
            return;
        }
    }

    // Random land position near the mob, like vanilla LandRandomPos getPos.
    pub(crate) fn land_pos(&mut self, level: &impl Level, h: i32, v: i32) -> Option<Vec3> {
        // Every attempt draws, the first good spot wins since all weigh the same.
        let mut found = None;
        for _ in 0..10 {
            let d = [
                self.rng.next_int(2 * h + 1) - h,
                self.rng.next_int(2 * v + 1) - v,
                self.rng.next_int(2 * h + 1) - h,
            ];
            if found.is_none() {
                found = self.land_at(level, d);
            }
        }
        found
    }

    // Checks a land target at an offset after moving it out of solid blocks.
    pub(super) fn land_at(&self, level: &impl Level, d: [i32; 3]) -> Option<Vec3> {
        let me = self.my_block();
        let mut p = [me[0] + d[0], me[1] + d[1], me[2] + d[2]];
        if !in_world(self.dim, p) {
            return None;
        }
        while in_world(self.dim, p)
            && magnetite_data::blocks::is_solid(level.block(p[0], p[1], p[2]))
        {
            p[1] += 1;
        }
        if !in_world(self.dim, p)
            || !solid_render(level, [p[0], p[1] - 1, p[2]])
            || has_malus(level, p)
        {
            return None;
        }
        Some(bottom_center(p))
    }

    // An offset within an angle of a direction, like generateRandomDirectionWithinRadians.
    pub(super) fn offset_toward(
        &mut self,
        h: i32,
        v: i32,
        dir: Vec3,
        max_angle: f64,
    ) -> Option<[i32; 3]> {
        let center = dir.z.atan2(dir.x) - HALF_PI;
        let rot = center + (2.0 * self.rng.next_float() as f64 - 1.0) * max_angle;
        let dist = self.rng.next_double().sqrt() * f64::from(h) * SQRT_OF_TWO;
        let xt = -dist * rot.sin();
        let zt = dist * rot.cos();
        if xt.abs() > f64::from(h) || zt.abs() > f64::from(h) {
            return None;
        }
        let yt = self.rng.next_int(2 * v + 1) - v;
        Some([mth::floor(xt), yt, mth::floor(zt)])
    }

    // Random position toward a point, like DefaultRandomPos getPosTowards.
    pub(crate) fn pos_towards(
        &mut self,
        level: &impl Level,
        h: i32,
        v: i32,
        target: Vec3,
    ) -> Option<Vec3> {
        let dir = target - self.pos;
        let mut found = None;
        for _ in 0..10 {
            let Some(d) = self.offset_toward(h, v, dir, HALF_PI) else {
                continue;
            };
            let me = self.my_block();
            let p = [me[0] + d[0], me[1] + d[1], me[2] + d[2]];
            if found.is_some()
                || !in_world(self.dim, p)
                || !solid_render(level, [p[0], p[1] - 1, p[2]])
                || has_malus(level, p)
            {
                continue;
            }
            found = Some(bottom_center(p));
        }
        found
    }

    // Random land position away from a point, like LandRandomPos getPosAway.
    pub(super) fn pos_away(
        &mut self,
        level: &impl Level,
        h: i32,
        v: i32,
        from: Vec3,
    ) -> Option<Vec3> {
        let dir = self.pos - from;
        let mut found = None;
        for _ in 0..10 {
            let Some(d) = self.offset_toward(h, v, dir, HALF_PI) else {
                continue;
            };
            if found.is_none() {
                found = self.land_at(level, d);
            }
        }
        found
    }

    // Starts, follows and ends the walk to the walk target, like MoveToTargetSink.
    pub(super) fn tick_sink(&mut self, b: &mut VillagerBrain, level: &impl Level, now: i64) {
        let me = self.my_block();
        if !b.sink.running {
            let Some(w) = b.walk else {
                return;
            };
            if b.sink.cooldown > 0 {
                b.sink.cooldown -= 1;
                return;
            }
            let Some(tb) = self.track_block(level, w.to) else {
                b.walk = None;
                return;
            };
            let reached = manhattan(tb, me) <= w.close;
            if !reached && let Some(path) = self.sink_path(b, level, tb, now) {
                let (min, max) = if b.activity == Activity::Play {
                    (80, 120)
                } else {
                    (150, 250)
                };
                b.sink.last_target = Some(tb);
                b.sink.running = true;
                b.sink.end = now + i64::from(self.rng.int_between(min, max));
                nav::follow_path(self, path, f64::from(w.speed));
            } else {
                b.walk = None;
                if reached {
                    b.cant_reach_since = None;
                }
            }
            return;
        }
        let walk = b.walk;
        let target = walk.and_then(|w| self.track_block(level, w.to));
        let reached = match (walk, target) {
            (Some(w), Some(t)) => manhattan(t, me) <= w.close,
            _ => false,
        };
        let done = self.m().nav.is_done();
        if now > b.sink.end || done || walk.is_none() || target.is_none() || reached {
            if walk.is_some() && !reached && done {
                b.sink.cooldown = self.rng.next_int(40);
            }
            self.stop_sink(b);
            return;
        }
        if let (Some(w), Some(t), Some(last)) = (walk, target, b.sink.last_target)
            && dist_sqr(t, last) > 4
            && let Some(path) = self.sink_path(b, level, t, now)
        {
            b.sink.last_target = Some(t);
            nav::follow_path(self, path, f64::from(w.speed));
        }
    }

    pub(super) fn stop_sink(&mut self, b: &mut VillagerBrain) {
        if b.sink.running {
            self.m().nav.stop();
        }
        b.sink.running = false;
        b.walk = None;
    }

    // A path to the walk target or a step toward it, like tryComputePath.
    pub(super) fn sink_path(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        target: [i32; 3],
        now: i64,
    ) -> Option<Vec<[i32; 3]>> {
        let (path, hit) = nav::plan_multi(self, level, &[target], PATH_RANGE, 0);
        if hit.is_some() {
            b.cant_reach_since = None;
        } else if b.cant_reach_since.is_none() {
            b.cant_reach_since = Some(now);
        }
        let start = path.first().copied();
        if path.len() > 1 || hit.is_some() && start.is_some_and(|s| s != self.my_block()) {
            return Some(path);
        }
        let step = self.pos_towards(level, 10, 7, bottom_center(target))?;
        let (path, _) = nav::plan_multi(self, level, &[block_of(step)], PATH_RANGE, 0);
        (path.len() > 1).then_some(path)
    }

    // Picks look targets or idles, like the vanilla look run one groups.
    pub(super) fn look_around(&mut self, b: &mut VillagerBrain, now: i64, full: bool) {
        if now < b.look_busy {
            return;
        }
        let k = kinds();
        let list: Vec<(LookAt, i32)> = if full {
            vec![
                (LookAt::Kind(k.cat), 8),
                (LookAt::Kind(k.villager), 2),
                (LookAt::Kind(k.player), 2),
                (LookAt::Category("creature"), 1),
                (LookAt::Category("water_creature"), 1),
                (LookAt::Category("axolotls"), 1),
                (LookAt::Category("underground_water_creature"), 1),
                (LookAt::Category("water_ambient"), 1),
                (LookAt::Category("monster"), 1),
                (LookAt::Nothing, 2),
            ]
        } else {
            vec![
                (LookAt::Kind(k.villager), 2),
                (LookAt::Kind(k.player), 2),
                (LookAt::Nothing, 8),
            ]
        };
        for pick in shuffled(&mut self.rng, &list) {
            match pick {
                LookAt::Nothing => {
                    b.look_busy = now + i64::from(self.rng.int_between(30, 60));
                    return;
                }
                LookAt::Kind(_) | LookAt::Category(_) if b.look.is_some() => continue,
                _ => {
                    let me = self.pos;
                    let found = b.near.iter().find(|s| {
                        s.visible
                            && s.pos.distance_sqr(me) <= 64.0
                            && match pick {
                                LookAt::Kind(kind) => s.kind == kind,
                                LookAt::Category(c) => magnetite_data::entities::by_id(s.kind)
                                    .is_some_and(|i| i.category == c),
                                LookAt::Nothing => false,
                            }
                    });
                    if let Some(s) = found {
                        b.look = Some(Track::Mob(s.id));
                        b.look_busy = now + 1;
                        return;
                    }
                }
            }
        }
    }

    // Sets a walk target to a remembered point, like SetWalkTargetFromBlockMemory.
    pub(super) fn walk_to_memory(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        slot: u8,
        spec: (f32, i32, i32, i64),
        fx: &mut Vec<Effect>,
    ) -> bool {
        let (speed, close, too_far, too_long) = spec;
        if b.walk.is_some() {
            return false;
        }
        let Some(g) = b.pois[slot as usize] else {
            return false;
        };
        let fresh = b.cant_reach_since.is_none_or(|t| now - t <= too_long);
        if g.dim != self.dim || !fresh {
            self.release_slot(b, level, slot, fx);
            b.cant_reach_since = Some(now);
            return true;
        }
        let me = self.my_block();
        let d = manhattan(g.pos, me);
        if d > too_far {
            for _ in 0..1000 {
                if let Some(p) = self.pos_towards(level, 15, 7, bottom_center(g.pos))
                    && manhattan(block_of(p), me) <= too_far
                {
                    b.set_walk(Track::Point(p), speed, close);
                    return true;
                }
            }
            self.release_slot(b, level, slot, fx);
            b.cant_reach_since = Some(now);
        } else if d > close {
            b.set_walk(Track::Block(g.pos), speed, close);
        }
        true
    }

    // Strolls near the village, like VillageBoundRandomStroll.
    pub(super) fn village_stroll(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        speed: f32,
        h: i32,
        v: i32,
    ) -> bool {
        if b.walk.is_some() {
            return false;
        }
        let me = self.my_block();
        let s = section(me);
        let mut villages = Vec::new();
        // A village next door settles it, the wide search is only for villagers far from one.
        level.village_sections(s, 1, &mut villages);
        if villages.is_empty() {
            level.village_sections(s, 8, &mut villages);
        }
        let here = village_dist(&villages, s);
        let pos = if here <= 1 {
            self.land_pos(level, h, v)
        } else {
            let mut best = (here, s);
            for dx in -2..=2 {
                for dy in -2..=2 {
                    for dz in -2..=2 {
                        let c = [s[0] + dx, s[1] + dy, s[2] + dz];
                        let d = village_dist(&villages, c);
                        if d < best.0 {
                            best = (d, c);
                        }
                    }
                }
            }
            if best.1 != s {
                let c = best.1;
                let target = Vec3::new(
                    (c[0] * 16 + 8) as f64,
                    (c[1] * 16 + 8) as f64,
                    (c[2] * 16 + 8) as f64,
                );
                self.pos_towards(level, h, v, target)
            } else {
                self.land_pos(level, h, v)
            }
        };
        b.walk = pos.map(|p| Walk {
            to: Track::Point(p),
            speed,
            close: 0,
        });
        true
    }

    // Picks a nearby entity of a type to walk to, like InteractWith.
    pub(super) fn interact_with(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        kind: u32,
        breed: bool,
    ) -> bool {
        if b.walk.is_some() {
            return false;
        }
        if breed && !self.villager_can_breed_with(b) {
            return false;
        }
        let ok = |s: &Seen| {
            s.visible
                && s.kind == kind
                && (!breed || level.villager(s.id).is_some_and(|f| f.can_breed))
        };
        if !b.near.iter().any(ok) {
            return false;
        }
        let me = self.pos;
        if let Some(s) = b
            .near
            .iter()
            .find(|s| ok(s) && s.pos.distance_sqr(me) <= 64.0)
        {
            if breed {
                b.breed = Some(s.id);
            } else {
                b.interaction = Some(s.id);
            }
            b.look = Some(Track::Mob(s.id));
            b.set_walk(Track::Mob(s.id), SPEED, 2);
        }
        true
    }

    pub(super) fn villager_can_breed_with(&self, b: &VillagerBrain) -> bool {
        b.food + b.food_points() >= 12
            && b.sleeping.is_none()
            && self.mob().is_some_and(|m| m.x.age == 0)
    }

    pub(super) fn stop_child(&mut self, b: &mut VillagerBrain, now: i64) {
        match b.child.take() {
            Some((Child::Harvest { .. }, _)) => {
                b.look = None;
                b.walk = None;
                b.harvest_next = now + 40;
            }
            Some((Child::Bonemeal { .. }, _)) => {
                self.m().x.equip.slots[0] = ItemStack::empty();
                b.bonemeal_last = self.age;
            }
            _ => {}
        }
    }

    // Runs one weighted child at a time, like vanilla RunOne.
    pub(super) fn run_one(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        list: &[(Pick, i32)],
        nothing: (i32, i32),
        fx: &mut Vec<Effect>,
    ) {
        if b.child.is_some() {
            return;
        }
        for pick in shuffled(&mut self.rng, list) {
            if self.try_pick(b, level, now, pick, nothing, fx) {
                return;
            }
        }
    }

    pub(super) fn try_pick(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        pick: Pick,
        nothing: (i32, i32),
        fx: &mut Vec<Effect>,
    ) -> bool {
        let dim = self.dim;
        let k = kinds();
        match pick {
            Pick::Nothing => {
                let end = now + i64::from(self.rng.int_between(nothing.0, nothing.1));
                b.child = Some((Child::Nothing, end));
                true
            }
            Pick::WorkAtPoi => self.start_work(b, level, now, fx),
            Pick::StrollAround => self.stroll_around(b, level, now, JOB_SITE, 4, 0),
            Pick::StrollTo => {
                let Some(job) = b.poi(JOB_SITE, dim) else {
                    return false;
                };
                if !near_center(job, self.pos, 10.0) {
                    return false;
                }
                if now > b.strolls[1] {
                    b.set_walk(Track::Block(job), 0.4, 1);
                    b.strolls[1] = now + 80;
                }
                true
            }
            Pick::StrollList => {
                let Some(job) = b.poi(JOB_SITE, dim) else {
                    return false;
                };
                if b.secondary.is_empty() {
                    return false;
                }
                let p = b.secondary[self.rng.next_int(b.secondary.len() as i32) as usize];
                if !near_center(job, self.pos, 6.0) {
                    return false;
                }
                if now > b.strolls[2] {
                    b.set_walk(Track::Block(p), SPEED, 1);
                    b.strolls[2] = now + 100;
                }
                true
            }
            Pick::Harvest => self.start_harvest(b, level, now),
            Pick::Bonemeal => self.start_bonemeal(b, level, now),
            Pick::MeetVillager => self.interact_with(b, level, k.villager, false),
            Pick::Breed => self.interact_with(b, level, k.villager, true),
            Pick::MeetCat => self.interact_with(b, level, k.cat, false),
            Pick::Stroll => self.village_stroll(b, level, SPEED, 10, 7),
            Pick::WalkToLook => {
                if b.walk.is_some() {
                    return false;
                }
                let Some(t) = b.look else {
                    return false;
                };
                b.set_walk(t, SPEED, 2);
                true
            }
            Pick::JumpOnBed => self.start_jump(b, level),
            Pick::ClosestHome => self.closest_home(b, level, now),
            Pick::Brownian => self.brownian(b, level),
            Pick::ClosestVillage => self.closest_village(b, level),
        }
    }

    // Strolls around a remembered point, like StrollAroundPoi.
    pub(super) fn stroll_around(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        slot: u8,
        max: i32,
        timer: usize,
    ) -> bool {
        let Some(p) = b.poi(slot, self.dim) else {
            return false;
        };
        if !near_center(p, self.pos, f64::from(max)) {
            return false;
        }
        if now <= b.strolls[timer] {
            return true;
        }
        let land = self.land_pos(level, 8, 6);
        b.walk = land.map(|v| Walk {
            to: Track::Point(v),
            speed: 0.4,
            close: 1,
        });
        b.strolls[timer] = now + 180;
        true
    }

    pub(super) fn tick_child(
        &mut self,
        b: &mut VillagerBrain,
        level: &impl Level,
        now: i64,
        fx: &mut Vec<Effect>,
    ) {
        let Some((mut child, end)) = b.child.take() else {
            return;
        };
        let keep = now <= end
            && match &mut child {
                Child::Nothing => true,
                Child::WorkAtPoi => b
                    .poi(JOB_SITE, self.dim)
                    .is_some_and(|j| near_center(j, self.pos, 1.73)),
                c @ Child::Harvest { .. } => self.tick_harvest(b, level, now, c, fx),
                c @ Child::Bonemeal { .. } => self.tick_bonemeal(b, level, now, c, fx),
                Child::JumpOnBed {
                    bed,
                    reach_left,
                    jumps,
                    cooldown,
                } => self.tick_jump(b, level, *bed, reach_left, jumps, cooldown),
            };
        b.child = Some((child, end));
        if !keep {
            self.stop_child(b, now);
        }
    }
}
