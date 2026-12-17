// What happens when an ender pearl lands.

use crate::game::Game;
use crate::plugin_events::cause;
use crate::survival::{self, rules::difficulty};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::{DamageSource, Effect, PLAYERS, Vec3, entity_rng, new_mob, sound_packet};

const ENDERMITE_CHANCE: f32 = 0.05;
const DAMAGE: f32 = 5.0;
const PLAYER_PORTAL_COOLDOWN: i32 = 10;

impl Game {
    /// Moves the owner of a pearl to where it landed.
    pub(crate) fn pearl_landed(&mut self, pearl: i32, owner: i32, to: Vec3) {
        let here = self.dims.active;
        let from = self.dim_of(owner);
        let Some(e) = self.entities.get_mut(owner) else {
            return;
        };
        let asleep = survival::state(e).is_some_and(|s| s.sleeping.is_some());
        if !e.is_alive() || asleep {
            return;
        }
        let (was, yaw, pitch, player) = (e.pos, e.yaw, e.pitch, e.is_player());
        match self.teleport_event(owner, cause::ENDER_PEARL, here, to.to_array(), None) {
            None => return,
            Some((dim, pos, _)) if dim == from => {
                self.teleport_entity(owner, Vec3::from_array(pos));
                self.apply_teleports();
            }
            Some((dim, pos, turn)) => {
                self.teleport_dimension(owner, crate::dimension::name(dim), pos, Some(turn));
            }
        }
        if player {
            self.pearl_mite(was, yaw, pitch);
            if self.portal_cooldown(pearl) > 0 {
                self.set_portal_cooldown(owner, PLAYER_PORTAL_COOLDOWN);
            }
        }
        if let Some(e) = self.entities.get_mut(owner) {
            e.fall_distance = 0.0;
            if let Some(st) = survival::state(e) {
                st.impulse_at = None;
                st.impulse_grace = 0;
            }
        }
        if player {
            let src =
                DamageSource::projectile("minecraft:ender_pearl", None, false, to).shown_as(pearl);
            self.hurt_entity(owner, src, DAMAGE);
        }
        let seed = entity_rng().next_long();
        let name = "minecraft:entity.player.teleport";
        if let Some(packet) = sound_packet(name, PLAYERS, to, 1.0, 1.0, seed) {
            self.apply_effects(vec![Effect::Sound { pos: to, packet }]);
        }
    }

    // Now and then an endermite takes the place of the thrower.
    fn pearl_mite(&mut self, at: Vec3, yaw: f32, pitch: f32) {
        let mut rng = entity_rng();
        let monsters = self
            .world_info()
            .rules
            .is_some_and(|r| r.spawn_mobs && r.spawn_monsters);
        if rng.next_float() >= ENDERMITE_CHANCE || !monsters || difficulty() == 0 {
            return;
        }
        let Some(kind) = magnetite_data::entities::by_name("minecraft:endermite") else {
            return;
        };
        if let Some(mut mite) = new_mob(0, kind, at, rng) {
            (mite.yaw, mite.pitch) = (yaw, pitch);
            mite.birth.reason = SpawnReason::EnderPearl;
            self.add_entity(magnetite_entity::spawned(mite));
        }
    }
}

#[cfg(test)]
#[path = "pearls_tests.rs"]
mod tests;
