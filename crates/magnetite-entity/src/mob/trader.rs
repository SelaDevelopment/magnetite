// Goals of the wandering trader, its night drinks, trading and fear of raiders and zombies.

use super::brain::{block_of, bottom_center, dist_sqr, near_center};
use super::brain_acts::{HALF_PI, has_malus, in_world, solid_render};
use super::nav;
use crate::entity::{Effect, Entity, Level, NearEntity};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Vec3};
use magnetite_data::blocks::{Fluid, fluid, is_solid};
use magnetite_data::entity_data::{entity as base, living_entity};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

// Speed of the calm goals.
const WALK: f64 = 0.35;
// Speed of fleeing and panic.
const FLEE: f64 = 0.5;
// Ticks a potion or milk takes, the default consume time.
const DRINK_TICKS: i32 = 32;
// Ticks the invisibility potion lasts.
const INVISIBILITY_TICKS: i32 = 3600;
// Shared flag bit of an invisible entity.
const INVISIBLE: i8 = 0x20;
// Living flag bit of an entity using an item.
const USING: i8 = 1;
// Living flag bit of an item used in the off hand.
const OFF_HAND: i8 = 2;

/// Mobs a wandering trader flees with how close they may come, like its AvoidEntityGoal list.
pub(crate) const THREATS: [(&[&str], f64); 7] = [
    (
        &[
            "minecraft:zombie",
            "minecraft:husk",
            "minecraft:drowned",
            "minecraft:zombie_villager",
            "minecraft:zombified_piglin",
        ],
        8.0,
    ),
    (&["minecraft:evoker"], 12.0),
    (&["minecraft:vindicator"], 8.0),
    (&["minecraft:vex"], 8.0),
    (&["minecraft:pillager"], 15.0),
    (&["minecraft:illusioner"], 12.0),
    (&["minecraft:zoglin"], 10.0),
];

/// Goals of a wandering trader with their running state.
#[derive(Debug, Clone)]
pub(crate) enum TraderGoal {
    /// Drinks invisibility at night or milk by day, like UseItemGoal.
    Drink { milk: bool },
    /// Stands still for the trading player, like TradeWithPlayerGoal.
    Trade,
    /// Runs from a threat, like AvoidEntityGoal.
    Avoid {
        threat: usize,
        path: Option<Vec<[i32; 3]>>,
    },
    /// Runs when hurt, like PanicGoal.
    Panic { to: Vec3 },
    /// Looks at the trading player, like LookAtTradingPlayerGoal.
    LookAtTrader { target: Option<i32>, time: i32 },
    /// Walks to its wander target, like WanderToPositionGoal.
    Wander,
    /// Walks back toward its home, like MoveTowardsRestrictionGoal.
    Restrict { to: Vec3 },
    /// Strolls about, like WaterAvoidingRandomStrollGoal.
    Stroll { to: Vec3 },
    /// Looks at a close player, like InteractGoal.
    Interact { target: Option<i32>, time: i32 },
    /// Looks at a mob now and then, like LookAtPlayerGoal for mobs.
    LookAtMob { target: Option<i32>, time: i32 },
}

// Goal tick delays are halved because goals update every other tick.
fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

// A potion of invisibility or a bucket of milk.
fn drink_stack(milk: bool) -> ItemStack {
    let mut c = Compound::new();
    let item = if milk {
        "minecraft:milk_bucket"
    } else {
        "minecraft:potion"
    };
    c.insert("id".into(), Tag::from(item));
    c.insert("count".into(), Tag::Int(1));
    if !milk {
        let mut contents = Compound::new();
        contents.insert("potion".into(), Tag::from("minecraft:invisibility"));
        let mut comps = Compound::new();
        comps.insert("minecraft:potion_contents".into(), Tag::Compound(contents));
        c.insert("components".into(), Tag::Compound(comps));
    }
    crate::item_nbt::item_from_nbt(&c).unwrap_or_else(ItemStack::empty)
}

fn item(name: &str) -> i32 {
    magnetite_data::registries::ITEM
        .id(name)
        .map_or(-1, |i| i as i32)
}

