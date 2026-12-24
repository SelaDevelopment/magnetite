// A mob's melee hit with its held weapon and its enchantments.

use super::attack::{self, Arena};
use super::spear::Stab;
use super::weapon;
use crate::game::Game;
use crate::loot_world::GameWorld;
use crate::mob_world::difficulty_at;
use magnetite_data::entity_data::living_entity;
use magnetite_entity::enchant_fx::{self, EnchantContext, HitParties};
use magnetite_entity::entity_events::{Burner, Who, combust};
use magnetite_entity::entity_hooks::Push;
use magnetite_entity::loot::{KillerGear, LootAttack, LootEntity, with_killer_gear};
use magnetite_entity::mob::nbt::is_zombie;
use magnetite_entity::{Aabb, DamageSource, Effect, Rng, Vec3, VehicleOp};
use magnetite_protocol::types::ItemStack;

// Hurts a player while the loot of a kill sees the gear of the attacker.
fn hurt_by(game: &mut Game, gear: KillerGear, target: i32, src: DamageSource, damage: f32) -> bool {
    let tick = game.tick;
    let entities = &mut game.entities;
    let teams = &game.world.cmd.scoreboard;
    let (fx, hurt) = crate::mobs::level_random(&game.world.cmd, |r| {
        with_killer_gear(gear, || {
            crate::survival::damage::apply_queued_hit(
                (entities, teams),
                target,
                src,
                damage,
                tick,
                r,
            )
        })
    });
    game.apply_effects(fx);
    hurt
}

/// A mob hurts a player without a weapon. True when it did.
pub(crate) fn hurt_player(game: &mut Game, target: i32, src: DamageSource, damage: f32) -> bool {
    let Some(a) = src.attacker.and_then(|id| game.entities.get(id)) else {
        return false;
    };
    let gear = attack::gear_of(a, &super::loot_of(a));
    hurt_by(game, gear, target, src, damage)
}

// A blow of a mob with the weapon in its main hand.
struct Blow {
    attacker: i32,
    target: i32,
    weapon: ItemStack,
    src: DamageSource,
    me: LootEntity,
    them: LootEntity,
    attack: LootAttack,
    gear: Option<KillerGear>,
    victim_pos: Vec3,
    living: bool,
    damage: f32,
    rng: Rng,
}

impl Blow {
    // The blow with enchanted damage.
    fn new(game: &mut Game, attacker: i32, target: i32, damage: f32) -> Option<Self> {
        if attacker == target {
            return None;
        }
        let a = game.entities.get(attacker)?;
        if !a.is_alive() || a.removed {
            return None;
        }
        let weapon = super::main_hand(a);
        let src = weapon::damage_source(&weapon, a);
        let me = super::loot_of(a);
        let gear = Some(attack::gear_of(a, &me));
        let t = game.entities.get_mut(target).filter(|t| !t.removed)?;
        let mut blow = Self {
            attacker,
            target,
            attack: super::melee_attack(&src, &me),
            weapon,
            src,
            me,
            gear,
            rng: Rng::new(t.rng.next_long() as u64),
            them: super::loot_of(t),
            victim_pos: t.pos,
            living: attack::is_living(t),
            damage,
        };
        blow.damage = blow.modify(game, "damage", damage);
        Some(blow)
    }

    // A value with the weapon enchantments applied.
    fn modify(&mut self, game: &Game, effect: &str, base: f32) -> f32 {
        let ctx = EnchantContext {
            this: Some(&self.them),
            attack: Some(&self.attack),
            origin: Some(self.victim_pos.to_array()),
            world: Some(&GameWorld(game, game.dims.active)),
            ..Default::default()
        };
        enchant_fx::modify_value(effect, &self.weapon, ctx, base, &mut self.rng)
    }

    // Half the enchanted attack knockback.
    fn knockback(&mut self, game: &mut Game) -> f32 {
        let base = game.entities.get(self.attacker).map_or(0.0, |a| {
            a.mob_attribute("attack_knockback")
                .map(|(_, v)| v)
                .or_else(|| a.kind.attribute("attack_knockback"))
                .unwrap_or(0.0)
        });
        self.modify(game, "knockback", base as f32) / 2.0
    }

