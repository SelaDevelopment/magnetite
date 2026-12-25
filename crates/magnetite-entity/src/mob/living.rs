use super::encode;
use super::voice::Voice;
use crate::Gone;
use crate::entity::{Body, DamageSource, Effect, Entity, GameOp, Kill, Level};
use crate::entity_hooks::{self, Push};
use crate::ext::Ext;
use crate::hit::{HitMath, Plating};
use crate::item::new_item;
use crate::loot::LootContext;
use crate::math::{Aabb, Vec3, mth};
use crate::passing::{DeathCry, Estate, Passing, thorns_sound};
use crate::physics::BlockView;
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_data::blocks;
use magnetite_data::entity_data::living_entity;
use magnetite_protocol::packets::play::DamageEvent;
use magnetite_protocol::types::{ItemStack, MetaValue};

// Clamped friction with a modifier.
fn modified_friction(friction: f32, modifier: f32) -> f32 {
    (1.0 - (1.0 - friction) * modifier).clamp(0.0, 1.0)
}

/// The input turned by the yaw and scaled by speed.
pub fn input_vector(input: Vec3, speed: f32, yaw: f32) -> Vec3 {
    let len = input.length_sqr();
    if len < 1.0e-7 {
        return Vec3::ZERO;
    }
    let m = (if len > 1.0 { input.normalize() } else { input }) * speed as f64;
    let r = (yaw * mth::DEG_TO_RAD) as f64;
    let (sin, cos) = (mth::sin(r) as f64, mth::cos(r) as f64);
    Vec3::new(m.x * cos - m.z * sin, m.y, m.z * cos + m.x * sin)
}

impl<P> Entity<P> {
    fn move_relative(&mut self, speed: f32, input: Vec3) {
        self.vel = self.vel + input_vector(input, speed, self.yaw);
    }

    pub(crate) fn jump_from_ground(&mut self, level: &impl BlockView) {
        let strength = self.m().jump_strength as f32;
        let mut power = strength * self.block_jump_factor(level);
        // Bigger magma cubes jump higher.
        if self.kind.name == "minecraft:magma_cube" {
            power += self.m().x.size as f32 * 0.1;
        }
        let rabbit = self.kind.name == "minecraft:rabbit";
        if rabbit {
            power *= self.hop_power();
        }
        power += 0.1 * self.mob_effect_level("jump_boost") as f32;
        if power > 1.0e-5 {
            self.vel.y = (power as f64).max(self.vel.y);
            self.needs_sync = true;
        }
        if rabbit {
            self.hop_push();
        }
    }

    fn friction_speed(&mut self, friction: f32) -> f32 {
        let speed = self.m().speed;
        if self.on_ground {
            if friction as f64 > 0.6 {
                speed * (0.21600002 / (friction * friction * friction))
            } else {
                speed
            }
        } else {
            0.02
        }
    }

    pub(super) fn living_move(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let step = if self.sulfur_full() {
            0.0
        } else {
            self.m().step_height()
        };
        let (moved, landed) = self.move_self(level, self.vel, step, true);
        let landed = if self.lands_softly() {
            self.fall_distance = 0.0;
            0.0
        } else {
            self.end_fall(level, landed, tick, fx)
        };
        self.landing_events(level, landed, fx);
        self.movement_events(level, moved.movement, fx);
    }

    // Vanilla LivingEntity travel for mobs on land and in fluids.
    pub(crate) fn travel(
        &mut self,
        level: &impl Level,
        input: Vec3,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        if self.has_mob_effect("slow_falling") || self.has_mob_effect("levitation") {
            self.fall_distance = 0.0;
        }
        let mut input = input;
        if self.is_camel() && self.on_ground && self.camel_refuses_to_move(level.game_time()) {
            self.vel = self.vel.multiply(0.0, 1.0, 0.0);
            input = input.multiply(0.0, 1.0, 0.0);
        }
        if (self.in_water || self.in_lava) && !self.stands_on_fluid(level) {
            self.travel_in_fluid(level, input, tick, fx);
        } else {
            self.travel_in_air(level, input, tick, fx);
        }
    }

    // A strider walks in the lava of its own block as on land.
    fn stands_on_fluid(&self, level: &impl Level) -> bool {
        let p = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        self.kind.name == "minecraft:strider"
            && blocks::fluid(level.block(p[0], p[1], p[2])) == blocks::Fluid::Lava
    }

    /// A strider stands on lava or bobs up through it.
    pub(crate) fn float_strider(&mut self, level: &impl Level) {
        if !self.in_lava {
            return;
        }
        let p = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let above = level.block(p[0], p[1] + 1, p[2]);
        let on_top = self.pos.y > f64::from(p[1]) + 0.5 - 9.999999747378752e-6;
        if on_top && blocks::fluid(above) != blocks::Fluid::Lava {
            self.on_ground = true;
        } else {
            self.vel = self.vel * 0.5 + Vec3::new(0.0, 0.05, 0.0);
        }
    }

