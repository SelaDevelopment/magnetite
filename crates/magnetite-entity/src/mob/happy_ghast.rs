// Happy ghasts and ghastlings, like vanilla HappyGhast, HappyGhastAi and the ghast move control.

use crate::entity::{Effect, Entity, Level};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::entity_data::happy_ghast::{IS_LEASH_HOLDER, STAYS_STILL};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;

/// Size of a ghastling against an adult, like vanilla BABY_SCALE.
pub const BABY_SCALE: f32 = 0.2375;
/// Eye height of a ghastling.
pub const BABY_EYE: f64 = 0.46875;
/// Still ticks after a rider leaves or a player stands on top.
const MAX_STILL_TIMEOUT: i32 = 10;
/// Ticks after loading before the still countdown runs.
const STILL_GRACE: u32 = 60;
/// Blocks a wandering adult keeps near the ground.
const WANDER_GROUND_DISTANCE: i32 = 16;
/// Tempt range attribute of the happy ghast.
const TEMPT_RANGE: f64 = 16.0;
/// Follow range of its sensors.
const SENSE_RANGE: f64 = 16.0;

/// Still timeout, home, goals and the ghastling brain of a happy ghast.
#[derive(Debug, Clone, Default)]
pub struct GhastState {
    /// Ticks the ghast keeps still, like vanilla serverStillTimeout.
    pub still_timeout: i32,
    leash_holder_time: i32,
    float_duration: i32,
    // Point the move control steers to with its speed modifier.
    wanted: Option<(Vec3, f64)>,
    yya: f32,
    /// Home block and radius, like the vanilla mob home.
    pub home: Option<([i32; 3], i32)>,
    tempt: Option<i32>,
    calm_down: i32,
    look_cooldown: i32,
    look_at: Vec3,
    baby: BabyBrain,
}

// Memories and running behaviours of the ghastling brain.
#[derive(Debug, Clone, Default)]
struct BabyBrain {
    temptation_cooldown: i32,
    tempted_by: Option<i32>,
    panic: i32,
    walk: Option<Walk>,
    look: Option<i32>,
}

// A walk target, a point or an entity to follow.
#[derive(Debug, Clone, Copy)]
struct Walk {
    to: Vec3,
    speed: f64,
    close: i32,
    follow: Option<i32>,
}

/// True for items that tempt a happy ghast, the food alone for babies and harnessed ones.
pub fn tempts(item: i32, food_only: bool) -> bool {
    let tag = if food_only {
        "minecraft:happy_ghast_food"
    } else {
        "minecraft:happy_ghast_tempt_items"
    };
    super::sulfur::item_in_tag(tag, item)
        || !food_only && super::sulfur::item_in_tag("minecraft:harnesses", item)
}

fn block_of(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

fn is_air(state: u32) -> bool {
    magnetite_data::blocks::is_air_state(state)
}

// Ghasts fly through blocks without collision unless the block is a fluid or one they avoid.
fn passable(state: u32) -> bool {
    if is_air(state) {
        return true;
    }
    if super::control::in_block_tag(state, "minecraft:happy_ghast_avoids") {
        return false;
    }
    if magnetite_data::blocks::fluid(state) != magnetite_data::blocks::Fluid::None {
        return false;
    }
    magnetite_data::blocks::collision_boxes(state).is_empty()
}

fn area_passable(level: &impl Level, area: &Aabb, skip: Option<&Aabb>) -> bool {
    let (x0, x1) = (mth::floor(area.min.x), mth::floor(area.max.x));
    let (y0, y1) = (mth::floor(area.min.y), mth::floor(area.max.y));
    let (z0, z1) = (mth::floor(area.min.z), mth::floor(area.max.z));
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let cell = Aabb::new(
                    Vec3::new(x as f64, y as f64, z as f64),
                    Vec3::new(x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0),
                );
                if skip.is_some_and(|s| s.intersects(&cell)) {
                    continue;
                }
                if !passable(level.block(x, y, z)) {
                    return false;
                }
            }
        }
    }
    true
}

