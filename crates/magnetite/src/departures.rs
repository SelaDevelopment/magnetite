// The last entities that left the world and why.

use crate::game::GameEntity;
use magnetite_entity::{Body, Gone};
use std::collections::VecDeque;

// Plugins ask about an entity soon after it left.
const KEPT: usize = 1024;

/// The entities that left last.
#[derive(Default)]
pub(crate) struct Departures(VecDeque<(i32, Gone, i32)>);

impl Departures {
    /// Remembers an entity that leaves.
    pub fn note(&mut self, e: &GameEntity, why: Gone) {
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back((e.id, why, reason(e, why)));
    }

    /// Why an entity left with the number of its removal reason.
    pub fn of(&self, id: i32) -> Option<(Gone, i32)> {
        self.0
            .iter()
            .rev()
            .find(|d| d.0 == id)
            .map(|&(_, why, reason)| (why, reason))
    }
}

// The ordinal of the removal reason in the plugin API.
fn reason(e: &GameEntity, why: Gone) -> i32 {
    match why {
        Gone::Death if !matches!(e.body, Body::Item(_) | Body::Orb(_)) => 0,
        Gone::Unload => 2,
        Gone::PlayerQuit => 3,
        _ => 1,
    }
}

#[cfg(test)]
#[path = "departures_tests.rs"]
mod departures_tests;
