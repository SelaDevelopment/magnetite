// A mob's melee hit with its held weapon and its enchantments, like Mob doHurtTarget.

use super::attack::{self, Arena};
use super::weapon;
use crate::game::Game;
use magnetite_entity::enchant_fx::{self, EnchantContext, HitParties};
use magnetite_entity::loot::with_killer_gear;
use magnetite_entity::{Aabb, Effect, Rng};

/// A mob hits its target in the commit phase with the damage its attack worked out.
pub(crate) fn melee(game: &mut Game, attacker: i32, target: i32, damage: f32) {
    if attacker == target {
        return;
    }
    let Some(a) = game.entities.get(attacker) else {
        return;
    };
    if !a.is_alive() || a.removed {
        return;
    }
    let weapon = super::main_hand(a);
    let src = weapon::damage_source(&weapon, a);
    let me = super::loot_of(a);
    let gear = attack::gear_of(a, &me);
    let smashes = weapon::smashes(&weapon, a);
    let knockback = a
        .mob_attribute("attack_knockback")
        .map(|(_, v)| v)
        .or_else(|| a.kind.attribute("attack_knockback"))
        .unwrap_or(0.0) as f32;
    let fall = a.fall_distance;
    let Some(t) = game.entities.get_mut(target) else {
        return;
    };
    if t.removed {
        return;
    }
    let mut rng = Rng::new(t.rng.next_long() as u64);
    let them = super::loot_of(t);
    let victim_pos = t.pos;
    let living = attack::is_living(t);
    let player = t.is_player();
    let melee = super::melee_attack(&src, &me);
    let ctx = EnchantContext {
        this: Some(&them),
        attack: Some(&melee),
        origin: Some(victim_pos.to_array()),
        ..Default::default()
    };
    let mut dmg = enchant_fx::modify_value("damage", &weapon, ctx, damage, &mut rng);
    if smashes && let Some(a) = game.entities.get(attacker) {
        let per =
            enchant_fx::modify_value("smash_damage_per_fallen_block", &weapon, ctx, 0.0, &mut rng);
        dmg += weapon::smash_bonus(&weapon, a, per);
    }
    let kb = enchant_fx::modify_value("knockback", &weapon, ctx, knockback, &mut rng) / 2.0;
    let tick = game.tick;
    let hurt = if player {
        let entities = &mut game.entities;
        let (fx, hurt) = crate::mobs::level_random(&game.world.cmd, |r| {
            with_killer_gear(gear, || {
                crate::survival::damage::apply_queued_hit(entities, target, src, dmg, tick, r)
            })
        });
        game.apply_effects(fx);
        hurt
    } else {
        game.hurt_entity_hit(target, src, dmg)
    };
    if hurt {
        let yaw = game.entities.get(attacker).map_or(0.0, |a| a.yaw);
        if kb > 0.0
            && living
            && let Some(t) = game.entities.get_mut(target)
        {
            attack::push_back(t, f64::from(kb), yaw);
            if let Some(a) = game.entities.get_mut(attacker) {
                a.vel = a.vel.multiply(0.6, 1.0, 0.6);
            }
        }
        if smashes && living {
            smash(game, attacker, target, fall);
        }
        let hit = HitParties {
            victim: &them,
            victim_pos,
            attack: &melee,
            attacker: game.entities.get(attacker).map(|a| (attacker, a.pos)),
            direct: game.entities.get(attacker).map(|a| (attacker, a.pos)),
        };
        let fired = enchant_fx::post_attack(&hit, Some(&weapon), &mut rng);
        let fx: Vec<Effect> = fired
            .into_iter()
            .map(|f| Effect::Enchanted(Box::new(f)))
            .collect();
        game.apply_effects(fx);
    }
    if enchant_fx::has_component(&weapon, "post_piercing_attack")
        && let Some(a) = game.entities.get(attacker)
    {
        let pos = a.pos;
        let fired = enchant_fx::entity_effects(
            "post_piercing_attack",
            &weapon,
            "mainhand",
            &me,
            pos,
            &mut rng,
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

fn publish(game: &mut Game, id: i32) {
    if let (Some(e), Some(p)) = (
        game.entities.get(id).map(|e| e.pub_state()),
        game.entities.published(id),
    ) {
        p.publish(&e);
    }
}

// The smash of a mob's falling mace, like MaceItem hurtEnemy.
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
