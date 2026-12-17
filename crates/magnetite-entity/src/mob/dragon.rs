// The flight and the body parts and the damage and the death of the ender dragon.

use super::dragon_phases::{Phase, Route};
use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, GameOp};
use crate::entity_events::{Who, regain, regain_health};
use crate::fresh::Fresh;
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3, mth};
use crate::orb::OrbReason;
use crate::physics::BlockView;
use crate::potion::{CloudData, EffectSpec};
use crate::size::Size;
use magnetite_data::entity_data::area_effect_cloud;
use magnetite_protocol::types::{MetaValue, Particle, ParticleOptions};
use uuid::Uuid;

/// The entity type id area queries give to a part of the dragon.
pub const PART_KIND: u32 = u32::MAX;
/// How many parts the dragon has.
pub const PARTS: usize = 8;
pub(super) const HEAD: usize = 0;
const NECK: usize = 1;
const BODY: usize = 2;
const TAIL: usize = 3;
const WINGS: usize = 6;
// Width and height of every part.
const SIZES: [(f32, f32); PARTS] = [
    (1.0, 1.0),
    (3.0, 3.0),
    (5.0, 3.0),
    (2.0, 2.0),
    (2.0, 2.0),
    (2.0, 2.0),
    (4.0, 2.0),
    (4.0, 2.0),
];
/// Experience of the first dragon of a fight and of every other one.
pub const FIRST_WORTH: i32 = 12000;
const WORTH: i32 = 500;
const DEATH_TICKS: i32 = 200;
const DEATH_RISE: f64 = 0.10000000149011612;
/// The level event of a dying dragon.
pub const DEATH_EVENT: i32 = 1028;
const CRYSTAL_RANGE: f64 = 32.0;
const HISTORY: i32 = 64;

/// The box of a part that stands at a point.
pub fn part_box(part: usize, at: Vec3) -> Aabb {
    let (w, h) = SIZES[part.min(PARTS - 1)];
    Aabb::of_entity(at, w, h)
}

/// The size of a part.
pub fn part_size(part: usize) -> Size {
    let (width, height) = SIZES[part.min(PARTS - 1)];
    Size {
        width,
        height,
        eye: height * 0.85,
        shell: None,
    }
}

// Heights and turns of the last ticks.
#[derive(Debug, Clone)]
struct Flight {
    samples: [(f64, f32); HISTORY as usize],
    head: i32,
}

impl Flight {
    fn new() -> Self {
        Self {
            samples: [(0.0, 0.0); HISTORY as usize],
            head: -1,
        }
    }

    fn record(&mut self, y: f64, yaw: f32) {
        if self.head < 0 {
            self.samples.fill((y, yaw));
        }
        self.head = (self.head + 1) % HISTORY;
        self.samples[self.head as usize] = (y, yaw);
    }

    fn get(&self, delay: i32) -> (f64, f32) {
        self.samples[((self.head - delay) & (HISTORY - 1)) as usize]
    }
}

/// A player the dragon looks at.
#[derive(Debug, Clone, Copy)]
pub struct Prey {
    /// Network id.
    pub id: i32,
    /// Feet position.
    pub pos: Vec3,
    /// How large the player is.
    pub size: Size,
    /// The dragon may go for this player.
    pub enemy: bool,
    /// Share of the range at which the player is noticed.
    pub visible: f64,
}

/// What the fight tells its dragon.
#[derive(Debug, Clone, Copy)]
pub struct FightFacts {
    /// Crystals left on the towers.
    pub crystals: i32,
    /// No dragon of the fight died yet.
    pub first: bool,
}

/// What the dragon sees of its world.
pub struct DragonView<'a, B: BlockView> {
    /// Blocks of the loaded chunks.
    pub blocks: &'a B,
    /// Living players of the world.
    pub players: &'a [Prey],
    /// Finds the end crystals that touch an area.
    pub crystals: &'a dyn Fn(&Aabb) -> Vec<(i32, Vec3)>,
    /// The crystal that heals the dragon still exists.
    pub crystal_there: bool,
    /// The fight the dragon belongs to.
    pub fight: Option<FightFacts>,
    /// Height of a column without leaves or with them.
    pub height: &'a dyn Fn(i32, i32, bool) -> i32,
}

