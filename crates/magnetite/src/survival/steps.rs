// Statistics and exhaustion of players that move by themselves.

use super::food::add_exhaustion;
use crate::deeds::Tired;
use crate::game::GameEntity;
use crate::stats::custom;
use magnetite_block::state as bs;
use magnetite_block::ticking::in_tag;
use magnetite_entity::{BlockView, Vec3, mth, pose};

/// Centimeters in one step that a flying player must pass to count.
const MIN_FLIGHT: i32 = 25;

/// True when a player holds on to a ladder or something like it.
pub(crate) fn climbs(e: &GameEntity, view: &impl BlockView) -> bool {
    let [x, y, z] = [e.pos.x, e.pos.y, e.pos.z].map(mth::floor);
    let feet = view.block(x, y, z);
    if super::is_spectator(e)
        || crate::player_pose::gliding(e) && in_tag(feet, "minecraft:can_glide_through")
    {
        return false;
    }
    let trapdoor = || {
        let below = view.block(x, y - 1, z);
        bs::name(feet).ends_with("_trapdoor")
            && bs::flag(feet, "open")
            && bs::is(below, "minecraft:ladder")
            && bs::prop(below, "facing") == bs::prop(feet, "facing")
    };
    in_tag(feet, "minecraft:climbable") || trapdoor()
}

fn centimeters(distance: f64) -> i32 {
    (distance as f32 * 100.0).round() as i32
}

/// Counts one step of a player.
pub(crate) fn walked(e: &mut GameEntity, view: &impl BlockView, d: Vec3) {
    if e.vehicle.is_some() || d == Vec3::ZERO {
        return;
    }
    let whole = centimeters(d.length_sqr().sqrt());
    let flat = centimeters(d.horizontal_distance_sqr().sqrt());
    let (stat, cm, cost, why) = if crate::player_pose::swimming(e) {
        ("minecraft:swim_one_cm", whole, 0.01, Tired::Swim)
    } else if e.eyes_in_water(view) {
        (
            "minecraft:walk_under_water_one_cm",
            whole,
            0.01,
            Tired::WalkUnderwater,
        )
    } else if e.in_water {
        (
            "minecraft:walk_on_water_one_cm",
            flat,
            0.01,
            Tired::WalkOnWater,
        )
    } else if climbs(e, view) {
        if d.y > 0.0 {
            custom(e, "minecraft:climb_one_cm", (d.y * 100.0).round() as i32);
        }
        return;
    } else if e.on_ground {
        if e.player().is_some_and(|p| p.sprinting) {
            ("minecraft:sprint_one_cm", flat, 0.1, Tired::Sprint)
        } else if e.pose() == pose::CROUCHING {
            ("minecraft:crouch_one_cm", flat, 0.0, Tired::Crouch)
        } else {
            ("minecraft:walk_one_cm", flat, 0.0, Tired::Walk)
        }
    } else {
        if crate::player_pose::gliding(e) {
            custom(e, "minecraft:aviate_one_cm", whole);
        } else if flat > MIN_FLIGHT {
            custom(e, "minecraft:fly_one_cm", flat);
        }
        return;
    };
    if cm > 0 {
        custom(e, stat, cm);
        add_exhaustion(e, cost * cm as f32 * 0.01, why);
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
