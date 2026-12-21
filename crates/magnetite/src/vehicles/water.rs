// Water bottles put out fires and hurt what water harms.

use super::potions::{named_of, potion_named};
use crate::game::{Game, GameEntity};
use crate::survival::state;
use magnetite_block::items::stack;
use magnetite_entity::entity_events::{Who, change_block, listening_change_block};
use magnetite_entity::mob::kinds::sensitive_to_water;
use magnetite_entity::projectile_hooks::{self as hooks, WaterSplash};
use magnetite_entity::{Aabb, DamageSource, Effect, SplashHit, item_info};

/// How far a water bottle reaches.
const RANGE: f64 = 4.0;

// True for an entity on fire.
fn burns(e: &mut GameEntity) -> bool {
    if e.is_player() {
        return state(e).is_some_and(|s| s.fire_ticks > 0);
    }
    let left = e.mob().map(|m| m.x.fire_ticks);
    let left = left.or_else(|| e.stand_fire()).or_else(|| e.burn_ticks());
    left.is_some_and(|t| t > 0)
}

/// Puts out the fire on an entity with a hiss.
pub(crate) fn put_out(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    if burns(e) {
        e.hiss_out(fx);
    }
    if e.is_player() {
        if let Some(s) = state(e) {
            s.fire_ticks = s.fire_ticks.min(0);
        }
    } else if e.mob().is_some() {
        e.extinguish();
    } else if !e.set_stand_fire(0) {
        e.set_burn(0);
    }
}

// Puts out the block the bottle broke on and the ones around.
fn douse(game: &mut Game, hit: &SplashHit) {
    let Some((block, face)) = hit.block else {
        return;
    };
    let steps = [
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
    ];
    let next = |p: [i32; 3], d: [i32; 3]| [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
    let Some(&out) = usize::try_from(face).ok().and_then(|f| steps.get(f)) else {
        return;
    };
    let at = next(block, out);
    let around = steps[2..].iter().map(|&d| next(at, d));
    let asks = listening_change_block();
    let potion = potion_named(hit);
    let cells: Vec<[i32; 3]> = [at, block].into_iter().chain(around).collect();
    game.with_level(|level| {
        for pos in cells {
            magnetite_block::blocks::douse(level, pos, hit.owner, &mut |new| {
                asks && change_block(Who::named(potion), pos, new)
            });
        }
    });
}

// True when the potion of a bottle has a tag.
fn tagged(hit: &SplashHit, tag: &str) -> bool {
    let potion = item_info::potion_contents(&hit.item).potion;
    potion.is_some_and(|p| stack::in_tag("minecraft:potion", tag, p.0))
}

/// What the water of a broken potion does. False when a plugin stops it.
pub(crate) fn splash(game: &mut Game, hit: &SplashHit) -> bool {
    let hurts = tagged(hit, "minecraft:hurts_water_sensitive_entities");
    let puts_out = tagged(hit, "minecraft:extinguishes_entities");
    let wets = tagged(hit, "minecraft:rehydrates_axolotls");
    if !hurts && !puts_out && !wets && !hooks::water_listening() {
        return true;
    }
    let potion = Aabb::new(hit.pos, hit.pos).inflate(0.125, 0.0, 0.125);
    let area = potion.inflate(RANGE, RANGE / 2.0, RANGE);
    let mut reached = WaterSplash::default();
    for id in game.ids_in(&area) {
        let Some(e) = game.entities.get_mut(id) else {
            continue;
        };
        if !e.is_alive() || !e.bbox().intersects(&area) {
            continue;
        }
        let kind = e.kind.name.trim_start_matches("minecraft:");
        if wets && kind == "axolotl" {
            reached.wet.push(id);
        }
        if e.pos.distance_sqr(hit.pos) >= RANGE * RANGE {
            continue;
        }
        if hurts && sensitive_to_water(kind) {
            reached.hurt.push(id);
        }
        if puts_out && burns(e) {
            reached.put_out.push(id);
        }
    }
    if hooks::water_listening() {
        let named = |id: i32| named_of(game, id);
        let asked = hooks::water_splash(
            potion_named(hit),
            &hit.item,
            (hit.hit, hit.block),
            &reached,
            &named,
        );
        match asked {
            Some(left) => reached = left,
            None => return false,
        }
    }
    if tagged(hit, "minecraft:douses_fire") {
        douse(game, hit);
    }
    let mut magic = DamageSource::projectile(
        "minecraft:indirect_magic",
        hit.owner,
        hit.by_player,
        hit.pos,
    )
    .dealt_by(hit.potion);
    magic.note.potion = Some(true);
    for id in reached.hurt {
        game.hurt_entity_hit(id, magic, 1.0);
    }
    for id in reached.put_out {
        let mut fx = Vec::new();
        if let Some(e) = game.entities.get_mut(id) {
            put_out(e, &mut fx);
        }
        game.apply_effects(fx);
    }
    for id in reached.wet {
        if let Some(e) = game.entities.get_mut(id) {
            e.rehydrate();
        }
    }
    true
}
