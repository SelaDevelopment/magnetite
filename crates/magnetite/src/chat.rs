#![doc = "Signed player chat, chat sessions in the tab list and the server list sample."]

use crate::game::Game;
use magnetite_command::walk::walk;
use magnetite_command::{Lists, Tree};
use magnetite_data::network;
use magnetite_data::packets::play::clientbound as cb;
use magnetite_net::chat::{SessionData, SharedChat, Verified};
use magnetite_net::{ChatHooks, Link, Net};
use magnetite_protocol::packets::play::BoundChatType;
use magnetite_protocol::packets::play::{ChatFilterMask, SystemChat};
use magnetite_protocol::types::command::{ArgumentParser, CommandNodeKind, PlainParser};
use magnetite_protocol::types::{ByteArray, Holder};
use magnetite_protocol::{Encode, write_varint};
use magnetite_text::Component;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use uuid::Uuid;

/// Registry id of minecraft:chat in the chat type registry the clients got.
fn chat_type_id() -> i32 {
    static ID: OnceLock<i32> = OnceLock::new();
    *ID.get_or_init(|| {
        network::registries()
            .iter()
            .find(|r| r.registry == "minecraft:chat_type")
            .and_then(|r| r.entries.iter().position(|e| e.id == "minecraft:chat"))
            .unwrap_or(0) as i32
    })
}

/// A tab list update that gives clients the chat sessions of these players.
pub(crate) fn sessions_packet(entries: &[(Uuid, SessionData)]) -> Vec<u8> {
    let mut w = Vec::new();
    write_varint(&mut w, cb::PLAYER_INFO_UPDATE);
    // Action bit two is the chat session.
    w.push(2);
    write_varint(&mut w, entries.len() as i32);
    for (uuid, s) in entries {
        uuid.encode(&mut w);
        true.encode(&mut w);
        s.id.encode(&mut w);
        s.expires_at.encode(&mut w);
        ByteArray(s.key.clone()).encode(&mut w);
        ByteArray(s.key_signature.clone()).encode(&mut w);
    }
    w
}

fn session_of(link: &Link) -> Option<(Uuid, SessionData)> {
    link.chat.lock().session().map(|s| (link.uuid(), s.clone()))
}

/// The tab update with the chat session of this player.
pub(crate) fn session_update(link: &Link) -> Option<Arc<Vec<u8>>> {
    session_of(link).map(|s| Arc::new(sessions_packet(&[s])))
}

struct Hooks {
    lists: Arc<Mutex<Lists>>,
    /// Vanilla tree with the plugin commands.
    plugins: Arc<parking_lot::RwLock<Option<Arc<Tree>>>>,
}

impl ChatHooks for Hooks {
    fn signable_arguments(&self, command: &str) -> Vec<(String, String)> {
        // The full tree has every command.
        let plugins = self.plugins.read().clone();
        let tree = plugins.as_deref().unwrap_or_else(|| Tree::vanilla(4));
        let walk = walk(tree, command);
        walk.steps
            .iter()
            .filter_map(|s| match &tree.nodes[s.node].kind {
                CommandNodeKind::Argument {
                    name,
                    parser: ArgumentParser::Plain(PlainParser::Message),
                    ..
                } => Some((name.clone(), command[s.start..s.end].to_owned())),
                _ => None,
            })
            .collect()
    }

    fn is_op(&self, id: &Uuid) -> bool {
        self.lists.lock().level(*id) > 0
    }
}

/// Gives the network layer the command tree and operator list for chat checks.
pub(crate) fn install_hooks(
    net: &Net,
    lists: Arc<Mutex<Lists>>,
    plugins: Arc<parking_lot::RwLock<Option<Arc<Tree>>>>,
) {
    net.set_chat_hooks(Arc::new(Hooks { lists, plugins }));
}

impl Game {
    /// Takes the validated message that belongs to a chat line from this player.
    pub(crate) fn take_signed_chat(&self, id: i32, msg: &str) -> Option<Verified> {
        self.views.get(&id)?.link.chat.lock().take_verified(msg)
    }

    /// Sends a chat message to everyone.
    pub(crate) fn broadcast_player_chat(&mut self, id: i32, msg: &str, signed: Option<Verified>) {
        let Some(sender) = self.views.get(&id).map(|v| v.link.clone()) else {
            return;
        };
        let message = signed.unwrap_or_else(|| Verified::unsigned(msg));
        let bound = BoundChatType {
            chat_type: Holder::Reference(chat_type_id()),
            name: crate::names::player_name(&self.world.cmd.scoreboard, &sender),
            target_name: None,
        };
        tracing::info!("[chat] <{}> {msg}", sender.profile.name);
        let everyone: Vec<(i32, Option<Component>)> =
            self.views.keys().map(|&id| (id, None)).collect();
        self.send_player_chat(&sender, &message, &bound, &everyone);
    }

