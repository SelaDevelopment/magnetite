// Ranged attacks of llamas, witches and shulkers and the spells of evokers.

use crate::entity::{Effect, Entity, GameOp, Level, NearPlayer};
use crate::gameevent::GameEvent;
use crate::math::{Axis, Vec3, mth};
use crate::potion::EffectSpec;
use magnetite_data::entity_data::{shulker, spellcaster_illager, witch};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Spell ids like vanilla IllagerSpell.
pub(crate) const SUMMON_VEX: u8 = 1;
/// Evoker fangs.
pub(crate) const FANGS: u8 = 2;
/// Turns a blue sheep red.
pub(crate) const WOLOLO: u8 = 3;

/// Spell casting of evokers, potion drinking of witches and the life of summoned vexes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CasterState {
    /// Ticks the current spell keeps the caster busy.
    pub spell_ticks: i32,
    /// Spell being cast.
    pub spell: u8,
    /// Blue sheep an evoker turns red.
    pub wololo: Option<i32>,
    /// Ticks a witch still drinks.
    pub drinking: i32,
    /// Ticks a summoned vex has left, none when it lives on.
    pub life: Option<i32>,
    /// Point an evoker flees to.
    pub flee: Option<Vec3>,
    /// Shell opening a shulker waits to show.
    pub peek: Option<i32>,
    /// Prepare sound of a spell that started without an effect list.
    pub prepare: Option<&'static str>,
    /// Ticks until a witch picks another raider to heal, players wait for it too.
    pub heal_cooldown: i32,
}

fn potion_stack(item: &str, potion: &str) -> ItemStack {
    let mut c = Compound::new();
    c.insert("id".into(), Tag::from(item));
    c.insert("count".into(), Tag::Int(1));
    let mut contents = Compound::new();
    contents.insert("potion".into(), Tag::from(potion));
    let mut comps = Compound::new();
    comps.insert("minecraft:potion_contents".into(), Tag::Compound(contents));
    c.insert("components".into(), Tag::Compound(comps));
    crate::item_nbt::item_from_nbt(&c).unwrap_or_else(ItemStack::empty)
}

fn effect(name: &str, duration: i32) -> Option<EffectSpec> {
    Some(EffectSpec {
        effect: magnetite_data::registries::MOB_EFFECT.id(name)? as i32,
        amplifier: 0,
        duration,
        ambient: false,
        visible: true,
        icon: true,
    })
}

impl<P> Entity<P> {
    fn caster(&mut self) -> &mut CasterState {
        self.m()
            .x
            .caster
            .get_or_insert_with(|| Box::new(CasterState::default()))
    }

    /// Ticks the current spell keeps an evoker busy.
    pub(crate) fn spell_ticks(&mut self) -> i32 {
        self.caster().spell_ticks
    }

    /// Shows a spell with the arm pose, like setIsCastingSpell.
    pub(crate) fn set_spell(&mut self, spell: u8) {
        self.caster().spell = spell;
        self.meta.set(
            spellcaster_illager::DATA_SPELL_CASTING_ID.index,
            MetaValue::Byte(spell as i8),
        );
    }

    /// Starts a spell like SpellcasterUseSpellGoal start, returns the warmup.
    pub(crate) fn start_spell(&mut self, spell: u8) -> i32 {
        let (casting, prepare) = match spell {
            SUMMON_VEX => (100, "minecraft:entity.evoker.prepare_summon"),
            FANGS => (40, "minecraft:entity.evoker.prepare_attack"),
            _ => (60, "minecraft:entity.evoker.prepare_wololo"),
        };
        self.caster().spell_ticks = casting;
        self.caster().prepare = Some(prepare);
        self.set_spell(spell);
        if spell == WOLOLO { 40 } else { 20 }
    }