    // Gravity after slow falling.
    fn felt_gravity(&self) -> f64 {
        let g = self.gravity();
        if self.vel.y <= 0.0 && self.has_mob_effect("slow_falling") {
            return g.min(0.01);
        }
        g
    }

    fn travel_in_air(&mut self, level: &impl Level, input: Vec3, tick: u64, fx: &mut Vec<Effect>) {
        let below = self.on_pos(0.500001);
        let (friction_mod, drag_mod, omni) = self.drag_mods();
        let block_friction = if self.on_ground {
            modified_friction(
                blocks::movement(level.block(below[0], below[1], below[2])).friction,
                friction_mod,
            )
        } else {
            1.0
        };
        let speed = self.friction_speed(block_friction);
        self.move_relative(speed, input);
        self.hold_on(level);
        let from = self.bbox();
        self.living_move(level, tick, fx);
        self.climb_up(level, &from);
        let m = self.vel;
        let my = match self.mob_effect_level("levitation") {
            0 => m.y - self.felt_gravity(),
            rise => m.y + (0.05 * f64::from(rise) - m.y) * 0.2,
        };
        if self.discards_friction() {
            self.vel = Vec3::new(m.x, my, m.z);
            return;
        }
        let air = modified_friction(0.91, drag_mod);
        let friction = block_friction * air;
        let vertical = if omni {
            air
        } else {
            modified_friction(0.98, drag_mod)
        };
        self.vel = Vec3::new(
            m.x * friction as f64,
            my * vertical as f64,
            m.z * friction as f64,
        );
    }

    fn travel_in_fluid(
        &mut self,
        level: &impl Level,
        input: Vec3,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        // Turtles swim their own way.
        if self.in_water && self.kind.name == "minecraft:turtle" {
            self.move_relative(0.1, input);
            self.living_move(level, tick, fx);
            self.vel = self.vel * 0.9;
            if self.turtle_sinks() {
                self.vel.y -= 0.005;
            }
            return;
        }
        // Drowned glide toward land or their prey.
        if self.drowned_swims(level) {
            self.move_relative(0.01, input);
            self.living_move(level, tick, fx);
            self.vel = self.vel * 0.9;
            return;
        }
        let falling = self.vel.y <= 0.0;
        let old_y = self.pos.y;
        let gravity = self.felt_gravity();
        if self.in_water {
            // Depth strider and other water movement efficiency.
            let (mut slow, mut speed) = (0.8f32, 0.02f32);
            if self.m().x.rises() {
                slow = 0.98;
            }
            let mut walker =
                self.mob()
                    .and_then(|m| m.attrs.as_ref())
                    .map_or(0.0, |a| a.value("water_movement_efficiency")) as f32;
            if !self.on_ground {
                walker *= 0.5;
            }
            if walker > 0.0 {
                slow += (0.54600006 - slow) * walker;
                speed += (self.m().speed - speed) * walker;
            }
            if self.has_mob_effect("dolphins_grace") {
                slow = 0.96;
            }
            self.move_relative(speed, input);
            self.living_move(level, tick, fx);
            self.climb_from_water(level);
            let slow = f64::from(slow);
            let m = self.vel.multiply(slow, 0.800000011920929, slow);
            self.vel = fluid_falling(gravity, falling, m);
        } else {
            self.move_relative(0.02, input);
            self.living_move(level, tick, fx);
            if self.lava_height <= self.fluid_jump_threshold() {
                self.vel = self.vel.multiply(0.5, 0.800000011920929, 0.5);
                self.vel = fluid_falling(gravity, falling, self.vel);
            } else {
                self.vel = self.vel * 0.5;
            }
            if gravity != 0.0 {
                self.vel.y -= gravity / 4.0;
            }
        }
        self.sulfur_float();
        // Jump out of the fluid onto a ledge.
        let v = self.vel;
        let m = self.m();
        if (m.jumping || m.x.led) && self.horizontal_collision {
            let shifted = self.bbox().move_by(Vec3::new(
                v.x,
                v.y + 0.6000000238418579 - self.pos.y + old_y,
                v.z,
            ));
            if self.is_free(level, &shifted) {
                self.vel.y = 0.30000001192092896;
            }
        }
    }