/// What the dragon touched in one step.
#[derive(Debug, Clone, Copy)]
pub struct DragonTouch {
    /// Areas under the wings that throw entities around.
    pub wings: [Aabb; 2],
    /// Areas of the head and the neck that hurt.
    pub jaws: [Aabb; 2],
    /// The middle of the body.
    pub center: Vec3,
    /// Boxes that break blocks.
    pub walls: [Aabb; 3],
    /// The dragon was hurt a moment ago and touches nobody.
    pub hurt: bool,
}

/// What an ender dragon keeps between its ticks.
#[derive(Debug, Clone)]
pub struct Dragon {
    pub(super) phase: Phase,
    flight: Flight,
    parts: Option<[Vec3; PARTS]>,
    // How fast it turns.
    pub(super) turn: f32,
    // The beat of the wings now and one tick ago.
    flap: [f32; 2],
    /// The last step hit a block it cannot break.
    pub in_wall: bool,
    crystal: Option<i32>,
    sitting_damage: f32,
    death: i32,
    worth: Option<i32>,
    first: bool,
    podium: Option<[i32; 3]>,
    // The state of the phase.
    pub(super) route: Option<Route>,
    pub(super) goal: Option<Vec3>,
    // Where the phase before this one was going.
    pub(super) left: Option<Vec3>,
    pub(super) timer: i32,
    pub(super) fresh: bool,
    pub(super) prey: Option<(i32, Vec3)>,
    // The turn of the circles of the holding and of the strafing phase.
    pub(super) clockwise: [bool; 2],
    pub(super) flames: i32,
    pub(super) cloud: Option<Uuid>,
    pub(super) snuffed: Vec<Uuid>,
    pub(super) nodes: Option<Box<[[i32; 3]; 24]>>,
}

impl Dragon {
    pub(super) fn new() -> Self {
        Self {
            phase: Phase::Hover,
            flight: Flight::new(),
            parts: None,
            turn: 0.0,
            flap: [0.0; 2],
            in_wall: false,
            crystal: None,
            sitting_damage: 0.0,
            death: 0,
            worth: None,
            first: false,
            podium: None,
            route: None,
            goal: None,
            left: None,
            timer: 0,
            fresh: true,
            prey: None,
            clockwise: [false; 2],
            flames: 0,
            cloud: None,
            snuffed: Vec::new(),
            nodes: None,
        }
    }

    /// The phase of the fight.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The crystal that heals the dragon.
    pub fn crystal(&self) -> Option<i32> {
        self.crystal
    }

    /// Ticks since the dragon died.
    pub fn death_ticks(&self) -> i32 {
        self.death
    }

    /// The block the dragon circles and lands on.
    pub fn podium(&self) -> [i32; 3] {
        self.podium.unwrap_or_default()
    }

    /// Moves the podium. None goes back to the podium of the world.
    pub fn set_podium(&mut self, at: Option<[i32; 3]>) {
        self.podium = at;
    }

    /// The boxes of all parts once the dragon has moved.
    pub fn boxes(&self) -> Option<[Aabb; PARTS]> {
        let at = self.parts?;
        Some(std::array::from_fn(|i| part_box(i, at[i])))
    }

    /// Where the parts stand.
    pub fn parts(&self) -> Option<&[Vec3; PARTS]> {
        self.parts.as_ref()
    }

    /// Takes the breath clouds that have to go.
    pub fn take_snuffed(&mut self) -> Vec<Uuid> {
        std::mem::take(&mut self.snuffed)
    }

    // Experience a kill is worth without a plugin.
    fn usual_worth(&self) -> i32 {
        if self.first { FIRST_WORTH } else { WORTH }
    }
}

