// The twitching death of a creaking whose heart broke, on the game side.

use crate::game::Game;
use magnetite_entity::{DamageSource, player_type};

impl Game {
    /// Kills the creaking of a broken heart with the twitch, blamed on the entity that caused it.
    pub(crate) fn creaking_twitch(&mut self, id: i32, cause: Option<i32>, explosion: bool) {
        let kind = |game: &Self, c: i32| game.entities.published(c).map(|s| s.read().kind);
        let cause = cause.filter(|&c| {
            kind(self, c)
                .and_then(magnetite_data::entities::by_id)
                .is_some_and(|k| k.is_living())
        });
        let player = cause.filter(|&c| kind(self, c) == Some(player_type().id));
        let tick = self.tick;
        let mut fx = Vec::new();
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let src = match (cause, explosion) {
            (Some(p), false) => DamageSource::player_attack(p, e.pos),
            // A blast with a cause is a player explosion, like DamageSources explosion.
            (Some(c), true) => DamageSource::explosion(
                DamageSource::kind_of("minecraft:player_explosion"),
                Some(c),
                player.is_some(),
                e.pos,
            ),
            (None, _) => DamageSource::explosion(
                DamageSource::kind_of("minecraft:explosion"),
                None,
                false,
                e.pos,
            ),
        };
        if !e.creaking_twitch(&src, &mut fx) {
            return;
        }
        // The heart broke before entities ticked in vanilla, so its death tick still counts.
        if e.last_tick == tick {
            e.creaking_twitch_tick(&mut fx);
        }
        let state = e.pub_state();
        if let Some(p) = self.entities.published(id) {
            p.publish(&state);
        }
        if let Some(pid) = player {
            if let Some(p) = self.entities.get_mut(pid) {
                crate::stats::killed(p, "minecraft:creaking");
            }
            self.killed_by_player_hit(pid, id, &src);
        }
        self.apply_effects(fx);
    }
}

#[cfg(test)]
#[path = "creaking_tests.rs"]
mod tests;