// Blocks in rings of growing manhattan distance, like BlockPos withinBoxByManhattanDistance.
fn by_manhattan(o: [i32; 3], rx: i32, ry: i32, rz: i32) -> Vec<[i32; 3]> {
    let max_depth = rx + ry + rz;
    let mut out = Vec::new();
    let (mut depth, mut max_x, mut max_y, mut x, mut y) = (0, 0, 0, 0, 0);
    loop {
        if y > max_y {
            x += 1;
            if x > max_x {
                depth += 1;
                if depth > max_depth {
                    return out;
                }
                max_x = rx.min(depth);
                x = -max_x;
            }
            max_y = ry.min(depth - x.abs());
            y = -max_y;
        }
        let z = depth - x.abs() - y.abs();
        if z <= rz {
            out.push([o[0] + x, o[1] + y, o[2] + z]);
            if z != 0 {
                out.push([o[0] + x, o[1] + y, o[2] - z]);
            }
        }
        y += 1;
    }
}

impl<P> Entity<P> {
    fn living_flags(&self) -> i8 {
        match self.meta.get(living_entity::DATA_LIVING_ENTITY_FLAGS.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    /// True while the mob drinks the item in its hand, like isUsingItem.
    pub fn using_item(&self) -> bool {
        self.living_flags() & USING != 0
    }

    /// True when the shared flags hide the entity, like isInvisible.
    pub fn invisible(&self) -> bool {
        matches!(
            self.meta.get(base::DATA_SHARED_FLAGS_ID.index),
            Some(MetaValue::Byte(b)) if b & INVISIBLE != 0
        )
    }

    /// Shows the mob using the item in its main hand or not, false when that was so already.
    pub(crate) fn show_using(&mut self, on: bool) -> bool {
        if self.using_item() == on {
            return false;
        }
        let flags = if on {
            (self.living_flags() | USING) & !OFF_HAND
        } else {
            self.living_flags() & !USING
        };
        self.meta.set(
            living_entity::DATA_LIVING_ENTITY_FLAGS.index,
            MetaValue::Byte(flags),
        );
        true
    }

    fn trader_state(&mut self) -> Option<&mut super::villager::Trading> {
        self.mob_mut()?.x.trading.as_deref_mut()
    }

    // Puts a drink in hand and starts drinking it, like UseItemGoal start and startUsingItem.
    fn start_drink(&mut self, milk: bool, fx: &mut Vec<Effect>) {
        self.set_equipment(super::equip::MAINHAND, drink_stack(milk));
        if !self.show_using(true) {
            return;
        }
        if let Some(t) = self.trader_state() {
            t.using = DRINK_TICKS;
        }
        self.game_event(GameEvent::ItemInteractStart, fx);
    }

    // Ends drinking, like stopUsingItem.
    fn stop_drinking(&mut self, fx: &mut Vec<Effect>) {
        if let Some(t) = self.trader_state() {
            t.using = 0;
        }
        if self.show_using(false) {
            self.game_event(GameEvent::ItemInteractFinish, fx);
        }
    }

    // The gulp of a drink, like Consumable emitParticlesAndSounds for a trader.
    fn drink_sound(&mut self, milk: bool, fx: &mut Vec<Effect>) {
        // The eat volume and pitch are drawn even for drinks.
        let _eat_volume = self.rng.next_bool();
        let _eat_pitch = 1.0 + 0.2 * (self.rng.next_float() - self.rng.next_float());
        let pitch = self.rng.next_float() * (1.0f32 - 0.9f32) + 0.9;
        let sound = if milk {
            "minecraft:entity.wandering_trader.drink_milk"
        } else {
            "minecraft:entity.wandering_trader.drink_potion"
        };
        self.play_sound(sound, 0.5, pitch, fx);
    }

    /// One tick of the drink in hand, like LivingEntity updatingUsingItem.
    pub(crate) fn tick_drink(&mut self, fx: &mut Vec<Effect>) {
        if !self.using_item() {
            return;
        }
        let held = self.equipment(super::equip::MAINHAND).item;
        let milk = held == item("milk_bucket");
        if !milk && held != item("potion") {
            self.stop_drinking(fx);
            return;
        }
        let left = self.trader_state().map_or(0, |t| t.using);
        let waited = (DRINK_TICKS as f32 * 0.21875) as i32;
        if DRINK_TICKS - left > waited && left % 4 == 0 {
            self.drink_sound(milk, fx);
        }
        if let Some(t) = self.trader_state() {
            t.using = left - 1;
        }
        if left - 1 == 0 {
            self.finish_drink(milk, fx);
        }
    }

    // Drinks up, like Consumable onConsume and completeUsingItem.
    fn finish_drink(&mut self, milk: bool, fx: &mut Vec<Effect>) {
        use crate::entity_events::{EffectCause, cause};
        self.drink_sound(milk, fx);
        if milk {
            self.clear_mob_effects_by(EffectCause::of(cause::MILK));
        } else if let Some(id) = magnetite_data::registries::MOB_EFFECT.id("invisibility") {
            let drink = EffectCause::of(cause::POTION_DRINK);
            self.add_mob_effect_by(
                crate::potion::EffectSpec {
                    effect: id as i32,
                    amplifier: 0,
                    duration: INVISIBILITY_TICKS,
                    ambient: false,
                    visible: true,
                    icon: true,
                },
                drink,
            );
        }
        self.game_event(GameEvent::Drink, fx);
        let left = if milk { "bucket" } else { "glass_bottle" };
        self.set_equipment(super::equip::MAINHAND, ItemStack::new(item(left), 1));
        self.stop_drinking(fx);
    }

    // Home block and radius of a wandering trader.
    fn trader_home(&self) -> Option<([i32; 3], i32)> {
        self.mob()?.x.trading.as_deref()?.home
    }

    // True when a block is inside the home radius, like isWithinHome.
    fn within_home(&self, p: [i32; 3]) -> bool {
        self.trader_home()
            .is_none_or(|(h, r)| dist_sqr(h, p) < i64::from(r) * i64::from(r))
    }

    // True when the home is near enough to limit random spots, like GoalUtils mobRestricted.
    fn home_limits(&self, h: f64) -> bool {
        self.trader_home()
            .is_some_and(|(c, r)| near_center(c, self.pos, f64::from(r) + h + 1.0))
    }

    // A block at an offset from the mob, pulled toward its home, like RandomPos.
    fn toward_home(&mut self, h: f64, d: [i32; 3]) -> [i32; 3] {
        let (mut xt, mut zt) = (f64::from(d[0]), f64::from(d[2]));
        if let Some((c, _)) = self.trader_home()
            && h > 1.0
        {
            let pull = self.rng.next_double() * h / 2.0;
            xt += if self.pos.x > f64::from(c[0]) {
                -pull
            } else {
                pull
            };
            let pull = self.rng.next_double() * h / 2.0;
            zt += if self.pos.z > f64::from(c[2]) {
                -pull
            } else {
                pull
            };
        }
        block_of(Vec3::new(
            xt + self.pos.x,
            f64::from(d[1]) + self.pos.y,
            zt + self.pos.z,
        ))
    }

    // One spot of DefaultRandomPos.
    fn default_spot(
        &mut self,
        level: &impl Level,
        h: i32,
        restrict: bool,
        d: [i32; 3],
    ) -> Option<[i32; 3]> {
        let p = self.toward_home(f64::from(h), d);
        let ok = in_world(self.dim, p)
            && (!restrict || self.within_home(p))
            && solid_render(level, [p[0], p[1] - 1, p[2]])
            && !has_malus(level, p);
        ok.then_some(p)
    }

    // One spot of LandRandomPos, lifted out of solid blocks.
    fn land_spot(
        &mut self,
        level: &impl Level,
        h: i32,
        restrict: bool,
        d: [i32; 3],
    ) -> Option<[i32; 3]> {
        let mut p = self.toward_home(f64::from(h), d);
        if !in_world(self.dim, p)
            || restrict && !self.within_home(p)
            || !solid_render(level, [p[0], p[1] - 1, p[2]])
        {
            return None;
        }
        let max_y = magnetite_data::dims::y_range(self.dim).1;
        if is_solid(level.block(p[0], p[1], p[2])) {
            p[1] += 1;
            while p[1] <= max_y && is_solid(level.block(p[0], p[1], p[2])) {
                p[1] += 1;
            }
        }
        let water = fluid(level.block(p[0], p[1], p[2])) == Fluid::Water;
        (!water && !has_malus(level, p)).then_some(p)
    }

    // Three random offsets, like RandomPos generateRandomDirection.
    fn random_offset(&mut self, h: i32, v: i32) -> [i32; 3] {
        let x = self.rng.next_int(2 * h + 1) - h;
        let y = self.rng.next_int(2 * v + 1) - v;
        let z = self.rng.next_int(2 * h + 1) - h;
        [x, y, z]
    }

    // A random spot, like DefaultRandomPos getPos. Every try draws and the first spot wins.
    fn trader_spot(&mut self, level: &impl Level, h: i32, v: i32) -> Option<Vec3> {
        let restrict = self.home_limits(f64::from(h));
        let mut found = None;
        for _ in 0..10 {
            let d = self.random_offset(h, v);
            let p = self.default_spot(level, h, restrict, d);
            found = found.or(p);
        }
        found.map(bottom_center)
    }

    // A random land spot, like LandRandomPos getPos.
    fn trader_land(&mut self, level: &impl Level, h: i32, v: i32) -> Option<Vec3> {
        let restrict = self.home_limits(f64::from(h));
        let mut found = None;
        for _ in 0..10 {
            let d = self.random_offset(h, v);
            let p = self.land_spot(level, h, restrict, d);
            found = found.or(p);
        }
        found.map(bottom_center)
    }

    // A spot within a quarter turn of a direction, like DefaultRandomPos getPosTowards.
    fn trader_spot_toward(
        &mut self,
        level: &impl Level,
        h: i32,
        v: i32,
        dir: Vec3,
    ) -> Option<Vec3> {
        let restrict = self.home_limits(f64::from(h));
        let mut found = None;
        for _ in 0..10 {
            let Some(d) = self.offset_toward(h, v, dir, HALF_PI) else {
                continue;
            };
            let p = self.default_spot(level, h, restrict, d);
            found = found.or(p);
        }
        found.map(bottom_center)
    }

    // True when a ray between the eyes hits no block, like hasLineOfSight.
    fn sees(&self, level: &impl Level, n: &NearEntity) -> bool {
        let eye = self.pos + Vec3::new(0.0, self.eye_height(), 0.0);
        let h = magnetite_data::entities::by_id(n.kind).map_or(0.0, |k| k.eye_height as f64);
        self.clip(level, eye, n.pos + Vec3::new(0.0, h, 0.0))
            .is_none()
    }

    // The nearest entity in an area passing a test and the targeting rules, like getNearestEntity.
    fn nearest_seen(
        &self,
        level: &impl Level,
        area: &Aabb,
        range: f64,
        from_eye: bool,
        keep: impl Fn(&NearEntity) -> bool,
    ) -> Option<NearEntity> {
        let mut found = Vec::new();
        level.entities_near(area, &mut found);
        let from = if from_eye {
            self.pos + Vec3::new(0.0, self.eye_height(), 0.0)
        } else {
            self.pos
        };
        let me = self.pos;
        // Sneaking, invisible or disguised mobs are seen closer, like TargetingConditions.
        let seen = |n: &NearEntity| (range * level.visibility(n.id, self.kind.id)).max(2.0);
        found
            .into_iter()
            .filter(|n| {
                n.id != self.id
                    && n.alive
                    && keep(n)
                    && n.pos.distance_sqr(me) <= seen(n).powi(2)
                    && !(n.is_player && level.spectator(n.id))
                    && self.sees(level, n)
            })
            .min_by(|a, b| {
                a.pos
                    .distance_sqr(from)
                    .total_cmp(&b.pos.distance_sqr(from))
            })
    }

    // A path away from the nearest threat of a kind, like AvoidEntityGoal canUse.
    pub(super) fn flee_path(&mut self, level: &impl Level, threat: usize) -> Option<Vec<[i32; 3]>> {
        let (names, dist) = THREATS[threat];
        let area = self.bbox().inflate(dist, 3.0, dist);
        let foe = self.nearest_seen(level, &area, dist, false, |n| {
            names.contains(&crate::entity::kind_name(n.kind))
                && magnetite_data::entities::by_id(n.kind)
                    .is_some_and(|k| Aabb::of_entity(n.pos, k.width, k.height).intersects(&area))
        })?;
        let to = self.trader_spot_toward(level, 16, 7, self.pos - foe.pos)?;
        if foe.pos.distance_sqr(to) < foe.pos.distance_sqr(self.pos) {
            return None;
        }
        nav::plan(self, level, to)
    }

    // Where a hurt trader runs, water when it burns, like PanicGoal canUse.
    fn panic_spot(&mut self, level: &impl Level) -> Option<Vec3> {
        let now = level.tick();
        let scared = self.m().last_damage.is_some_and(|(src, at)| {
            now.saturating_sub(at) <= 40 && src.is("minecraft:panic_causes")
        });
        if !scared {
            return None;
        }
        let me = self.my_block();
        let open =
            magnetite_data::blocks::collision_boxes(level.block(me[0], me[1], me[2])).is_empty();
        if self.m().x.fire_ticks > 0 && open {
            let water = by_manhattan(me, 5, 1, 5)
                .into_iter()
                .find(|p| fluid(level.block(p[0], p[1], p[2])) == Fluid::Water);
            if let Some(w) = water {
                return Some(Vec3::new(f64::from(w[0]), f64::from(w[1]), f64::from(w[2])));
            }
        }
        self.trader_spot(level, 5, 4)
    }

    // True while the trading player is close and the trader stands calm, like TradeWithPlayerGoal.
    fn trade_holds(&self, level: &impl Level) -> bool {
        let calm = self.is_alive()
            && !self.in_water
            && self.on_ground
            && self.mob().is_some_and(|m| m.hurt_time == 0);
        calm && self
            .trading_player()
            .and_then(|p| level.player(p))
            .is_some_and(|p| p.pos.distance_sqr(self.pos) <= 16.0)
    }

    // True when the wander target is farther than a distance from the block center.
    fn wander_far(&self, d: f64) -> bool {
        self.mob()
            .and_then(|m| m.x.trading.as_deref())
            .and_then(|t| t.wander_target)
            .is_some_and(|w| !near_center(w, self.pos, d))
    }

    // A random walk target, like WaterAvoidingRandomStrollGoal getPosition.
    fn stroll_spot(&mut self, level: &impl Level) -> Option<Vec3> {
        if self.in_water {
            return self
                .trader_land(level, 15, 7)
                .or_else(|| self.trader_spot(level, 10, 7));
        }
        if self.rng.next_float() >= 0.001 {
            self.trader_land(level, 10, 7)
        } else {
            self.trader_spot(level, 10, 7)
        }
    }

    // Dark outside in a world with a day, like isDarkOutside.
    fn dark_outside(&self, level: &impl Level) -> bool {
        self.dim == 0 && !level.is_day()
    }

    // Bright outside in a world with a day, like isBrightOutside.
    fn bright_outside(&self, level: &impl Level) -> bool {
        self.dim == 0 && level.is_day()
    }
}

// The goal can start.
pub(crate) fn can_use<P>(g: &mut TraderGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        TraderGoal::Drink { milk: true } => e.bright_outside(level) && e.invisible(),
        TraderGoal::Drink { milk: false } => e.dark_outside(level) && !e.invisible(),
        TraderGoal::Trade => e.trade_holds(level),
        TraderGoal::Avoid { threat, path } => {
            *path = e.flee_path(level, *threat);
            path.is_some()
        }
        TraderGoal::Panic { to } => match e.panic_spot(level) {
            Some(p) => {
                *to = p;
                true
            }
            None => false,
        },
        TraderGoal::LookAtTrader { target, .. } => {
            *target = e.trading_player();
            target.is_some()
        }
        TraderGoal::Wander => e.wander_far(2.0),
        TraderGoal::Restrict { to } => {
            let Some((home, _)) = e.trader_home() else {
                return false;
            };
            if e.within_home(e.my_block()) {
                return false;
            }
            let dir = bottom_center(home) - e.pos;
            match e.trader_spot_toward(level, 16, 7, dir) {
                Some(p) => {
                    *to = p;
                    true
                }
                None => false,
            }
        }
        TraderGoal::Stroll { to } => {
            if e.m().no_action_time >= 100 || e.rng.next_int(reduced(120)) != 0 {
                return false;
            }
            match e.stroll_spot(level) {
                Some(p) => {
                    *to = p;
                    true
                }
                None => false,
            }
        }
        TraderGoal::Interact { target, .. } => {
            if e.rng.next_float() >= 1.0 {
                return false;
            }
            let area = Aabb::new(e.pos, e.pos).inflate(3.0, 3.0, 3.0);
            *target = e
                .nearest_seen(level, &area, 3.0, true, |n| n.is_player)
                .map(|n| n.id);
            target.is_some()
        }
        TraderGoal::LookAtMob { target, .. } => {
            if e.rng.next_float() >= 0.02 {
                return false;
            }
            let area = e.bbox().inflate(8.0, 3.0, 8.0);
            *target = e
                .nearest_seen(level, &area, 8.0, true, |n| {
                    let name = crate::entity::kind_name(n.kind);
                    !n.is_player
                        && crate::entity::is_living_kind(n.kind)
                        && !matches!(name, "minecraft:armor_stand" | "minecraft:mannequin")
                        && magnetite_data::entities::by_id(n.kind).is_some_and(|k| {
                            Aabb::of_entity(n.pos, k.width, k.height).intersects(&area)
                        })
                })
                .map(|n| n.id);
            target.is_some()
        }
    }
}

// Look goals go on while the target lives in range and time is left.
fn looking<P>(e: &Entity<P>, level: &impl Level, target: Option<i32>, time: i32, r: f64) -> bool {
    target
        .and_then(|t| level.living(t))
        .is_some_and(|p| p.pos.distance_sqr(e.pos) <= r * r && time > 0)
}

// The running goal may go on.
pub(crate) fn can_continue<P>(g: &mut TraderGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        TraderGoal::Drink { .. } => e.using_item(),
        TraderGoal::Trade => e.trade_holds(level),
        TraderGoal::Avoid { .. }
        | TraderGoal::Panic { .. }
        | TraderGoal::Restrict { .. }
        | TraderGoal::Stroll { .. } => !e.m().nav.is_done(),
        TraderGoal::LookAtTrader { target, time } => looking(e, level, *target, *time, 8.0),
        TraderGoal::Interact { target, time } => looking(e, level, *target, *time, 3.0),
        TraderGoal::LookAtMob { target, time } => looking(e, level, *target, *time, 8.0),
        TraderGoal::Wander => e.wander_far(2.0),
    }
}

