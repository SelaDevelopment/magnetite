// A projectile hit that runs the enchantments of the item it carries, like doPostAttackEffectsWithItemSource.

use super::attack;
use crate::game::Game;
use magnetite_entity::enchant_fx::{self, HitParties};
use magnetite_entity::loot::LootAttack;
use magnetite_entity::{Effect, ItemHit, Rng};

/// Hurts the target, then runs its worn and the item effects when a living target took the hit.
pub(crate) fn item_hit(game: &mut Game, h: ItemHit) {
    let ItemHit {
        target,
        src,
        amount,
        direct,
        item,
    } = h;
    let Some(t) = game.entities.get_mut(target) else {
        return;
    };
    if t.removed {
        return;
    }
    let mut rng = Rng::new(t.rng.next_long() as u64);
    let living = attack::is_living(t);
    let hurt = if t.is_player() {
        if !super::player_hit_allowed(&game.world.cmd.scoreboard, &game.entities, target, &src) {
            return;
        }
        let tick = game.tick;
        let entities = &mut game.entities;
        let (fx, hurt) = crate::mobs::level_random(&game.world.cmd, |r| {
            crate::survival::damage::apply_queued_hit(entities, target, src, amount, tick, r)
        });
        game.apply_effects(fx);
        hurt
    } else {
        game.hurt_entity_hit(target, src, amount)
    };
    if !hurt || !living {
        return;
    }
    let Some(t) = game.entities.get(target) else {
        return;
    };
    let them = super::loot_of(t);
    let victim_pos = t.pos;
    let owner = src
        .attacker
        .and_then(|a| game.entities.get(a))
        .map(|a| (a.id, a.pos, super::loot_of(a)));
    let ball = game
        .entities
        .get(direct)
        .map(|d| (d.id, d.pos, d.loot_entity()));
    let attack = LootAttack {
        damage: src.type_name().to_owned(),
        source: owner.as_ref().map(|o| o.2.clone()),
        direct: ball.as_ref().map(|b| b.2.clone()),
        attacker: owner.as_ref().map(|o| o.2.clone()),
        direct_attacker: ball.as_ref().map(|b| b.2.clone()),
        player: owner
            .as_ref()
            .map(|o| o.2.clone())
            .filter(|e| e.kind == "minecraft:player"),
    };
    let hit = HitParties {
        victim: &them,
        victim_pos,
        attack: &attack,
        attacker: owner.as_ref().map(|o| (o.0, o.1)),
        direct: ball.as_ref().map(|b| (b.0, b.1)),
    };
    let fx = enchant_fx::post_attack(&hit, Some(&item), &mut rng)
        .into_iter()
        .map(|f| Effect::Enchanted(Box::new(f)))
        .collect();
    game.apply_effects(fx);
}

#[cfg(test)]
#[path = "item_hit_tests.rs"]
mod tests;
