// What enchantments do to projectiles that fly off or hit a block.

use super::attack;
use crate::game::Game;
use crate::loot_world::GameWorld;
use magnetite_entity::enchant_fx::{self, EnchantContext};
use magnetite_entity::{Effect, Rng, Vec3};
use magnetite_protocol::types::ItemStack;

// How far inside a block the point of a hit stays.
const EDGE: f64 = 9.999_999_747_378_752e-6;

/// Runs the enchantments of a projectile that was just shot.
pub(crate) fn shot(game: &mut Game, id: i32) {
    let Some(e) = game.entities.get(id) else {
        return;
    };
    let (items, at) = (e.shot_items(), e.pos);
    for item in &items {
        run(game, "projectile_spawned", item, (id, at), None);
    }
}

/// Runs the enchantments of the weapon behind a projectile that hit a block.
pub(crate) fn struck_block(game: &mut Game, id: i32, hit: Vec3, block: [i32; 3]) {
    let weapon = game.entities.get(id).and_then(|e| e.shot_weapon().cloned());
    let Some(weapon) = weapon else {
        return;
    };
    let inside = |v: f64, low: i32| v.clamp(f64::from(low) + EDGE, f64::from(low) + 1.0 - EDGE);
    let at = Vec3::new(
        inside(hit.x, block[0]),
        inside(hit.y, block[1]),
        inside(hit.z, block[2]),
    );
    let state = game.bs(block);
    run(game, "hit_block", &weapon, (id, at), Some(state));
}

fn run(
    game: &mut Game,
    component: &str,
    item: &ItemStack,
    (id, at): (i32, Vec3),
    state: Option<u32>,
) {
    if !enchant_fx::has_component(item, component) {
        return;
    }
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    let mut rng = Rng::new(e.rng.next_long() as u64);
    let who = e.loot_entity();
    let owner = e.thing().and_then(|t| t.owner);
    let owner = owner.filter(|o| game.entities.get(*o).is_some_and(attack::is_living));
    let fired = {
        let world = GameWorld(game, game.dims.active);
        let ctx = EnchantContext {
            this: Some(&who),
            origin: Some(at.to_array()),
            state,
            world: Some(&world),
            ..Default::default()
        };
        enchant_fx::loose_effects(component, item, ctx, owner, &mut rng)
    };
    let fired = fired.into_iter().map(|f| Effect::Enchanted(Box::new(f)));
    game.apply_effects(fired.collect());
}

#[cfg(test)]
#[path = "shots_tests.rs"]
mod tests;