    /// Picks a blue sheep for the wololo spell, true when one is near.
    pub(crate) fn find_wololo(&mut self, level: &impl Level) -> bool {
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(16.0, 4.0, 16.0), &mut near);
        let sheep = magnetite_data::entities::by_name("minecraft:sheep").map(|k| k.id);
        let blue: Vec<i32> = near
            .iter()
            .filter(|n| Some(n.kind) == sheep && n.alive && n.pos.distance_sqr(self.pos) <= 256.0)
            .filter(|n| level.sheep_color(n.id) == Some(11))
            .map(|n| n.id)
            .collect();
        if blue.is_empty() {
            return false;
        }
        let pick = blue[self.rng.next_int(blue.len() as i32) as usize];
        self.caster().wololo = Some(pick);
        true
    }

    /// The wololo target, cleared when it is gone.
    pub(crate) fn wololo_target(&mut self) -> Option<i32> {
        self.mob()?.x.caster.as_ref()?.wololo
    }

    /// Forgets the wololo target.
    pub(crate) fn clear_wololo(&mut self) {
        self.caster().wololo = None;
    }

    /// Casts a spell when its warmup ends, like performSpellCasting.
    pub(crate) fn cast_spell(&mut self, spell: u8, level: &impl Level, fx: &mut Vec<Effect>) {
        match spell {
            FANGS => {
                if let Some(t) = self
                    .m()
                    .x
                    .target
                    .and_then(|id| level.player(id).or_else(|| level.living(id)))
                {
                    self.cast_fangs(&t, level, fx);
                }
            }
            SUMMON_VEX => self.summon_vexes(fx),
            _ => {
                if let Some(sheep) = self.wololo_target() {
                    fx.push(Effect::Game(GameOp::Wololo { sheep }));
                }
            }
        }
        self.play_sound("minecraft:entity.evoker.cast_spell", 1.0, 1.0, fx);
    }

    // Lines or rings of fangs toward the target, like EvokerAttackSpellGoal.
    fn cast_fangs(&mut self, t: &NearPlayer, level: &impl Level, fx: &mut Vec<Effect>) {
        let min_y = t.pos.y.min(self.pos.y);
        let max_y = t.pos.y.max(self.pos.y) + 1.0;
        let angle = (t.pos.z - self.pos.z).atan2(t.pos.x - self.pos.x) as f32;
        if self.pos.distance_sqr(t.pos) < 9.0 {
            for i in 0..5 {
                let a = angle + i as f32 * std::f32::consts::PI * 0.4;
                let (c, s) = (mth::cos(a as f64) as f64, mth::sin(a as f64) as f64);
                self.fang_at(
                    (self.pos.x + c * 1.5, self.pos.z + s * 1.5),
                    (min_y, max_y),
                    (a, 0),
                    level,
                    fx,
                );
            }
            for i in 0..8 {
                let a = angle + i as f32 * std::f32::consts::PI * 2.0 / 8.0 + 1.2566371;
                let (c, s) = (mth::cos(a as f64) as f64, mth::sin(a as f64) as f64);
                self.fang_at(
                    (self.pos.x + c * 2.5, self.pos.z + s * 2.5),
                    (min_y, max_y),
                    (a, 3),
                    level,
                    fx,
                );
            }
        } else {
            let (c, s) = (mth::cos(angle as f64) as f64, mth::sin(angle as f64) as f64);
            for i in 0..16 {
                let reach = 1.25 * (i + 1) as f64;
                self.fang_at(
                    (self.pos.x + c * reach, self.pos.z + s * reach),
                    (min_y, max_y),
                    (angle, i),
                    level,
                    fx,
                );
            }
        }
    }

    // One fang on the first sturdy top between two heights, like createSpellEntity.
    fn fang_at(
        &mut self,
        (x, z): (f64, f64),
        (min_y, max_y): (f64, f64),
        (angle, delay): (f32, i32),
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let (bx, bz) = (mth::floor(x), mth::floor(z));
        let mut y = mth::floor(max_y);
        loop {
            let below = level.block(bx, y - 1, bz);
            if sturdy_top(below) {
                let here = level.block(bx, y, bz);
                let top = magnetite_data::blocks::collision_boxes(here)
                    .iter()
                    .map(|b| b[4])
                    .fold(0.0f64, f64::max);
                let at = Vec3::new(x, y as f64 + top, z);
                let fangs = crate::missile::new_fangs(
                    0,
                    at,
                    angle,
                    delay,
                    self.id,
                    crate::entity::entity_rng(),
                );
                fx.push(Effect::Spawn(Box::new(fangs)));
                self.game_event_at(GameEvent::EntityPlace, at.to_array(), None, fx);
                return;
            }
            y -= 1;
            if y < mth::floor(min_y) - 1 {
                return;
            }
        }
    }

    // Three vexes around the evoker with a limited life, like EvokerSummonSpellGoal.
    fn summon_vexes(&mut self, fx: &mut Vec<Effect>) {
        let Some(kind) = magnetite_data::entities::by_name("minecraft:vex") else {
            return;
        };
        let target = self.m().x.target;
        for _ in 0..3 {
            let p = [
                mth::floor(self.pos.x) - 2 + self.rng.next_int(5),
                mth::floor(self.pos.y) + 1,
                mth::floor(self.pos.z) - 2 + self.rng.next_int(5),
            ];
            let at = Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5);
            let life = 20 * (30 + self.rng.next_int(90));
            if let Some(mut vex) = super::new_mob(0, kind, at, crate::entity::entity_rng()) {
                vex.yaw = 0.0;
                vex.head_yaw = 0.0;
                vex.body_yaw = 0.0;
                if let Some(m) = vex.mob_mut() {
                    m.x.target = target;
                    m.x.owner = Some(self.id);
                }
                vex.caster().life = Some(life);
                fx.push(Effect::Spawn(Box::new(vex)));
                self.game_event_at(GameEvent::EntityPlace, at.to_array(), None, fx);
            }
        }
    }

    /// Counts down the life of a summoned vex, which then hurts itself each second.
    pub(crate) fn tick_vex_life(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        let Some(left) = self
            .mob()
            .and_then(|m| m.x.caster.as_ref())
            .and_then(|c| c.life)
        else {
            return;
        };
        let left = left - 1;
        if left <= 0 {
            self.caster().life = Some(20);
            self.hurt(
                &crate::entity::DamageSource::plain("minecraft:starve"),
                1.0,
                tick,
                fx,
            );
        } else {
            self.caster().life = Some(left);
        }
    }

    /// Fires at a target, like performRangedAttack. False for mobs that have no ranged attack.
    pub fn ranged_attack(
        &mut self,
        t: &NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let Some(m) = self.mob() else {
            return false;
        };
        match m.x.name {
            "llama" | "trader_llama" => self.spit_at(t, level, fx),
            "witch" => self.throw_potion_at(t, level, fx),
            "snow_golem" => self.throw_snowball_at(t, fx),
            "wither" => self.wither_ranged(t, fx),
            "drowned" => self.throw_trident_at(t, level, fx),
            "frostbite" => self.throw_ice_ball_at(t, level, fx),
            "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton" | "pillager"
            | "piglin" | "illusioner" => self.shoot_arrow_at(t, fx),
            _ => return false,
        }
        true
    }

    // Llama spit, then the llama calms down, like Llama spit and didSpit.
    fn spit_at(&mut self, t: &NearPlayer, level: &impl Level, fx: &mut Vec<Effect>) {
        let h = level
            .kind_of(t.id)
            .and_then(magnetite_data::entities::by_id)
            .map_or(1.8, |k| k.height as f64);
        let spit = crate::missile::new_llama_spit(0, self, t.pos, h, crate::entity::entity_rng());
        fx.push(Effect::Spawn(Box::new(spit)));
        let pitch = 1.0 + (self.rng.next_float() - self.rng.next_float()) * 0.2;
        self.play_sound("minecraft:entity.llama.spit", 1.0, pitch, fx);
        self.m().x.did_spit = true;
    }

    // A splash potion chosen for the target, like Witch performRangedAttack.
    fn throw_potion_at(&mut self, t: &NearPlayer, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.witch_drinking() {
            return;
        }
        // The aim leads where the target moves next, like performRangedAttack.
        let lead = level.velocity_of(t.id).unwrap_or(Vec3::ZERO);
        let dx = t.pos.x + lead.x - self.pos.x;
        let dy = t.pos.y + t.eye_height - 1.100000023841858 - self.pos.y;
        let dz = t.pos.z + lead.z - self.pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        let raider = level
            .kind_of(t.id)
            .is_some_and(|k| crate::ext::in_entity_tag(k, "minecraft:raiders"));
        let health = level.health_of(t.id).unwrap_or(20.0);
        let potion = if raider {
            self.set_target(level, None, crate::entity_events::reason::UNKNOWN);
            if health <= 4.0 {
                "minecraft:healing"
            } else {
                "minecraft:regeneration"
            }
        } else if dist >= 8.0 && !level.has_effect(t.id, "slowness") {
            "minecraft:slowness"
        } else if health >= 8.0 && !level.has_effect(t.id, "poison") {
            "minecraft:poison"
        } else if dist <= 3.0 && !level.has_effect(t.id, "weakness") && self.rng.next_float() < 0.25
        {
            "minecraft:weakness"
        } else {
            "minecraft:harming"
        };
        let item = potion_stack("minecraft:splash_potion", potion);
        let from = Vec3::new(
            self.pos.x,
            self.pos.y + self.eye_height() - 0.10000000149011612,
            self.pos.z,
        );
        let dir = Vec3::new(dx, dy + dist * 0.2, dz);
        let mut rng = crate::entity::entity_rng();
        let power = if dist <= 2.0 { 0.45 } else { 0.75 };
        // Harder worlds throw straighter, like rangedAttackUncertainty.
        let spread = (14 - 4 * i32::from(level.difficulty())) as f32;
        let vel = crate::missile::shoot_velocity(&mut rng, dir, power, spread);
        let h = vel.horizontal_distance_sqr().sqrt();
        let yaw = (vel.x.atan2(vel.z) * 57.2957763671875) as f32;
        let pitch = (vel.y.atan2(h) * 57.2957763671875) as f32;
        let mut e = crate::potion::throw_potion(
            0,
            item,
            false,
            from,
            -yaw,
            -pitch,
            Some(self.id),
            false,
            rng,
        );
        e.vel = vel;
        e.yaw = yaw;
        e.pitch = pitch;
        fx.push(Effect::Spawn(Box::new(e)));
        let p = 0.8 + self.rng.next_float() * 0.4;
        self.play_sound("minecraft:entity.witch.throw", 1.0, p, fx);
    }

    fn witch_drinking(&self) -> bool {
        matches!(
            self.meta.get(witch::DATA_USING_ITEM.index),
            Some(MetaValue::Boolean(true))
        )
    }

    /// A witch drinks a potion that helps it, like Witch aiStep.
    pub(crate) fn witch_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        // The heal cooldown runs every tick, like decrementCooldown in Witch aiStep.
        let c = &mut self.caster().heal_cooldown;
        *c = (*c - 1).max(0);
        if self.witch_drinking() {
            let left = self.caster().drinking;
            self.caster().drinking = left - 1;
            if left > 0 {
                return;
            }
            self.meta
                .set(witch::DATA_USING_ITEM.index, MetaValue::Boolean(false));
            let held = self.equipment(super::equip::MAINHAND);
            self.set_equipment(super::equip::MAINHAND, ItemStack::empty());
            match potion_of(&held).as_deref() {
                Some("minecraft:healing") => {
                    self.heal_mob(4.0, crate::entity_events::regain::MAGIC)
                }
                Some("minecraft:water_breathing") => self.witch_effect("water_breathing", 3600),
                Some("minecraft:fire_resistance") => self.witch_effect("fire_resistance", 3600),
                Some("minecraft:swiftness") => self.witch_effect("speed", 3600),
                _ => {}
            }
            self.game_event(GameEvent::Drink, fx);
            self.m().set_drink_slowdown(false);
            return;
        }
        let eye = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y + self.eye_height()),
            mth::floor(self.pos.z),
        ];
        let eye_wet = magnetite_data::blocks::fluid(level.block(eye[0], eye[1], eye[2]))
            == magnetite_data::blocks::Fluid::Water;
        let burning = self.m().x.fire_ticks > 0
            || self
                .m()
                .last_damage
                .is_some_and(|(s, _)| s.is("minecraft:is_fire"));
        let hurt = self.m().health < self.m().max_health;
        let far = self
            .m()
            .x
            .target
            .and_then(|id| level.player(id).or_else(|| level.living(id)))
            .is_some_and(|t| t.pos.distance_sqr(self.pos) > 121.0);
        let potion = if self.rng.next_float() < 0.15
            && eye_wet
            && !self.has_mob_effect("water_breathing")
        {
            Some("minecraft:water_breathing")
        } else if self.rng.next_float() < 0.15 && burning && !self.has_mob_effect("fire_resistance")
        {
            Some("minecraft:fire_resistance")
        } else if self.rng.next_float() < 0.05 && hurt {
            Some("minecraft:healing")
        } else if self.rng.next_float() < 0.5 && far && !self.has_mob_effect("speed") {
            Some("minecraft:swiftness")
        } else {
            None
        };
        if let Some(p) = potion {
            let item = potion_stack("minecraft:potion", p);
            self.set_equipment(super::equip::MAINHAND, item);
            self.caster().drinking = 32;
            self.meta
                .set(witch::DATA_USING_ITEM.index, MetaValue::Boolean(true));
            let pitch = 0.8 + self.rng.next_float() * 0.4;
            self.play_sound("minecraft:entity.witch.drink", 1.0, pitch, fx);
            self.m().set_drink_slowdown(true);
        }
        if self.rng.next_float() < 7.5e-4 {
            self.broadcast_event(15, fx);
        }
    }

    fn witch_effect(&mut self, name: &str, duration: i32) {
        if let Some(e) = effect(name, duration) {
            let drink = crate::entity_events::cause::POTION_DRINK;
            self.add_mob_effect_by(e, crate::entity_events::EffectCause::of(drink));
        }
    }

    /// Opens or closes a shulker shell, like setRawPeekAmount.
    pub(crate) fn set_peek(&mut self, amount: i32, fx: &mut Vec<Effect>) {
        let cur = match self.meta.get(shulker::DATA_PEEK_ID.index) {
            Some(MetaValue::Byte(b)) => *b as i32,
            _ => 0,
        };
        if cur == amount {
            return;
        }
        let sound = if amount == 0 {
            "minecraft:entity.shulker.close"
        } else {
            "minecraft:entity.shulker.open"
        };
        self.play_sound(sound, 1.0, 1.0, fx);
        self.meta
            .set(shulker::DATA_PEEK_ID.index, MetaValue::Byte(amount as i8));
    }

    /// Fires a shulker bullet at a target, like ShulkerAttackGoal tick.
    pub(crate) fn shulker_shoot(
        &mut self,
        t: &NearPlayer,
        level: &impl Level,
        fx: &mut Vec<Effect>,
    ) {
        let face = match self.meta.get(shulker::DATA_ATTACH_FACE_ID.index) {
            Some(MetaValue::Direction(d)) => *d,
            _ => 0,
        };
        let axis = match face {
            0 | 1 => Axis::Y,
            2 | 3 => Axis::Z,
            _ => Axis::X,
        };
        let h = level
            .kind_of(t.id)
            .and_then(magnetite_data::entities::by_id)
            .map_or(1.8, |k| k.height as f64);
        let b = self.bbox();
        let center = (b.min + b.max) * 0.5;
        let bullet = crate::missile::new_shulker_bullet(
            0,
            self.id,
            center,
            (t.id, t.pos, h),
            Some(axis),
            level,
            crate::entity::entity_rng(),
        );
        fx.push(Effect::Spawn(Box::new(bullet)));
        let pitch = (self.rng.next_float() - self.rng.next_float()) * 0.2 + 1.0;
        self.play_sound("minecraft:entity.shulker.shoot", 2.0, pitch, fx);
    }
}

