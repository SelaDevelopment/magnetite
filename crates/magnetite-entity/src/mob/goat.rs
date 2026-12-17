// How goats ram and leap.

use super::breeze::jump_for_angle;
use super::control::in_block_tag;
use super::goals::{chosen, halt};
use super::random_pos::bottom_center;
use super::state::MobState;
use super::{nav, targets};
use crate::entity::{Effect, Entity, Level, NearEntity, NearPlayer};
use crate::entity_events::closest;
use crate::gameevent::containing;
use crate::item::new_item;
use crate::item_fn::members_into;
use crate::item_nbt::item_from_nbt;
use crate::math::Vec3;
use crate::mob::herd::HerdOp;
use crate::size::pose;
use crate::{GameOp, entity};
use magnetite_data::blocks;
use magnetite_data::entity_data::goat;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};
use serde_json::Value;

/// Ticks between two rams of a goat and of one that screams.
const RAM_PAUSE: [(i32, i32); 2] = [(600, 6000), (100, 300)];
/// Ticks between two leaps.
const LEAP_PAUSE: (i32, i32) = (600, 1200);
/// Blocks between a goat and its prey before it charges.
const RUN_UP: (i32, i32) = (4, 7);
/// Ticks a goat lowers its head before it charges.
const LOWERED: u32 = 20;
/// Ticks a goat looks for a place to charge from.
const PREPARE_TIME: u32 = 160;
/// Ticks a charge takes at most.
const CHARGE_TIME: u32 = 200;
/// Speed of a charge.
const CHARGE_SPEED: f64 = 3.0;
/// How far a goat sees its prey.
const SIGHT: f64 = 16.0;
/// Blocks a leap goes at most.
const LEAP_REACH: i32 = 5;
/// Ticks a goat crouches before it leaps.
const CROUCH: u32 = 40;
/// Ticks a goat flies at most.
const AIR_TIME: u32 = 100;
/// Ticks a goat looks for a place to leap to.
const LEAP_TRIES: i32 = 20;
/// Paths a goat checks in one tick.
const MOST_PATHS: i32 = 12;
/// Strength of a leap for each jump strength.
const LEAP_POWER: f64 = 3.5714288;
/// Angles of a leap in degrees.
const ANGLES: [i32; 4] = [65, 70, 75, 80];

/// Goals only goats have.
#[derive(Debug, Clone)]
pub(crate) enum GoatGoal {
    /// Runs into others.
    Ram(Ram),
    /// Leaps to a place it cannot walk to.
    Leap(Leap),
}

/// What a goat waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pause {
    /// The next ram.
    Ram,
    /// The next leap.
    Leap,
}

/// A goat on its way to run into somebody.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ram {
    // Age from which it rams again.
    ready: Option<u32>,
    prey: Option<i32>,
    // Block it charges from.
    from: [i32; 3],
    // Block its prey stood at.
    mark: [i32; 3],
    // Age when it reached its place.
    lowered: Option<u32>,
    // Age at the start of the search or charge.
    since: u32,
    // Where the charge ends.
    end: Option<Vec3>,
    // Way back along the charge.
    back: Vec3,
    // A victim a plugin chose.
    asked: Option<i32>,
}

/// A goat that gets ready to leap.
#[derive(Debug, Clone, Default)]
pub(crate) struct Leap {
    // Age from which it leaps again.
    ready: Option<u32>,
    from: Vec3,
    spots: Vec<([i32; 3], i32)>,
    tries: i32,
    // Speed of the leap and the place it goes to.
    jump: Option<(Vec3, Vec3)>,
    since: u32,
    aloft: bool,
}

impl GoatGoal {
    pub(super) fn ram() -> Self {
        GoatGoal::Ram(Ram::default())
    }

