// The wither.

use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::math::{Vec3, mth};
use magnetite_data::entity_data::wither_boss;
use magnetite_protocol::types::MetaValue;
use magnetite_text::Component;
use std::collections::BTreeSet;

/// Ticks a new wither charges before it explodes and wakes.
pub const WITHER_CHARGE: i32 = 220;
/// The level event of a wither that is done charging.
const SPAWN_EVENT: i32 = 1023;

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

/// State of a wither.
#[derive(Debug, Clone)]
pub struct Boss {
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
            invul: 0,
            skull_cd: [40, 50, 60],
            break_ticks: 0,
            bar: BossBar::wither(1.0),
        }
    }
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

    /// Wither logic of one tick.
    pub(crate) fn wither_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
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
            if left == 0 && !self.is_silent() {
                fx.push(Effect::Game(GameOp::GlobalEvent {
                    event: SPAWN_EVENT,
                    pos: self.pos,
                }));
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
            .is_some_and(|b| b.invul > 0)
    }
}