impl super::Mob {
    // Witches stand still while they drink, like SPEED_MODIFIER_DRINKING.
    fn set_drink_slowdown(&mut self, on: bool) {
        self.set_cube_speed(if on { 0.0 } else { 0.25 });
    }
}

// Potion id in the potion contents of a stack.
fn potion_of(stack: &ItemStack) -> Option<String> {
    if stack.is_empty() {
        return None;
    }
    let tag = crate::item_nbt::item_to_nbt(stack);
    let comps = tag.get("components")?.as_compound()?;
    let pc = comps.get("minecraft:potion_contents")?;
    match pc {
        Tag::String(s) => Some(s.clone()),
        Tag::Compound(c) => c.get("potion").and_then(Tag::as_str).map(str::to_owned),
        _ => None,
    }
}

// Top face full enough to stand fangs on, like isFaceSturdy up.
pub(crate) fn sturdy_top(state: u32) -> bool {
    magnetite_data::blocks::collision_boxes(state)
        .iter()
        .any(|b| b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0)
}

/// Goals of llamas, witches, evokers and shulkers, run by the goal selector.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SpellGoal {
    /// Vanilla RangedAttackGoal.
    Ranged {
        speed: f64,
        min: i32,
        max: i32,
        radius: f64,
        attack_time: i32,
        see_time: i32,
    },
    /// Vanilla RangedZombieRangedAttackGoal, which only runs while a throw beats a swing.
    RangedZombie {
        speed: f64,
        radius: f64,
        attack_time: i32,
        see_time: i32,
    },
    /// Vanilla ShulkerAttackGoal.
    ShulkerAttack { attack_time: i32 },
    /// Vanilla ShulkerPeekGoal.
    ShulkerPeek { time: i32 },
    /// Vanilla SpellcasterUseSpellGoal of one spell.
    UseSpell {
        spell: u8,
        warmup: i32,
        next_at: u32,
    },
    /// Vanilla SpellcasterCastingSpellGoal.
    Casting,
    /// Vanilla AvoidEntityGoal against players.
    Avoid { dist: f64, walk: f64, sprint: f64 },
    /// Vanilla LlamaAttackWolfGoal.
    AttackWolf,
    /// Vanilla NearestHealableRaiderTargetGoal of a witch in a raid.
    HealRaiders {
        /// Raider found by the last search.
        found: Option<i32>,
        /// Selection passes the target stayed out of sight.
        unseen: i32,
    },
}

