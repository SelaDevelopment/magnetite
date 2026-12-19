// Players learn about the mob effects of what they ride.

use super::riding::peek;
use crate::game::Game;
use magnetite_entity::EffectSpec;
use magnetite_protocol::packets::play::{RemoveMobEffect, UpdateMobEffect};

/// What was last sent about an entity with riders.
#[derive(Debug, Default)]
pub(crate) struct Ridden {
    /// Its riders.
    pub riders: Vec<i32>,
    /// Its mob effects.
    pub effects: Vec<EffectSpec>,
}

// True when an effect only got older.
fn same(a: &EffectSpec, b: &EffectSpec) -> bool {
    let look = |e: &EffectSpec| (e.effect, e.amplifier, e.ambient, e.visible, e.icon);
    look(a) == look(b) && (a.duration == b.duration || a.duration == b.duration + 1)
}

fn update(entity_id: i32, e: &EffectSpec) -> UpdateMobEffect {
    UpdateMobEffect {
        entity_id,
        effect: e.effect,
        amplifier: e.amplifier,
        duration: e.duration,
        flags: u8::from(e.ambient) | u8::from(e.visible) << 1 | u8::from(e.icon) << 2,
    }
}

/// Sends what changed about the effects of a ridden entity.
pub(super) fn tell(game: &mut Game, vehicle: i32) {
    let Some((riders, now)) = peek(game, vehicle).map(|v| (&v.passengers, &v.mob_effects)) else {
        return;
    };
    let Some(last) = game.ridden.get(&vehicle) else {
        return;
    };
    if now.is_empty() && last.effects.is_empty() {
        return;
    }
    let remove = |effect| RemoveMobEffect {
        entity_id: vehicle,
        effect,
    };
    for id in riders {
        let Some(view) = game.views.get(id) else {
            continue;
        };
        let new = !last.riders.contains(id);
        for e in now {
            if new || !last.effects.iter().any(|old| same(old, e)) {
                view.link.send(&update(vehicle, e));
            }
        }
        let gone = |old: &&EffectSpec| !now.iter().any(|e| e.effect == old.effect);
        for old in last.effects.iter().filter(|_| !new).filter(gone) {
            view.link.send(&remove(old.effect));
        }
    }
    for id in last.riders.iter().filter(|id| !riders.contains(id)) {
        if let Some(view) = game.views.get(id) {
            for old in &last.effects {
                view.link.send(&remove(old.effect));
            }
        }
    }
    let now = now.clone();
    if let Some(last) = game.ridden.get_mut(&vehicle) {
        last.effects = now;
    }
}
