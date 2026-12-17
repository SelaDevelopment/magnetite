// Which entities every player sees and the plugin events about it.

use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use crate::view::Seen;
use magnetite_entity::IdBuild;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Tag;
use magnetite_net::Link;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    PlayerInfoEntry, PlayerInfoRemove, PlayerInfoUpdate, info_action,
};
use magnetite_world::ChunkPos;
use parking_lot::{Mutex, RwLock, RwLockReadGuard};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use uuid::Uuid;

// Saved flag of an entity nobody sees by default.
const DEFAULT_KEY: &str = "Bukkit.visibleByDefault";

/// Sub ops of the sight host call.
mod sub {
    /// Whether a player sees an entity.
    pub const SEES: i32 = 0;
    /// Whether players see an entity unless a plugin says otherwise.
    pub const DEFAULT: i32 = 1;
    /// Changes the default and lists the players that now see it differently.
    pub const SET_DEFAULT: i32 = 2;
    /// Shows or hides an entity for one player.
    pub const SET: i32 = 3;
    /// Entities with a rule of one player that hides them.
    pub const HIDDEN: i32 = 4;
}

// The plugins that turned the default of an entity around by its id.
type Turned = HashMap<i32, Vec<String>, IdBuild>;

/// The rules of plugins about who sees what.
#[derive(Default)]
pub(crate) struct Rules {
    // Entities nobody sees by default.
    hidden: HashSet<i32, IdBuild>,
    turned: HashMap<i32, Turned, IdBuild>,
}

/// The rules as one player needs them.
#[derive(Clone, Copy)]
pub(crate) struct Lens<'a> {
    hidden: &'a HashSet<i32, IdBuild>,
    turned: Option<&'a Turned>,
}

impl Lens<'_> {
    /// Whether the player does not see an entity.
    pub fn hides(&self, id: i32) -> bool {
        self.hidden.contains(&id) != self.turned.is_some_and(|t| t.contains_key(&id))
    }
}

impl Rules {
    /// The rules of one player. None when it sees everything.
    pub fn lens(&self, viewer: i32) -> Option<Lens<'_>> {
        let turned = self.turned.get(&viewer);
        (turned.is_some() || !self.hidden.is_empty()).then_some(Lens {
            hidden: &self.hidden,
            turned,
        })
    }

    /// Whether a player sees an entity.
    pub fn sees(&self, viewer: i32, id: i32) -> bool {
        viewer == id || self.lens(viewer).is_none_or(|l| !l.hides(id))
    }

    // Shows or hides an entity for one player. True when that changed what it sees.
    fn set(&mut self, viewer: i32, id: i32, visible: bool, plugin: &str) -> bool {
        if viewer == id {
            return false;
        }
        if visible == self.hidden.contains(&id) {
            let plugins = self
                .turned
                .entry(viewer)
                .or_default()
                .entry(id)
                .or_default();
            let first = plugins.is_empty();
            if !plugins.iter().any(|p| p == plugin) {
                plugins.push(plugin.to_owned());
            }
            return first;
        }
        let Some(turned) = self.turned.get_mut(&viewer) else {
            return false;
        };
        let Some(plugins) = turned.get_mut(&id) else {
            return false;
        };
        plugins.retain(|p| p != plugin);
        // Another plugin still wants it this way.
        if !plugins.is_empty() {
            return false;
        }
        turned.remove(&id);
        if turned.is_empty() {
            self.turned.remove(&viewer);
        }
        true
    }

    fn forget(&mut self, id: i32) {
        self.hidden.remove(&id);
        self.turned.remove(&id);
        self.turned.retain(|_, t| {
            t.remove(&id);
            !t.is_empty()
        });
    }

    fn is_empty(&self) -> bool {
        self.hidden.is_empty() && self.turned.is_empty()
    }
}

/// A tab list entry that may have to change.
struct TabChange {
    viewer: i32,
    player: i32,
    listed: bool,
}

/// What plugins hid from whom.
#[derive(Default)]
pub(crate) struct Sight {
    any: AtomicBool,
    version: AtomicU64,
    rules: RwLock<Rules>,
    tab: Mutex<Vec<TabChange>>,
    // Entities whose saved default changed.
    saves: Mutex<Vec<(i32, bool)>>,
}