/// A lingering cloud of dragon breath.
pub(crate) fn breath_cloud(
    at: Vec3,
    (from, to): (f32, f32),
    duration: i32,
    harm: EffectSpec,
    owner: Option<i32>,
) -> Option<Fresh> {
    let particle = magnetite_data::registries::PARTICLE_TYPE.id("dragon_breath")? as i32;
    let data = CloudData {
        radius: from,
        duration,
        wait_time: 20,
        reapply_delay: 20,
        duration_on_use: 0,
        radius_on_use: 0.0,
        radius_per_tick: (to - from) / duration as f32,
        effects: vec![harm],
        potion: None,
        base: 0,
        scale: 0.25,
        color: -1,
        owner,
        victims: Vec::new(),
        particle,
    };
    let mut cloud = crate::potion::new_cloud(0, at, data, crate::entity::entity_rng());
    cloud.meta.init(
        area_effect_cloud::DATA_PARTICLE.index,
        MetaValue::Particle(Particle {
            kind: particle,
            options: ParticleOptions::Power(1.0),
        }),
    );
    Some(cloud)
}

/// Instant damage of a level.
pub(crate) fn harm(amplifier: i32, duration: i32) -> Option<EffectSpec> {
    let effect = magnetite_data::registries::MOB_EFFECT.id("instant_damage")? as i32;
    Some(EffectSpec {
        effect,
        amplifier,
        duration,
        ambient: false,
        visible: true,
        icon: true,
        hidden: None,
    })
}

fn level_offset(rng: &mut Rng, from: i32, to: i32) -> i32 {
    from + rng.next_int(to - from + 1)
}

/// A random block of a box.
pub fn block_in(rng: &mut Rng, b: &Aabb) -> [i32; 3] {
    let lo = [b.min.x, b.min.y, b.min.z].map(mth::floor);
    let hi = [b.max.x, b.max.y, b.max.z].map(mth::floor);
    std::array::from_fn(|i| level_offset(rng, lo[i], hi[i]))
}

impl<P> Entity<P> {
    /// True for the ender dragon.
    pub fn is_dragon(&self) -> bool {
        self.mob().is_some_and(|m| m.x.dragon.is_some())
    }

    /// The state of an ender dragon.
    pub fn dragon(&self) -> Option<&Dragon> {
        self.mob()?.x.dragon.as_deref()
    }

    /// The state of an ender dragon to change.
    pub fn dragon_mut(&mut self) -> Option<&mut Dragon> {
        self.mob_mut()?.x.dragon.as_deref_mut()
    }

    pub(super) fn d(&mut self) -> &mut Dragon {
        self.m().x.dragon.as_deref_mut().expect("dragon state")
    }

    /// One step of a dragon. None when it touches nothing.
    pub fn dragon_step<B: BlockView>(
        &mut self,
        view: &DragonView<'_, B>,
        fx: &mut Vec<Effect>,
    ) -> Option<DragonTouch> {
        self.dragon()?;
        self.d().first = view.fight.is_some_and(|f| f.first);
        self.dragon_flaps(fx);
        if self.m().is_dead_or_dying() {
            return None;
        }
        self.dragon_crystal(view);
        self.dragon_beats();
        self.yaw = mth::wrap_degrees(self.yaw);
        if self.m().x.no_ai {
            self.d().flap[0] = 0.5;
            return None;
        }
        let (y, yaw) = (self.pos.y, self.yaw);
        self.d().flight.record(y, yaw);
        let mut ran = self.d().phase;
        let mut goal = self.phase_tick(view, fx);
        if self.d().phase != ran {
            ran = self.d().phase;
            goal = self.phase_tick(view, fx);
        }
        // A hovering dragon stays where it is.
        if let Some(goal) = goal
            && ran != Phase::Hover
        {
            self.dragon_steer(goal, ran);
        }
        self.body_yaw = self.yaw;
        let old = self.d().parts;
        self.dragon_parts();
        self.tick_body_rotation();
        let hurt = self.m().hurt_time > 0;
        let now = self.d().parts.unwrap_or_default();
        let old = old.unwrap_or(now);
        let under = |wing: usize| {
            part_box(wing, now[wing])
                .inflate(4.0, 2.0, 4.0)
                .move_by(Vec3::new(0.0, -2.0, 0.0))
        };
        let jaw = |part: usize| part_box(part, old[part]).inflate(1.0, 1.0, 1.0);
        Some(DragonTouch {
            wings: [under(WINGS), under(WINGS + 1)],
            jaws: [jaw(HEAD), jaw(NECK)],
            center: now[BODY],
            walls: [HEAD, NECK, BODY].map(|i| part_box(i, now[i])),
            hurt,
        })
    }

