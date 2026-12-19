// A projectile hit that runs the enchantments of the item it carries.

use super::attack;
use crate::game::Game;
use crate::loot_world::GameWorld;
use magnetite_entity::enchant_fx::{self, EnchantContext, HitParties};
use magnetite_entity::loot::{LootAttack, LootEntity};
use magnetite_entity::{DamageSource, Effect, ItemHit, Rng, Vec3};
use magnetite_protocol::types::ItemStack;

/// Both sides of a projectile hit as the conditions of enchantments read them.
pub(super) struct Sides {
    them: LootEntity,
    at: Vec3,
    attack: LootAttack,
    attacker: Option<(i32, Vec3)>,
    direct: Option<(i32, Vec3)>,
    /// The item works even when nobody threw it.
    pub(super) lone: bool,
}

impl Sides {
    pub(super) fn of(
        game: &mut Game,
        target: i32,
        src: &DamageSource,
        direct: i32,
    ) -> Option<Self> {
        let t = game.entities.get(target)?;
        let (them, at) = (super::loot_of(t), t.pos);
        let owner = src
            .attacker
            .and_then(|a| game.entities.get(a))
            .map(|a| (a.id, a.pos, super::loot_of(a)));
        let shot = game
            .entities
            .get(direct)
            .map(|d| (d.id, d.pos, d.loot_entity()));
        let who = owner.as_ref().map(|o| o.2.clone());
        let ball = shot.as_ref().map(|b| b.2.clone());
        Some(Self {
            them,
            at,
            attack: LootAttack {
                damage: src.type_name().to_owned(),
                source: who.clone(),
                direct: ball.clone(),
                player: who.clone().filter(|e| e.kind == "minecraft:player"),
                attacker: who,
                direct_attacker: ball,
            },
            attacker: owner.map(|o| (o.0, o.1)),
            direct: shot.map(|b| (b.0, b.1)),
            lone: false,
        })
    }

    pub(super) fn context<'a>(&'a self, world: &'a GameWorld<'a>) -> EnchantContext<'a> {
        EnchantContext {
            this: Some(&self.them),
            attack: Some(&self.attack),
            origin: Some(self.at.to_array()),
            world: Some(world),
            ..Default::default()
        }
    }

    /// Runs the worn effects of the target and those of the item behind the hit.
    pub(super) fn after(&self, game: &mut Game, item: Option<&ItemStack>, rng: &mut Rng) {
        let hit = HitParties {
            victim: &self.them,
            victim_pos: self.at,
            attack: &self.attack,
            attacker: self.attacker,
            direct: self.direct,
            lone: self.lone,
            world: Some(&GameWorld(game, game.dims.active)),
        };
        let fx = enchant_fx::post_attack(&hit, item, rng)
            .into_iter()
            .map(|f| Effect::Enchanted(Box::new(f)))
            .collect();
        game.apply_effects(fx);
    }
}

/// Deals the damage of a projectile at once.
pub(super) fn take(game: &mut Game, target: i32, src: DamageSource, amount: f32) -> bool {
    if !game.entities.get(target).is_some_and(|t| t.is_player()) {
        return game.hurt_entity_hit(target, src, amount);
    }
    if !super::player_hit_allowed(&game.world.cmd.scoreboard, &game.entities, target, &src) {
        return false;
    }
    let tick = game.tick;
    let entities = &mut game.entities;
    let teams = &game.world.cmd.scoreboard;
    let (fx, hurt) = crate::mobs::level_random(&game.world.cmd, |r| {
        crate::survival::damage::apply_queued_hit((entities, teams), target, src, amount, tick, r)
    });
    game.apply_effects(fx);
    hurt
}

/// An entity hurts another with its body.
pub(crate) fn body_hit(game: &mut Game, by: i32, target: i32, amount: f32) {
    let Some(pos) = game.entities.get(by).map(|e| e.pos) else {
        return;
    };
    let Some(seed) = game.entities.get_mut(target).map(|t| t.rng.next_long()) else {
        return;
    };
    let src = DamageSource::mob_attack(by, pos);
    take(game, target, src, amount);
    if let Some(sides) = Sides::of(game, target, &src, by) {
        sides.after(game, None, &mut Rng::new(seed as u64));
    }
}

/// Hurts the target.
pub(crate) fn item_hit(game: &mut Game, h: ItemHit) {
    let ItemHit {
        target,
        src,
        amount,
        direct,
        item,
    } = h;
    let (whole, part) = game.dragons.owner(target);
    let Some(t) = game.entities.get_mut(whole).filter(|t| !t.removed) else {
        return;
    };
    let mut rng = Rng::new(t.rng.next_long() as u64);
    let living = part.is_none() && attack::is_living(t);
    if take(game, target, src, amount)
        && living
        && let Some(sides) = Sides::of(game, target, &src, direct)
    {
        sides.after(game, Some(&item), &mut rng);
    }
}

#[cfg(test)]
#[path = "item_hit_tests.rs"]
mod tests;
