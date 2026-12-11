// Owners kept as uuids and found again by uuid when needed, like vanilla EntityReference.

use crate::entity::{Entity, Level, player_type};
use crate::mob::nbt::is_tamable;
use crate::thing::ThingKind;

/// Ticks between two searches for an owner that is not around.
const RETRY: u32 = 20;

impl<P> Entity<P> {
    /// Learns the uuid of a known owner and finds an owner known only by uuid.
    pub(crate) fn resolve_thing_owner(&mut self, level: &impl Level) {
        let age = self.age;
        let pos = self.pos;
        let Some(t) = self.thing() else {
            return;
        };
        if matches!(t.kind, ThingKind::Lightning | ThingKind::Bobber(_)) {
            return;
        }
        let (owner, uuid) = (t.owner, t.owner_uuid);
        if let (Some(o), None) = (owner, uuid) {
            let found = level.uuid_of(o);
            if let Some(t) = self.thing_mut() {
                t.owner_uuid = found;
            }
            return;
        }
        let Some(u) = uuid else {
            return;
        };
        let gone = owner.is_none_or(|o| level.kind_of(o).is_none());
        if !gone || !age.is_multiple_of(RETRY) {
            return;
        }
        if let Some(id) = level.find_uuid(pos, u) {
            let is_player = level.kind_of(id) == Some(player_type().id);
            if let Some(t) = self.thing_mut() {
                t.owner = Some(id);
                t.owner_is_player = is_player;
            }
        }
    }

    /// Finds the owner of a tamed animal by its saved uuid, after a load or a relog.
    pub(crate) fn resolve_mob_owner(&mut self, level: &impl Level) {
        if !is_tamable(self.kind.name) || !self.age.is_multiple_of(RETRY) {
            return;
        }
        let Some(u) = self.owner_uuid() else {
            return;
        };
        let pos = self.pos;
        let Some(m) = self.mob_mut() else {
            return;
        };
        if m.x.owner.is_some_and(|o| level.player(o).is_some()) {
            return;
        }
        if let Some(id) = level.find_uuid(pos, u)
            && level.player(id).is_some()
        {
            m.x.owner = Some(id);
        }
    }
}