    pub(super) fn leap() -> Self {
        GoatGoal::Leap(Leap::default())
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            GoatGoal::Ram(_) => "ram",
            GoatGoal::Leap(_) => "long_jump",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            GoatGoal::Ram(_) => "RamGoal",
            GoatGoal::Leap(_) => "LongJumpGoal",
        }
    }

    /// True for a goat in the air.
    pub(super) fn firm(&self) -> bool {
        matches!(self, GoatGoal::Leap(l) if l.aloft)
    }

    /// Ticks before the goat does this again.
    pub(super) fn pause(&self, what: Pause, age: u32) -> Option<i32> {
        let ready = match (self, what) {
            (GoatGoal::Ram(r), Pause::Ram) => r.ready,
            (GoatGoal::Leap(l), Pause::Leap) => l.ready,
            _ => return None,
        };
        Some(ready.map_or(0, |at| at.saturating_sub(age) as i32))
    }

    /// Sets the ticks before the goat does this again.
    pub(super) fn set_pause(&mut self, what: Pause, age: u32, ticks: i32) {
        let at = Some(age.saturating_add(ticks.max(0) as u32));
        match (self, what) {
            (GoatGoal::Ram(r), Pause::Ram) => r.ready = at,
            (GoatGoal::Leap(l), Pause::Leap) => l.ready = at,
            _ => {}
        }
    }

    /// Ends the pause before the first ram.
    #[cfg(test)]
    pub(super) fn make_ready(&mut self) {
        if let GoatGoal::Ram(r) = self {
            r.ready = Some(0);
        }
    }

    /// Sends the goat at a victim without a run up.
    pub(super) fn aim(&mut self, victim: i32) -> bool {
        match self {
            GoatGoal::Ram(r) => {
                r.asked = Some(victim);
                true
            }
            GoatGoal::Leap(_) => false,
        }
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            GoatGoal::Ram(r) => r.can_use(e, level),
            GoatGoal::Leap(l) => l.can_use(e, level),
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&mut self, e: &Entity<P>, level: &impl Level) -> bool {
        match self {
            GoatGoal::Ram(r) => {
                let (alive, limit) = match r.end {
                    Some(_) => (true, CHARGE_TIME),
                    None => {
                        let prey = r.prey.and_then(|id| level.entity(id));
                        (prey.is_some_and(|p| p.alive), PREPARE_TIME)
                    }
                };
                let runs = r.prey.is_some() && alive && e.age.saturating_sub(r.since) <= limit;
                r.asked.is_some() || runs
            }
            GoatGoal::Leap(l) => {
                let ready = l.tries > 0 && (l.jump.is_some() || !l.spots.is_empty());
                if l.aloft {
                    !e.on_ground && e.age.saturating_sub(l.since) <= CROUCH + AIR_TIME
                } else {
                    ready && e.pos == l.from && !e.in_water
                }
            }
        }
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>) {
        match self {
            GoatGoal::Ram(r) => r.since = e.age,
            GoatGoal::Leap(l) => l.start(e),
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
        match self {
            GoatGoal::Ram(r) => {
                if r.prey.is_some() || r.end.is_some() {
                    let (short, long) = e.ram_pause();
                    let pause = match r.end {
                        Some(_) => e.rng.int_between(short, long),
                        None => short,
                    };
                    r.finish(e, pause, fx);
                }
                halt(e);
            }
            GoatGoal::Leap(l) => l.stop(e, fx),
        }
    }

    /// Runs the goal.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            GoatGoal::Ram(r) => {
                r.charge_asked(e, level);
                if r.end.is_some() {
                    r.charge(e, level, fx);
                } else {
                    r.prepare(e, level, fx);
                }
            }
            GoatGoal::Leap(l) => l.tick(e, level, fx),
        }
    }
}