impl SpellGoal {
    /// Ranged attack with intervals and radius.
    pub(crate) fn ranged(speed: f64, min: i32, max: i32, radius: f64) -> Self {
        SpellGoal::Ranged {
            speed,
            min,
            max,
            radius,
            attack_time: -1,
            see_time: 0,
        }
    }

    /// The ice ball goal of a frostbite.
    pub(crate) fn ranged_zombie(speed: f64, radius: f64) -> Self {
        SpellGoal::RangedZombie {
            speed,
            radius,
            attack_time: -1,
            see_time: 0,
        }
    }

    /// The raider healing target goal of a witch.
    pub(crate) fn heal_raiders() -> Self {
        SpellGoal::HealRaiders {
            found: None,
            unseen: 0,
        }
    }

    /// A spell goal of an evoker.
    pub(crate) fn spell(spell: u8) -> Self {
        SpellGoal::UseSpell {
            spell,
            warmup: 0,
            next_at: 0,
        }
    }

    /// True for goals that tick every game tick.
    pub(crate) fn every_tick(&self) -> bool {
        matches!(
            self,
            SpellGoal::Ranged { .. }
                | SpellGoal::RangedZombie { .. }
                | SpellGoal::ShulkerAttack { .. }
        )
    }
}

fn reduced(ticks: i32) -> i32 {
    (ticks + 1) / 2
}