// The goal starts.
pub(crate) fn start<P>(
    g: &mut TraderGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        TraderGoal::Drink { milk } => e.start_drink(*milk, fx),
        TraderGoal::Trade => e.m().nav.stop(),
        TraderGoal::Avoid { path, .. } => {
            if let Some(p) = path.take() {
                nav::follow_path(e, p, FLEE);
            }
        }
        TraderGoal::Panic { to } => {
            nav::move_to(e, level, *to, FLEE);
        }
        TraderGoal::Restrict { to } | TraderGoal::Stroll { to } => {
            nav::move_to(e, level, *to, WALK);
        }
        TraderGoal::LookAtTrader { time, .. }
        | TraderGoal::Interact { time, .. }
        | TraderGoal::LookAtMob { time, .. } => *time = reduced(40 + e.rng.next_int(40)),
        TraderGoal::Wander => {}
    }
}

// The goal stops.
pub(crate) fn stop<P>(g: &mut TraderGoal, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
    match g {
        TraderGoal::Drink { milk } => {
            e.set_equipment(super::equip::MAINHAND, ItemStack::empty());
            let sound = if *milk {
                "minecraft:entity.wandering_trader.reappeared"
            } else {
                "minecraft:entity.wandering_trader.disappeared"
            };
            let pitch = e.rng.next_float() * 0.2 + 0.9;
            e.play_sound(sound, 1.0, pitch, fx);
        }
        TraderGoal::Trade => e.set_trading_player(None),
        TraderGoal::LookAtTrader { target, .. }
        | TraderGoal::Interact { target, .. }
        | TraderGoal::LookAtMob { target, .. } => *target = None,
        TraderGoal::Wander => {
            if let Some(t) = e.trader_state() {
                t.wander_target = None;
            }
            e.m().nav.stop();
        }
        TraderGoal::Stroll { .. } => e.m().nav.stop(),
        TraderGoal::Avoid { .. } | TraderGoal::Panic { .. } | TraderGoal::Restrict { .. } => {}
    }
}

// One tick of the running goal.
pub(crate) fn tick<P>(g: &mut TraderGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        TraderGoal::LookAtTrader { target, time }
        | TraderGoal::Interact { target, time }
        | TraderGoal::LookAtMob { target, time } => {
            if let Some(p) = target.and_then(|t| level.living(t)) {
                e.m()
                    .look
                    .set_look_at(p.pos + Vec3::new(0.0, p.eye_height, 0.0));
                *time -= 1;
            }
        }
        TraderGoal::Wander => {
            let Some(w) = e.trader_state().and_then(|t| t.wander_target) else {
                return;
            };
            if !e.m().nav.is_done() {
                return;
            }
            let to = Vec3::new(f64::from(w[0]), f64::from(w[1]), f64::from(w[2]));
            let to = if near_center(w, e.pos, 10.0) {
                to
            } else {
                (to - e.pos).normalize() * 10.0 + e.pos
            };
            nav::move_to(e, level, to, WALK);
        }
        _ => {}
    }
}