impl Ram {
    fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if self.asked.is_some() {
            return true;
        }
        // A goat in love keeps its head up.
        if e.m().x.love > 0 {
            return false;
        }
        let (short, long) = e.ram_pause();
        if self.ready.is_none() {
            let (short, long) = RAM_PAUSE[0];
            self.ready = Some(e.age + e.rng.int_between(short, long) as u32);
        }
        if self.ready.is_some_and(|at| e.age < at) {
            return false;
        }
        // It looks again after the shortest pause.
        self.ready = Some(e.age + short.min(long) as u32);
        let Some(prey) = nearest_prey(e, level) else {
            return false;
        };
        let Some(prey) = chosen(e, level, prey, closest(level, prey)) else {
            return false;
        };
        self.prey = Some(prey);
        self.take_place(e, level)
    }

    // Finds a block to charge from. False when there is none.
    fn take_place<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        self.lowered = None;
        let prey = self.prey.and_then(|id| level.entity(id));
        let place = prey.and_then(|p| {
            self.mark = containing(p.pos.to_array());
            run_up(e, level, self.mark)
        });
        match place {
            Some(from) => self.from = from,
            None => self.prey = None,
        }
        place.is_some()
    }

    fn finish<P>(&mut self, e: &mut Entity<P>, pause: i32, fx: &mut Vec<Effect>) {
        e.broadcast_event(59, fx);
        self.ready = Some(e.age + pause.max(0) as u32);
        self.prey = None;
        self.end = None;
        self.lowered = None;
    }

    // Walks to its place and lowers the head.
    fn prepare<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(prey) = self.prey.and_then(|id| level.entity(id)) else {
            return;
        };
        let eyes = Vec3::new(0.0, f64::from(prey.size.eye), 0.0);
        e.m().look.look_at_by(prey.pos + eyes, 45.0, 90.0);
        if containing(prey.pos.to_array()) != self.mark {
            e.broadcast_event(59, fx);
            e.m().nav.stop();
            if !self.take_place(e, level) {
                let (short, _) = e.ram_pause();
                self.finish(e, short, fx);
            }
            return;
        }
        if e.block_pos() != self.from {
            if e.m().nav.is_done()
                && let Some(path) = way_to(e, level, self.from)
            {
                nav::follow_path(e, path, 1.25);
            }
            return;
        }
        let now = e.age;
        let since = *self.lowered.get_or_insert_with(|| {
            e.broadcast_event(58, fx);
            now
        });
        if now - since < LOWERED {
            return;
        }
        let edge = |i: usize| 0.5 * f64::from((self.mark[i] - self.from[i]).signum());
        self.rush(
            e,
            level,
            bottom_center(self.mark) + Vec3::new(edge(0), 0.0, edge(2)),
        );
        let pitch = e.voice_pitch();
        e.play_sound(e.goat_sound(PREPARE), 1.0, pitch, fx);
    }

    // Runs off to the end of the charge.
    fn rush<P>(&mut self, e: &mut Entity<P>, level: &impl Level, end: Vec3) {
        let at = e.block_pos();
        let back = Vec3::new(f64::from(at[0]) - end.x, 0.0, f64::from(at[2]) - end.z);
        self.back = back.normalize();
        self.end = Some(end);
        self.since = e.age;
        nav::move_to(e, level, end, CHARGE_SPEED);
    }

    fn charge_asked<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        if let Some(at) = self.asked.take().and_then(|id| level.entity(id)) {
            self.prey = Some(at.id);
            self.rush(e, level, at.pos);
        }
    }

    fn charge<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let (short, long) = e.ram_pause();
        let pause = e.rng.int_between(short, long);
        let mut near = Vec::new();
        level.entities_near(&e.bbox(), &mut near);
        let body = e.bbox();
        let hit = near
            .iter()
            .find(|n| n.bbox().intersects(&body) && prey(e, level, n));
        if let Some(victim) = hit {
            let boost = e.mob_effect_level("speed") - e.mob_effect_level("slowness");
            let speed = (e.m().speed * 1.65).clamp(0.2, 3.0) + 0.25 * boost as f32;
            let force = if e.is_young() { 1.0 } else { 2.5 };
            fx.push(Effect::Game(GameOp::Herd(HerdOp::Ram {
                goat: e.id,
                victim: victim.id,
                damage: e.m().x.attack,
                power: speed * force,
                yaw: (self.back.x.atan2(-self.back.z) * 57.2957763671875) as f32,
            })));
            self.finish(e, pause, fx);
            e.play_sound(e.goat_sound(IMPACT), 1.0, 1.0, fx);
        } else if hits_hard_block(e, level) {
            e.play_sound(e.goat_sound(IMPACT), 1.0, 1.0, fx);
            if e.drop_horn(fx) {
                e.play_sound("minecraft:entity.goat.horn_break", 1.0, 1.0, fx);
            }
            self.finish(e, pause, fx);
        } else if e.m().nav.is_done() {
            self.finish(e, pause, fx);
        }
    }
}

