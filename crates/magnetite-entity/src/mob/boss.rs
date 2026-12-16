// The ender dragon and the wither.

use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity};
use crate::math::{Aabb, Vec3, mth};
use crate::mob_hooks;
use magnetite_data::entity_data::{ender_dragon, wither_boss};
use magnetite_protocol::types::MetaValue;
use magnetite_text::Component;
use std::collections::BTreeSet;

/// Ticks a new wither charges before it explodes and wakes.
pub const WITHER_CHARGE: i32 = 220;
const DRAGON_SPEED: f64 = 0.8;
const RING_RADIUS: f64 = 42.0;
const RING_HEIGHT: f64 = 100.0;
const DEATH_TICKS: i32 = 200;

/// Flight phases of the dragon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Circles the island.
    Hold = 0,
    /// Dives at a player and breathes a fireball.
    Strafe = 1,
    /// Flies toward the perch.
    LandingApproach = 2,
    /// Descends onto the perch.
    Landing = 3,
    /// Leaves the perch.
    Takeoff = 4,
    /// Breathes on the perch.
    Flaming = 5,
    /// Waits on the perch.
    Scanning = 6,
    /// Roars on the perch.
    Attacking = 7,
    /// Charges at a player.
    Charging = 8,
    /// Dying with beams of light.
    Dying = 9,
}

impl Phase {
    /// The phase with a network id.
    pub fn of(id: i32) -> Option<Self> {
        use Phase::*;
        [
            Hold,
            Strafe,
            LandingApproach,
            Landing,
            Takeoff,
            Flaming,
            Scanning,
            Attacking,
            Charging,
            Dying,
        ]
        .into_iter()
        .find(|p| *p as i32 == id)
    }
}

/// Purple.
const PURPLE: i32 = 5;
/// The darken screen bit of the bar flags.
const DARKEN: u8 = 1;
/// The level event of a wither shot.
const WITHER_SHOOT: i32 = 1024;

/// The boss bar a wither keeps.
#[derive(Debug, Clone)]
pub struct BossBar {
    /// Bar id on the wire.
    pub id: uuid::Uuid,
    /// Title shown above the bar.
    pub name: Component,
    /// Color by its wire index.
    pub color: i32,
    /// Overlay by its wire index.
    pub overlay: i32,
    /// Darken, music and fog bits.
    pub flags: u8,
    /// Filled share from zero to one.
    pub progress: f32,
    /// Shown at all.
    pub visible: bool,
    /// Ids of the players that see the bar.
    pub players: BTreeSet<i32>,
}

impl BossBar {
    // A purple progress bar that darkens the sky.
    fn wither(progress: f32) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            name: Component::translate("entity.minecraft.wither", Vec::new()),
            color: PURPLE,
            overlay: 0,
            flags: DARKEN,
            progress,
            visible: true,
            players: BTreeSet::new(),
        }
    }
}

/// Boss state of the dragon or wither.
#[derive(Debug, Clone)]
pub struct Boss {
    /// Dragon phase.
    pub phase: Phase,
    timer: i32,
    center: Option<Vec3>,
    goal: Vec3,
    shot: bool,
    death: i32,
    crystals: i32,
    beam: bool,
    /// Charge ticks left of a new wither.
    pub invul: i32,
    skull_cd: [i32; 3],
    /// Ticks until a hurt wither breaks the blocks around it.
    pub break_ticks: i32,
    /// The boss bar of a wither.
    pub bar: BossBar,
}

impl Boss {
    pub(crate) fn new() -> Self {
        Self {
            phase: Phase::Hold,
            timer: 0,
            center: None,
            goal: Vec3::ZERO,
            shot: false,
            death: 0,
            crystals: 0,
            beam: false,
            invul: 0,
            skull_cd: [40, 50, 60],
            break_ticks: 0,
            bar: BossBar::wither(1.0),
        }
    }
}