fn target_of<P>(e: &mut Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let id = e.m().x.target?;
    level
        .player(id)
        .or_else(|| level.living(id))
        .filter(|p| p.attackable)
}

/// Least range a target stays visible within, like MIN_VISIBILITY_DISTANCE_FOR_INVISIBLE_TARGET.
const MIN_VISIBILITY: f64 = 2.0;

// A witch in a running raid, like Raider hasActiveRaid.
fn in_active_raid<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    if e.m().x.raid_goal.is_none() {
        return false;
    }
    let at = [
        mth::floor(e.pos.x),
        mth::floor(e.pos.y),
        mth::floor(e.pos.z),
    ];
    level.raid_at(at).is_some_and(|r| r.active)
}

// Nearest raider other than a witch it sees within its follow range, like findTarget.
fn healable_raider<P>(e: &mut Entity<P>, level: &impl Level) -> Option<i32> {
    let range = e.m().follow_range;
    let witch = e.kind.id;
    let mut near = Vec::new();
    level.entities_near(&e.bbox().inflate(range, 4.0, range), &mut near);
    let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let mut best: Option<(f64, i32)> = None;
    for n in near {
        if n.id == e.id
            || !n.alive
            || !n.attackable
            || n.kind == witch
            || !crate::ext::in_entity_tag(n.kind, "minecraft:raiders")
        {
            continue;
        }
        // An invisible raider without armor is seen only up close, like getVisibilityPercent.
        let seen = if level.has_effect(n.id, "invisibility") {
            0.7 * 0.1
        } else {
            1.0
        };
        let reach = (range * seen).max(MIN_VISIBILITY);
        if n.pos.distance_sqr(e.pos) > reach * reach {
            continue;
        }
        let Some(t) = level.living(n.id) else {
            continue;
        };
        if !sees(e, level, &t) {
            continue;
        }
        let d = n.pos.distance_sqr(eye);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, n.id));
        }
    }
    best.map(|(_, id)| id)
}

