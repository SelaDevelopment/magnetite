// Random teleports of chorus fruit and other items.

use super::state;
use crate::game::Game;
use crate::plugin_events::cause;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::mob::teleport::{random_landing, trail};
use magnetite_entity::{Effect, NEUTRAL, PLAYERS, Vec3, mth, sound_packet};
use magnetite_protocol::packets::play::EntityEvent;

/// Entity event of a random teleport.
const TELEPORTED: i8 = 46;
/// Level event of the particles a teleport leaves.
const TRAIL: i32 = 2017;
/// Block tag of grounds nobody lands on.
const AVOID: &str = "minecraft:consumable_does_not_teleport_to";
/// Spots tried before giving up.
const TRIES: usize = 16;

impl Game {
    /// Teleports an entity to a random spot near it.
    pub(crate) fn stray(&mut self, id: i32, diameter: f32, directed: bool) {
        let dim = self.dims.active;
        for _ in 0..TRIES {
            let Some(to) = self.random_point(id, diameter) else {
                return;
            };
            if self.ent(id).is_some_and(|e| e.vehicle.is_some()) {
                crate::vehicles::dismount(self, id);
            }
            let Some((from, size)) = self.ent(id).map(|e| (e.pos, e.size())) else {
                return;
            };
            let Some((spot, _)) = random_landing(&self.settled(), size, dim, to, AVOID) else {
                continue;
            };
            let why = cause::CONSUMABLE_EFFECT;
            if let Some(place) = self.teleport_event(id, why, dim, spot.to_array(), None) {
                self.put_entity(id, place);
                self.strayed(id, from, directed);
            }
            return;
        }
    }

    /// Moves an entity to where a teleport event sent it.
    pub(crate) fn put_entity(&mut self, id: i32, place: (u8, [f64; 3], [f32; 2])) {
        let (dim, pos, turn) = place;
        if dim == self.dim_of(id) {
            self.teleport_entity(id, Vec3::from_array(pos));
            self.apply_teleports();
        } else {
            self.teleport_dimension(id, crate::dimension::name(dim), pos, Some(turn));
        }
    }

    // A point within half the diameter on every axis.
    fn random_point(&mut self, id: i32, diameter: f32) -> Option<Vec3> {
        let e = self.entities.get_mut(id)?;
        let ty = magnetite_data::dims::type_of(e.dim);
        let (low, top) = (ty.min_y, ty.min_y + ty.logical_height - 1);
        let wide = f64::from(diameter);
        let mut near = |v: f64| v + (e.rng.next_double() - 0.5) * wide;
        let [x, y, z] = e.pos.to_array().map(&mut near);
        Some(Vec3::new(x, y.clamp(f64::from(low), f64::from(top)), z))
    }

    // Everyone sees and hears where an entity went.
    fn strayed(&mut self, id: i32, from: Vec3, directed: bool) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        e.fall_distance = 0.0;
        e.stop_walking();
        if let Some(st) = state(e) {
            st.impulse_at = None;
            st.impulse_grace = 0;
        }
        let (to, silent) = (e.pos, e.is_silent());
        let fox = e.kind.name == "minecraft:fox";
        let source = crate::gameevents::source_of(e);
        let seed = e.rng.next_long();
        let event = EntityEvent {
            entity_id: id,
            event: TELEPORTED,
        };
        self.send_self_and_tracking(id, &event);
        let heard = Emission::new(GameEvent::Teleport, from.to_array());
        self.queue_game_event(heard.by(Some(source)));
        let (name, category) = if fox {
            ("minecraft:entity.fox.teleport", NEUTRAL)
        } else {
            ("minecraft:item.chorus_fruit.teleport", PLAYERS)
        };
        if !silent && let Some(packet) = sound_packet(name, category, to, 1.0, 1.0, seed) {
            self.apply_effects(vec![Effect::Sound { pos: to, packet }]);
        }
        if directed {
            let [here, there] = [from, to].map(|p| p.to_array().map(mth::floor));
            self.entity_level_event(TRAIL, here, trail(here, there));
        }
    }
}

#[cfg(test)]
#[path = "stray_tests.rs"]
mod stray_tests;