    // Deals the damage.
    fn land(&mut self, game: &mut Game) -> bool {
        let (target, src, damage) = (self.target, self.src, self.damage);
        let player = game.entities.get(target).is_some_and(|t| t.is_player());
        match self.gear.take().filter(|_| player) {
            Some(gear) => hurt_by(game, gear, target, src, damage),
            None => game.hurt_entity_hit(target, src, damage),
        }
    }

    // Pushes a living victim along the look of the attacker.
    fn push(&self, game: &mut Game, power: f32) {
        if power <= 0.0 || !self.living {
            return;
        }
        let yaw = game.entities.get(self.attacker).map_or(0.0, |a| a.yaw);
        let Some(t) = game.entities.get_mut(self.target) else {
            return;
        };
        let why = Push::new(Some(self.attacker), "ENTITY_ATTACK");
        attack::push_back(t, f64::from(power), yaw, why);
        if let Some(a) = game.entities.get_mut(self.attacker) {
            a.vel = a.vel.multiply(0.6, 1.0, 0.6);
        }
    }

    // What the enchantments of the weapon and armor do after a hit.
    fn after_hit(&mut self, game: &mut Game) -> Vec<Effect> {
        let tick = game.tick;
        let victim = self.living.then_some(self.target);
        if let Some(a) = game.entities.get_mut(self.attacker) {
            super::note_victim(a, victim, tick);
        }
        let attacker = game
            .entities
            .get(self.attacker)
            .map(|a| (self.attacker, a.pos));
        let hit = HitParties {
            victim: &self.them,
            victim_pos: self.victim_pos,
            attack: &self.attack,
            attacker,
            direct: attacker,
            lone: false,
            world: Some(&GameWorld(game, game.dims.active)),
        };
        enchant_fx::post_attack(&hit, Some(&self.weapon), &mut self.rng)
            .into_iter()
            .map(|f| Effect::Enchanted(Box::new(f)))
            .collect()
    }
}

// A burning zombie with empty hands now and then sets what it hit alight.
fn singe(game: &mut Game, blow: &Blow) -> Option<Effect> {
    let a = game.entities.get(blow.attacker)?;
    let burns = a.mob().is_some_and(|m| m.x.fire_ticks > 0) && !a.fireproof();
    if !burns || !blow.weapon.is_empty() || !is_zombie(a.kind.name) {
        return None;
    }
    let at = a.pos.to_array().map(|v| v.floor() as i32);
    let difficulty = difficulty_at(game, at);
    let a = game.entities.get_mut(blow.attacker)?;
    if a.rng.next_float() >= difficulty * 0.3 {
        return None;
    }
    let target = blow.target;
    let burner = Who::of(game.entities.get(blow.attacker)?);
    let victim = Who::of(game.entities.get(target)?);
    let seconds = (2 * difficulty as i32) as f32;
    let seconds = combust(victim, seconds, Burner::Entity(burner))?;
    Some(Effect::Ignite { target, seconds })
}