impl Sight {
    /// The rules. None when nothing is hidden from anyone.
    pub fn rules(&self) -> Option<RwLockReadGuard<'_, Rules>> {
        self.any.load(Ordering::Acquire).then(|| self.rules.read())
    }

    /// Whether a player sees an entity.
    pub fn sees(&self, viewer: i32, id: i32) -> bool {
        self.rules().is_none_or(|r| r.sees(viewer, id))
    }

    /// Grows with every change.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn change<R>(&self, f: impl FnOnce(&mut Rules) -> R) -> R {
        let mut rules = self.rules.write();
        let out = f(&mut rules);
        self.any.store(!rules.is_empty(), Ordering::Release);
        self.version.fetch_add(1, Ordering::AcqRel);
        out
    }

    /// Reads the saved default of an entity that joined the world.
    pub fn load(&self, e: &GameEntity) {
        let saved = e.nbt_rest.as_ref().and_then(|n| n.get(DEFAULT_KEY));
        if saved.and_then(Tag::as_i64) == Some(0) {
            self.change(|r| r.hidden.insert(e.id));
        }
    }

    /// Forgets an entity that left.
    pub fn forget(&self, id: i32) {
        if self.any.load(Ordering::Acquire) {
            self.change(|r| r.forget(id));
        }
    }
}

