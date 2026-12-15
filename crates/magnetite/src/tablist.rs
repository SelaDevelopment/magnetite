// Tab list entries encoded once per player.

use magnetite_protocol::packets::play::info_action::{
    ADD_PLAYER, UPDATE_DISPLAY_NAME, UPDATE_GAME_MODE, UPDATE_HAT, UPDATE_LATENCY, UPDATE_LISTED,
};
use magnetite_protocol::packets::play::{PlayerInfoEntry, PlayerInfoUpdate};
use magnetite_protocol::{Encode, Packet, write_varint};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Actions of the entries a joining player gets for everyone.
pub(crate) const JOIN_ACTIONS: u8 = ADD_PLAYER
    | UPDATE_GAME_MODE
    | UPDATE_LISTED
    | UPDATE_LATENCY
    | UPDATE_DISPLAY_NAME
    | UPDATE_HAT;

/// Encoded join entries of the online players.
#[derive(Default)]
pub(crate) struct TabCache {
    index: HashMap<Uuid, usize>,
    entries: Vec<(Uuid, Vec<u8>)>,
    // Every entry back to back.
    body: Vec<u8>,
    stale: bool,
}

/// One entry as the join packet writes it.
pub(crate) fn encode_entry(e: PlayerInfoEntry) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    PlayerInfoUpdate {
        actions: JOIN_ACTIONS,
        entries: vec![e],
    }
    .encode(&mut out);
    // The action byte and the count of one come first.
    out.drain(..2);
    out
}

/// A join packet from encoded entries.
pub(crate) fn packet(count: usize, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    write_varint(&mut out, PlayerInfoUpdate::ID);
    out.push(JOIN_ACTIONS);
    write_varint(&mut out, count as i32);
    out.extend_from_slice(body);
    out
}

impl TabCache {
    /// Adds a player at the end or replaces its entry in place.
    pub fn set(&mut self, uuid: Uuid, entry: Vec<u8>) {
        if let Some(&i) = self.index.get(&uuid) {
            self.entries[i].1 = entry;
            self.stale = true;
            return;
        }
        if !self.stale {
            self.body.extend_from_slice(&entry);
        }
        self.index.insert(uuid, self.entries.len());
        self.entries.push((uuid, entry));
    }

    /// Forgets a player that left.
    pub fn remove(&mut self, uuid: &Uuid) {
        let Some(i) = self.index.remove(uuid) else {
            return;
        };
        self.entries.swap_remove(i);
        if let Some((moved, _)) = self.entries.get(i) {
            self.index.insert(*moved, i);
        }
        self.stale = true;
    }

    /// Whether a player has an entry.
    pub fn has(&self, uuid: &Uuid) -> bool {
        self.index.contains_key(uuid)
    }

    /// The join packet with every online player.
    pub fn everyone(&mut self) -> Vec<u8> {
        if self.stale {
            self.stale = false;
            self.body.clear();
            for (_, e) in &self.entries {
                self.body.extend_from_slice(e);
            }
        }
        packet(self.entries.len(), &self.body)
    }

    /// The join packet without some players.
    pub fn without(&self, skip: &HashSet<Uuid>) -> Vec<u8> {
        let kept = self.entries.iter().filter(|(u, _)| !skip.contains(u));
        let (mut body, mut count) = (Vec::new(), 0);
        for (_, e) in kept {
            body.extend_from_slice(e);
            count += 1;
        }
        packet(count, &body)
    }

    /// Players in packet order.
    #[cfg(test)]
    fn order(&self) -> Vec<Uuid> {
        self.entries.iter().map(|(u, _)| *u).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::types::Property;
    use magnetite_text::Component;

    fn entry(n: u8, mode: i32) -> PlayerInfoEntry {
        PlayerInfoEntry {
            uuid: Uuid::from_bytes([n; 16]),
            name: format!("p{n}"),
            properties: vec![Property {
                name: "textures".into(),
                value: "v".repeat(n as usize * 40),
                signature: n.is_multiple_of(2).then(|| "s".repeat(300)),
            }],
            game_mode: mode,
            listed: true,
            display_name: n
                .is_multiple_of(3)
                .then(|| Component::text(format!("name {n}"))),
            ..Default::default()
        }
    }

    // The join packet as it was encoded before the cache.
    fn whole(list: Vec<PlayerInfoEntry>) -> Vec<u8> {
        PlayerInfoUpdate {
            actions: JOIN_ACTIONS,
            entries: list,
        }
        .to_bytes()
    }

    #[test]
    fn cached_packets_match_full_encoding() {
        let mut c = TabCache::default();
        let mut modes = std::collections::HashMap::new();
        let want = |c: &TabCache, modes: &std::collections::HashMap<Uuid, i32>| {
            whole(
                c.order()
                    .into_iter()
                    .map(|u| entry(u.as_bytes()[0], modes[&u]))
                    .collect(),
            )
        };
        for n in 1..=250u8 {
            let u = Uuid::from_bytes([n; 16]);
            modes.insert(u, 0);
            c.set(u, encode_entry(entry(n, 0)));
            assert_eq!(
                packet(1, &encode_entry(entry(n, 0))),
                whole(vec![entry(n, 0)])
            );
        }
        assert_eq!(c.everyone(), want(&c, &modes));
        // Mode changes, leaves and new joins between packets.
        for n in (1..=250u8).step_by(7) {
            let u = Uuid::from_bytes([n; 16]);
            modes.insert(u, 3);
            c.set(u, encode_entry(entry(n, 3)));
        }
        for n in (2..=250u8).step_by(11) {
            let u = Uuid::from_bytes([n; 16]);
            modes.remove(&u);
            c.remove(&u);
            assert!(!c.has(&u));
        }
        assert_eq!(c.everyone(), want(&c, &modes));
        for n in (2..=90u8).step_by(11) {
            let u = Uuid::from_bytes([n; 16]);
            modes.insert(u, 1);
            c.set(u, encode_entry(entry(n, 1)));
        }
        assert_eq!(c.everyone(), want(&c, &modes));
        assert_eq!(c.order().len(), modes.len());
    }
}
