use super::encode;
use crate::entity::{Body, DamageSource, Effect, Entity, Kill, Level};
use crate::entity_hooks::{self, Push};
use crate::item::new_item;
use crate::loot::LootContext;
use crate::math::{Aabb, Vec3, mth};
use crate::physics::BlockView;
use crate::plugin_hooks::{self as hooks, ids};
use magnetite_data::blocks;
use magnetite_data::entity_data::{entity, living_entity};
use magnetite_protocol::packets::play::DamageEvent;
use magnetite_protocol::types::MetaValue;

// Clamped friction with a modifier.
fn modified_friction(friction: f32, modifier: f32) -> f32 {
    (1.0 - (1.0 - friction) * modifier).clamp(0.0, 1.0)
}

/// The input turned by the yaw and scaled by speed.
pub(crate) fn input_vector(input: Vec3, speed: f32, yaw: f32) -> Vec3 {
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
        if power > 1.0e-5 {
            self.vel.y = (power as f64).max(self.vel.y);
            self.needs_sync = true;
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

    fn living_move(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let step = if self.sulfur_full() {
            0.0
        } else {
            self.m().step_height()
        };
        let (moved, landed) = self.move_self(level, self.vel, step, true);
        let landed = self.count_landing(landed, tick);
        if landed > 0.0 {
            self.cause_fall_damage(level, landed, tick, fx);
        }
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
        self.living_move(level, tick, fx);
        let m = self.vel;
        let my = m.y - self.m().gravity;
        if self.breeze_discards_friction() {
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
        let gravity = self.m().gravity;
        if self.in_water {
            // Depth strider and other water movement efficiency.
            let (mut slow, mut speed) = (0.8f32, 0.02f32);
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
            self.move_relative(speed, input);
            self.living_move(level, tick, fx);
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
        if self.horizontal_collision {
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

    fn cause_fall_damage(
        &mut self,
        level: &impl BlockView,
        distance: f64,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        let at = self.on_pos(0.2);
        let land = crate::landing::landing(level.block(at[0], at[1], at[2]), distance);
        let m = self.m();
        if m.fall_immune {
            return;
        }
        let damage = land.damage(m.safe_fall, m.fall_multiplier);
        if damage <= 0 {
            return;
        }
        let sound = if damage > 4 {
            "minecraft:entity.generic.big_fall"
        } else {
            "minecraft:entity.generic.small_fall"
        };
        self.play_sound(sound, 1.0, 1.0, fx);
        self.hurt(&land.source(at), damage as f32, tick, fx);
    }

    /// Damages the entity. Returns true if it took damage.
    pub fn hurt(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        // Plugin hooks see mobs and things. Players go through the hurt effect and the game.
        let hooks = crate::entity::hurt_hooks()
            .filter(|_| matches!(self.body, Body::Mob(_) | Body::Thing(_)));
        let Some(hooks) = hooks else {
            return self.hurt_inner(src, amount, tick, fx);
        };
        if self.mob().is_some() && self.ignores_hit(src, amount) {
            return false;
        }
        let facts = crate::entity::HurtFacts {
            id: self.id,
            uuid: self.uuid,
            kind: self.kind.name,
            pos: self.pos,
            health: self.mob().map_or(0.0, |m| m.health),
        };
        let Some(amount) = (hooks.damage)(&facts, src, amount) else {
            return false;
        };
        let was_alive = self.is_alive();
        let hit = self.hurt_inner(src, amount, tick, fx);
        if was_alive && !self.is_alive() {
            (hooks.death)(&facts, src);
        }
        hit
    }

    fn hurt_inner(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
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
                // The attacker is the cause.
                fx.push(Effect::GameEvent(Box::new(
                    crate::gameevent::Emission::new(
                        crate::gameevent::GameEvent::EntityDamage,
                        self.pos.to_array(),
                    )
                    .by(src.attacker.map(crate::gameevent::Source::by_id)),
                )));
                if gone {
                    self.remove(fx);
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
                    self.remove(fx);
                }
                true
            }
        }
    }

    /// Sets the health.
    pub fn set_health(&mut self, health: f32) {
        let m = self.m();
        m.health = health.clamp(0.0, m.max_health);
        let h = m.health;
        self.meta
            .set(living_entity::DATA_HEALTH_ID.index, MetaValue::Float(h));
    }

    // The size of a hit before armor.
    fn hit_size(&mut self, src: &DamageSource, amount: f32) -> f32 {
        let amount = self.armadillo_damage(amount);
        let amount = if amount.is_finite() {
            amount.max(0.0)
        } else {
            f32::MAX
        };
        let amount = amount * super::frost::freeze_damage_scale(self.kind.id, src);
        if self.is_dragon() {
            self.dragon_damage(amount)
        } else {
            amount
        }
    }

    // True while the last hit protects the mob from one of this size.
    fn still_safe(&mut self, src: &DamageSource, size: f32) -> bool {
        let immunity = self.max_no_damage_ticks();
        let m = self.m();
        m.damage_cooldown as f32 > immunity as f32 / 2.0
            && !src.bypasses_cooldown
            && size <= m.last_hurt
    }

    /// True for a hit that does nothing. Plugins never hear of it.
    pub(crate) fn ignores_hit(&mut self, src: &DamageSource, amount: f32) -> bool {
        if self.removed || self.m().is_dead_or_dying() {
            return true;
        }
        let m = self.m();
        let safe = m.invulnerable || m.invulnerable_time > 0;
        if safe && !src.is("minecraft:bypasses_invulnerability") && !src.creative {
            return true;
        }
        let size = self.hit_size(src, amount);
        self.enchant_immune(src) || self.still_safe(src, size)
    }

    fn hurt_mob(
        &mut self,
        src: &DamageSource,
        amount: f32,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if self.removed || self.m().is_dead_or_dying() {
            return false;
        }
        // Lightning scrapes a copper golem one stage back.
        if src.kind == DamageSource::kind_of("minecraft:lightning_bolt")
            && self.kind.name == "minecraft:copper_golem"
        {
            self.scrape_golem();
        }
        // The Invulnerable tag or short invulnerability. Creative players still hit.
        let m = self.m();
        if (m.invulnerable || m.invulnerable_time > 0)
            && !src.is("minecraft:bypasses_invulnerability")
            && !src.creative
        {
            return false;
        }
        if self.enchant_immune(src) {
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
        self.stand_when_hurt();
        if self.kind.name == "minecraft:creaking"
            && let Some(r) = self.creaking_hurt(src, fx)
        {
            return r;
        }
        if self.kind.name == "minecraft:sulfur_cube" && self.sulfur_hurt(src, amount, fx) {
            return !self.sulfur_primed();
        }
        if self.wither_charging() && !src.bypasses_cooldown
            || self.wither_armored() && src.is("minecraft:is_projectile")
        {
            return false;
        }
        self.m().no_action_time = 0;
        let size = self.hit_size(src, amount);
        if self.still_safe(src, size) {
            return false;
        }
        let immunity = self.max_no_damage_ticks();
        let (full, amount) = {
            let m = self.m();
            let last = std::mem::replace(&mut m.last_hurt, size);
            if m.damage_cooldown as f32 > immunity as f32 / 2.0 && !src.bypasses_cooldown {
                (false, size - last)
            } else {
                m.damage_cooldown = immunity;
                m.hurt_time = 10;
                (true, size)
            }
        };
        // Wolf armor takes the whole hit before any armor math.
        let absorbed = self.wolf_armor_absorbs(src);
        let amount = if absorbed || src.is("minecraft:bypasses_armor") || self.is_dragon() {
            amount
        } else {
            let (armor, tough) = self.armor_stats();
            let a = (armor / 5.0)
                .max(armor - amount / (2.0 + tough / 4.0))
                .clamp(0.0, 20.0);
            amount * (1.0 - self.weapon_armor(src, a / 25.0))
        };
        // Protection enchantments on worn gear.
        let dealt = if absorbed
            || amount <= 0.0
            || src.is("minecraft:bypasses_effects")
            || src.is("minecraft:bypasses_enchantments")
        {
            amount
        } else {
            let points = self.enchant_protection(src);
            if points > 0.0 {
                amount * (1.0 - points.clamp(0.0, 20.0) / 25.0)
            } else {
                amount
            }
        };
        let hp_before = self.m().health;
        if absorbed {
            self.wolf_armor_hurt(dealt, fx);
        } else {
            // Absorption takes the hit first.
            let dealt = self.absorb_damage(dealt);
            let h = self.m().health - dealt;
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
            if !src.is("minecraft:no_knockback") && self.m().species != super::Species::Boss {
                let (xd, zd) = src
                    .source_pos
                    .map_or((0.0, 0.0), |p| (p.x - self.pos.x, p.z - self.pos.z));
                if !self.sulfur_knockback(src, xd, zd, size, fx) {
                    let why = Push::damage(src.direct_entity());
                    self.knockback(0.4000000059604645, xd, zd, why);
                }
            }
        }
        self.m().last_damage = Some((*src, tick));
        self.villager_hurt();
        self.piglin_struck(src.attacker);
        if let Some(a) = src.attacker.filter(|_| !src.is("minecraft:no_anger")) {
            self.m().last_hurt_by = Some((a, tick));
        }
        if self.m().health < hp_before {
            self.game_event(crate::gameevent::GameEvent::EntityDamage, fx);
            if self.kind.name == "minecraft:shulker" {
                self.shulker_hurt_note(src);
            }
        }
        self.wither_hurt();
        self.maybe_play_dead();
        if self.m().is_dead_or_dying() && !self.totem_saves(src, fx) {
            if full {
                self.make_sound(|s| &s.death, fx);
            }
            self.die(src, fx);
        } else if full {
            self.m().ambient_sound_time = -super::AMBIENT_INTERVAL;
            if self.armadillo_scared() {
                let pitch = self.voice_pitch();
                self.play_sound("minecraft:entity.armadillo.hurt_reduced", 1.0, pitch, fx);
            } else if absorbed {
                let pitch = self.voice_pitch();
                self.play_sound("minecraft:item.wolf_armor.damage", 1.0, pitch, fx);
            } else {
                self.make_sound(|s| &s.hurt, fx);
            }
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

    pub(super) fn die(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        if self.removed || self.m().dead {
            return;
        }
        let mut kill = Kill {
            victim: self.id,
            pos: self.pos,
            src: *src,
            credit: self.kill_credit(),
            drops: true,
            message: None,
        };
        if self.is_dragon() {
            fx.push(Effect::Killed(Box::new(kill)));
            self.dragon_dies();
            return;
        }
        self.m().dead = true;
        self.sniffer_died();
        self.villager_died(fx);
        // A zombie may infect a villager.
        let at = fx.len();
        let drops = !self.zombie_kill(src, fx);
        kill.drops = drops;
        fx.insert(at, Effect::Killed(Box::new(kill)));
        if drops {
            self.drop_loot(src, fx);
        }
        self.broadcast_event(3, fx);
        self.meta.set(entity::DATA_POSE.index, MetaValue::Pose(7));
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

    pub(super) fn drop_loot(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        let (species, name, by_player, no_drops) = {
            let m = self.m();
            (
                m.species,
                m.x.name,
                m.hurt_by_player_time > 0 || src.by_player,
                m.world_facts.no_mob_drops,
            )
        };
        let baby = self.is_young();
        let size = self.cube_size();
        // Babies of ageable mobs drop no loot.
        let ageable_baby = baby && super::nbt::saves_age(self.kind.name);
        let loot = !ageable_baby && !no_drops;
        // Monsters and hoglins give experience as babies and tadpoles never.
        let gives_xp = name != "tadpole" && (!ageable_baby || name == "hoglin");
        // The mob itself is the this parameter.
        let this = self.loot_entity();
        // The killer brings itself.
        let gear = src.attacker.and_then(crate::loot::killer_gear);
        // The last player that hurt it.
        let noted = self.m().last_player.take();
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
        let mut drops = Vec::new();
        if loot {
            drops = crate::loot::roll_kill_loot(&table, &ctx, &extra, &attack, &mut self.rng);
            if name == "wither"
                && let Some(star) = magnetite_data::registries::ITEM.id("nether_star")
            {
                drops.push(magnetite_protocol::types::ItemStack::new(star as i32, 1));
            }
            self.drop_equipment(by_player, &mut drops);
            self.enderman_death_drop(&mut drops);
            self.drop_carried(&mut drops);
        }
        // A chest and its items always drop.
        self.drop_mount_items(&mut drops);
        let mut xp = if by_player && gives_xp && !no_drops {
            super::state::base_xp(species, name, baby, size, &mut self.rng)
        } else {
            0
        };
        if let Some(hooks) = crate::entity::hurt_hooks() {
            let facts = crate::entity::HurtFacts {
                id: self.id,
                uuid: self.uuid,
                kind: self.kind.name,
                pos: self.pos,
                health: 0.0,
            };
            (hooks.loot)(&facts, src, &mut drops, &mut xp);
        }
        for stack in drops {
            let item = new_item(0, self.pos, stack, None, 10, crate::entity::entity_rng());
            fx.push(Effect::Spawn(Box::new(item)));
        }
        self.split_cube(fx);
        // The death event carries the experience.
        let reward = super::state::base_xp(species, name, baby, size, &mut self.rng);
        let mut source = self.game_source();
        source.xp_reward = if gives_xp { reward } else { 0 };
        source.xp_drop = xp.max(0);
        fx.push(Effect::GameEvent(Box::new(crate::gameevent::Emission {
            event: crate::gameevent::GameEvent::EntityDie,
            pos: self.pos.to_array(),
            source: Some(source),
            state: None,
        })));
    }

    /// Kills the entity like the kill command.
    pub fn kill(&mut self, tick: u64, fx: &mut Vec<Effect>) {
        match &self.body {
            Body::Mob(_) => {
                self.hurt(&DamageSource::generic_kill(), f32::MAX, tick, fx);
            }
            Body::Item(_) | Body::Orb(_) | Body::Thing(_) | Body::Falling(_) => self.remove(fx),
            Body::Player(_) => {}
        }
    }

    // Body follows head or movement.
    pub(crate) fn tick_body_rotation(&mut self) {
        let moving = (self.pos.x - self.old_pos.x).powi(2) + (self.pos.z - self.old_pos.z).powi(2)
            > 2.500000277905201e-7;
        let mut body = std::mem::take(&mut self.m().body_rot);
        body.tick(self, moving);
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
        assert!(fx.iter().any(|f| matches!(f, Effect::Remove(1))));
    }
}
