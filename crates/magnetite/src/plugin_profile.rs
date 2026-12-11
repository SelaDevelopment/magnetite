// Profile and connection facts of a player for plugins, the profile host call.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::Link;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    EntityEvent, GameEvent, PlayerInfoRemove, RemoveEntities, Respawn, SetHeldSlot, SetPassengers,
    SetPlayerInventory,
};
use magnetite_protocol::types::{Property, VarInt};
use std::sync::Arc;

/// Sub operations of the profile host call.
pub(crate) mod sub {
    pub const PROFILE_GET: i32 = 0;
    pub const PROFILE_SET: i32 = 1;
    pub const HAPROXY: i32 = 2;
}

/// Respawn flags that keep attributes and entity data, like KEEP_ALL_DATA.
const KEEP_ALL_DATA: u8 = 3;

/// The profile properties clients see for a player, those a plugin set or those of the login.
pub(crate) fn properties(host: &GameHost, id: i32, link: &Link) -> Vec<Property> {
    host.player_ops
        .lock()
        .profiles
        .get(&id)
        .cloned()
        .unwrap_or_else(|| link.profile.properties.clone())
}

fn write_properties(w: &mut WireWriter, list: &[Property]) {
    w.int(list.len() as i32);
    for p in list {
        w.str(&p.name).str(&p.value);
        match &p.signature {
            Some(s) => w.int(1).str(s),
            None => w.int(0),
        };
    }
}

fn read_properties(r: &mut WireReader<'_>) -> Result<Vec<Property>, i32> {
    let n = r.int().ok_or(-1)?.clamp(0, 64);
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let name = r.str().ok_or(-1)?.to_owned();
        let value = r.str().ok_or(-1)?.to_owned();
        let signature = if r.int().ok_or(-1)? != 0 {
            Some(r.str().ok_or(-1)?.to_owned())
        } else {
            None
        };
        out.push(Property {
            name,
            value,
            signature,
        });
    }
    Ok(out)
}

impl GameHost {
    /// Handles the profile host call. A new profile shows in the next plugin sync.
    pub(crate) fn plugin_link(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let op = r.int().ok_or(-1)?;
        let player = self.player(id).ok_or(-1)?;
        let link = &player.link;
        match op {
            sub::PROFILE_GET => {
                let (hi, lo) = link.uuid().as_u64_pair();
                w.str(&link.profile.name).long(hi as i64).long(lo as i64);
                write_properties(w, &properties(self, id, link));
            }
            sub::PROFILE_SET => {
                // Like Paper the name and UUID stay, the properties are replaced.
                let list = read_properties(r)?;
                self.player_ops.lock().set_profile(id, list);
            }
            sub::HAPROXY => match link.haproxy_address {
                Some(a) => {
                    w.int(1).str(&a.ip().to_string()).int(i32::from(a.port()));
                }
                None => {
                    w.int(0);
                }
            },
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    /// Shows a player with new profile properties like Paper setPlayerProfile, then refreshes it.
    pub(crate) fn refresh_profile(&mut self, id: i32) {
        // The world of the player holds its entity, so the work runs there.
        let Some(dim) = self.views.get(&id).map(|v| v.dim) else {
            return;
        };
        if dim == self.dims.active {
            self.refresh_profile_here(id);
        } else {
            self.with_dim(dim, |g| g.refresh_profile_here(id));
        }
    }

    fn refresh_profile_here(&mut self, id: i32) {
        let Some(link) = self.views.get(&id).map(|v| v.link.clone()) else {
            return;
        };
        let uuid = link.uuid();
        let entry = crate::tablist::encode_entry(self.info_entry(id, &link));
        let add = Arc::new(crate::tablist::packet(1, &entry));
        let remove = Arc::new(PlayerInfoRemove { uuids: vec![uuid] }.to_bytes());
        // A new entry has no chat session, so it goes again like vanilla does.
        let session = crate::chat::session_update(&link);
        for v in self.views.values() {
            v.link.send_raw(remove.clone());
            v.link.send_raw(add.clone());
            if let Some(s) = &session {
                v.link.send_raw(s.clone());
            }
        }
        // Players that join later get the new entry from the tab list cache.
        self.host.tab_dirty.lock().push(id);
        // The entry comes first, so the entity spawns again with the new skin.
        let gone = Arc::new(
            RemoveEntities {
                ids: vec![VarInt(id)],
            }
            .to_bytes(),
        );
        for (&other, v) in self.views.iter_mut() {
            if other != id && v.untrack(id) {
                v.link.send_raw(gone.clone());
            }
        }
        self.refresh_player(id);
    }

    // Like Paper refreshPlayer, a respawn into the same world that resends what the client forgot.
    fn refresh_player(&mut self, id: i32) {
        let cooldown = self.portal_cooldown(id);
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let Some(p) = e.player() else {
            return;
        };
        let to = [e.pos.x, e.pos.y, e.pos.z];
        let vehicle = e.vehicle;
        let passengers = e.passengers.clone();
        let link = p.link.clone();
        let host = p.host.clone();
        let mode = p.game_mode;
        let last_death = p.survival.last_death;
        let inventory = p.inventory.slots.clone();
        let selected = p.inventory.selected;
        let previous = host.record()[crate::host::field::PREVIOUS_GAME_MODE] as i32;
        let info = self.spawn_info_here(mode, previous, last_death, cooldown);
        link.send(&Respawn {
            spawn: info,
            data_to_keep: KEEP_ALL_DATA,
        });
        link.send(&host.abilities());
        if let Some(e) = self.entities.get_mut(id) {
            // The client sends health, food, experience, attributes and effects again.
            if let Some(st) = crate::survival::state(e) {
                st.started = false;
            }
            crate::game::teleport(e, to);
        }
        link.send(&GameEvent {
            event: GameEvent::LEVEL_CHUNKS_LOAD_START,
            param: 0.0,
        });
        let level = self.lists.lock().level(link.uuid());
        link.send(&EntityEvent {
            entity_id: id,
            event: 24 + level as i8,
        });
        self.send_level_info(&link);
        for (i, item) in inventory.into_iter().enumerate() {
            if !item.is_empty() {
                link.send(&SetPlayerInventory {
                    slot: i as i32,
                    item,
                });
            }
        }
        link.send(&SetHeldSlot {
            slot: selected as i32,
        });
        if let Some(v) = vehicle {
            let riders = self
                .entities
                .get(v)
                .map(|ve| ve.passengers.clone())
                .unwrap_or_default();
            link.send(&SetPassengers {
                vehicle: v,
                passengers: riders.into_iter().map(VarInt).collect(),
            });
        }
        if !passengers.is_empty() {
            link.send(&SetPassengers {
                vehicle: id,
                passengers: passengers.into_iter().map(VarInt).collect(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_survive_the_wire() {
        let list = vec![
            Property {
                name: "textures".into(),
                value: "abc".into(),
                signature: Some("sig".into()),
            },
            Property {
                name: "plain".into(),
                value: "v".into(),
                signature: None,
            },
        ];
        let mut w = WireWriter::new();
        write_properties(&mut w, &list);
        let bytes = w.finish();
        let back = read_properties(&mut WireReader::new(&bytes)).expect("properties");
        assert_eq!(back, list);
    }
}

#[cfg(test)]
#[path = "plugin_link_tests.rs"]
mod plugin_link_tests;

#[cfg(test)]
#[path = "plugin_link_jvm_tests.rs"]
mod plugin_link_jvm_tests;
