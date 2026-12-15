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
mod tests {
    use crate::game::test_server::TestServer;
    use magnetite_data::packets::play::clientbound as cb;
    use magnetite_net::chat::{SessionChange, SessionData};
    use magnetite_net::offline_uuid;
    use magnetite_protocol::packets::play::info_action::*;
    use magnetite_protocol::types::{ByteArray, Property};
    use magnetite_protocol::{Decode, read_string, read_varint};
    use magnetite_text::Component;
    use rsa::pkcs8::EncodePublicKey;
    use rsa::{Pkcs1v15Sign, PrivateKey, PublicKey};
    use sha1::{Digest, Sha1};
    use std::collections::HashMap;
    use std::sync::Arc;
    use uuid::Uuid;

    // The DER header of a SHA-1 digest in a PKCS1 signature.
    const SHA1_PREFIX: [u8; 15] = [
        0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
    ];

    fn rsa_key() -> PrivateKey {
        PrivateKey::new(&mut rand::rng(), 1024).expect("key")
    }

    fn der(key: &PrivateKey) -> Vec<u8> {
        PublicKey::from(key)
            .to_public_key_der()
            .expect("der")
            .as_bytes()
            .to_vec()
    }

    // A chat key of this player signed by the services key.
    fn signed_session(services: &PrivateKey, holder: Uuid) -> SessionData {
        let key = der(&rsa_key());
        let expires_at = 4_000_000_000_000i64;
        let mut payload = holder.as_bytes().to_vec();
        payload.extend_from_slice(&expires_at.to_be_bytes());
        payload.extend_from_slice(&key);
        let scheme = Pkcs1v15Sign {
            hash_len: Some(20),
            prefix: SHA1_PREFIX.to_vec().into_boxed_slice(),
        };
        let key_signature = services
            .sign(scheme, &Sha1::digest(&payload))
            .expect("signature");
        SessionData {
            id: Uuid::new_v4(),
            expires_at,
            key,
            key_signature,
        }
    }

    // The client sends its chat key.
    fn send_chat_key(s: &mut TestServer, services: &PrivateKey, name: &str) {
        let uuid = offline_uuid(name);
        let link = s
            .game
            .views
            .values()
            .find(|v| v.link.uuid() == uuid)
            .expect("online")
            .link
            .clone();
        let keys = s.game.net.service_keys().expect("keys").to_vec();
        let change = link
            .chat
            .lock()
            .update_session(signed_session(services, uuid), &keys);
        assert!(matches!(change, SessionChange::Accepted));
        s.game.net.chat_events.push(link);
    }

    // The tab list of a vanilla client.
    #[derive(Default)]
    struct Client {
        tab: HashMap<Uuid, bool>,
        ignored: usize,
    }

    impl Client {
        fn read(&mut self, packets: &[Arc<Vec<u8>>]) {
            for p in packets {
                let mut r = p.as_slice();
                let id = read_varint(&mut r).expect("id");
                if id == cb::PLAYER_INFO_REMOVE {
                    for _ in 0..read_varint(&mut r).expect("count") {
                        self.tab.remove(&Uuid::decode(&mut r).expect("uuid"));
                    }
                } else if id == cb::PLAYER_INFO_UPDATE {
                    self.update(&mut r);
                }
            }
        }

        fn update(&mut self, r: &mut &[u8]) {
            let actions = u8::decode(r).expect("actions");
            for _ in 0..read_varint(r).expect("count") {
                let uuid = Uuid::decode(r).expect("uuid");
                if actions & ADD_PLAYER != 0 {
                    read_string(r, 16).expect("name");
                    Vec::<Property>::decode(r).expect("properties");
                    self.tab.entry(uuid).or_insert(false);
                }
                let mut session = None;
                if actions & INITIALIZE_CHAT != 0 {
                    let present = bool::decode(r).expect("present");
                    if present {
                        Uuid::decode(r).expect("session");
                        i64::decode(r).expect("expiry");
                        ByteArray::decode(r).expect("key");
                        ByteArray::decode(r).expect("signature");
                    }
                    session = Some(present);
                }
                if actions & UPDATE_GAME_MODE != 0 {
                    read_varint(r).expect("mode");
                }
                if actions & UPDATE_LISTED != 0 {
                    bool::decode(r).expect("listed");
                }
                if actions & UPDATE_LATENCY != 0 {
                    read_varint(r).expect("latency");
                }
                if actions & UPDATE_DISPLAY_NAME != 0 {
                    Option::<Component>::decode(r).expect("display name");
                }
                if actions & UPDATE_LIST_ORDER != 0 {
                    read_varint(r).expect("order");
                }
                if actions & UPDATE_HAT != 0 {
                    bool::decode(r).expect("hat");
                }
                match (self.tab.get_mut(&uuid), session) {
                    (Some(has), Some(present)) => *has = present,
                    (None, _) => self.ignored += 1,
                    _ => {}
                }
            }
        }
    }

    fn look(s: &mut TestServer, clients: &mut [Client]) {
        for (i, c) in clients.iter_mut().enumerate() {
            c.read(&s.packets(i));
        }
    }

    #[test]
    fn clients_hold_every_chat_session() {
        let mut s = TestServer::new("chat-sessions");
        let services = rsa_key();
        s.game
            .net
            .trust_service_keys_der(&[der(&services)])
            .expect("trusted");
        let (p0, p1) = (offline_uuid("p0"), offline_uuid("p1"));

        s.join(0, 1, false);
        s.tick();
        send_chat_key(&mut s, &services, "p0");
        s.tick();
        let mut clients = vec![Client::default()];
        look(&mut s, &mut clients);
        assert_eq!(clients[0].tab.get(&p0), Some(&true), "its own session");

        s.join(1, 1, false);
        s.tick();
        send_chat_key(&mut s, &services, "p1");
        s.tick();
        clients.push(Client::default());
        look(&mut s, &mut clients);
        for c in &clients {
            assert_eq!(c.tab.get(&p0), Some(&true));
            assert_eq!(c.tab.get(&p1), Some(&true));
            assert_eq!(c.ignored, 0, "no update came before its player");
        }

        // A plugin that changes a profile sends the entry again.
        let id = s
            .game
            .views
            .iter()
            .find(|(_, v)| v.link.uuid() == p0)
            .map(|(&id, _)| id)
            .expect("p0");
        s.game.refresh_profile(id);
        s.tick();
        look(&mut s, &mut clients);
        for c in &clients {
            assert_eq!(c.tab.get(&p0), Some(&true), "the session after a refresh");
            assert_eq!(c.ignored, 0);
        }
    }
}