/// A mob hits its target in the commit phase with the damage its attack worked out.
pub(crate) fn melee(game: &mut Game, attacker: i32, target: i32, damage: f32) {
    let own = game.entities.get_mut(attacker);
    if own.is_some_and(|a| a.own_attack(target)) {
        return;
    }
    let Some(mut blow) = Blow::new(game, attacker, target, damage) else {
        return;
    };
    // Safe because the commit phase runs alone.
    let pair = unsafe { game.entities.get_shared(attacker) }
        .zip(unsafe { game.entities.get_shared(target) });
    let Some((a, t)) = pair else {
        return;
    };
    let smashes = weapon::smashes(&blow.weapon, a, t);
    let fall = a.fall_distance;
    if smashes {
        let per = blow.modify(game, "smash_damage_per_fallen_block", 0.0);
        blow.damage += weapon::smash_bonus(a, per);
    }
    let kb = blow.knockback(game);
    if blow.land(game) {
        blow.push(game, kb);
        if smashes && blow.living {
            smash(game, attacker, target, fall);
        }
        let mut fx = blow.after_hit(game);
        // A hit of a slime squelches.
        if let Some(a) = game.entities.get_mut(attacker)
            && matches!(a.kind.name, "minecraft:slime" | "minecraft:magma_cube")
        {
            let pitch = (a.rng.next_float() - a.rng.next_float()) * 0.2 + 1.0;
            a.play_sound("minecraft:entity.slime.attack", 1.0, pitch, &mut fx);
        }
        if let Some(a) = game.entities.get_mut(attacker) {
            a.strike_sound(&mut fx);
        }
        // A frostbite hit chills what it hurt.
        let frostbite = game
            .entities
            .get(attacker)
            .is_some_and(|a| a.kind.name == "minecraft:frostbite");
        if frostbite && blow.living {
            fx.extend(magnetite_entity::mob::frostbite::melee_freeze(
                attacker, target,
            ));
        }
        let bee = game
            .entities
            .get(attacker)
            .is_some_and(|a| a.kind.name == "minecraft:bee");
        if bee {
            let difficulty = game.world.difficulty as u8;
            if blow.living {
                super::strike::stick(game, target, living_entity::DATA_STINGER_COUNT_ID.index);
            }
            if let Some(a) = game.entities.get_mut(attacker) {
                a.lose_sting(target, blow.living, difficulty, &mut fx);
            }
        }
        fx.extend(singe(game, &blow));
        game.apply_effects(fx);
    }
    if let Some(a) = game.entities.get(attacker)
        && let Some(lunging) = weapon::lunging(a, &blow.weapon)
    {
        let pos = a.pos;
        let fired = enchant_fx::entity_effects(
            "post_piercing_attack",
            &lunging,
            "mainhand",
            &blow.me,
            pos,
            &mut blow.rng,
        );
        let fx = fired
            .into_iter()
            .map(|f| Effect::Enchanted(Box::new(f)))
            .collect();
        game.apply_effects(fx);
    }
    publish(game, target);
    publish(game, attacker);
}

/// A charging mob runs its spear into an entity.
pub(super) fn stab(game: &mut Game, attacker: i32, target: i32, s: &Stab) -> bool {
    let Some(mut blow) = Blow::new(game, attacker, target, s.damage) else {
        return false;
    };
    let hurt = s.damages && blow.land(game);
    if s.knocks {
        let kb = blow.knockback(game);
        blow.push(game, 0.4);
        blow.push(game, kb);
    }
    let riding = game
        .entities
        .get(target)
        .is_some_and(|t| t.vehicle.is_some() && !super::spear::sits_fast(t));
    let dismounted = s.dismounts && riding;
    let mut fx = Vec::new();
    if dismounted {
        fx.push(Effect::Vehicle(VehicleOp::Dismount { passenger: target }));
    }
    if hurt {
        fx.extend(blow.after_hit(game));
    }
    game.apply_effects(fx);
    publish(game, target);
    publish(game, attacker);
    hurt || s.knocks || dismounted
}

fn publish(game: &mut Game, id: i32) {
    if let (Some(e), Some(p)) = (
        game.entities.get(id).map(|e| e.pub_state()),
        game.entities.published(id),
    ) {
        p.publish(&e);
    }
}

// The smash of a mob's falling mace.
fn smash(game: &mut Game, attacker: i32, target: i32, fall: f64) {
    let mut fx = Vec::new();
    {
        let near = |area: &Aabb| game.ids_in(area);
        let ours = |_: i32| true;
        let reader = crate::explosion::Reader(&game.chunks);
        let arena = Arena {
            entities: &game.entities,
            tick: game.tick,
            blocks: &reader,
            near: &near,
            ours: &ours,
            teams: Some(&game.world.cmd.scoreboard),
            dragons: &game.dragons,
            shielded: &|_, _| false,
        };
        // Safe because the commit phase runs alone and the two ids differ.
        let (Some(a), Some(t)) = (unsafe { game.entities.get_unchecked(attacker) }, unsafe {
            game.entities.get_unchecked(target)
        }) else {
            return;
        };
        let mut rng = Rng::new(a.rng.next_long() as u64);
        a.fall_distance = fall;
        attack::smash(&arena, a, t, &mut rng, &mut fx);
    }
    game.apply_effects(fx);
}

#[cfg(test)]
#[path = "mob_melee_tests.rs"]
mod tests;