impl<P> Entity<P> {
    /// True for a happy ghast or ghastling.
    pub fn is_happy_ghast(&self) -> bool {
        self.kind.name == "minecraft:happy_ghast"
    }

    /// Happy ghast state.
    pub fn ghast_state(&self) -> Option<&GhastState> {
        match self.mob()?.x.behaviour.as_deref()? {
            super::kinds::Behaviour::HappyGhast(g) => Some(g),
            _ => None,
        }
    }

    fn ghast(&mut self) -> &mut GhastState {
        let m = self.m();
        if !matches!(
            m.x.behaviour.as_deref(),
            Some(super::kinds::Behaviour::HappyGhast(_))
        ) {
            m.x.behaviour = Some(Box::new(
                super::kinds::Behaviour::HappyGhast(Box::default()),
            ));
        }
        match m.x.behaviour.as_deref_mut() {
            Some(super::kinds::Behaviour::HappyGhast(g)) => g,
            _ => unreachable!("happy ghast state was just set"),
        }
    }

    fn is_baby(&self) -> bool {
        self.mob().is_some_and(|m| m.x.age < 0)
    }

    fn wears_harness(&self) -> bool {
        !self.equipment(super::equip::BODY).is_empty()
    }

    /// True while the ghast keeps still, like vanilla isOnStillTimeout.
    pub fn happy_ghast_still(&self) -> bool {
        self.ghast_state().is_some_and(|g| g.still_timeout > 0)
            || matches!(
                self.meta.get(STAYS_STILL.index),
                Some(MetaValue::Boolean(true))
            )
    }

    // Sets the still timeout and syncs the flag, a ghast that stops sends its exact position.
    fn set_still_timeout(&mut self, ticks: i32, fx: &mut Vec<Effect>) {
        let was = self.ghast().still_timeout;
        if was <= 0 && ticks > 0 {
            fx.push(Effect::Tracking {
                id: self.id,
                packet: super::encode(&magnetite_protocol::packets::play::EntityPositionSync {
                    id: self.id,
                    x: self.pos.x,
                    y: self.pos.y,
                    z: self.pos.z,
                    yaw: self.yaw,
                    pitch: self.pitch,
                    head_yaw: self.head_yaw,
                    on_ground: self.on_ground,
                }),
            });
        }
        self.ghast().still_timeout = ticks;
        let still = ticks > 0;
        if !matches!(self.meta.get(STAYS_STILL.index), Some(MetaValue::Boolean(b)) if *b == still) {
            self.meta.set(STAYS_STILL.index, MetaValue::Boolean(still));
        }
    }

    /// Sound name, volume and pitch of a happy ghast voice, ghastlings have their own.
    pub(crate) fn ghast_voice(&self, name: &str) -> Option<(String, f32, f32)> {
        let rest = name.strip_prefix("minecraft:entity.happy_ghast.")?;
        if self.is_baby() {
            Some((format!("minecraft:entity.ghastling.{rest}"), 1.0, 1.0))
        } else {
            Some((name.to_owned(), 4.0, 1.0))
        }
    }

    /// Ambient sound pause, six times longer while carrying riders.
    pub(crate) fn ghast_ambient_interval(&self) -> i32 {
        if self.is_vehicle() {
            super::AMBIENT_INTERVAL * 6
        } else {
            super::AMBIENT_INTERVAL
        }
    }

    /// A rider got on, like vanilla addPassenger. The harness goggles go down for the first one.
    pub fn happy_ghast_boarded(&mut self, first: bool, player_on_top: bool, fx: &mut Vec<Effect>) {
        if first {
            self.play_sound(
                "minecraft:entity.happy_ghast.harness_goggles_down",
                1.0,
                1.0,
                fx,
            );
        }
        if !player_on_top {
            self.set_still_timeout(0, fx);
        } else if self.ghast().still_timeout > MAX_STILL_TIMEOUT {
            self.set_still_timeout(MAX_STILL_TIMEOUT, fx);
        }
    }

