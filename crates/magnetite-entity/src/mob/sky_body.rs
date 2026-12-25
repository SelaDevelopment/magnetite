// What flying mobs remember and show.

use super::goals::live_target;
use super::kinds::Behaviour;
use super::sky::{Glide, Hover};
use super::targets::may_fight;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::Vec3;
use crate::thing::{ThingKind, new_fireball};
use magnetite_data::entity_data::{blaze, ghast, vex};
use magnetite_data::registries::ENTITY_TYPE;
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;

/// How far a cat scares a phantom.
const CAT_RANGE: f64 = 16.0;
/// Highest offset of a blaze above its target.
const BLAZE_SPREAD: f64 = 6.891;

fn as_pos(tag: &Tag) -> Option<[i32; 3]> {
    match tag {
        Tag::IntArray(v) => v.as_slice().try_into().ok(),
        _ => None,
    }
}

impl<P> Entity<P> {
    /// Where a phantom glides.
    pub(super) fn glide_state(&mut self) -> &mut Glide {
        match self.m().x.behaviour.as_deref_mut() {
            Some(Behaviour::Phantom(g)) => g,
            _ => unreachable!("only phantoms glide"),
        }
    }

    fn hover(&mut self) -> Option<&mut Hover> {
        match self.m().x.behaviour.as_deref_mut() {
            Some(Behaviour::Blaze(h)) => Some(h),
            _ => None,
        }
    }

    /// The block a vex stays near.
    pub(super) fn vex_bound(&self) -> Option<[i32; 3]> {
        self.kept("bound_pos").and_then(as_pos)
    }

    /// Makes a vex stay near a block.
    pub(super) fn bind_vex(&mut self, at: [i32; 3]) {
        self.set_kept("bound_pos", Some(Tag::IntArray(at.to_vec())));
    }

    /// The block a phantom circles around.
    pub(super) fn phantom_anchor(&self) -> Option<[i32; 3]> {
        self.kept("anchor_pos").and_then(as_pos)
    }

    /// Makes a phantom circle around a block.
    pub fn set_phantom_anchor(&mut self, at: [i32; 3]) {
        self.set_kept("anchor_pos", Some(Tag::IntArray(at.to_vec())));
    }

    // Sets one bit of a synched byte.
    fn set_flag(&mut self, index: u8, bit: u8, on: bool) {
        let now = match self.meta.get(index) {
            Some(MetaValue::Byte(b)) => *b as u8,
            _ => 0,
        };
        let new = if on { now | bit } else { now & !bit };
        self.meta.set(index, MetaValue::Byte(new as i8));
    }

    /// True while a vex charges.
    pub(super) fn vex_charges(&self) -> bool {
        matches!(self.meta.get(vex::DATA_FLAGS_ID.index), Some(MetaValue::Byte(b)) if b & 1 != 0)
    }

    pub(super) fn set_vex_charging(&mut self, on: bool) {
        self.set_flag(vex::DATA_FLAGS_ID.index, 1, on);
    }

    pub(super) fn set_blaze_charged(&mut self, on: bool) {
        self.set_flag(blaze::DATA_FLAGS_ID.index, 1, on);
    }

    pub(super) fn set_ghast_charging(&mut self, on: bool) {
        self.meta
            .set(ghast::DATA_IS_CHARGING.index, MetaValue::Boolean(on));
    }

    /// True right after a hit.
    pub(super) fn hurt_recently(&self) -> bool {
        self.mob().is_some_and(|m| m.hurt_time > 0)
    }

    /// Cats around a phantom hiss at it.
    pub(super) fn cats_near(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let Some(cat) = ENTITY_TYPE.id("cat") else {
            return false;
        };
        let mut near = Vec::new();
        let area = self.bbox().inflate(CAT_RANGE, CAT_RANGE, CAT_RANGE);
        level.entities_near(&area, &mut near);
        near.retain(|n| n.kind == cat && n.alive && n.bbox().intersects(&area));
        for c in &near {
            fx.push(Effect::Game(GameOp::Hiss { cat: c.id }));
        }
        !near.is_empty()
    }

    /// Plays an event of the level where it is.
    pub(super) fn level_event(&self, event: i32, fx: &mut Vec<Effect>) {
        if !self.is_silent() {
            let pos = self.block_pos();
            fx.push(Effect::Game(GameOp::LevelEvent {
                event,
                pos,
                data: 0,
            }));
        }
    }

    /// Shoots a fireball.
    pub(super) fn spit_fire(&mut self, name: &str, from: Vec3, way: Vec3, fx: &mut Vec<Effect>) {
        let rng = crate::entity::entity_rng();
        let mut ball = new_fireball(0, name, from, way, Some(self.id), false, rng);
        (ball.yaw, ball.pitch) = (self.yaw, self.pitch);
        // Plugins and data packs change the blast of a ghast.
        let blast = self.kept("ExplosionPower").and_then(Tag::as_i64);
        if let Some(blast) = blast
            && let Some(ThingKind::Fireball { power, .. }) = ball.thing_mut().map(|t| &mut t.kind)
        {
            *power = f32::from(blast as i8);
        }
        fx.push(Effect::Spawn(Box::new(ball)));
    }

    /// Rises over its target as a blaze does.
    pub(super) fn blaze_hover(&mut self, level: &impl Level) {
        let Some(h) = self.hover() else {
            return;
        };
        h.next -= 1;
        let mut height = h.height;
        if h.next <= 0 {
            height = self.rng.triangle(0.5, BLAZE_SPREAD) as f32;
            if let Some(h) = self.hover() {
                (h.next, h.height) = (100, height);
            }
        }
        let Some(t) = live_target(self, level) else {
            return;
        };
        let eye = self.pos.y + self.eye_height();
        if t.pos.y + t.eye_height > eye + f64::from(height) && may_fight(self, level, t.id) {
            self.vel.y += (0.30000001192092896 - self.vel.y) * 0.30000001192092896;
            self.needs_sync = true;
        }
    }
}