// True for whom a goat runs into.
fn prey<P>(e: &Entity<P>, level: &impl Level, n: &NearEntity) -> bool {
    let name = entity::kind_name(n.kind);
    n.id != e.id
        && n.alive
        && n.attackable
        && n.kind != e.kind.id
        && entity::is_living_kind(n.kind)
        && (name != "minecraft:armor_stand" || level.mob_griefing())
        && targets::sees(
            e,
            level,
            &NearPlayer {
                id: n.id,
                pos: n.pos,
                eye_height: f64::from(n.size.eye),
                attackable: n.attackable,
            },
        )
}

fn nearest_prey<P>(e: &Entity<P>, level: &impl Level) -> Option<i32> {
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(SIGHT, SIGHT, SIGHT), &mut near);
    near.sort_by(|a, b| {
        let far = |n: &NearEntity| n.pos.distance_sqr(e.pos);
        far(a).total_cmp(&far(b))
    });
    near.iter().find(|n| prey(e, level, n)).map(|n| n.id)
}

// The closest block in line with the prey that the goat can walk to.
fn run_up<P>(e: &mut Entity<P>, level: &impl Level, mark: [i32; 3]) -> Option<[i32; 3]> {
    let walkable = |p: [i32; 3]| {
        let below = level.block(p[0], p[1] - 1, p[2]);
        blocks::is_solid_render(below) && !nav::has_malus(level, p)
    };
    if !walkable(mark) {
        return None;
    }
    let mut places: Vec<[i32; 3]> = [[0, -1], [1, 0], [0, 1], [-1, 0]]
        .into_iter()
        .filter_map(|[x, z]| {
            let at = |n: i32| [mark[0] + x * n, mark[1], mark[2] + z * n];
            let free = (1..=RUN_UP.1).take_while(|n| walkable(at(*n))).last()?;
            (free >= RUN_UP.0).then(|| at(free))
        })
        .collect();
    let here = e.block_pos();
    let far = |p: &[i32; 3]| (0..3).map(|i| (p[i] - here[i]).pow(2)).sum::<i32>();
    places.sort_by_key(far);
    places.into_iter().find(|p| can_walk_to(e, level, *p))
}

fn can_walk_to<P>(e: &mut Entity<P>, level: &impl Level, p: [i32; 3]) -> bool {
    e.block_pos() == p || way_to(e, level, p).is_some()
}

// A path that ends on the very block.
fn way_to<P>(e: &mut Entity<P>, level: &impl Level, p: [i32; 3]) -> Option<Vec<[i32; 3]>> {
    let mut path = nav::plan(e, level, bottom_center(p))?;
    let last = *path.last()?;
    let beside = (last[0] - p[0]).abs() + (last[2] - p[2]).abs() <= 1;
    if last != p {
        path.push(p);
    }
    (beside && last[1] == p[1]).then_some(path)
}

// True when a block in the way snaps a horn.
fn hits_hard_block<P>(e: &Entity<P>, level: &impl Level) -> bool {
    let way = Vec3::new(e.vel.x, 0.0, e.vel.z).normalize();
    let p = containing((e.pos + way).to_array());
    (0..2).any(|up| {
        let state = level.block(p[0], p[1] + up, p[2]);
        in_block_tag(state, "minecraft:snaps_goat_horn")
    })
}

