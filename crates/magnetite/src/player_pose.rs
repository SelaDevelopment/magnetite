// The flags and the pose others see a player in.

use crate::game::GameEntity;
use crate::host::flag;
use crate::player_events::{glide_change, pose_change, swim_change};
use crate::survival::{is_spectator, set_flag_bit, set_meta, state};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_data::{entity, living_entity};
use magnetite_entity::{BlockView, mth, pose};
use magnetite_protocol::types::MetaValue;
use std::sync::atomic::Ordering;

const SNEAKS: u8 = 1;
const SPRINTS: u8 = 3;
const SWIMS: u8 = 4;
const GLIDES: u8 = 7;
// Bit of the living flags while a riptide spin lasts.
const SPINS: i8 = 4;

fn shows(e: &GameEntity, bit: u8) -> bool {
    matches!(e.meta.get(entity::DATA_SHARED_FLAGS_ID.index), Some(MetaValue::Byte(b)) if b & (1 << bit) != 0)
}

/// True while the player glides.
pub(crate) fn gliding(e: &GameEntity) -> bool {
    matches!(e.meta.get(entity::DATA_SHARED_FLAGS_ID.index), Some(MetaValue::Byte(b)) if *b < 0)
}

/// True while the player swims.
pub(crate) fn swimming(e: &GameEntity) -> bool {
    shows(e, SWIMS)
}

/// Starts or stops gliding unless a plugin cancels it.
pub(crate) fn set_gliding(e: &mut GameEntity, on: bool) {
    if gliding(e) == on {
        return;
    }
    if glide_change(e.id, on) {
        let flags = entity::DATA_SHARED_FLAGS_ID.index;
        if let Some(st) = state(e)
            && !st.self_meta.contains(&flags)
        {
            st.self_meta.push(flags);
        }
        return;
    }
    set_flag_bit(e, GLIDES, on);
}

fn set_swimming(e: &mut GameEntity, on: bool) {
    if shows(e, SWIMS) != on && !swim_change(e.id, on) {
        set_flag_bit(e, SWIMS, on);
    }
}

/// Sets the pose and tells plugins when it is a new one.
pub(crate) fn set_pose(e: &mut GameEntity, pose: i32) {
    if !e.is_player() {
        e.take_pose(pose);
    } else if e.pose() != pose {
        pose_change(e.id, pose);
        set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(pose));
    }
}

// Sprinting under water starts a swim.
fn swims(e: &GameEntity, view: &impl BlockView, flying: bool) -> bool {
    if flying || !e.in_water || e.vehicle.is_some() || e.player().is_none_or(|p| !p.sprinting) {
        return false;
    }
    shows(e, SWIMS) || {
        let feet = view.block(
            mth::floor(e.pos.x),
            mth::floor(e.pos.y),
            mth::floor(e.pos.z),
        );
        blocks::fluid(feet) == Fluid::Water && e.eyes_in_water(view)
    }
}

fn wanted(e: &GameEntity, sneaks: bool) -> i32 {
    let spins = matches!(
        e.meta.get(living_entity::DATA_LIVING_ENTITY_FLAGS.index),
        Some(MetaValue::Byte(b)) if b & SPINS != 0
    );
    if e.player().is_some_and(|p| p.survival.sleeping.is_some()) {
        pose::SLEEPING
    } else if shows(e, SWIMS) {
        pose::SWIMMING
    } else if gliding(e) {
        pose::FALL_FLYING
    } else if spins {
        pose::SPIN_ATTACK
    } else if sneaks {
        pose::CROUCHING
    } else {
        pose::STANDING
    }
}

fn fits(e: &GameEntity, view: &impl BlockView, pose: i32) -> bool {
    let area = e.size_in(pose).at(e.pos).deflate(1.0e-7);
    e.no_collision(view, &area)
}

/// Shows what the player does now and picks the pose that fits where it is.
pub(crate) fn tick(e: &mut GameEntity, view: &impl BlockView) {
    let Some(p) = e.player() else {
        return;
    };
    let (held, sprints) = (p.host.flags.load(Ordering::Relaxed), p.sprinting);
    let scale = p.survival.attrs.value("scale") as f32;
    let (sneaks, flying) = (held & flag::SNEAKING != 0, held & flag::FLYING != 0);
    e.scale = scale;
    set_flag_bit(e, SNEAKS, sneaks);
    set_flag_bit(e, SPRINTS, sprints);
    let swim = swims(e, view, flying);
    set_swimming(e, swim);
    if e.plugin_state().is_some_and(|p| p.fixed_pose) {
        return;
    }
    let want = wanted(e, sneaks && !flying);
    let pose = if is_spectator(e) || e.vehicle.is_some() || fits(e, view, want) {
        want
    } else if !fits(e, view, pose::SWIMMING) {
        return;
    } else if fits(e, view, pose::CROUCHING) {
        pose::CROUCHING
    } else {
        pose::SWIMMING
    };
    set_pose(e, pose);
}

#[cfg(test)]
#[path = "player_pose_tests.rs"]
mod tests;