fn perch_y(level: &impl Level, x: i32, z: i32) -> f64 {
    let mut y = 120;
    while y > 1 && magnetite_data::blocks::is_air_state(level.block(x, y, z)) {
        y -= 1;
    }
    (y + 1) as f64
}

impl<P> Entity<P> {
    pub(super) fn boss(&mut self) -> &mut Boss {
        self.m().x.boss.as_deref_mut().expect("boss state")
    }

    /// Sets the ticks a wither still charges.
    pub fn set_wither_charge(&mut self, ticks: i32) {
        if let Some(b) = self.mob_mut().and_then(|m| m.x.boss.as_deref_mut()) {
            b.invul = ticks;
            self.meta
                .set(wither_boss::DATA_ID_INV.index, MetaValue::Int(ticks));
        }
    }

    /// Starts the charge of a wither somebody built.
    pub fn charge_wither(&mut self) {
        self.set_wither_charge(WITHER_CHARGE);
        if let Some(m) = self.mob_mut() {
            m.health = m.max_health / 3.0;
        }
        self.boss().bar.progress = 0.0;
    }

    /// True for the ender dragon.
    pub fn is_dragon(&self) -> bool {
        self.mob().is_some_and(|m| m.x.name == "ender_dragon")
    }

    /// Boss logic of one tick.
    pub(crate) fn boss_ai(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        if self.m().is_dead_or_dying() && !self.is_dragon() {
            return;
        }
        if self.is_dragon() {
            self.dragon_ai(level, tick, fx);
        } else {
            self.wither_ai(level, fx);
        }
    }

    /// Switches the dragon to a phase.
    pub fn set_phase(&mut self, phase: Phase) {
        let old = self.boss().phase;
        let phase = if old == phase {
            phase
        } else {
            match mob_hooks::dragon_phase(self, old as i32, phase as i32) {
                Some(to) => Phase::of(to).unwrap_or(phase),
                None => return,
            }
        };
        self.boss().phase = phase;
        self.boss().timer = 0;
        self.boss().shot = false;
        self.meta
            .set(ender_dragon::DATA_PHASE.index, MetaValue::Int(phase as i32));
    }

    /// Damage the dragon takes.
    pub(crate) fn dragon_damage(&mut self, amount: f32) -> f32 {
        let perched = matches!(
            self.boss().phase,
            Phase::Flaming | Phase::Scanning | Phase::Attacking
        );
        if perched { amount } else { amount / 4.0 + 1.0 }
    }

    /// Starts the death sequence of the dragon.
    pub(crate) fn dragon_dies(&mut self) {
        self.m().dead = true;
        self.set_phase(Phase::Dying);
        // A dragon kept out of its last phase lives on.
        if self.boss().phase != Phase::Dying {
            self.m().dead = false;
            self.set_health(1.0);
        }
    }