fn sees<P>(e: &Entity<P>, level: &impl Level, p: &NearPlayer) -> bool {
    let from = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let to = Vec3::new(p.pos.x, p.pos.y + p.eye_height, p.pos.z);
    e.clip(level, from, to).is_none()
}

// A walk target away from a threat, like DefaultRandomPos getPosAway.
fn pos_away<P>(e: &mut Entity<P>, level: &impl Level, from: Vec3) -> Option<Vec3> {
    let mine = from.distance_sqr(e.pos);
    for _ in 0..10 {
        let p = super::nav::random_pos(e, level, 16, 7, false)?;
        if from.distance_sqr(p) > mine {
            return Some(p);
        }
    }
    None
}

pub(crate) fn can_use<P>(g: &mut SpellGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        SpellGoal::Ranged { .. } => target_of(e, level).is_some(),
        SpellGoal::RangedZombie { .. } => {
            target_of(e, level).is_some_and(|t| e.should_throw_at(&t, level, false))
        }
        SpellGoal::ShulkerAttack { .. } => target_of(e, level).is_some() && level.difficulty() != 0,
        SpellGoal::ShulkerPeek { .. } => {
            e.m().x.target.is_none() && e.rng.next_int(reduced(40)) == 0
        }
        SpellGoal::UseSpell { spell, next_at, .. } => {
            let casting = e.spell_ticks() > 0;
            if casting || e.age < *next_at {
                return false;
            }
            if *spell == WOLOLO {
                return e.m().x.target.is_none() && e.find_wololo(level);
            }
            if target_of(e, level).is_none() {
                return false;
            }
            if *spell == SUMMON_VEX {
                let vex = magnetite_data::entities::by_name("minecraft:vex").map(|k| k.id);
                let mut near = Vec::new();
                level.entities_near(&e.bbox().inflate(16.0, 16.0, 16.0), &mut near);
                let count = near
                    .iter()
                    .filter(|n| {
                        Some(n.kind) == vex && n.alive && n.pos.distance_sqr(e.pos) <= 256.0
                    })
                    .count() as i32;
                return e.rng.next_int(8) + 1 > count;
            }
            true
        }
        SpellGoal::Casting => e.spell_ticks() > 0,
        SpellGoal::Avoid { dist, .. } => {
            let Some(p) = level.nearest_attackable(e.pos, *dist) else {
                return false;
            };
            if !sees(e, level, &p) {
                return false;
            }
            let Some(to) = pos_away(e, level, p.pos) else {
                return false;
            };
            if super::nav::plan(e, level, to).is_none() {
                return false;
            }
            e.caster().flee = Some(to);
            true
        }
        SpellGoal::HealRaiders { found, .. } => {
            if e.caster().heal_cooldown > 0 || !e.rng.next_bool() || !in_active_raid(e, level) {
                return false;
            }
            *found = healable_raider(e, level);
            found.is_some()
        }
        SpellGoal::AttackWolf => {
            if e.rng.next_int(reduced(16)) != 0 {
                return false;
            }
            let range = e.m().follow_range * 0.25;
            let wolf = magnetite_data::entities::by_name("minecraft:wolf").map(|k| k.id);
            let mut near = Vec::new();
            level.entities_near(&e.bbox().inflate(range, 4.0, range), &mut near);
            let pos = e.pos;
            let best = near
                .iter()
                .filter(|n| Some(n.kind) == wolf && n.alive && !level.tamed(n.id))
                .min_by(|a, b| a.pos.distance_sqr(pos).total_cmp(&b.pos.distance_sqr(pos)))
                .map(|n| n.id);
            if best.is_some() {
                e.set_target(level, best, crate::entity_events::reason::CLOSEST_ENTITY);
            }
            best.is_some()
        }
    }
}

