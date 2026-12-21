// When a mob vanishes because no player is around.

use super::equip::BODY;
use super::grief::carried_block;
use super::nbt::{is_animal, is_fish};
use super::raider::is_raider;
use crate::birth::SpawnReason;
use crate::entity::{Effect, Entity, Level};
use crate::{Gone, Vec3};
use magnetite_data::entity_data::{abstract_fish, axolotl, entity, sulfur_cube};
use magnetite_nbt::Tag;
use magnetite_protocol::types::MetaValue;

/// Distance to a player within which a mob never vanishes.
const NEAR: f64 = 32.0;
/// Distance beyond which most mobs vanish at once.
const FAR: f64 = 128.0;
/// The same distance for small fish.
const FAR_FISH: f64 = 64.0;
/// Idle ticks before a mob may vanish.
const IDLE: i32 = 600;
/// An idle mob vanishes once in this many ticks.
const ODDS: i32 = 800;
/// Light above which a monster idles faster.
const BRIGHT: f32 = 0.5;
/// Age at which a cat may vanish.
const GROWN_OLD: u32 = 2400;

impl<P> Entity<P> {
    /// A mob far from every player vanishes.
    pub(super) fn check_despawn(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let name = self.m().x.name;
        if name == "ender_dragon" {
            return;
        }
        // Peaceful removes the types kept out of it at once.
        if level.difficulty() == 0 && self.despawns_in_peaceful() {
            self.remove(Gone::Despawn, fx);
            return;
        }
        if name == "wither" {
            self.m().no_action_time = 0;
            return;
        }
        let d2 = level.nearest_spawner(self.pos);
        if d2.is_some_and(|d| d < NEAR * NEAR) {
            self.m().no_action_time = 0;
            return;
        }
        self.idle_in_light(level);
        let Some(d2) = d2 else {
            return;
        };
        let far = if self.kind.category == "water_ambient" {
            FAR_FISH
        } else {
            FAR
        };
        let m = self.m();
        let stays = m.x.persistent || d2 <= far * far && m.no_action_time <= IDLE;
        if stays || self.tied() || !self.leaves_when_far(d2) {
            return;
        }
        if d2 > far * far || self.rng.next_int(ODDS) == 0 {
            self.remove(Gone::Despawn, fx);
        }
    }

    // Light makes a monster idle faster.
    fn idle_in_light(&mut self, level: &impl Level) {
        let name = self.m().x.name;
        let monster = self.kind.category == "monster"
            && !is_animal(name)
            && !is_raider(name)
            && !matches!(
                name,
                "slime" | "magma_cube" | "sulfur_cube" | "ghast" | "phantom" | "shulker"
            );
        if !monster {
            return;
        }
        let Vec3 { x, z, .. } = self.pos;
        let y = self.pos.y + self.eye_height();
        let [x, y, z] = [x, y, z].map(|v| v.floor() as i32);
        if level.brightness(x, y, z) > BRIGHT {
            self.m().no_action_time += 2;
        }
    }

    // Something ties the mob to the world.
    fn tied(&self) -> bool {
        if self.vehicle.is_some() || self.leash.is_some() {
            return true;
        }
        let Some(m) = self.mob() else {
            return false;
        };
        match m.x.name {
            "enderman" => carried_block(self) != 0,
            "nautilus" | "zombie_nautilus" => self.is_tame(),
            "sulfur_cube" => !self.equipment(BODY).is_empty() || self.came_from_bucket(),
            _ => m.x.raid.is_some() || self.came_from_bucket(),
        }
    }

    // True for a fish someone poured out of a bucket.
    fn came_from_bucket(&self) -> bool {
        let at = match self.kind.name {
            "minecraft:axolotl" => axolotl::FROM_BUCKET.index,
            "minecraft:sulfur_cube" => sulfur_cube::FROM_BUCKET.index,
            n if is_fish(n) => abstract_fish::FROM_BUCKET.index,
            _ => return false,
        };
        self.meta.get(at) == Some(&MetaValue::Boolean(true))
    }

    /// Animals whose save names no spawn reason count as natural ones.
    pub fn guess_spawn_reason(&mut self) {
        let stays = self
            .mob()
            .is_some_and(|m| (is_animal(m.x.name) || is_fish(m.x.name)) && !m.x.persistent)
            && !self.came_from_bucket();
        if stays && self.birth.reason == SpawnReason::Default && !self.leaves_when_far(0.0) {
            self.birth.reason = SpawnReason::Natural;
        }
    }

    /// Marks a chicken that came to carry a zombie.
    pub fn mark_chicken_jockey(&mut self) {
        self.set_kept("IsChickenJockey", Some(Tag::Byte(1)));
    }

    // True when the type may vanish this far from a player.
    fn leaves_when_far(&self, d2: f64) -> bool {
        let Some(m) = self.mob() else {
            return false;
        };
        let named = matches!(
            self.meta.get(entity::DATA_CUSTOM_NAME.index),
            Some(MetaValue::OptionalComponent(Some(_)))
        );
        match m.x.name {
            "camel_husk" | "zombie_horse" | "hoglin" | "nautilus" | "zombie_nautilus" => true,
            "cat" => !self.is_tame() && self.age > GROWN_OLD,
            "ocelot" => self.strays(),
            "chicken" => matches!(self.kept("IsChickenJockey"), Some(Tag::Byte(1))),
            "axolotl" => !named,
            "zombie_villager" => {
                let z = m.x.zombie_villager.as_ref();
                z.is_none_or(|z| z.conversion < 0 && z.xp == 0)
            }
            "allay" | "villager" | "wandering_trader" | "iron_golem" | "snow_golem"
            | "copper_golem" | "shulker" | "warden" => false,
            n if is_fish(n) => !named,
            n if is_raider(n) => !self.patrolling() || d2 > FAR * FAR,
            n => !is_animal(n),
        }
    }
}

#[cfg(test)]
#[path = "despawn_tests.rs"]
mod tests;