    /// A rider got off, like vanilla removePassenger. The ghast holds still and forgets its home.
    pub fn happy_ghast_unboarded(&mut self, fx: &mut Vec<Effect>) {
        self.set_still_timeout(MAX_STILL_TIMEOUT, fx);
        if self.passengers.is_empty() {
            self.ghast().home = None;
            self.play_sound(
                "minecraft:entity.happy_ghast.harness_goggles_up",
                1.0,
                1.0,
                fx,
            );
        }
    }

    /// Grows up or turns baby, the ghast forgets its goals and brain, like ageBoundaryReached.
    pub(crate) fn happy_ghast_age_boundary(&mut self) {
        let baby = self.is_baby();
        let g = self.ghast();
        g.wanted = None;
        g.tempt = None;
        g.baby = BabyBrain::default();
        g.yya = 0.0;
        if baby {
            g.still_timeout = 0;
            self.meta.set(STAYS_STILL.index, MetaValue::Boolean(false));
        }
    }

    // Players above the ghast who are not riding one, like vanilla scanPlayerAboveGhast.
    fn player_above(&self, level: &impl Level) -> bool {
        let b = self.bbox();
        let area = Aabb::new(
            Vec3::new(
                b.min.x - 1.0,
                b.max.y - 9.999_999_747_378_752e-6,
                b.min.z - 1.0,
            ),
            Vec3::new(
                b.max.x + 1.0,
                b.max.y + (b.max.y - b.min.y) / 2.0,
                b.max.z + 1.0,
            ),
        );
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        near.iter().any(|n| {
            n.is_player
                && !level.spectator(n.id)
                && !level.player_motion(n.id).is_some_and(|(_, rides)| rides)
                && n.pos.x >= area.min.x
                && n.pos.x < area.max.x
                && n.pos.y >= area.min.y
                && n.pos.y < area.max.y
                && n.pos.z >= area.min.z
                && n.pos.z < area.max.z
        })
    }