    fn dragon_ai(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let pos = self.pos;
        if self.boss().center.is_none() {
            let c = Vec3::new(mth::floor(pos.x) as f64, 0.0, mth::floor(pos.z) as f64);
            self.boss().center = Some(c);
            self.meta
                .init(ender_dragon::DATA_PHASE.index, MetaValue::Int(0));
        }
        let center = self.boss().center.unwrap_or(Vec3::ZERO);
        let phase = self.boss().phase;
        if phase == Phase::Dying {
            self.dragon_death(fx);
            return;
        }
        if self.age.is_multiple_of(10) {
            self.dragon_crystals(level);
        }
        let player = level.nearest_attackable(pos, 150.0);
        self.boss().timer += 1;
        let timer = self.boss().timer;
        let crystals = self.boss().crystals;
        let perch = perch_y(level, mth::floor(center.x), mth::floor(center.z));
        let mut speed = DRAGON_SPEED;
        let mut goal = self.boss().goal;
        match phase {
            Phase::Hold => {
                let (dx, dz) = (pos.x - center.x, pos.z - center.z);
                let a = dz.atan2(dx) + 0.55;
                goal = Vec3::new(
                    center.x + RING_RADIUS * a.cos(),
                    RING_HEIGHT + 6.0 * (a * 2.0).sin(),
                    center.z + RING_RADIUS * a.sin(),
                );
                if timer > 150 && timer % 100 == 0 {
                    if crystals == 0 && self.rng.next_int(2) == 0 {
                        self.set_phase(Phase::LandingApproach);
                    } else if player.is_some() && self.rng.next_int(crystals + 3) == 0 {
                        self.set_phase(Phase::Strafe);
                    } else if player.is_some_and(|p| p.pos.distance_sqr(pos) < 3600.0)
                        && self.rng.next_int(5) == 0
                    {
                        self.set_phase(Phase::Charging);
                    }
                }
            }
            Phase::Strafe => match player {
                Some(p) => {
                    goal = Vec3::new(p.pos.x, p.pos.y + 1.0, p.pos.z);
                    let d = goal - pos;
                    let dist = d.length();
                    if !self.boss().shot && dist < 64.0 && dist > 8.0 {
                        self.boss().shot = true;
                        let from = pos + d.normalize() * 6.0;
                        let ball = crate::thing::new_fireball(
                            0,
                            "minecraft:dragon_fireball",
                            from,
                            d,
                            Some(self.id),
                            false,
                            crate::entity::entity_rng(),
                        );
                        if let Some(ball) = mob_hooks::dragon_breath(self, ball) {
                            fx.push(Effect::Spawn(Box::new(ball)));
                        }
                        self.play_sound("minecraft:entity.ender_dragon.shoot", 5.0, 1.0, fx);
                    }
                    if self.boss().shot && timer > 40 || timer > 200 {
                        self.set_phase(Phase::Hold);
                    }
                }
                None => self.set_phase(Phase::Hold),
            },
            Phase::Charging => match player {
                Some(p) => {
                    goal = Vec3::new(p.pos.x, p.pos.y + 1.0, p.pos.z);
                    speed = 1.2;
                    if timer > 60 || goal.distance_sqr(pos) < 36.0 {
                        self.set_phase(Phase::Hold);
                    }
                }
                None => self.set_phase(Phase::Hold),
            },
            Phase::LandingApproach => {
                goal = Vec3::new(center.x, perch + 30.0, center.z);
                if pos.horizontal_distance_sqr() < 150.0 || timer > 400 {
                    self.set_phase(Phase::Landing);
                }
            }
            Phase::Landing => {
                goal = Vec3::new(center.x + 0.5, perch, center.z + 0.5);
                speed = 0.5;
                if goal.distance_sqr(pos) < 6.0 || timer > 300 {
                    self.set_phase(Phase::Flaming);
                }
            }
            Phase::Flaming | Phase::Scanning | Phase::Attacking => {
                self.vel = Vec3::ZERO;
                self.needs_sync = true;
                if phase == Phase::Flaming && (timer == 2 || timer == 52) {
                    self.dragon_breath(fx);
                }
                let limit = match phase {
                    Phase::Flaming => 100,
                    Phase::Scanning => 60,
                    _ => 20,
                };
                if timer >= limit {
                    let near = player.is_some_and(|p| p.pos.distance_sqr(pos) < 400.0);
                    match phase {
                        Phase::Flaming => self.set_phase(Phase::Scanning),
                        Phase::Scanning if near => self.set_phase(Phase::Attacking),
                        _ => self.set_phase(Phase::Takeoff),
                    }
                }
                return;
            }
            Phase::Takeoff => {
                goal = Vec3::new(center.x + 20.0, perch + 40.0, center.z);
                if pos.y > perch + 20.0 || timer > 200 {
                    self.set_phase(Phase::Hold);
                }
            }
            Phase::Dying => {}
        }
        self.boss().goal = goal;
        let to = goal - pos;
        let d = to.length();
        if d > 1.0e-3 {
            let want = to.normalize() * speed.min(d * 0.2 + 0.1);
            self.vel = self.vel * 0.85 + want * 0.15;
        }
        self.pos = self.pos + self.vel;
        self.fall_distance = 0.0;
        self.needs_sync = true;
        if self.vel.horizontal_distance_sqr() > 1.0e-4 {
            // The model faces backward.
            let yaw = (-self.vel.x.atan2(self.vel.z) * 57.2957763671875) as f32 + 180.0;
            self.yaw = mth::rotate_towards(self.yaw, yaw, 3.0);
            self.head_yaw = self.yaw;
            self.body_yaw = self.yaw;
        }
        self.pitch = (-self.vel.y * 20.0).clamp(-30.0, 30.0) as f32;
        self.dragon_contact(level, tick, fx);
        self.dragon_break(fx);
    }

