// Skeleton horse traps that lightning leaves behind.

use super::copper_golem::MobWork;
use crate::Gone;
use crate::entity::{Effect, Entity, GameOp, Level};
use magnetite_nbt::{Compound, Tag};

/// Ticks a trap waits for a player before it vanishes.
pub const TRAP_MAX_LIFE: i32 = 18_000;
/// Distance at which a player springs the trap.
const TRAP_RANGE: f64 = 10.0;

/// Nbt key a natural lightning bolt carries when its strike may leave a trap.
pub const TRAP_ROLL_KEY: &str = "magnetite:skeleton_trap";
/// Nbt key of a lightning bolt that only flashes.
pub const VISUAL_ONLY_KEY: &str = "magnetite:visual_only";

/// Saved data key of a bolt that does nothing to the world.
pub const EFFECT_ONLY_KEY: &str = "magnetite:effect_only";

impl<P> Entity<P> {
    /// True for a skeleton horse waiting as a trap.
    pub fn is_horse_trap(&self) -> bool {
        self.mob()
            .and_then(|m| m.x.horse.as_ref())
            .is_some_and(|h| h.trap)
    }

    /// Makes a skeleton horse a trap or a plain horse.
    pub fn set_horse_trap(&mut self, trap: bool) {
        if self.kind.name != "minecraft:skeleton_horse" {
            return;
        }
        let h = self.m().x.horse.get_or_insert_with(Box::default);
        h.trap = trap;
    }

    /// The goal and the despawn timer of a trap.
    pub(crate) fn tick_horse_trap(&mut self, fx: &mut Vec<Effect>) {
        let trap = self.is_horse_trap();
        self.m().goals.set_trap(trap);
        if !trap {
            return;
        }
        let persistent = self.mob().is_some_and(|m| m.x.persistent);
        let time = {
            let h = self.m().x.horse.get_or_insert_with(Box::default);
            let t = h.trap_time;
            h.trap_time += 1;
            t
        };
        if !persistent && time >= TRAP_MAX_LIFE {
            self.remove(Gone::Despawn, fx);
        }
    }

    /// True when a player is close enough to spring the trap.
    pub(super) fn trap_bait(&self, level: &impl Level) -> bool {
        self.is_horse_trap() && level.nearest_player(self.pos, TRAP_RANGE).is_some()
    }

    /// Springs the trap unless a plugin keeps it.
    pub(super) fn spring_trap(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_horse_trap() {
            return;
        }
        let mut near = Vec::new();
        let area = self.bbox().inflate(TRAP_RANGE, TRAP_RANGE, TRAP_RANGE);
        level.entities_near(&area, &mut near);
        let players: Vec<i32> = near
            .iter()
            .filter(|n| n.is_player && n.alive && !level.spectator(n.id))
            .filter(|n| n.pos.distance_sqr(self.pos) < TRAP_RANGE * TRAP_RANGE)
            .map(|n| n.id)
            .collect();
        if players.is_empty() || crate::mob_hooks::horse_trap(self, &players) {
            return;
        }
        // The trap springs.
        self.set_horse_trap(false);
        self.apply_age(0);
        fx.push(Effect::Game(GameOp::MobWork(MobWork::SkeletonTrap {
            horse: self.id,
        })));
    }

    /// Writes the trap fields of a skeleton horse.
    pub(crate) fn save_horse_trap(&self, tag: &mut Compound) {
        if self.kind.name != "minecraft:skeleton_horse" {
            return;
        }
        let (trap, time) = self
            .mob()
            .and_then(|m| m.x.horse.as_ref())
            .map_or((false, 0), |h| (h.trap, h.trap_time));
        tag.insert("SkeletonTrap".into(), Tag::from(trap));
        tag.insert("SkeletonTrapTime".into(), Tag::Int(time));
    }

    /// Reads what save_horse_trap wrote.
    pub(crate) fn load_horse_trap(&mut self, tag: &Compound) {
        if self.kind.name != "minecraft:skeleton_horse" {
            return;
        }
        let trap = tag
            .get("SkeletonTrap")
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        let time = tag
            .get("SkeletonTrapTime")
            .and_then(Tag::as_i64)
            .unwrap_or(0) as i32;
        let h = self.m().x.horse.get_or_insert_with(Box::default);
        h.trap = trap;
        h.trap_time = time;
    }

    /// True for a lightning bolt that does nothing to the world.
    pub fn lightning_effect_only(&self) -> bool {
        self.nbt_rest
            .as_ref()
            .is_some_and(|r| r.contains_key(EFFECT_ONLY_KEY))
    }

    /// True for a lightning bolt that only flashes and hurts nothing.
    pub fn lightning_visual_only(&self) -> bool {
        self.nbt_rest
            .as_ref()
            .is_some_and(|r| r.contains_key(VISUAL_ONLY_KEY))
    }
}