    /// Sends one player message to some players.
    pub(crate) fn send_player_chat(
        &self,
        sender: &Link,
        message: &Verified,
        bound: &BoundChatType,
        recipients: &[(i32, Option<Component>)],
    ) {
        let mask = self.net.filter_text(&sender.profile, &message.content);
        let sender_filters = sender.text_filtering.load(Ordering::Relaxed);
        let shared = SharedChat::new(message, sender.uuid(), bound);
        let mut fully_filtered = false;
        for (id, content) in recipients {
            let Some(v) = self.views.get(id) else {
                continue;
            };
            // Text filtering applies when either side asked for it.
            let filtered = v.link.uuid() != sender.uuid()
                && (sender_filters || v.link.text_filtering.load(Ordering::Relaxed));
            let shown = if filtered {
                mask.clone()
            } else {
                ChatFilterMask::PassThrough
            };
            if shown == ChatFilterMask::FullyFiltered {
                fully_filtered = true;
                continue;
            }
            let (packet, too_many) = v
                .link
                .chat
                .lock()
                .outgoing(message, &shared, content, &shown);
            v.link.send_raw(Arc::new(packet));
            if too_many {
                let reason =
                    Component::translate("multiplayer.disconnect.too_many_pending_chats", vec![]);
                v.link.expel(reason, "TOO_MANY_PENDING_CHATS");
            }
        }
        if fully_filtered {
            sender.send(&SystemChat {
                message: Component::translate("chat.filtered_full", vec![]),
                overlay: false,
            });
        }
    }

    /// The bound chat type for a plugin result.
    pub(crate) fn plugin_chat_type(raw: bool, name: Component) -> BoundChatType {
        let chat_type = if raw {
            Holder::Reference(magnetite_net::raw_chat_type_id())
        } else {
            Holder::Reference(chat_type_id())
        };
        BoundChatType {
            chat_type,
            name,
            target_name: None,
        }
    }

    // Sends the chat sessions of the players each receiver sees.
    fn tell_sessions(&self, list: &[(Uuid, SessionData)], to: impl Fn(&Link) -> bool) {
        let all = Arc::new(sessions_packet(list));
        for v in self.views.values().filter(|v| to(&v.link)) {
            if v.tab_hidden.is_empty() {
                v.link.send_raw(all.clone());
                continue;
            }
            let hidden = v.tab_hidden.iter().filter_map(|id| self.views.get(id));
            let hidden: HashSet<Uuid> = hidden.map(|v| v.link.uuid()).collect();
            let seen: Vec<_> = list
                .iter()
                .filter(|(u, _)| !hidden.contains(u))
                .cloned()
                .collect();
            if !seen.is_empty() {
                v.link.send_raw(Arc::new(sessions_packet(&seen)));
            }
        }
    }

    /// Announces new chat sessions, catches new players up and keeps the server list sample.
    pub(crate) fn chat_sessions(&mut self) {
        let mut listing = self.net.listing.lock();
        let mut fresh = Vec::new();
        for v in self.views.values() {
            if !v.link.chat_synced.swap(true, Ordering::Relaxed) {
                listing.push(v.link.clone());
                fresh.push(v.link.clone());
            }
        }
        if listing.iter().any(|l| l.is_closed()) {
            listing.retain(|l| !l.is_closed());
        }
        drop(listing);
        if self.net.service_keys().is_none() {
            return;
        }
        let mut changed: Vec<(Uuid, SessionData)> = Vec::new();
        while let Some(link) = self.net.chat_events.pop() {
            changed.extend(session_of(&link));
        }
        if !changed.is_empty() {
            self.tell_sessions(&changed, |_| true);
        }
        if !fresh.is_empty() {
            let all: Vec<_> = self
                .views
                .values()
                .filter_map(|v| session_of(&v.link))
                .collect();
            if !all.is_empty() {
                let new: HashSet<Uuid> = fresh.iter().map(|l| l.uuid()).collect();
                self.tell_sessions(&all, |link| new.contains(&link.uuid()));
            }
        }
    }
}

#[cfg(test)]
mod tests {}