    fn is_free(&self, level: &impl Level, area: &Aabb) -> bool {
        if !self.no_collision(level, area) {
            return false;
        }
        let (x0, x1) = (mth::floor(area.min.x), area.max.x.ceil() as i32);
        let (y0, y1) = (mth::floor(area.min.y), area.max.y.ceil() as i32);
        let (z0, z1) = (mth::floor(area.min.z), area.max.z.ceil() as i32);
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if blocks::fluid(level.block(x, y, z)) != blocks::Fluid::None {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Damages the entity. Returns true if it took damage.
    pub fn hurt(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        match self.own_hurt(src, amount, tick, fx) {
            Some(hit) => hit,
            None => self.hurt_now(src, amount, tick, fx),
        }
    }

    /// Damages the entity without asking its plugin class.
    pub fn hurt_now(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.shrugs_off(src) {
            return false;
        }
        let amount = if self.dies_of(src) { 1000.0 } else { amount };
        self.startle_bee();
        self.may_play_dead(src, amount);
        // Plugin hooks see mobs, things and items. Players go through the hurt effect and the game.
        let hooks = crate::entity::hurt_hooks()
            .filter(|_| matches!(self.body, Body::Mob(_) | Body::Thing(_) | Body::Item(_)));
        let Some(hooks) = hooks else {
            return self.hurt_heard(src, amount, tick, fx);
        };
        let facts = self.hurt_facts();
        let mut amount = amount;
        // A mob asks once it knows what stands between the hit and its health.
        if self.asks_damage(src) {
            match crate::lend(self, || (hooks.damage)(&facts, src, amount, None)) {
                Some(parts) => amount = parts.dealt(),
                None => return false,
            }
        }
        let was_alive = self.is_alive();
        let hit = self.hurt_heard(src, amount, tick, fx);
        // A plugin took the mob away inside the hit. Things go away when they die.
        let taken = self.removed && self.mob().is_some();
        if was_alive && !self.is_alive() && !taken && self.item().is_none() {
            (hooks.death)(&facts, src);
        }
        hit
    }

    /// Asks plugins about a hit that only the entity notices. False when cancelled.
    pub fn may_be_hit(&mut self, src: &DamageSource, amount: f32) -> bool {
        let Some(hooks) = crate::entity::hurt_hooks() else {
            return true;
        };
        let facts = self.hurt_facts();
        crate::lend(self, || (hooks.damage)(&facts, src, amount, None)).is_some()
    }

    // A hit with the sounds that come after it.
    fn hurt_heard(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let cracks = self.golem_cracks();
        let hit = self.hurt_inner(src, amount, tick, fx);
        if hit && !self.is_player() {
            if self.golem_cracks() != cracks {
                self.play_sound("minecraft:entity.iron_golem.damage", 1.0, 1.0, fx);
            }
            self.lava_hiss(src, fx);
        }
        hit || self.dies_of(src)
    }

    // A ghast always dies of its own fireball.
    fn dies_of(&self, src: &DamageSource) -> bool {
        src.note.returned && self.kind.name == "minecraft:ghast"
    }

    // How cracked an iron golem looks.
    fn golem_cracks(&self) -> usize {
        let golem = self.mob();
        let golem = golem.filter(|_| self.kind.name == "minecraft:iron_golem");
        golem.map_or(0, |m| {
            let left = m.health / m.max_health;
            [0.75, 0.5, 0.25].iter().filter(|&&f| left < f).count()
        })
    }

    pub(crate) fn hurt_facts(&self) -> crate::entity::HurtFacts {
        crate::entity::HurtFacts {
            id: self.id,
            uuid: self.uuid,
            kind: self.kind.name,
            pos: self.pos,
            health: self.mob().map_or(0.0, |m| m.health),
        }
    }

    fn hurt_inner(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.is_dragon() {
            return self.hurt_dragon(src, amount, tick, fx);
        }
        match &mut self.body {
            Body::Player(_) => {
                fx.push(Effect::HurtPlayer {
                    id: self.id,
                    src: *src,
                    amount,
                });
                true
            }
            Body::Item(i) => {
                if self.removed {
                    return false;
                }
                i.health = (i.health as f32 - amount) as i32;
                let gone = i.health <= 0 || src.bypasses_cooldown;
                self.sync_velocity = true;
                self.tell_hurt(src, fx);
                if gone {
                    self.spill(fx);
                    self.remove(Gone::Death, fx);
                }
                true
            }
            Body::Mob(_) => self.hurt_mob(src, amount, tick, fx),
            Body::Thing(_) => self.hurt_thing(src, amount, tick, fx),
            Body::Falling(_) => false,
            Body::Orb(o) => {
                if self.removed {
                    return false;
                }
                o.health -= amount as i32;
                if o.health <= 0 {
                    self.remove(Gone::Death, fx);
                }
                true
            }
        }
    }

    /// Sets the health.
    pub fn set_health(&mut self, health: f32) {
        let h = if self.mob().is_some() {
            let m = self.m();
            m.health = mth::clamp(health, 0.0, m.max_health);
            m.health
        } else if let Some(h) = self.set_stand_health(health) {
            h
        } else {
            return;
        };
        self.meta
            .set(living_entity::DATA_HEALTH_ID.index, MetaValue::Float(h));
    }

    // Damage of a hit before anything else counts.
    fn raw_damage(&mut self, amount: f32) -> f32 {
        let amount = self.armadillo_damage(amount);
        if amount.is_finite() {
            amount.max(0.0)
        } else {
            f32::MAX
        }
    }

    // What stands between a hit and the health of this mob.
    fn hit_math(&mut self, src: &DamageSource) -> HitMath {
        let immunity = self.max_no_damage_ticks();
        let m = self.m();
        let fresh = m.damage_cooldown as f32 > immunity as f32 / 2.0;
        let last = (fresh && !src.bypasses_cooldown).then_some(m.last_hurt);
        let helmet = if self.equipment(super::equip::HEAD).is_empty() {
            1.0
        } else {
            0.75
        };
        let armored = !src.is("minecraft:bypasses_armor");
        let plating = armored.then(|| {
            let (armor, toughness) = self.armor_stats();
            let (scale, shift) = self.weapon_armor(src);
            Plating {
                armor,
                toughness,
                scale,
                shift,
            }
        });
        let magical = !src.is("minecraft:bypasses_effects");
        let resists = magical && !src.is("minecraft:bypasses_resistance");
        let enchanted = magical && !src.is("minecraft:bypasses_enchantments");
        HitMath {
            last,
            freezing: src
                .is("minecraft:is_freezing")
                .then(|| super::frost::freeze_damage_scale(self.kind.id, src)),
            helmet: src.is("minecraft:damages_helmet").then_some(helmet),
            block: None,
            plating,
            resistance: if resists {
                self.mob_effect_level("resistance")
            } else {
                0
            },
            protection: if enchanted {
                self.enchant_protection(src)
            } else {
                0.0
            },
            magic: self.magic_share(src),
            absorption: self.absorption(),
        }
    }

    // Witches shrug off most magic and all of their own.
    fn magic_share(&self, src: &DamageSource) -> f32 {
        if self.kind.name != "minecraft:witch" {
            return 1.0;
        }
        if src.attacker == Some(self.id) {
            0.0
        } else if src.is("minecraft:witch_resistant_to") {
            0.15
        } else {
            1.0
        }
    }

    pub(super) fn hurt_mob(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.removed || self.m().is_dead_or_dying() {
            return false;
        }
        if matches!(self.m().x.name, "guardian" | "elder_guardian") {
            self.guardian_hurt_note(src, fx);
        }
        if self.allay_spares(src) || self.shell_stops(src) {
            return false;
        }
        // The Invulnerable tag or short invulnerability. Creative players still hit.
        let m = self.m();
        if (m.invulnerable || m.invulnerable_time > 0)
            && !src.is("minecraft:bypasses_invulnerability")
            && !src.creative
        {
            return false;
        }
        if !self.dies_of(src) && (self.unharmed_by(src) || self.enchant_immune(src)) {
            return false;
        }
        if src.is("minecraft:is_fire") && self.has_mob_effect("fire_resistance") {
            return false;
        }
        if self.kind.name == "minecraft:warden" && self.warden_hurt_note(src) {
            return false;
        }
        if self.kind.name == "minecraft:enderman" && self.enderman_hurt_note(src) {
            return false;
        }
        if self.kind.name == "minecraft:silverfish" {
            self.silverfish_hurt_note(src);
        }
        self.wake_bat();
        if self.kind.name == "minecraft:creaking"
            && let Some(r) = self.creaking_hurt(src, fx)
        {
            return r;
        }
        if self.kind.name == "minecraft:sulfur_cube" && self.sulfur_hurt(src, amount, fx) {
            return !self.sulfur_primed();
        }
        if self.wither_charging() && !src.bypasses_cooldown
            || self.wither_armored() && super::boss::bounces_off(src)
        {
            return false;
        }
        // A wither never hurts itself.
        if self.m().x.boss.is_some() && src.attacker == Some(self.id) {
            return false;
        }
        self.wither_hurt();
        self.m().no_action_time = 0;
        let raw = self.raw_damage(amount);
        let math = self.hit_math(src);
        if math.safe(raw) {
            return false;
        }
        let parts = match crate::entity::hurt_hooks() {
            Some(hooks) => {
                let facts = self.hurt_facts();
                let asked = crate::lend(self, || (hooks.damage)(&facts, src, raw, Some(&math)));
                let Some(parts) = asked else {
                    return false;
                };
                parts
            }
            None => math.parts(raw),
        };
        self.stand_when_hurt();
        let (size, full) = (parts.size(), math.last.is_none());
        let immunity = self.max_no_damage_ticks();
        let m = self.m();
        m.last_hurt = size;
        if full {
            m.damage_cooldown = immunity;
            m.hurt_time = 10;
        }
        self.startle_camel(fx);
        // Wolf armor takes the whole hit before any armor math.
        let absorbed = self.wolf_armor_absorbs(src);
        let hp_before = self.m().health;
        if absorbed {
            self.wolf_armor_hurt(parts.on_armor(), fx);
        } else {
            parts.tell_dealer(src, parts.resisted(), fx);
            self.lose_absorption(parts.absorbed());
            let h = self.m().health - parts.dealt();
            self.set_health(h);
        }
        self.armadillo_hurt(src, fx);
        self.golem_hurt();
        if src.by_player {
            self.m().hurt_by_player_time = 100;
            if src.attacker.is_some() {
                self.m().last_hurt_by_player = src.attacker;
            }
        } else if let Some(tamer) = src.note.tamer {
            // A tame wolf bites in the name of its owner.
            self.m().hurt_by_player_time = 100;
            self.m().last_hurt_by_player = (tamer >= 0).then_some(tamer);
        }
        if full {
            fx.push(Effect::Tracking {
                id: self.id,
                packet: encode(&DamageEvent {
                    entity_id: self.id,
                    source_type: src.kind,
                    source_cause_id: src.attacker.unwrap_or(-1),
                    source_direct_id: src.direct_entity().unwrap_or(-1),
                    source_pos: None,
                }),
            });
            if !src.is("minecraft:no_impact") {
                self.sync_velocity = true;
            }
            let stands = self.dragon().is_some_and(|d| d.phase().sits());
            if !src.is("minecraft:no_knockback") && !stands {
                let (xd, zd) = src.came_from(self.pos).unwrap_or_default();
                if !self.sulfur_knockback(src, xd, zd, size, fx) {
                    let why = Push::damage(src.direct_entity());
                    self.knockback(0.4000000059604645, xd, zd, why);
                }
            }
        }
        self.m().last_damage = Some((*src, tick));
        self.villager_hurt(src, fx);
        self.piglin_struck(src.attacker);
        self.feud_struck(src.attacker);
        if let Some(a) = src.attacker.filter(|_| !src.is("minecraft:no_anger")) {
            self.m().last_hurt_by = Some((a, tick));
        }
        if self.m().health < hp_before {
            self.game_event(crate::gameevent::GameEvent::EntityDamage, fx);
            if self.kind.name == "minecraft:shulker" {
                self.shulker_hurt_note(src);
            }
        }
        self.squid_hurt(fx);
        if self.m().is_dead_or_dying() && !self.totem_saves(src, fx) {
            self.die(src, full, fx);
        } else if full {
            self.m().ambient_sound_time = -self.ambient_interval();
            if absorbed {
                let pitch = self.voice_pitch();
                self.play_sound("minecraft:item.wolf_armor.damage", 1.0, pitch, fx);
            } else {
                self.cry(Voice::Hurt, src, fx);
            }
            self.pricked(src, fx);
        }
        if self.has_mob_effect("infested") {
            super::infested::infested_hurt(self, fx);
        }
        if super::mount::HORSES.contains(&self.m().x.name) && self.rng.next_int(3) == 0 {
            self.rear();
        }
        let target = self.m().x.target.or(src.attacker);
        let zombie = super::nbt::ZOMBIES.contains(&self.m().x.name);
        if let Some(target) = target.filter(|_| zombie) {
            fx.push(Effect::Game(GameOp::Reinforce {
                zombie: self.id,
                target,
            }));
        }
        if src.by_player && src.attacker.is_some() {
            fx.push(Effect::HitLanded(Box::new(crate::HitLanded {
                victim: self.id,
                src: *src,
                dealt: raw,
                taken: size,
                blocked: false,
            })));
        }
        true
    }

    /// Pushes the entity away from a direction.
    pub fn knockback(&mut self, power: f64, mut xd: f64, mut zd: f64, why: Push) {
        if self.kind.name == "minecraft:creaking" && !self.creaking_can_move() {
            return;
        }
        let resistance = self
            .sulfur_knockback_resistance()
            .unwrap_or_else(|| self.mob().map_or(0.0, |m| m.knockback_resistance));
        let power = power * (1.0 - resistance);
        if power <= 0.0 {
            return;
        }
        while xd * xd + zd * zd < 9.999999747378752e-6 {
            xd = (self.rng.next_double() - self.rng.next_double()) * 0.01;
            zd = (self.rng.next_double() - self.rng.next_double()) * 0.01;
        }
        let d = Vec3::new(xd, 0.0, zd).normalize() * power;
        let v = self.vel;
        let next = Vec3::new(
            v.x / 2.0 - d.x,
            if self.on_ground {
                0.4f64.min(v.y / 2.0 + power)
            } else {
                v.y
            },
            v.z / 2.0 - d.z,
        );
        if hooks::listening(ids::KNOCKBACK) {
            let Some(add) = entity_hooks::push(self, why, power, next - v) else {
                return;
            };
            self.vel = v + add;
        } else {
            self.vel = next;
        }
        self.needs_sync = true;
    }

    // The extra sound of thorns.
    fn pricked(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        const HOSTILE: i32 = 5;
        if self.is_silent() {
            return;
        }
        if let Some(packet) = thorns_sound(src, HOSTILE, self.pos, 0) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    /// Ends a life. A loud death plays its sound. False when a listener saved the mob.
    pub(super) fn die(&mut self, src: &DamageSource, loud: bool, fx: &mut Vec<Effect>) -> bool {
        if self.removed || self.m().dead {
            return true;
        }
        match self.own_death(src, loud, fx) {
            Some((died, ran)) => {
                // It still falls over and goes away.
                self.m().dead |= died && !ran;
                died
            }
            None => self.die_now(src, loud, fx),
        }
    }

    pub(crate) fn die_now(&mut self, src: &DamageSource, loud: bool, fx: &mut Vec<Effect>) -> bool {
        let mut kill = Kill {
            victim: self.id,
            pos: self.pos,
            src: *src,
            credit: self.kill_credit(),
            drops: true,
            message: None,
        };
        self.m().dead = true;
        let Some(mut estate) = self.last_will(src, loud, fx) else {
            self.m().dead = false;
            return false;
        };
        if self.is_dragon() {
            // The experience comes out while it bursts.
            self.m().dead = false;
            self.dragon_dies(std::mem::take(&mut estate.xp));
            estate.worth = 0;
            if let Some(hooks) = crate::entity::hurt_hooks().filter(|_| self.is_alive()) {
                (hooks.death)(&self.hurt_facts(), src);
            }
        }
        self.sniffer_died();
        self.villager_died(src.attacker, fx);
        // A zombie may infect a villager.
        let at = fx.len();
        kill.drops = !self.zombie_kill(src, fx);
        let drops = kill.drops;
        fx.insert(at, Effect::Killed(Box::new(kill)));
        if drops {
            self.hand_down(estate, fx);
        } else {
            self.m().estate = Some(Box::new(estate));
        }
        self.broadcast_event(3, fx);
        self.take_pose(crate::size::pose::DYING);
        true
    }

    // Who takes the credit for a death.
    fn kill_credit(&self) -> Option<i32> {
        const MEMORY: u64 = 100;
        let m = self.mob()?;
        if m.hurt_by_player_time > 0 {
            return m.last_hurt_by_player;
        }
        let now = m.last_damage.map_or(0, |d| d.1);
        m.last_hurt_by
            .filter(|&(_, at)| now.saturating_sub(at) <= MEMORY)
            .map(|(id, _)| id)
    }

    // Rolls the drops and asks plugins about the death. None when a listener saved the mob.
    fn last_will(
        &mut self,
        src: &DamageSource,
        loud: bool,
        fx: &mut Vec<Effect>,
    ) -> Option<Estate> {
        let (name, by_player, no_drops) = {
            let m = self.m();
            (
                m.x.name,
                m.hurt_by_player_time > 0 || src.by_player,
                m.world_facts.no_mob_drops,
            )
        };
        let baby = self.is_young();
        // Babies of ageable mobs drop no loot.
        let ageable_baby = baby && super::nbt::saves_age(self.kind.name);
        let loot = !ageable_baby && !no_drops;
        let dragon = self.is_dragon();
        let gives_xp = self.gives_xp();
        let mut worth = if dragon {
            self.dragon_worth()
        } else {
            self.base_xp()
        };
        // The mob itself is the this parameter.
        let this = self.loot_entity();
        // The killer brings itself.
        let gear = src.attacker.and_then(crate::loot::killer_gear);
        if let Some(killer) = gear.as_ref().filter(|_| !dragon) {
            worth = self.worth_to(&killer.entity, worth);
        }
        // The last player that hurt it.
        let noted = self.m().last_player.clone();
        let last = self.killer().filter(|_| by_player).and_then(|p| {
            crate::loot::killer_gear(p).or_else(|| Some(*noted.filter(|g| g.entity.id == p)?))
        });
        let extra = crate::loot::LootExtra {
            luck: last.as_ref().map_or(0.0, |g| g.luck),
            ..Default::default()
        };
        let mut attack = crate::loot::kill_attack(src, gear.as_ref());
        attack.player = last.as_ref().map(|g| g.entity.clone());
        // Slots entries read the slots of the mob and of everyone behind its death.
        let slots = crate::loot::slots_used().then(|| {
            let direct = src.direct.and_then(crate::loot::killer_gear);
            let others = [&gear, &direct, &last].into_iter().flatten();
            let others = others.filter_map(|g| g.slots.clone());
            let own = std::iter::once(std::sync::Arc::new(self.slot_snapshot()));
            crate::PartySlots(own.chain(others).collect())
        });
        let ctx = LootContext {
            killed_by_player: by_player,
            this: Some(&this),
            origin: Some(self.pos.to_array()),
            slots: slots.as_ref().map(|s| s as &dyn crate::loot::LootSlots),
            ..Default::default()
        };
        // A plugin or saved DeathLootTable replaces the table of the type.
        let table = self
            .death_loot_table()
            .unwrap_or_else(|| format!("entities/{name}"));
        // The first victim of a charged creeper leaves its head.
        let creeper = src
            .attacker
            .filter(|&a| !no_drops && crate::loot::makes_skull(a));
        let heads = creeper.map_or_else(Vec::new, |_| {
            let ctx = LootContext {
                killed_by_player: false,
                ..ctx
            };
            let attack = crate::loot::kill_attack(src, gear.as_ref());
            let table = "charged_creeper/root";
            crate::loot::roll_kill_loot(table, &ctx, &Default::default(), &attack, &mut self.rng)
        });
        let mut drops = heads.clone();
        let mut worn = Vec::new();
        if loot {
            let rolled = crate::loot::roll_kill_loot(&table, &ctx, &extra, &attack, &mut self.rng);
            drops.extend(rolled);
            if name == "wither"
                && let Some(star) = magnetite_data::registries::ITEM.id("nether_star")
            {
                drops.push(magnetite_protocol::types::ItemStack::new(star as i32, 1));
            }
            worn = self.drop_equipment(by_player, src, &mut drops);
            self.enderman_death_drop(&mut drops);
            self.carried_loot(&mut drops);
        }
        // A chest and its items always drop.
        self.mount_loot(&mut drops);
        self.allay_loot(&mut drops, &mut worn);
        let xp = if dragon || by_player && gives_xp && !no_drops {
            worth
        } else {
            0
        };
        let (sound, volume, pitch) = self.own_or_usual(Voice::Death, src);
        let mut end = Passing {
            drops,
            xp,
            cry: DeathCry {
                wanted: loud && !self.is_silent(),
                sound,
                source: magnetite_data::entity_facts::of(self.kind.id).source,
                volume,
                pitch,
            },
            revive: f64::from(self.m().max_health),
            saved: false,
        };
        if let Some(hooks) = crate::entity::hurt_hooks() {
            let facts = crate::entity::HurtFacts {
                health: 0.0,
                ..self.hurt_facts()
            };
            crate::lend(self, || (hooks.loot)(&facts, src, &mut end));
        }
        if end.saved {
            self.set_health(end.revive as f32);
            return None;
        }
        if let Some(creeper) = creeper.filter(|_| heads.iter().any(|h| end.drops.contains(h))) {
            crate::loot::skull_made(creeper);
            fx.push(Effect::Game(GameOp::SkullDropped(creeper)));
        }
        let seed = self.rng.next_long();
        if let Some(packet) = end.cry.packet(self.pos, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
            self.pricked(src, fx);
        }
        Some(Estate {
            drops: end.drops,
            gear: worn,
            xp: end.xp.max(0),
            worth: if gives_xp { worth } else { 0 },
            killer: src.attacker,
        })
    }

    /// Drops what a dead mob leaves behind.
    pub(super) fn hand_down(&mut self, estate: Estate, fx: &mut Vec<Effect>) {
        for slot in estate.gear {
            self.set_equipment(slot, ItemStack::empty());
        }
        self.sound_out_equipment(fx);
        if !self.m().world_facts.no_mob_drops || self.kind.name == "minecraft:allay" {
            self.lose_carried();
        }
        self.lose_mount_items();
        for stack in estate.drops {
            let item = new_item(0, self.pos, stack, None, 10, crate::entity::entity_rng());
            fx.push(Effect::Spawn(Box::new(item)));
        }
        self.split_cube(fx);
        // The death event carries the experience.
        let mut source = self.game_source();
        source.xp_reward = estate.worth;
        source.xp_drop = estate.xp;
        source.killer = estate.killer;
        fx.push(Effect::GameEvent(Box::new(crate::gameevent::Emission {
            event: crate::gameevent::GameEvent::EntityDie,
            pos: self.pos.to_array(),
            source: Some(source),
            state: None,
        })));
    }

    // Tells game event listeners that something without a life bar was hit.
    pub(crate) fn tell_hurt(&self, src: &DamageSource, fx: &mut Vec<Effect>) {
        let event = crate::gameevent::GameEvent::EntityDamage;
        let by = src.attacker.map(crate::gameevent::Source::by_id);
        let hit = crate::gameevent::Emission::new(event, self.pos.to_array()).by(by);
        fx.push(Effect::GameEvent(Box::new(hit)));
    }

    /// Kills the entity like the kill command.
    pub fn kill(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        if !self.own_kill(tick, fx) {
            self.kill_now(tick, fx);
        }
    }

    pub(crate) fn kill_now(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        match &self.body {
            Body::Mob(_) if self.is_dragon() => {
                if !self.removed
                    && self
                        .last_will(&DamageSource::generic_kill(), false, fx)
                        .is_some()
                {
                    self.dragon_gone(fx);
                }
            }
            Body::Mob(_) => {
                self.hurt(&DamageSource::generic_kill(), f32::MAX, tick, fx);
            }
            Body::Thing(_) if self.stand().is_some() => {
                self.kill_stand(&DamageSource::generic_kill(), fx);
            }
            Body::Item(_) | Body::Orb(_) | Body::Thing(_) | Body::Falling(_) => {
                if let Some(Ext::Frame(f)) = self.ext() {
                    self.unframe(f, false, fx);
                }
                self.end_by(Gone::Death, fx);
            }
            Body::Player(_) => {}
        }
    }

    /// Ends the life of a mob without hurting it first.
    pub fn die_at_once(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        if self.mob().is_some() {
            self.set_health(0.0);
            self.die(src, true, fx);
        } else if self.stand().is_some() && !self.removed {
            self.set_health(0.0);
            self.kill_stand(src, fx);
        }
    }

    // Body follows head or movement.
    pub(crate) fn tick_body_rotation(&mut self, level: &impl Level) {
        if self.m().x.name == "phantom" {
            self.head_yaw = self.body_yaw;
            self.body_yaw = self.yaw;
            return;
        }
        if self.is_camel() && self.camel_refuses_to_move(level.game_time()) {
            return;
        }
        let rider = self.passengers.first().and_then(|id| level.entity(*id));
        let rider = rider.and_then(|r| magnetite_data::entities::by_id(r.kind));
        self.turn_body(rider.is_some_and(|k| super::Species::of(k).is_some()));
    }

    /// Turns the body after the head. A mob that carries another mob keeps its head still.
    pub(super) fn turn_body(&mut self, carries: bool) {
        let moving = (self.pos.x - self.old_pos.x).powi(2) + (self.pos.z - self.old_pos.z).powi(2)
            > 2.500000277905201e-7;
        let mut body = std::mem::take(&mut self.m().body_rot);
        body.tick(self, moving, carries);
        self.m().body_rot = body;
    }
}

/// Fluid sinking with gravity.
pub(crate) fn fluid_falling(gravity: f64, falling: bool, m: Vec3) -> Vec3 {
    if gravity == 0.0 {
        return m;
    }
    let y = if falling && (m.y - 0.005).abs() >= 0.003 && (m.y - gravity / 16.0).abs() < 0.003 {
        -0.003
    } else {
        m.y - gravity / 16.0
    };
    Vec3::new(m.x, y, m.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::spawned;
    use crate::math::Rng;
    use crate::physics::tests::TestWorld;

    fn cow(pos: Vec3) -> Entity<()> {
        let kind = magnetite_data::entities::by_name("cow").unwrap();
        spawned(super::super::new_mob(1, kind, pos, Rng::new(9)).unwrap())
    }

    // Vanilla falling with zero input.
    #[test]
    fn mob_falls_and_lands_like_vanilla() {
        let w = TestWorld::default();
        let mut e = cow(Vec3::new(0.5, 10.0, 0.5));
        let mut fx = Vec::new();
        let (mut y, mut vy) = (10.0f64, 0.0f64);
        let mut landed_at = None;
        for t in 0..60 {
            if vy.abs() < 0.003 {
                vy = 0.0;
            }
            let post = if y + vy <= 0.0 {
                y = 0.0;
                landed_at.get_or_insert(t);
                0.0
            } else {
                y += vy;
                vy
            };
            vy = (post - 0.08) * 0.98f32 as f64;

            if e.vel.y.abs() < 0.003 {
                e.vel.y = 0.0;
            }
            e.travel(&w, Vec3::ZERO, t, &mut fx);
            assert_eq!(e.pos.y, y, "tick {t}");
            assert_eq!(e.vel.y, vy, "tick {t}");
        }
        assert_eq!(landed_at, Some(17));
        assert_eq!(e.pos.y, 0.0);
        assert!(e.on_ground);
        // Ten blocks of falling hurts a cow.
        assert!(e.mob().unwrap().health < 10.0);
        assert!(fx.iter().any(|f| matches!(f, Effect::Tracking { .. })));
    }

    #[test]
    fn knockback_and_death_drop_loot() {
        let mut e = cow(Vec3::new(0.5, 0.0, 0.5));
        e.on_ground = true;
        let mut fx = Vec::new();
        let src = DamageSource::player_attack(99, Vec3::new(2.5, 0.0, 0.5));
        assert!(e.hurt(&src, 1.0, 0, &mut fx));
        assert_eq!(e.mob().unwrap().health, 9.0);
        // Pushed away from the attacker on X and up by the knockback power.
        assert!(e.vel.x < 0.0 && (e.vel.y - 0.4).abs() < 1e-6, "{:?}", e.vel);
        assert!(e.sync_velocity);
        assert!(
            !e.hurt(&src, 1.0, 1, &mut fx),
            "hurt cooldown blocks equal damage"
        );
        fx.clear();
        e.kill(2, &mut fx);
        assert!(e.mob().unwrap().is_dead_or_dying());
        let beef = magnetite_data::registries::ITEM.id("beef").unwrap() as i32;
        let spawned_beef = fx.iter().any(|f| match f {
            Effect::Spawn(s) => s.item().is_some_and(|i| i.stack.item == beef),
            _ => false,
        });
        assert!(spawned_beef);
        let w = TestWorld::default();
        for _ in 0..20 {
            e.tick_mob(&w, &mut fx);
        }
        assert!(e.removed);
        assert!(
            fx.iter()
                .any(|f| matches!(f, Effect::Remove(1, Gone::Death)))
        );
    }
}