    // Wings that pass their lowest point make a sound only listeners hear.
    fn dragon_flaps(&mut self, fx: &mut Vec<Effect>) {
        let d = self.d();
        let [now, old] = d.flap;
        d.flap[1] = now;
        let wave = |t: f32| mth::cos(f64::from(t * std::f32::consts::TAU));
        if wave(old) <= -0.3 && wave(now) >= -0.3 {
            self.game_event(GameEvent::Flap, fx);
        }
    }

    fn dragon_beats(&mut self) {
        let v = self.vel;
        let walled = self.d().in_wall;
        let sits = self.d().phase.sits();
        let mut speed = 0.2 / (v.horizontal_distance_sqr().sqrt() as f32 * 10.0 + 1.0);
        speed *= 2.0f64.powf(v.y) as f32;
        let d = self.d();
        d.flap[0] += if sits {
            0.1
        } else if walled {
            speed * 0.5
        } else {
            speed
        };
    }

    // The nearest crystal heals the dragon.
    fn dragon_crystal<B: BlockView>(&mut self, view: &DragonView<'_, B>) {
        if self.d().crystal.is_some() {
            if !view.crystal_there {
                self.d().crystal = None;
            } else if self.age.is_multiple_of(10) && self.m().health < self.m().max_health {
                let who = Who::of(self);
                if let Some(add) = regain_health(who, 1.0, regain::ENDER_CRYSTAL, false) {
                    let health = self.m().health + add;
                    self.set_health(health);
                }
            }
        }
        if self.rng.next_int(10) == 0 {
            let reach = self
                .bbox()
                .inflate(CRYSTAL_RANGE, CRYSTAL_RANGE, CRYSTAL_RANGE);
            let pos = self.pos;
            self.d().crystal = (view.crystals)(&reach)
                .into_iter()
                .min_by(|a, b| a.1.distance_sqr(pos).total_cmp(&b.1.distance_sqr(pos)))
                .map(|c| c.0);
        }
    }

    // Turns and flies toward a point.
    fn dragon_steer(&mut self, goal: Vec3, ran: Phase) {
        let way = goal - self.pos;
        let far = way.length_sqr();
        let max = f64::from(ran.fly_speed());
        let flat = way.horizontal_distance_sqr().sqrt();
        let up = if flat > 0.0 {
            (way.y / flat).clamp(-max, max)
        } else {
            way.y
        };
        self.vel.y += up * 0.1;
        self.yaw = mth::wrap_degrees(self.yaw);
        let aim = way.normalize();
        let dir = facing(self.yaw, self.vel.y);
        let dot = ((dir.dot(aim) as f32 + 0.5) / 1.5).max(0.0);
        if way.x.abs() > 9.999999747378752e-6 || way.z.abs() > 9.999999747378752e-6 {
            let want = 180.0 - way.x.atan2(way.z) as f32 * mth::RAD_TO_DEG - self.yaw;
            let want = mth::wrap_degrees(want).clamp(-50.0, 50.0);
            let speed = ran.turn_speed(self.vel);
            let d = self.d();
            d.turn = d.turn * 0.8 + want * speed;
            let turn = d.turn;
            self.yaw += turn * 0.1;
        }
        let span = (2.0 / (far + 1.0)) as f32;
        let speed = 0.06 * (dot * span + (1.0 - span));
        self.vel =
            self.vel + super::living::input_vector(Vec3::new(0.0, 0.0, -1.0), speed, self.yaw);
        let share = if self.d().in_wall {
            0.800000011920929
        } else {
            1.0
        };
        self.pos = self.pos + self.vel * share;
        self.horizontal_collision = false;
        self.vertical_collision = false;
        let slide = 0.8 + 0.15 * (self.vel.normalize().dot(dir) + 1.0) / 2.0;
        self.vel = self.vel.multiply(slide, 0.9100000262260437, slide);
    }