    /// The server half of vanilla HappyGhast tick, the leash flag and the still countdown.
    pub(crate) fn happy_ghast_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let g = self.ghast();
        if g.leash_holder_time > 0 {
            g.leash_holder_time -= 1;
        }
        let holder = g.leash_holder_time > 0;
        if !matches!(self.meta.get(IS_LEASH_HOLDER.index), Some(MetaValue::Boolean(b)) if *b == holder)
        {
            self.meta
                .set(IS_LEASH_HOLDER.index, MetaValue::Boolean(holder));
        }
        let left = self.ghast().still_timeout;
        if left > 0 {
            let next = if self.age > STILL_GRACE {
                left - 1
            } else {
                left
            };
            self.set_still_timeout(next, fx);
        }
        if self.player_above(level) {
            self.set_still_timeout(MAX_STILL_TIMEOUT, fx);
        }
    }

    /// Notes a quad leash tied to this ghast, like vanilla notifyLeashHolder.
    pub fn happy_ghast_hold_leash(&mut self) {
        self.ghast().leash_holder_time = 5;
    }

    /// A lead pulled the ghast, it stops flying to its goal, like the setWait of onElasticLeashPull.
    pub(crate) fn happy_ghast_wait(&mut self) {
        self.ghast().wanted = None;
    }

    // The home follows the ghast while it roams free, like vanilla checkRestriction.
    fn check_restriction(&mut self) {
        if self.leash.is_some() || self.is_vehicle() {
            return;
        }
        let radius = if !self.is_baby() && !self.wears_harness() {
            64
        } else {
            32
        };
        let here = block_of(self.pos);
        let stale = match self.ghast().home {
            None => true,
            Some((c, r)) => {
                let reach = i64::from(radius + 16);
                dist_sqr(c, here) >= reach * reach || r != radius
            }
        };
        if stale {
            self.ghast().home = Some((here, radius));
        }
    }

    fn ghast_within_home(&mut self, p: Vec3) -> bool {
        match self.ghast().home {
            Some((c, r)) => dist_sqr(c, block_of(p)) < i64::from(r) * i64::from(r),
            None => true,
        }
    }

    /// Server AI of a happy ghast, the ghastling brain or the adult goals with both controls.
    pub(crate) fn happy_ghast_ai(&mut self, level: &impl Level, _fx: &mut Vec<Effect>) {
        let baby = self.is_baby();
        if baby {
            self.ghastling_brain(level);
        }
        self.check_restriction();
        if !baby {
            let full = (self.age as i64 + self.id as i64) % 2 == 0 || self.age <= 1;
            self.adult_goals(level, full);
            self.ghast_move_control(level);
            self.ghast_look_control();
        } else {
            self.flying_move_control();
            super::control::look_tick(self);
        }
    }

    // Float, tempt and float around goals of the adult, like vanilla registerGoals.
    fn adult_goals(&mut self, level: &impl Level, full: bool) {
        let still = self.happy_ghast_still();
        // The float goal keeps it above water unless it stands still.
        if !still
            && (self.water_height > self.fluid_jump_threshold() || self.in_lava)
            && self.rng.next_float() < 0.8
        {
            self.m().jump_requested = true;
        }
        // The tempt goal locks movement while it runs and updates on full goal ticks.
        let food_only = self.wears_harness();
        let running = self.ghast().tempt.is_some();
        if !full {
            return;
        }
        let calm = self.ghast().calm_down;
        let player = if calm > 0 {
            self.ghast().calm_down = calm - 1;
            None
        } else {
            level
                .nearest_player(self.pos, TEMPT_RANGE)
                .filter(|p| !level.spectator(p.id))
                .filter(|p| level.holds(p.id, &|item| tempts(item, food_only)))
        };
        match player {
            Some(p) => {
                self.ghast().tempt = Some(p.id);
                let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                let g = self.ghast();
                g.look_at = eye;
                g.look_cooldown = 2;
                if self.pos.distance_sqr(p.pos) < 49.0 {
                    self.ghast().wanted = None;
                } else {
                    let k = self.rng.next_double();
                    let to = self.pos + (eye - self.pos) * k;
                    self.ghast().wanted = Some((to, 1.0));
                }
                return;
            }
            None if running => {
                let g = self.ghast();
                g.tempt = None;
                g.calm_down = 50;
                g.wanted = None;
            }
            None => {}
        }
        // Float around picks a new point once the old one is reached or far.
        let pick = match self.ghast().wanted {
            None => true,
            Some((w, _)) => {
                let d = w.distance_sqr(self.pos);
                !(1.0..=3600.0).contains(&d)
            }
        };
        if pick {
            let to = self.fly_to_position(level, WANDER_GROUND_DISTANCE);
            self.ghast().wanted = Some((to, 1.0));
        }
    }

    // A point near the ground within the home, like RandomFloatAroundGoal getSuitableFlyToPosition.
    fn fly_to_position(&mut self, level: &impl Level, distance: i32) -> Vec3 {
        let center = self.pos;
        let mut result = None;
        for _ in 0..64 {
            let p = self.random_float_pos(center);
            result = if self.ghast_within_home(p) {
                Some(p)
            } else {
                None
            };
            if let Some(p) = result
                && good_target(level, p, distance)
            {
                return p;
            }
        }
        let mut p = result.unwrap_or_else(|| self.random_float_pos(center));
        let b = block_of(p);
        let ty = magnetite_data::dims::type_of(self.dim);
        let (min, max) = (ty.min_y, ty.max_y());
        // Over open air the point goes as far down instead of up, like the heightmap check.
        let blocking = |y: i32| {
            let s = level.block(b[0], y, b[2]);
            magnetite_data::blocks::is_solid(s)
                || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
        };
        let clear_above = (b[1] - 1..=max).all(|y| !blocking(y));
        if clear_above && (min..b[1] - 1).any(blocking) {
            p.y = self.pos.y - (self.pos.y - p.y).abs();
        }
        p
    }

    fn random_float_pos(&mut self, c: Vec3) -> Vec3 {
        let mut r = || f64::from(self.rng.next_float() * 2.0 - 1.0) * 16.0;
        let (x, y, z) = (r(), r(), r());
        Vec3::new(c.x + x, c.y + y, c.z + z)
    }

    // Vanilla GhastMoveControl, careful about blocks and fluids, stopped while still.
    fn ghast_move_control(&mut self, level: &impl Level) {
        if self.happy_ghast_still() {
            self.ghast().wanted = None;
            let m = self.m();
            m.nav.stop();
            m.xxa = 0.0;
            m.zza = 0.0;
            m.speed = 0.0;
            self.ghast().yya = 0.0;
            self.vel = Vec3::ZERO;
            return;
        }
        let Some((to, _)) = self.ghast().wanted else {
            return;
        };
        let g = self.ghast();
        g.float_duration -= 1;
        if g.float_duration + 1 > 0 {
            return;
        }
        let extra = self.rng.next_int(5) + 2;
        self.ghast().float_duration += extra;
        let travel = to - self.pos;
        if self.can_reach(level, travel) {
            let speed = self.kind.attribute("flying_speed").unwrap_or(0.05) * 5.0 / 3.0;
            self.vel = self.vel + travel.normalize() * speed;
        } else {
            self.ghast().wanted = None;
        }
    }

    // The box at the goal and along the way must be free, like GhastMoveControl canReach.
    fn can_reach(&self, level: &impl Level, travel: Vec3) -> bool {
        let here = self.bbox();
        let there = here.move_by(travel);
        if !area_passable(level, &there.inflate(1.0, 1.0, 1.0), None) {
            return false;
        }
        let len = travel.length();
        let steps = len.ceil() as i32;
        for i in 1..steps {
            let at = here.move_by(travel * (f64::from(i) / len));
            if !area_passable(level, &at, Some(&here)) {
                return false;
            }
        }
        true
    }

    // Vanilla HappyGhastLookControl, square to the world while still, else face the way it moves.
    fn ghast_look_control(&mut self) {
        if self.happy_ghast_still() {
            let close = wrap_degrees_90(self.yaw);
            self.yaw -= close;
            self.head_yaw = self.yaw;
            return;
        }
        let g = self.ghast();
        if g.look_cooldown > 0 {
            g.look_cooldown -= 1;
            let d = g.look_at - self.pos;
            self.yaw = -(d.x.atan2(d.z) as f32) * 57.295_776;
        } else {
            self.yaw = -(self.vel.x.atan2(self.vel.z) as f32) * 57.295_776;
        }
        self.body_yaw = self.yaw;
        self.head_yaw = self.yaw;
    }

    // Vanilla FlyingMoveControl of the ghastling, turning at most ninety degrees a tick.
    fn flying_move_control(&mut self) {
        let Some((to, speed_mod)) = self.ghast().wanted.take() else {
            let m = self.m();
            m.zza = 0.0;
            self.ghast().yya = 0.0;
            return;
        };
        let d = to - self.pos;
        if d.length_sqr() < 2.500_000_277_905_201e-7 {
            self.m().zza = 0.0;
            self.ghast().yya = 0.0;
            return;
        }
        let target = (d.z.atan2(d.x) * 57.295_776_367_187_5) as f32 - 90.0;
        self.yaw = super::control::rotlerp(self.yaw, target, 90.0);
        let base = if self.on_ground {
            self.m().movement_speed()
        } else {
            self.kind.attribute("flying_speed").unwrap_or(0.05)
        };
        let speed = (speed_mod * base) as f32;
        let m = self.m();
        m.speed = speed;
        m.zza = speed;
        let h = (d.x * d.x + d.z * d.z).sqrt();
        if d.y.abs() > 1.0e-5 || h > 1.0e-5 {
            let pitch = -(d.y.atan2(h) * 57.295_776_367_187_5) as f32;
            self.pitch = super::control::rotlerp(self.pitch, pitch, 180.0);
            self.ghast().yya = if d.y > 0.0 { speed } else { -speed };
        }
    }

    /// Vanilla HappyGhast travel with travelFlying, then the slow healing of aiStep.
    pub(crate) fn happy_ghast_travel(
        &mut self,
        level: &impl Level,
        _tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        if self.m().jump_requested_now() && (self.in_water || self.in_lava) {
            self.vel.y += 0.039_999_999_105_930_33;
        }
        let speed = (self.kind.attribute("flying_speed").unwrap_or(0.05) * 5.0 / 3.0) as f32;
        let input = {
            let yya = self.ghast().yya;
            let m = self.m();
            Vec3::new(f64::from(m.xxa), f64::from(yya), f64::from(m.zza))
        };
        let scale = if self.in_water {
            0.800_000_011_920_929
        } else if self.in_lava {
            0.5
        } else {
            0.910_000_026_226_043_7
        };
        let add = super::living::input_vector(input, speed, self.yaw);
        self.vel = self.vel + add;
        let (moved, _) = self.move_self(level, self.vel, 0.0, true);
        self.movement_events(level, moved.movement, fx);
        self.fall_distance = 0.0;
        self.vel = self.vel * scale;
        self.needs_sync = self.needs_sync || self.vel.length_sqr() > 1.0e-6;
        self.continuous_heal(level);
    }

    // Heals a point every thirty seconds, or every second in clouds or rain, like continuousHeal.
    fn continuous_heal(&mut self, level: &impl Level) {
        let Some(m) = self.mob() else {
            return;
        };
        if !self.is_alive() || m.death_time != 0 || m.health == m.max_health {
            return;
        }
        let b = block_of(self.pos);
        let fast = self.in_clouds() || level.rain_at(b[0], b[1], b[2]);
        if self.age.is_multiple_of(if fast { 20 } else { 600 }) {
            self.heal_mob(1.0, crate::entity_events::regain::CUSTOM);
        }
    }

    // Inside the cloud layer of a world that draws clouds, like vanilla isInClouds.
    fn in_clouds(&self) -> bool {
        let ty = magnetite_data::dims::type_of(self.dim);
        let color = ty
            .attribute("minecraft:visual/cloud_color")
            .and_then(|v| v.as_str())
            .unwrap_or("#00000000");
        let alpha = color
            .strip_prefix('#')
            .filter(|c| c.len() == 8)
            .and_then(|c| u8::from_str_radix(&c[..2], 16).ok())
            .unwrap_or(0);
        let Some(bottom) = ty
            .attribute("minecraft:visual/cloud_height")
            .and_then(|v| v.as_f64())
        else {
            return false;
        };
        if alpha == 0 {
            return false;
        }
        let height = self.bbox().max.y - self.pos.y;
        self.pos.y + height >= bottom && self.pos.y <= bottom + 4.0
    }

    // The ghastling brain, panic, temptation, following and strolling, like HappyGhastAi.
    fn ghastling_brain(&mut self, level: &impl Level) {
        {
            let b = &mut self.ghast().baby;
            if b.temptation_cooldown > 0 {
                b.temptation_cooldown -= 1;
            }
        }
        // Swim keeps it up in fluids.
        if (self.water_height > self.fluid_jump_threshold() || self.in_lava)
            && self.rng.next_float() < 0.8
        {
            self.m().jump_requested = true;
        }
        let panic = self.ghast().baby.panic;
        if panic > 0 {
            self.ghast().baby.panic = panic - 1;
            if self.ghast().baby.walk.is_none() {
                let to = self.air_pos(level, 5, 4);
                self.ghast().baby.walk = to.map(|to| Walk {
                    to,
                    speed: 2.0,
                    close: 0,
                    follow: None,
                });
            }
        } else if super::goals::should_panic(self, level.tick()) {
            let b = &mut self.ghast().baby;
            b.walk = None;
            b.tempted_by = None;
            let d = self.rng.next_int(21);
            self.ghast().baby.panic = 100 + d;
        } else {
            self.ghastling_idle(level);
        }
        self.ghastling_walk(level);
    }

    fn ghastling_idle(&mut self, level: &impl Level) {
        // Follow temptation, a player holding snowballs.
        let cool = self.ghast().baby.temptation_cooldown > 0;
        let lure = if cool {
            None
        } else {
            level
                .nearest_player(self.pos, TEMPT_RANGE)
                .filter(|p| !level.spectator(p.id))
                .filter(|p| level.holds(p.id, &|item| tempts(item, true)))
        };
        match lure {
            Some(p) => {
                let close = self.pos.distance_sqr(p.pos) < 9.0;
                let b = &mut self.ghast().baby;
                b.tempted_by = Some(p.id);
                b.look = Some(p.id);
                let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                b.walk = if close {
                    None
                } else {
                    Some(Walk {
                        to: eye,
                        speed: 1.25,
                        close: 2,
                        follow: Some(p.id),
                    })
                };
                return;
            }
            None => {
                let b = &mut self.ghast().baby;
                if b.tempted_by.take().is_some() {
                    b.temptation_cooldown = 100;
                    b.walk = None;
                }
            }
        }
        if self.ghast().baby.walk.is_some() {
            return;
        }
        // Follow a visible player, then an adult happy ghast.
        let near = |e: &Self, at: Vec3| {
            let d = e.pos.distance_sqr(at);
            (9.0..17.0 * 17.0).contains(&d)
        };
        let player = level
            .nearest_player(self.pos, SENSE_RANGE)
            .filter(|p| !level.spectator(p.id))
            .filter(|p| {
                self.ghast_sees(level, Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z))
            });
        let leader = match player {
            Some(p) => Some((p.id, p.pos, p.eye_height)),
            None => self.nearest_adult(level),
        };
        if let Some((id, at, eye)) = leader
            && near(self, at)
        {
            let b = &mut self.ghast().baby;
            b.look = Some(id);
            b.walk = Some(Walk {
                to: Vec3::new(at.x, at.y + eye, at.z),
                speed: 1.1,
                close: 2,
                follow: Some(id),
            });
            return;
        }
        // Random flight, the look target walk only exists with a look target.
        let look = self.ghast().baby.look;
        let use_look = look.is_some() && self.rng.next_bool();
        let target = if use_look {
            look.and_then(|id| level.player(id).or_else(|| level.living(id)))
                .map(|p| (p.pos, Some(p.id)))
        } else {
            self.air_pos(level, 10, 7).map(|p| (p, None))
        };
        if let Some((to, follow)) = target {
            self.ghast().baby.walk = Some(Walk {
                to,
                speed: 1.0,
                close: if follow.is_some() { 3 } else { 0 },
                follow,
            });
        }
    }

    fn ghast_sees(&self, level: &impl Level, eye: Vec3) -> bool {
        let from = Vec3::new(self.pos.x, self.pos.y + self.eye_height(), self.pos.z);
        self.clip(level, from, eye).is_none()
    }

    fn nearest_adult(&self, level: &impl Level) -> Option<(i32, Vec3, f64)> {
        let mut near = Vec::new();
        let area = self.bbox().inflate(SENSE_RANGE, SENSE_RANGE, SENSE_RANGE);
        level.entities_near(&area, &mut near);
        let pos = self.pos;
        near.iter()
            .filter(|n| n.id != self.id && n.alive && n.adult && n.kind == self.kind.id)
            .filter(|n| n.pos.distance_sqr(pos) < SENSE_RANGE * SENSE_RANGE)
            .min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
            .map(|n| (n.id, n.pos, f64::from(self.kind.eye_height)))
    }

    // An empty block near the ghastling, like AirAndWaterRandomPos.
    fn air_pos(&mut self, level: &impl Level, h: i32, v: i32) -> Option<Vec3> {
        for _ in 0..10 {
            let dx = self.rng.next_int(2 * h + 1) - h;
            let dy = self.rng.next_int(2 * v + 1) - v;
            let dz = self.rng.next_int(2 * h + 1) - h;
            let b = block_of(self.pos);
            let at = [b[0] + dx, b[1] + dy, b[2] + dz];
            if !self.ghast_within_home(Vec3::new(
                f64::from(at[0]),
                f64::from(at[1]),
                f64::from(at[2]),
            )) {
                continue;
            }
            if is_air(level.block(at[0], at[1], at[2])) {
                return Some(Vec3::new(
                    f64::from(at[0]) + 0.5,
                    f64::from(at[1]),
                    f64::from(at[2]) + 0.5,
                ));
            }
        }
        None
    }

    // Walks toward the walk target and looks at the look target, like MoveToTargetSink.
    fn ghastling_walk(&mut self, level: &impl Level) {
        if let Some(id) = self.ghast().baby.look {
            match level.player(id).or_else(|| level.living(id)) {
                Some(p) => {
                    let eye = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
                    self.m().look.set_look_at(eye);
                }
                None => self.ghast().baby.look = None,
            }
        }
        let Some(mut w) = self.ghast().baby.walk else {
            return;
        };
        if let Some(id) = w.follow {
            match level.player(id).or_else(|| level.living(id)) {
                Some(p) => w.to = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z),
                None => {
                    self.ghast().baby.walk = None;
                    return;
                }
            }
        }
        let (a, b) = (block_of(w.to), block_of(self.pos));
        let manhattan = (0..3).map(|i| (a[i] - b[i]).abs()).sum::<i32>();
        if manhattan <= w.close {
            self.ghast().baby.walk = None;
            return;
        }
        self.ghast().baby.walk = Some(w);
        self.ghast().wanted = Some((w.to, w.speed));
    }

    /// Writes the still timeout and home, like vanilla addAdditionalSaveData.
    pub(crate) fn save_happy_ghast(&self, tag: &mut Compound) {
        let Some(g) = self.ghast_state() else {
            return;
        };
        tag.insert("still_timeout".into(), Tag::Int(g.still_timeout));
        if let Some((p, r)) = g.home {
            tag.insert("home_pos".into(), Tag::IntArray(p.to_vec()));
            tag.insert("home_radius".into(), Tag::Int(r));
        }
    }

    /// Reads what save_happy_ghast wrote.
    pub(crate) fn load_happy_ghast(&mut self, tag: &Compound) {
        let still = tag.get("still_timeout").and_then(Tag::as_i64).unwrap_or(0) as i32;
        let home = match (
            tag.get("home_pos"),
            tag.get("home_radius").and_then(Tag::as_i64),
        ) {
            (Some(Tag::IntArray(a)), Some(r)) if a.len() == 3 => {
                Some(([a[0], a[1], a[2]], r as i32))
            }
            _ => None,
        };
        self.ghast().home = home;
        let mut fx = Vec::new();
        self.set_still_timeout(still, &mut fx);
    }
}

/// The angle off the nearest right angle, like vanilla Mth wrapDegrees90.
pub fn wrap_degrees_90(angle: f32) -> f32 {
    let mut a = angle % 90.0;
    if a >= 45.0 {
        a -= 90.0;
    }
    if a < -45.0 {
        a += 90.0;
    }
    a
}

// An air block with something solid within reach on some side, like isGoodTarget.
fn good_target(level: &impl Level, p: Vec3, distance: i32) -> bool {
    if distance <= 0 {
        return true;
    }
    let b = block_of(p);
    if !is_air(level.block(b[0], b[1], b[2])) {
        return false;
    }
    const DIRS: [[i32; 3]; 6] = [
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
    ];
    DIRS.iter().any(|d| {
        (1..distance)
            .any(|i| !is_air(level.block(b[0] + d[0] * i, b[1] + d[1] * i, b[2] + d[2] * i)))
    })
}