    // Counts crystals around the dragon and heals from the nearest one in range.
    fn dragon_crystals(&mut self, level: &impl Level) {
        let Some(kind) = magnetite_data::entities::by_name("minecraft:end_crystal") else {
            return;
        };
        let mut near: Vec<NearEntity> = Vec::new();
        let center = self.boss().center.unwrap_or(Vec3::ZERO);
        let area = Aabb::new(center, center).inflate(90.0, 200.0, 90.0);
        level.entities_near(&area, &mut near);
        let crystals: Vec<&NearEntity> = near.iter().filter(|n| n.kind == kind.id).collect();
        let pos = self.pos;
        let beam = crystals
            .iter()
            .any(|c| c.pos.distance_sqr(pos) < 32.0 * 32.0);
        let count = crystals.len() as i32;
        self.boss().crystals = count;
        self.boss().beam = beam;
        let m = self.m();
        if beam && m.health < m.max_health {
            let who = crate::entity_events::Who::of(self);
            let crystal = crate::entity_events::regain::ENDER_CRYSTAL;
            if let Some(add) = crate::entity_events::regain_health(who, 1.0, crystal, false) {
                let h = self.m().health + add;
                self.set_health(h);
            }
        }
    }

    // The dragon breathes a lingering cloud of harming that hurts anyone who stands in it.
    fn dragon_breath(&mut self, fx: &mut Vec<Effect>) {
        let (Some(harm), Some(particle)) = (
            magnetite_data::registries::MOB_EFFECT.id("instant_damage"),
            magnetite_data::registries::PARTICLE_TYPE.id("dragon_breath"),
        ) else {
            return;
        };
        let data = crate::potion::CloudData {
            radius: 3.0,
            duration: 600,
            wait_time: 10,
            reapply_delay: 20,
            duration_on_use: 0,
            radius_on_use: 0.0,
            radius_per_tick: -3.0 / 600.0,
            effects: vec![crate::potion::EffectSpec {
                effect: harm as i32,
                amplifier: 1,
                duration: 1,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            }],
            potion: None,
            base: 0,
            scale: 1.0,
            color: 0xA020F0,
            owner: Some(self.id),
            victims: Vec::new(),
            particle: particle as i32,
        };
        let at = Vec3::new(self.pos.x, self.pos.y, self.pos.z);
        let cloud = crate::potion::new_cloud(0, at, data, crate::entity::entity_rng());
        if let Some(cloud) = mob_hooks::dragon_breath(self, cloud) {
            fx.push(Effect::Spawn(Box::new(cloud)));
        }
    }

    // Players touching the wings are hit and thrown.
    fn dragon_contact(&mut self, level: &impl Level, _tick: u64, fx: &mut Vec<Effect>) {
        if !self.age.is_multiple_of(5) {
            return;
        }
        let mut near = Vec::new();
        let area = self.bbox().inflate(1.0, 1.0, 1.0);
        level.entities_near(&area, &mut near);
        for n in near
            .iter()
            .filter(|n| n.is_player && n.alive && n.attackable)
        {
            let away = Vec3::new(n.pos.x - self.pos.x, 0.0, n.pos.z - self.pos.z);
            let push = if away.length_sqr() > 1.0e-6 {
                away.normalize() * 1.2
            } else {
                Vec3::ZERO
            };
            fx.push(Effect::Push {
                target: n.id,
                vel: Vec3::new(push.x, 0.4, push.z),
            });
            fx.push(Effect::Hurt {
                target: n.id,
                src: DamageSource::mob_attack(self.id, self.pos),
                amount: 5.0,
            });
        }
    }