impl Leap {
    fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let pause = e.rng.int_between(LEAP_PAUSE.0, LEAP_PAUSE.1) as u32;
        let ready = *self.ready.get_or_insert(e.age + pause);
        if e.age < ready || !e.m().nav.is_done() {
            return false;
        }
        let p = e.block_pos();
        let here = blocks::block_of_state(level.block(p[0], p[1], p[2]));
        let sticky = here.is_some_and(|b| b.name == "minecraft:honey_block");
        if !e.on_ground || e.in_water || e.in_lava || sticky {
            self.ready = Some(e.age + pause / 2);
            return false;
        }
        true
    }

    fn start<P>(&mut self, e: &Entity<P>) {
        const R: i32 = LEAP_REACH;
        self.from = e.pos;
        self.tries = LEAP_TRIES;
        self.jump = None;
        self.aloft = false;
        let here = e.block_pos();
        let around =
            (-R..=R).flat_map(|z| (-R..=R).flat_map(move |y| (-R..=R).map(move |x| [x, y, z])));
        self.spots = around
            .filter(|d| d[0] != 0 || d[2] != 0)
            .map(|d| {
                let weight = d.iter().map(|v| v * v).sum();
                ([here[0] + d[0], here[1] + d[1], here[2] + d[2]], weight)
            })
            .collect();
    }

    fn stop<P>(&mut self, e: &mut Entity<P>, fx: &mut Vec<Effect>) {
        let pause = e.rng.int_between(LEAP_PAUSE.0, LEAP_PAUSE.1) as u32;
        self.ready = Some(e.age + if self.aloft { pause } else { pause / 2 });
        self.spots.clear();
        self.jump = None;
        if std::mem::take(&mut self.aloft) {
            if e.on_ground {
                e.vel = e
                    .vel
                    .multiply(0.10000000149011612, 1.0, 0.10000000149011612);
                e.play_sound("minecraft:entity.goat.step", 2.0, 1.0, fx);
            }
            e.m().x.leaps = false;
            e.take_pose(pose::STANDING);
        }
    }

    fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.aloft {
            return;
        }
        let Some((speed, to)) = self.jump else {
            self.tries -= 1;
            self.jump = self.pick(e, level);
            self.since = e.age;
            return;
        };
        e.m().look.look_at_by(to, 45.0, 90.0);
        if e.age - self.since < CROUCH {
            return;
        }
        e.yaw = e.body_yaw;
        let boost = 0.1 * f64::from(e.mob_effect_level("jump_boost"));
        let length = speed.length();
        e.vel = speed * ((length + boost) / length);
        e.needs_sync = true;
        e.m().x.leaps = true;
        self.aloft = true;
        e.take_pose(pose::LONG_JUMPING);
        e.play_sound(e.goat_sound(LEAP), 1.0, 1.0, fx);
    }

    // Draws places until the goat can leap to one but not walk there.
    fn pick<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> Option<(Vec3, Vec3)> {
        let mut paths = 0;
        while paths < MOST_PATHS {
            let total: i32 = self.spots.iter().map(|s| s.1).sum();
            if total <= 0 {
                break;
            }
            let mut left = e.rng.next_int(total);
            let drawn = self.spots.iter().position(|s| {
                left -= s.1;
                left < 0
            })?;
            let (p, _) = self.spots.swap_remove(drawn);
            let below = level.block(p[0], p[1] - 1, p[2]);
            if !blocks::is_solid_render(below) || nav::has_malus(level, p) {
                continue;
            }
            let to = bottom_center(p) + Vec3::new(0.0, 0.5, 0.0);
            let Some(speed) = leap_speed(e, level, to) else {
                continue;
            };
            paths += 1;
            if !can_walk_to(e, level, p) {
                return Some((speed, to));
            }
        }
        None
    }
}

// The speed that carries a goat to a place along a free way.
fn leap_speed<P>(e: &mut Entity<P>, level: &impl Level, to: Vec3) -> Option<Vec3> {
    let mut angles = ANGLES;
    for i in (1..angles.len()).rev() {
        angles.swap(i, e.rng.next_int(i as i32 + 1) as usize);
    }
    let max = (e.m().jump_strength * LEAP_POWER) as f32;
    let gravity = e.m().gravity;
    angles.into_iter().find_map(|angle| {
        let speed = jump_for_angle(e.pos, to, max, angle, gravity)?;
        flies_freely(e, level, speed, to).then_some(speed)
    })
}

// True when no block is in the way of a leap.
fn flies_freely<P>(e: &Entity<P>, level: &impl Level, speed: Vec3, to: Vec3) -> bool {
    let size = e.size_in(pose::LONG_JUMPING);
    let gravity = e.mob().map_or(0.08, |m| m.gravity);
    let across = |v: Vec3| v.horizontal_distance_sqr().sqrt();
    let real = speed * (1.0 / 0.949999988079071);
    let ticks = (across(to - e.pos) - 0.5) / across(real);
    let steps = (ticks * 4.0).ceil().max(1.0) as i32;
    (1..steps).all(|i| {
        let t = ticks * f64::from(i) / f64::from(steps);
        let drop = Vec3::new(0.0, gravity * t * t * 0.5, 0.0);
        e.no_collision(level, &size.at(e.pos + real * t - drop))
    })
}