pub(crate) fn can_continue<P>(g: &mut SpellGoal, e: &mut Entity<P>, level: &impl Level) -> bool {
    match g {
        SpellGoal::Ranged { .. } | SpellGoal::AttackWolf => target_of(e, level).is_some(),
        SpellGoal::RangedZombie { .. } => {
            target_of(e, level).is_some_and(|t| e.should_throw_at(&t, level, true))
        }
        SpellGoal::HealRaiders { unseen, .. } => {
            // Like TargetGoal canContinueToUse with the memory of sixty ticks.
            let Some(t) = target_of(e, level) else {
                return false;
            };
            let range = e.m().follow_range;
            if t.pos.distance_sqr(e.pos) > range * range {
                return false;
            }
            if sees(e, level, &t) {
                *unseen = 0;
            } else {
                *unseen += 1;
                if *unseen > reduced(60) {
                    return false;
                }
            }
            true
        }
        SpellGoal::ShulkerAttack { .. } => target_of(e, level).is_some() && level.difficulty() != 0,
        SpellGoal::ShulkerPeek { time } => e.m().x.target.is_none() && *time > 0,
        SpellGoal::UseSpell { spell, warmup, .. } => {
            if *spell == WOLOLO {
                e.wololo_target().is_some() && *warmup > 0
            } else {
                target_of(e, level).is_some() && *warmup > 0
            }
        }
        SpellGoal::Casting => e.spell_ticks() > 0,
        SpellGoal::Avoid { .. } => !e.m().nav.is_done(),
    }
}

pub(crate) fn start<P>(g: &mut SpellGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        SpellGoal::ShulkerAttack { attack_time } => {
            *attack_time = 20;
            e.queue_peek(100);
        }
        SpellGoal::ShulkerPeek { time } => {
            *time = reduced(20 * (1 + e.rng.next_int(3)));
            e.queue_peek(30);
        }
        SpellGoal::UseSpell {
            spell,
            warmup,
            next_at,
        } => {
            let w = e.start_spell(*spell);
            *warmup = reduced(w);
            let interval = match *spell {
                SUMMON_VEX => 340,
                FANGS => 100,
                _ => 140,
            };
            *next_at = e.age + interval;
        }
        SpellGoal::Casting => e.m().nav.stop(),
        SpellGoal::Avoid { walk, .. } => {
            if let Some(to) = e.caster().flee {
                super::nav::move_to(e, level, to, *walk);
            }
        }
        SpellGoal::HealRaiders { found, unseen } => {
            e.caster().heal_cooldown = reduced(200);
            e.set_target(level, *found, crate::entity_events::reason::CLOSEST_ENTITY);
            *unseen = 0;
        }
        SpellGoal::RangedZombie { .. } => e.set_aggressive(true),
        SpellGoal::Ranged { .. } | SpellGoal::AttackWolf => {}
    }
}

pub(crate) fn stop<P>(g: &mut SpellGoal, e: &mut Entity<P>, level: &impl Level) {
    match g {
        SpellGoal::Ranged {
            attack_time,
            see_time,
            ..
        } => {
            *attack_time = -1;
            *see_time = 0;
        }
        SpellGoal::RangedZombie {
            attack_time,
            see_time,
            ..
        } => {
            *attack_time = -1;
            *see_time = 0;
            e.set_aggressive(false);
        }
        SpellGoal::ShulkerAttack { .. } => e.queue_peek(0),
        SpellGoal::ShulkerPeek { .. } => {
            if e.m().x.target.is_none() {
                e.queue_peek(0);
            }
        }
        SpellGoal::UseSpell { spell, .. } => {
            if *spell == WOLOLO {
                e.clear_wololo();
            }
        }
        SpellGoal::Casting => e.set_spell(0),
        SpellGoal::Avoid { .. } => e.caster().flee = None,
        SpellGoal::AttackWolf => {
            e.set_target(level, None, crate::entity_events::reason::FORGOT_TARGET);
        }
        SpellGoal::HealRaiders { found, .. } => {
            *found = None;
            e.set_target(level, None, crate::entity_events::reason::FORGOT_TARGET);
        }
    }
}