    fn dragon_break(&mut self, fx: &mut Vec<Effect>) {
        if !self.age.is_multiple_of(4) {
            return;
        }
        fx.push(Effect::Game(GameOp::BreakBlocks {
            area: self.bbox(),
            immune: "minecraft:dragon_immune",
            drops: false,
            by: None,
        }));
    }

    fn dragon_death(&mut self, fx: &mut Vec<Effect>) {
        self.vel = Vec3::ZERO;
        self.pos.y += 0.1;
        self.needs_sync = true;
        let death = {
            let b = self.boss();
            b.death += 1;
            b.death
        };
        if death == 1 {
            self.play_sound("minecraft:entity.ender_dragon.death", 5.0, 1.0, fx);
        }
        if death >= DEATH_TICKS {
            fx.push(Effect::Game(GameOp::DragonKilled(self.pos)));
            self.remove(Gone::Death, fx);
        }
    }

    fn wither_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let max = self.m().max_health;
        let invul = self.boss().invul;
        if invul > 0 {
            let left = invul - 1;
            self.boss().invul = left;
            self.boss().bar.progress = 1.0 - left as f32 / WITHER_CHARGE as f32;
            self.meta
                .set(wither_boss::DATA_ID_INV.index, MetaValue::Int(left));
            let spawn = crate::entity_events::regain::WITHER_SPAWN;
            self.heal_mob(max / WITHER_CHARGE as f32, spawn);
            self.m().x.fly_to = None;
            // A cancelled prime event skips the blast but not the sound.
            if left == 0
                && let Some((power, fire)) = crate::life_events::prime_entity(self, 7.0, false)
            {
                fx.push(Effect::Explode(crate::entity::Explosion {
                    pos: self.pos + Vec3::new(0.0, self.eye_height(), 0.0),
                    power,
                    fire,
                    breaks_blocks: true,
                    source: Some(self.id),
                    direct: None,
                    by_player: false,
                    damage_kind: DamageSource::kind_of("minecraft:explosion"),
                    interaction: crate::entity::ExplosionInteraction::Mob,
                    block: None,
                }));
            }
            if left == 0 {
                self.play_sound("minecraft:entity.wither.spawn", 1.0, 1.0, fx);
            }
            return;
        }
        if self.age.is_multiple_of(20) {
            self.heal_mob(1.0, crate::entity_events::regain::REGEN);
        }
        let target = level.nearest_attackable(self.pos, 40.0);
        let tid = target.map_or(0, |t| t.id);
        for slot in [
            wither_boss::DATA_TARGET_A,
            wither_boss::DATA_TARGET_B,
            wither_boss::DATA_TARGET_C,
        ] {
            self.meta.set(slot.index, MetaValue::Int(tid));
        }
        if let Some(t) = target {
            let to = t.pos - self.pos;
            let dist = Vec3::new(to.x, 0.0, to.z).length();
            self.m().x.fly_to = if dist > 22.0 {
                Some(Vec3::new(t.pos.x, t.pos.y + 6.0, t.pos.z))
            } else if dist < 10.0 {
                Some(self.pos - Vec3::new(to.x, -3.0, to.z))
            } else {
                None
            };
            self.m()
                .look
                .set_look_at(Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z));
            for i in 0..3 {
                self.boss().skull_cd[i] -= 1;
                if self.boss().skull_cd[i] > 0 {
                    continue;
                }
                self.boss().skull_cd[i] = if i == 0 {
                    40
                } else {
                    40 + self.rng.next_int(20)
                };
                let at = Vec3::new(t.pos.x, t.pos.y + t.eye_height * 0.5, t.pos.z);
                let dangerous = i == 0 && self.rng.next_float() < 0.001;
                self.wither_shoot(i, at, dangerous, fx);
            }
        } else {
            self.m().x.fly_to = None;
        }
        let breaks = {
            let b = self.boss();
            if b.break_ticks > 0 {
                b.break_ticks -= 1;
                b.break_ticks == 0
            } else {
                false
            }
        };
        if breaks {
            fx.push(Effect::Game(GameOp::BreakBlocks {
                area: self.bbox().inflate(1.0, 0.5, 1.0),
                immune: "minecraft:wither_immune",
                drops: true,
                by: Some(self.id),
            }));
            self.play_sound("minecraft:entity.wither.break_block", 1.0, 1.0, fx);
        }
        let m = self.m();
        let progress = m.health / m.max_health;
        self.boss().bar.progress = progress;
    }

    // Where a head of the wither sits.
    fn wither_head(&self, head: usize) -> Vec3 {
        let scale = self.mob_attribute("scale").map_or(1.0, |(_, v)| v);
        let height = if head == 0 { 3.0 } else { 2.2 };
        let y = self.pos.y + height * scale;
        if head == 0 {
            return Vec3::new(self.pos.x, y, self.pos.z);
        }
        let angle = (self.body_yaw + 180.0 * (head as f32 - 1.0)) * mth::DEG_TO_RAD;
        Vec3::new(
            self.pos.x + f64::from(mth::cos(f64::from(angle))) * 1.3 * scale,
            y,
            self.pos.z + f64::from(mth::sin(f64::from(angle))) * 1.3 * scale,
        )
    }

    /// Fires a wither skull from one head at a point.
    pub(crate) fn wither_shoot(
        &mut self,
        head: usize,
        at: Vec3,
        dangerous: bool,
        fx: &mut Vec<Effect>,
    ) {
        if !self.is_silent() {
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: WITHER_SHOOT,
                pos: [
                    mth::floor(self.pos.x),
                    mth::floor(self.pos.y),
                    mth::floor(self.pos.z),
                ],
                data: 0,
            }));
        }
        let from = self.wither_head(head);
        let mut skull = crate::thing::new_fireball(
            0,
            "minecraft:wither_skull",
            from,
            at - from,
            Some(self.id),
            false,
            crate::entity::entity_rng(),
        );
        // The skull takes the rotation of the wither.
        skull.yaw = self.yaw;
        skull.pitch = self.pitch;
        if dangerous {
            skull.meta.set(
                magnetite_data::entity_data::wither_skull::DATA_DANGEROUS.index,
                MetaValue::Boolean(true),
            );
        }
        fx.push(Effect::Spawn(Box::new(skull)));
    }

    /// The ranged attack plugins start.
    pub(crate) fn wither_ranged(&mut self, t: &crate::entity::NearPlayer, fx: &mut Vec<Effect>) {
        let at = Vec3::new(t.pos.x, t.pos.y + t.eye_height * 0.5, t.pos.z);
        let dangerous = self.rng.next_float() < 0.001;
        self.wither_shoot(0, at, dangerous, fx);
    }

    /// Tells a wither that it was hurt.
    pub(crate) fn wither_hurt(&mut self) {
        if self.mob().is_some_and(|m| m.x.name == "wither") {
            self.boss().break_ticks = 20;
        }
    }

    /// True while a wither is under half health and ignores arrows.
    pub(crate) fn wither_armored(&self) -> bool {
        self.mob()
            .is_some_and(|m| m.x.name == "wither" && m.health <= m.max_health / 2.0)
    }

    /// True while a new wither charges and takes no damage.
    pub(crate) fn wither_charging(&self) -> bool {
        self.mob()
            .and_then(|m| m.x.boss.as_ref())
            .is_some_and(|b| b.invul > 0 && !self.is_dragon())
    }
}
