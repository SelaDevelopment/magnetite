// Experience that becomes orbs.

use crate::game::Game;
use magnetite_entity::{Aabb, Award, OrbOrigin, Vec3, entity_rng, new_orb, spawned};

// Orbs of one amount in one place share this many groups.
const GROUPS: i32 = 40;

impl Game {
    /// Turns experience into orbs of the active world.
    pub(crate) fn award(&mut self, mut award: Award) {
        let origin = OrbOrigin {
            reason: award.reason,
            trigger: award.trigger.and_then(|id| self.ent(id)).map(|e| e.uuid),
            source: award.source,
        };
        while let Some((value, count)) = award.next_orb() {
            if !award.whole && self.joins_orb(award.pos, value, count) {
                continue;
            }
            let mut orb = new_orb(0, award.pos, award.way, value, entity_rng());
            if let Some(o) = orb.orb_mut() {
                o.origin = origin;
                o.count = count;
            }
            self.add_entity(spawned(orb));
        }
    }

    // Adds an orb to one that already lies there.
    fn joins_orb(&mut self, pos: Vec3, value: i32, count: i32) -> bool {
        let half = Vec3::new(0.5, 0.5, 0.5);
        let area = Aabb::new(pos - half, pos + half);
        let group = entity_rng().next_int(GROUPS);
        let Some(id) = self.ids_in(&area).into_iter().find(|&id| {
            (id - group) % GROUPS == 0
                && self
                    .ent(id)
                    .and_then(|e| e.orb())
                    .is_some_and(|o| o.value == value)
        }) else {
            return false;
        };
        let Some(orb) = self.entities.get_mut(id).and_then(|e| e.orb_mut()) else {
            return false;
        };
        orb.count = orb.count.saturating_add(count);
        orb.age = 0;
        true
    }
}

#[cfg(test)]
#[path = "orbs_tests.rs"]
mod orbs_tests;