impl GameHost {
    /// Handles the sight host call.
    pub(crate) fn plugin_sight(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        let id = r.int().ok_or(-1)?;
        match op {
            sub::SEES => {
                let viewer = r.int().ok_or(-1)?;
                w.int(i32::from(self.sight.sees(viewer, id)));
            }
            sub::DEFAULT => {
                let hidden = self.sight.rules().is_some_and(|r| r.hidden.contains(&id));
                w.int(i32::from(!hidden));
            }
            sub::SET_DEFAULT => {
                let visible = r.int().ok_or(-1)? != 0;
                let online: Vec<i32> = self.players.read().keys().copied().collect();
                let changed = self.sight.change(|rules| {
                    let same = if visible {
                        !rules.hidden.remove(&id)
                    } else {
                        !rules.hidden.insert(id)
                    };
                    if same {
                        return Vec::new();
                    }
                    // Players with a rule of their own saw it this way already.
                    let mut changed = online;
                    changed.retain(|v| {
                        let turned = rules.turned.get_mut(v).and_then(|t| t.remove(&id));
                        *v != id && turned.is_none()
                    });
                    rules.turned.retain(|_, t| !t.is_empty());
                    changed
                });
                self.sight.saves.lock().push((id, visible));
                w.int(changed.len() as i32);
                for viewer in changed {
                    self.note_tab(viewer, id, true);
                    w.int(viewer);
                }
            }
            sub::SET => {
                let viewer = r.int().ok_or(-1)?;
                let visible = r.int().ok_or(-1)? != 0;
                let listed = r.int().ok_or(-1)? != 0;
                let plugin = r.str().ok_or(-1)?;
                self.player(viewer).ok_or(-1)?;
                let changed = self.sight.change(|s| s.set(viewer, id, visible, plugin));
                if changed {
                    self.note_tab(viewer, id, listed);
                }
                w.int(i32::from(changed));
            }
            sub::HIDDEN => {
                let rules = self.sight.rules();
                let ids: Vec<i32> = rules
                    .iter()
                    .filter_map(|r| r.turned.get(&id).map(|t| (r, t)))
                    .flat_map(|(r, t)| t.keys().filter(|k| !r.hidden.contains(k)))
                    .copied()
                    .collect();
                w.int(ids.len() as i32);
                for id in ids {
                    w.int(id);
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    fn note_tab(&self, viewer: i32, player: i32, listed: bool) {
        if self.player(player).is_some() {
            self.sight.tab.lock().push(TabChange {
                viewer,
                player,
                listed,
            });
        }
    }
}

impl Game {
    /// Sends bytes about the tab list entry of a player to everyone who has it.
    pub(crate) fn tell_tab(&self, id: i32, bytes: &Arc<Vec<u8>>) {
        for v in self.views.values() {
            if !v.tab_hidden.contains(&id) {
                v.link.send_raw(bytes.clone());
            }
        }
    }

    /// Sends the tab list entries of new players.
    pub(crate) fn tab_join(&mut self, adds: &[i32]) {
        let mut fresh: Vec<(i32, Vec<u8>)> = Vec::new();
        for id in adds {
            let Some(v) = self.views.get(id) else {
                continue;
            };
            let e = crate::tablist::encode_entry(self.info_entry(*id, &v.link));
            self.tab.set(v.link.uuid(), e.clone());
            fresh.push((*id, e));
        }
        // Each list is encoded once and shared.
        let whole = |list: &[&(i32, Vec<u8>)]| {
            let body: Vec<u8> = list.iter().flat_map(|(_, e)| e).copied().collect();
            Arc::new(crate::tablist::packet(list.len(), &body))
        };
        let everyone = Arc::new(self.tab.everyone());
        let joined = whole(&fresh.iter().collect::<Vec<_>>());
        let added: HashSet<i32> = adds.iter().copied().collect();
        let host = self.host.clone();
        let rules = host.sight.rules();
        let online: Vec<(i32, Uuid)> = match &rules {
            Some(_) => self
                .views
                .iter()
                .map(|(i, v)| (*i, v.link.uuid()))
                .collect(),
            None => Vec::new(),
        };
        for (id, v) in &mut self.views {
            let new = added.contains(id);
            let lens = rules.as_ref().and_then(|r| r.lens(*id));
            let unseen: Vec<(i32, Uuid)> = lens.map_or_else(Vec::new, |l| {
                let known = online.iter().filter(|(i, _)| new || added.contains(i));
                known
                    .filter(|(i, _)| i != id && l.hides(*i))
                    .copied()
                    .collect()
            });
            if unseen.is_empty() {
                let all = if new { &everyone } else { &joined };
                v.link.send_raw(all.clone());
                continue;
            }
            v.tab_hidden.extend(unseen.iter().map(|(i, _)| *i));
            if new {
                let skip: HashSet<Uuid> = unseen.iter().map(|(_, u)| *u).collect();
                v.link.send_raw(Arc::new(self.tab.without(&skip)));
                continue;
            }
            let seen: Vec<_> = fresh
                .iter()
                .filter(|(i, _)| !v.tab_hidden.contains(i))
                .collect();
            if !seen.is_empty() {
                v.link.send_raw(whole(&seen));
            }
        }
    }

    /// Takes the entries of players that left out of the tab lists.
    pub(crate) fn tab_leave(&mut self, gone: &[(i32, Uuid)]) {
        for (_, uuid) in gone {
            self.tab.remove(uuid);
        }
        let packet = |uuids: Vec<Uuid>| Arc::new(PlayerInfoRemove { uuids }.to_bytes());
        let all = packet(gone.iter().map(|(_, u)| *u).collect());
        for v in self.views.values_mut() {
            if !gone.iter().any(|(id, _)| v.tab_hidden.contains(id)) {
                v.link.send_raw(all.clone());
                continue;
            }
            let known = gone.iter().filter(|(id, _)| !v.tab_hidden.remove(id));
            let uuids: Vec<Uuid> = known.map(|(_, u)| *u).collect();
            if !uuids.is_empty() {
                v.link.send_raw(packet(uuids));
            }
        }
    }

    /// Adds the tab list entries of players that came into sight. Returns the ones to take out.
    pub(crate) fn settle_sight(&mut self) -> Vec<(Arc<Link>, Uuid)> {
        for (id, visible) in std::mem::take(&mut *self.host.sight.saves.lock()) {
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            if visible {
                if let Some(n) = &mut e.nbt_rest {
                    n.shift_remove(DEFAULT_KEY);
                }
            } else {
                e.nbt_rest
                    .get_or_insert_with(Default::default)
                    .insert(DEFAULT_KEY.into(), Tag::Byte(0));
            }
        }
        let changes = std::mem::take(&mut *self.host.sight.tab.lock());
        let mut out = Vec::new();
        for c in changes {
            // A player still waiting for its first list gets the right one.
            if self.tab_adds.contains(&c.viewer) || self.tab_adds.contains(&c.player) {
                continue;
            }
            let Some(link) = self.views.get(&c.player).map(|v| v.link.clone()) else {
                continue;
            };
            let sees = self.host.sight.sees(c.viewer, c.player);
            let order = self.host.player_ops.lock().orders.get(&c.player).copied();
            let mut entry = self.info_entry(c.player, &link);
            entry.listed = c.listed;
            entry.latency = link.latency.load(Ordering::Relaxed);
            let Some(v) = self.views.get_mut(&c.viewer) else {
                continue;
            };
            if !sees {
                if v.tab_hidden.insert(c.player) {
                    out.push((v.link.clone(), link.uuid()));
                }
                continue;
            }
            if !v.tab_hidden.remove(&c.player) {
                continue;
            }
            let entry = crate::tablist::encode_entry(entry);
            v.link.send_raw(Arc::new(crate::tablist::packet(1, &entry)));
            if let Some(session) = crate::chat::session_update(&link) {
                v.link.send_raw(session);
            }
            if let Some(list_order) = order {
                v.link.send(&PlayerInfoUpdate {
                    actions: info_action::UPDATE_LIST_ORDER,
                    entries: vec![PlayerInfoEntry {
                        uuid: link.uuid(),
                        list_order,
                        ..Default::default()
                    }],
                });
            }
        }
        out
    }

    /// Tells plugins that the players around an entity lose it because it leaves the world.
    pub(crate) fn untrack_removed(&mut self, id: i32) {
        if !hooks::listening(ids::PLAYER_UNTRACK) {
            return;
        }
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let mut viewers: Vec<i32> = self
            .views
            .iter()
            .filter(|(v, view)| **v != id && view.tracks(id))
            .map(|(v, _)| *v)
            .collect();
        viewers.sort_unstable();
        for &viewer in &viewers {
            untracked(viewer, e);
        }
        for viewer in viewers {
            if let Some(v) = self.views.get_mut(&viewer) {
                v.told.insert(id);
            }
        }
    }

    /// Tells plugins that a leaving player loses every chunk and entity.
    pub(crate) fn lose_everything(&mut self, id: i32) {
        let Some(v) = self.views.get_mut(&id) else {
            return;
        };
        let dim = v.dim;
        v.seen.clear();
        if hooks::listening(ids::PLAYER_CHUNK) {
            let mut gone: Vec<ChunkPos> = v.sent_chunks().collect();
            gone.sort_unstable();
            let gone = gone.into_iter();
            v.seen
                .extend(gone.map(|at| Seen::Chunk { at, loaded: false }));
        }
        if hooks::listening(ids::PLAYER_UNTRACK) {
            let mut lost: Vec<i32> = v.tracked_entities().collect();
            lost.sort_unstable();
            v.seen.extend(lost.into_iter().map(Seen::Lost));
        }
        if !v.seen.is_empty() {
            self.enter(dim);
            self.tell_seen();
        }
    }

    /// Tells everyone the ping of the players they see.
    pub(crate) fn tell_latency(&self) {
        let packet = |skip: &dyn Fn(i32) -> bool| {
            let entries = self
                .views
                .iter()
                .filter(|(id, _)| !skip(**id))
                .map(|(_, v)| PlayerInfoEntry {
                    uuid: v.link.uuid(),
                    latency: v.link.latency.load(Ordering::Relaxed),
                    ..Default::default()
                })
                .collect();
            let update = PlayerInfoUpdate {
                actions: info_action::UPDATE_LATENCY,
                entries,
            };
            Arc::new(update.to_bytes())
        };
        let all = packet(&|_| false);
        for v in self.views.values() {
            if v.tab_hidden.is_empty() {
                v.link.send_raw(all.clone());
            } else {
                v.link.send_raw(packet(&|id| v.tab_hidden.contains(&id)));
            }
        }
    }

    /// Fires what the views of the active world saw since the last tick.
    pub(crate) fn tell_seen(&mut self) {
        let dim = self.dims.active;
        let mut all: Vec<(i32, Vec<Seen>)> = self
            .views
            .iter_mut()
            .filter(|(_, v)| v.dim == dim && !(v.seen.is_empty() && v.told.is_empty()))
            .map(|(id, v)| (*id, std::mem::take(&mut v.seen)))
            .collect();
        all.sort_unstable_by_key(|(id, _)| *id);
        for (viewer, list) in all {
            for seen in list {
                self.tell_one(viewer, seen);
            }
            if let Some(v) = self.views.get_mut(&viewer) {
                v.told.clear();
            }
        }
    }

    fn tell_one(&mut self, viewer: i32, seen: Seen) {
        match seen {
            Seen::Chunk { at, loaded } => {
                hooks::fire(ids::PLAYER_CHUNK, |p| {
                    p.int(viewer).int(at.x).int(at.z).int(i32::from(loaded));
                });
            }
            Seen::Wants(id) => {
                let Some(e) = self.entities.get(id) else {
                    return;
                };
                let refused = hooks::cancelled(ids::PLAYER_TRACK, |p| {
                    p.int(viewer);
                    p.entity(e.id, e.kind.name, e.pos.to_array());
                });
                let tick = self.tick;
                if let Some(v) = self.views.get_mut(&viewer) {
                    v.answer(id, refused, tick);
                }
            }
            Seen::Lost(id) => {
                let told = self
                    .views
                    .get(&viewer)
                    .is_some_and(|v| v.told.contains(&id));
                if !told && let Some(e) = self.entities.get(id) {
                    untracked(viewer, e);
                }
            }
        }
    }
}

fn untracked(viewer: i32, e: &GameEntity) {
    hooks::fire(ids::PLAYER_UNTRACK, |p| {
        p.int(viewer);
        p.entity(e.id, e.kind.name, e.pos.to_array());
    });
}

#[cfg(test)]
#[path = "sight_tests.rs"]
mod tests;
