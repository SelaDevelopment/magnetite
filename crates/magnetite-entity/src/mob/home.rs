// The place a mob stays near.

use super::brain::{dist_sqr, near_center};
use super::nav;
use crate::entity::{Entity, Level};
use crate::gameevent::containing;
use crate::math::Vec3;
use magnetite_nbt::{Compound, Tag};

/// Block and radius a mob stays within.
pub type Home = ([i32; 3], i32);

// How close a led mob walks up to its holder.
const FOLLOWED: f64 = 2.0;

// Mobs that find no ways have no use for a home.
fn wanders(kind: &str) -> bool {
    !matches!(
        kind,
        "minecraft:bat" | "minecraft:ghast" | "minecraft:phantom" | "minecraft:ender_dragon"
    )
}

impl<P> Entity<P> {
    /// Home block and radius of a mob.
    pub fn mob_home(&self) -> Option<Home> {
        self.mob()?.x.home
    }

    /// Gives a mob a home or takes it.
    pub fn set_mob_home(&mut self, home: Option<Home>) {
        if let Some(m) = self.mob_mut() {
            m.x.home = home;
        }
    }

    /// Makes the place of the holder of a lead the home.
    pub(crate) fn settle_by(&mut self, holder: [i32; 3], radius: i32) {
        if wanders(self.kind.name) {
            self.set_mob_home(Some((holder, radius)));
        }
    }

    /// Walks up to the holder of a slack lead.
    pub(crate) fn walk_after(&mut self, holder: Vec3, level: &impl Level) {
        let kind = self.kind.name;
        let follows = wanders(kind) && !matches!(kind, "minecraft:allay" | "minecraft:happy_ghast");
        if !follows || self.mob().is_none_or(|m| m.goals.panicking()) {
            return;
        }
        let gap = holder - self.pos;
        let to = self.pos + gap.normalize() * (gap.length() - FOLLOWED).max(0.0);
        let llama = matches!(kind, "minecraft:llama" | "minecraft:trader_llama");
        nav::move_to(self, level, to, if llama { 2.0 } else { 1.0 });
    }

    /// Keeps the goals from walking for a moment.
    pub(crate) fn stop_walks(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.goals.stunned = true;
        }
    }

    /// True when a block lies inside the home or there is none.
    pub fn within_home(&self, p: [i32; 3]) -> bool {
        self.mob_home()
            .is_none_or(|(h, r)| dist_sqr(h, p) < i64::from(r).pow(2))
    }

    /// True when a point lies inside the home or there is none.
    pub(super) fn point_within_home(&self, p: Vec3) -> bool {
        self.mob_home()
            .is_none_or(|(h, r)| near_center(h, p, f64::from(r)))
    }

    /// True when the block of an entity lies inside the home or there is none.
    pub(super) fn home_holds(&self, level: &impl Level, id: i32) -> bool {
        self.mob_home().is_none()
            || super::targets::living(level, id)
                .is_none_or(|t| self.within_home(containing(t.pos.to_array())))
    }

    /// True when the home is near enough to limit random spots this far around.
    pub fn home_limits(&self, reach: f64) -> bool {
        self.mob_home()
            .is_some_and(|(h, r)| near_center(h, self.pos, f64::from(r) + reach + 1.0))
    }

    /// The block a random step leads to. A home bends the step its way.
    pub(super) fn step_to(&mut self, reach: f64, step: [i32; 3]) -> [i32; 3] {
        let mut at = self.pos + Vec3::from_array(step.map(f64::from));
        if let Some((h, _)) = self.mob_home().filter(|_| reach > 1.0) {
            let mut pull = |at: f64, to: i32| {
                let by = self.rng.next_double() * reach / 2.0;
                if at > f64::from(to) { -by } else { by }
            };
            at.x += pull(self.pos.x, h[0]);
            at.z += pull(self.pos.z, h[2]);
        }
        containing(at.to_array())
    }

    /// Writes the home. A turtle saves its beach over the block later.
    pub(super) fn save_home(&self, tag: &mut Compound) {
        if let Some((h, r)) = self.mob_home() {
            tag.insert("home_radius".into(), Tag::Int(r));
            tag.insert("home_pos".into(), Tag::IntArray(h.to_vec()));
        }
    }

    /// Reads the home.
    pub(super) fn load_home(&mut self, tag: &Compound) {
        let radius = tag.get("home_radius").and_then(Tag::as_i64).unwrap_or(-1) as i32;
        let home = match tag.get("home_pos") {
            Some(Tag::IntArray(a)) if a.len() == 3 => [a[0], a[1], a[2]],
            _ => [0; 3],
        };
        self.set_mob_home((radius >= 0).then_some((home, radius)));
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
