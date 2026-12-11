// Anger and disturbance of a warden as Paper methods change them, like CraftWarden, with no sound.

use super::{ANGRY, expiry};
use crate::entity::Entity;
use uuid::Uuid;

impl<P> Entity<P> {
    fn is_warden(&self) -> bool {
        self.kind.name == "minecraft:warden" && self.mob().is_some()
    }

    /// Anger at one entity, none for other mobs, like AngerManagement getActiveAnger.
    pub fn warden_anger(&self, id: i32) -> Option<i32> {
        self.is_warden()
            .then(|| self.brain_ref().map_or(0, |b| b.anger.of(id)))
    }

    /// The highest anger of a warden, none for other mobs.
    pub fn warden_highest_anger(&self) -> Option<i32> {
        self.is_warden()
            .then(|| self.brain_ref().map_or(0, |b| b.anger.highest))
    }

    /// Adds anger at an entity up to the most, like increaseAnger. False for other mobs.
    pub fn warden_add_anger(&mut self, id: i32, uuid: Uuid, player: bool, amount: i32) -> bool {
        if !self.is_warden() {
            return false;
        }
        self.warden_brain().anger.increase(id, uuid, player, amount);
        true
    }

    /// Forgets the anger at an entity, like Warden clearAnger. False for other mobs.
    pub fn warden_clear_anger(&mut self, id: i32) -> bool {
        if !self.is_warden() {
            return false;
        }
        self.warden_brain().anger.clear(id);
        true
    }

    /// The entities a warden may be angry at in pick order, empty below the angry level.
    pub fn warden_angry_candidates(&self) -> Vec<i32> {
        if !self.is_warden() || self.active_anger() < ANGRY {
            return Vec::new();
        }
        self.brain_ref()
            .map(|b| b.anger.suspects.iter().map(|s| s.id).collect())
            .unwrap_or_default()
    }

    /// Marks a spot the warden sniffs toward, unless angry or fighting. False for other mobs.
    pub fn warden_disturb(&mut self, pos: [i32; 3], angry_at_someone: bool) -> bool {
        if !self.is_warden() {
            return false;
        }
        if angry_at_someone || self.brain_ref().and_then(|b| b.attack_target).is_some() {
            return true;
        }
        let b = self.warden_brain();
        b.set_dig_cooldown();
        b.sniff_cooldown = expiry(100);
        b.look = Some((pos, 100));
        b.disturbance = Some((pos, 100));
        b.walk = None;
        true
    }
}