    // Puts every part where the body bends.
    fn dragon_parts(&mut self) {
        let (pos, yaw) = (self.pos, self.yaw);
        let d = self.d();
        let sits = d.phase.sits();
        let rise = d.flight.get(5).0 - d.flight.get(10).0;
        let tilt = f64::from(rise as f32 * 10.0 * mth::DEG_TO_RAD);
        let (cos_tilt, sin_tilt) = (mth::cos(tilt), mth::sin(tilt));
        let turned = |rad: f32| (mth::sin(f64::from(rad)), mth::cos(f64::from(rad)));
        let rad = yaw * mth::DEG_TO_RAD;
        let (sin, cos) = turned(rad);
        let at = |x: f32, y: f64, z: f32| {
            Vec3::new(pos.x + f64::from(x), pos.y + y, pos.z + f64::from(z))
        };
        let mut parts = [Vec3::ZERO; PARTS];
        parts[BODY] = at(sin * 0.5, 0.0, -cos * 0.5);
        parts[WINGS] = at(cos * 4.5, 2.0, sin * 4.5);
        parts[WINGS + 1] = at(cos * -4.5, 2.0, sin * -4.5);
        let lift = if sits {
            -1.0
        } else {
            (d.flight.get(5).0 - d.flight.get(0).0) as f32
        };
        let (head_sin, head_cos) = turned(rad - d.turn * 0.01);
        for (part, reach) in [(HEAD, 6.5f32), (NECK, 5.5)] {
            parts[part] = at(
                head_sin * reach * cos_tilt,
                f64::from(lift + sin_tilt * reach),
                -head_cos * reach * cos_tilt,
            );
        }
        let near = d.flight.get(5);
        for i in 0..3 {
            let old = d.flight.get(12 + i * 2);
            let bend = mth::wrap_degrees(old.1 - near.1);
            let (s, c) = turned(rad + bend * mth::DEG_TO_RAD);
            let reach = (i + 1) as f32 * 2.0;
            parts[TAIL + i as usize] = at(
                -(sin * 1.5 + s * reach) * cos_tilt,
                old.0 - near.0 - f64::from((reach + 1.5) * sin_tilt) + 1.5,
                (cos * 1.5 + c * reach) * cos_tilt,
            );
        }
        d.parts = Some(parts);
    }

    /// Hurts the dragon. The source names the part that was hit.
    pub(super) fn hurt_dragon(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let phase = self.d().phase;
        if phase == Phase::Dying {
            return false;
        }
        let mut damage = amount;
        if phase.perches() && src.is("minecraft:cannot_hurt_perching_ender_dragon") {
            if let Some(id) = src.direct_entity() {
                fx.push(Effect::Game(GameOp::Singe { id }));
            }
            damage = 0.0;
        }
        if !matches!(src.note.part, Some(p) if usize::from(p) <= NECK) {
            damage = damage / 4.0 + damage.min(1.0);
        }
        if damage < 0.01 {
            return false;
        }
        if src.by_player || src.is("minecraft:always_hurts_ender_dragons") {
            let before = self.m().health;
            self.hurt_mob(src, damage, tick, fx);
            if self.d().phase.sits() {
                let m = self.m();
                let (lost, most) = (before - m.health, m.max_health * 0.25);
                let d = self.d();
                d.sitting_damage += lost;
                if d.sitting_damage > most {
                    d.sitting_damage = 0.0;
                    self.set_phase(Phase::Takeoff);
                }
            }
        }
        true
    }

    /// Experience of a killed dragon.
    pub(super) fn dragon_worth(&mut self) -> i32 {
        if self.m().world_facts.no_mob_drops {
            0
        } else {
            self.d().usual_worth()
        }
    }