pub(crate) fn tick<P>(
    g: &mut SpellGoal,
    e: &mut Entity<P>,
    level: &impl Level,
    fx: &mut Vec<Effect>,
) {
    match g {
        SpellGoal::Ranged {
            speed,
            min,
            max,
            radius,
            attack_time,
            see_time,
        } => {
            let Some(t) = target_of(e, level) else {
                return;
            };
            let d2 = e.pos.distance_sqr(t.pos);
            let seen = sees(e, level, &t);
            *see_time = if seen { *see_time + 1 } else { 0 };
            if d2 <= *radius * *radius && *see_time >= 5 {
                e.m().nav.stop();
            } else if e.m().nav.is_done() || e.age.is_multiple_of(10) {
                super::nav::move_to(e, level, t.pos, *speed);
            }
            e.m()
                .look
                .set_look_at(Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z));
            *attack_time -= 1;
            if *attack_time == 0 {
                if !seen {
                    return;
                }
                let dist = d2.sqrt() / *radius;
                e.ranged_attack(&t, level, fx);
                *attack_time = mth::floor(dist * (*max - *min) as f64 + *min as f64);
            } else if *attack_time < 0 {
                let f = d2.sqrt() / *radius;
                *attack_time = mth::floor(*min as f64 + f * (*max - *min) as f64);
            }
        }
        SpellGoal::RangedZombie {
            speed,
            radius,
            attack_time,
            see_time,
        } => {
            let Some(t) = target_of(e, level) else {
                return;
            };
            let d2 = e.pos.distance_sqr(t.pos);
            let seen = sees(e, level, &t);
            *see_time = if seen { *see_time + 1 } else { 0 };
            // It keeps walking at the target while it throws, like stopWhenInRange false.
            if e.m().nav.is_done() || e.age.is_multiple_of(10) {
                super::nav::move_to(e, level, t.pos, *speed);
            }
            e.m()
                .look
                .set_look_at(Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z));
            let (min, max) = super::frostbite::ranged_intervals(level.difficulty());
            *attack_time -= 1;
            if *attack_time == 0 {
                if !seen {
                    return;
                }
                let dist = d2.sqrt() / *radius;
                e.ranged_attack(&t, level, fx);
                *attack_time = mth::floor(dist * f64::from(max - min) + f64::from(min));
            } else if *attack_time < 0 {
                let f = d2.sqrt() / *radius;
                *attack_time = mth::floor(f64::from(min) + f * f64::from(max - min));
            }
        }
        SpellGoal::ShulkerAttack { attack_time } => {
            *attack_time -= 1;
            let Some(t) = target_of(e, level) else {
                return;
            };
            e.m()
                .look
                .set_look_at(Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z));
            if e.pos.distance_sqr(t.pos) < 400.0 {
                if *attack_time <= 0 {
                    *attack_time = 20 + e.rng.next_int(10) * 20 / 2;
                    e.shulker_shoot(&t, level, fx);
                }
            } else {
                e.set_target(level, None, crate::entity_events::reason::UNKNOWN);
            }
        }
        SpellGoal::ShulkerPeek { time } => *time -= 1,
        SpellGoal::UseSpell { spell, warmup, .. } => {
            *warmup -= 1;
            if *warmup == 0 {
                e.cast_spell(*spell, level, fx);
            }
        }
        SpellGoal::Casting => {
            let at = target_of(e, level)
                .map(|t| Vec3::new(t.pos.x, t.pos.y + t.eye_height, t.pos.z))
                .or_else(|| {
                    let w = e.wololo_target()?;
                    level
                        .living(w)
                        .map(|s| s.pos + Vec3::new(0.0, s.eye_height, 0.0))
                });
            if let Some(at) = at {
                e.m().look.set_look_at(at);
            }
        }
        SpellGoal::Avoid { sprint, walk, dist } => {
            let near = level
                .nearest_attackable(e.pos, *dist)
                .is_some_and(|p| p.pos.distance_sqr(e.pos) < 49.0);
            let speed = if near { *sprint } else { *walk };
            e.m().move_ctl.speed_mod = speed;
        }
        SpellGoal::AttackWolf | SpellGoal::HealRaiders { .. } => {}
    }
}

impl<P> Entity<P> {
    /// Ticks until a witch may pick another raider to heal, players are left alone meanwhile.
    pub(crate) fn witch_heal_cooldown(&self) -> i32 {
        self.mob()
            .filter(|m| m.x.name == "witch")
            .and_then(|m| m.x.caster.as_ref())
            .map_or(0, |c| c.heal_cooldown)
    }

    // Peek changes wait for a tick with an effect list to play their sound.
    fn queue_peek(&mut self, amount: i32) {
        self.caster().peek = Some(amount);
    }

    /// Per tick upkeep of spells, potions, vex life and queued shell sounds.
    pub(crate) fn caster_tick(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let name = self.m().x.name;
        if self.mob().is_none_or(|m| m.x.caster.is_none()) && name != "witch" {
            return;
        }
        if let Some(sound) = self.caster().prepare.take() {
            self.play_sound(sound, 1.0, 1.0, fx);
        }
        if let Some(p) = self.caster().peek.take() {
            self.set_peek(p, fx);
        }
        let s = self.caster();
        if s.spell_ticks > 0 {
            s.spell_ticks -= 1;
        }
        match name {
            "witch" => self.witch_tick(level, fx),
            "vex" => self.tick_vex_life(tick, fx),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "witch_tests.rs"]
mod witch_tests;