const PREPARE: [&str; 2] = [
    "minecraft:entity.goat.prepare_ram",
    "minecraft:entity.goat.screaming.prepare_ram",
];
const IMPACT: [&str; 2] = [
    "minecraft:entity.goat.ram_impact",
    "minecraft:entity.goat.screaming.ram_impact",
];
const LEAP: [&str; 2] = [
    "minecraft:entity.goat.long_jump",
    "minecraft:entity.goat.screaming.long_jump",
];

impl MobState {
    /// Damage of a fall that goats and frogs do not feel.
    pub(super) fn sure_feet(&self) -> i32 {
        match self.name {
            "goat" => 10,
            "frog" => 5,
            _ => 0,
        }
    }
}

impl<P> Entity<P> {
    /// A grown goat hits harder than a kid.
    pub(super) fn goat_grows(&mut self) {
        let hit = if self.is_young() { 1.0 } else { 2.0 };
        self.set_mob_attribute_base("attack_damage", hit);
    }

    fn goat_sound(&self, which: [&'static str; 2]) -> &'static str {
        which[usize::from(self.goat_screams())]
    }

    fn ram_pause(&self) -> (i32, i32) {
        RAM_PAUSE[usize::from(self.goat_screams())]
    }

    // A grown goat loses one of its horns.
    fn drop_horn(&mut self, fx: &mut Vec<Effect>) -> bool {
        let has = |at: u8| !matches!(self.meta.get(at), Some(MetaValue::Boolean(false)));
        let horns = [
            goat::DATA_HAS_LEFT_HORN.index,
            goat::DATA_HAS_RIGHT_HORN.index,
        ];
        let lost = match horns.map(has) {
            _ if self.is_young() => return false,
            [false, false] => return false,
            [true, false] => horns[0],
            [false, true] => horns[1],
            [true, true] => horns[usize::from(!self.rng.next_bool())],
        };
        self.meta.set(lost, MetaValue::Boolean(false));
        let mut throw = |low: f32, high: f32| f64::from(low + self.rng.next_float() * (high - low));
        let vel = Vec3::new(throw(-0.2, 0.2), throw(0.3, 0.7), throw(-0.2, 0.2));
        let rng = entity::entity_rng();
        let item = new_item(0, self.pos, self.horn(), Some(vel), 0, rng);
        fx.push(Effect::Spawn(Box::new(item)));
        true
    }

    // Every goat has horns with a tune of its own.
    fn horn(&self) -> ItemStack {
        let tag = if self.goat_screams() {
            "#minecraft:screaming_goat_horns"
        } else {
            "#minecraft:regular_goat_horns"
        };
        let mut tunes = Vec::new();
        members_into("instrument", &Value::from(tag), &mut tunes);
        let mut item = Compound::new();
        item.insert("id".into(), Tag::String("minecraft:goat_horn".into()));
        item.insert("count".into(), Tag::Int(1));
        if !tunes.is_empty() {
            let (high, low) = self.uuid.as_u64_pair();
            let hash = ((high ^ low) >> 32) as u32 ^ (high ^ low) as u32;
            let tune = &tunes[first_draw(hash, tunes.len() as i32) as usize];
            let mut parts = Compound::new();
            parts.insert("minecraft:instrument".into(), Tag::String(tune.clone()));
            item.insert("components".into(), Tag::Compound(parts));
        }
        item_from_nbt(&item).unwrap_or_else(ItemStack::empty)
    }
}

// The first bounded number of a linear congruential random with a seed.
fn first_draw(seed: u32, bound: i32) -> i32 {
    const FACTOR: u64 = 0x5_DEEC_E66D;
    const MASK: u64 = (1 << 48) - 1;
    let seed = i64::from(seed as i32) as u64;
    let state = ((seed ^ FACTOR) & MASK)
        .wrapping_mul(FACTOR)
        .wrapping_add(11)
        & MASK;
    let bits = (state >> 17) as i64;
    let bound = i64::from(bound);
    if bound & (bound - 1) == 0 {
        ((bound * bits) >> 31) as i32
    } else {
        (bits % bound) as i32
    }
}

#[cfg(test)]
#[path = "goat_tests.rs"]
mod tests;