    /// Takes the killing blow. A dragon in the air flies home to die there.
    pub(super) fn dragon_dies(&mut self, worth: i32) {
        self.d().worth = Some(worth);
        if !self.d().phase.sits() {
            self.set_health(1.0);
            self.set_phase(Phase::Dying);
        }
    }

    /// One tick of the dragon rising and bursting into light.
    pub(super) fn dragon_death_tick(&mut self, fx: &mut Vec<Effect>) {
        let d = self.d();
        d.death += 1;
        let time = d.death;
        let worth = d.worth.unwrap_or_else(|| d.usual_worth()) as f32;
        let drops = !self.m().world_facts.no_mob_drops;
        let hunter = self.m().last_hurt_by_player;
        if time > 150 && time % 5 == 0 && drops {
            self.award_xp(
                (worth * 0.08).floor() as i32,
                OrbReason::EntityDeath,
                hunter,
                fx,
            );
        }
        if time == 1 && !self.is_silent() {
            fx.push(Effect::Game(GameOp::GlobalEvent {
                event: DEATH_EVENT,
                pos: self.pos,
            }));
        }
        let rise = Vec3::new(0.0, DEATH_RISE, 0.0);
        self.pos = self.pos + rise;
        for part in self.d().parts.iter_mut().flatten() {
            *part = *part + rise;
        }
        if time >= DEATH_TICKS {
            if drops {
                self.award_xp(
                    (worth * 0.2).floor() as i32,
                    OrbReason::EntityDeath,
                    hunter,
                    fx,
                );
            }
            self.dragon_gone(fx);
        }
    }

    /// Takes the dragon out of the world and tells its fight.
    pub(super) fn dragon_gone(&mut self, fx: &mut Vec<Effect>) {
        fx.push(Effect::Game(GameOp::DragonKilled(self.uuid)));
        self.remove(Gone::Death, fx);
        self.game_event(GameEvent::EntityDie, fx);
    }

    /// Writes what a dragon saves.
    pub(super) fn save_dragon(&self, tag: &mut magnetite_nbt::Compound) {
        use magnetite_nbt::Tag;
        let Some(d) = self.dragon() else {
            return;
        };
        tag.insert("DragonPhase".into(), Tag::Int(d.phase as i32));
        tag.insert("DragonDeathTime".into(), Tag::Int(d.death));
        tag.insert(
            "sitting_damage_received".into(),
            Tag::Float(d.sitting_damage),
        );
        let worth = d.worth.unwrap_or_else(|| d.usual_worth());
        tag.insert("Bukkit.expToDrop".into(), Tag::Int(worth));
    }

    /// Reads what a dragon saved.
    pub(super) fn load_dragon(&mut self, tag: &magnetite_nbt::Compound) {
        let int = |key: &str| tag.get(key).and_then(|t| t.as_i64()).map(|v| v as i32);
        let Some(d) = self.dragon_mut() else {
            return;
        };
        d.death = int("DragonDeathTime").unwrap_or(0);
        let dying = d.death > 0 || int("DragonPhase") == Some(Phase::Dying as i32);
        d.worth = int("Bukkit.expToDrop").filter(|_| dying);
        d.sitting_damage = match tag.get("sitting_damage_received") {
            Some(magnetite_nbt::Tag::Float(v)) => *v,
            Some(t) => t.as_i64().map_or(0.0, |v| v as f32),
            None => 0.0,
        };
        if let Some(id) = int("DragonPhase") {
            self.enter_phase(Phase::of(id).unwrap_or(Phase::Hold));
        }
    }
}

// The way the dragon flies. Its model looks backward.
pub(super) fn facing(yaw: f32, up: f64) -> Vec3 {
    let rad = f64::from(yaw * mth::DEG_TO_RAD);
    Vec3::new(f64::from(mth::sin(rad)), up, f64::from(-mth::cos(rad))).normalize()
}

#[cfg(test)]
#[path = "dragon_tests.rs"]
mod tests;
