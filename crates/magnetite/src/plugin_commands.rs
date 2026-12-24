// Plugin Brigadier nodes for the client tree and signed command arguments for plugins.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::chat::Verified;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::BoundChatType;
use magnetite_protocol::types::Holder;
use magnetite_protocol::types::command::{
    ArgumentParser, CommandNode, CommandNodeKind, CustomSuggestion, StringKind,
};
use magnetite_text::Component;
use std::collections::VecDeque;
use std::sync::Arc;

/// Plugin command nodes in packet form.
pub(crate) struct Graft {
    pub bytes: Vec<u8>,
    pub nodes: Vec<CommandNode>,
    pub roots: Vec<usize>,
}

/// Most nodes one plugin tree may carry.
const MAX_NODES: usize = 1 << 16;

// Parser from its registry name and network properties.
fn parser(name: &str, props: &[u8]) -> Option<ArgumentParser> {
    let id = magnetite_data::registries::COMMAND_ARGUMENT_TYPE.id(name)?;
    let mut bytes = Vec::with_capacity(props.len() + 2);
    magnetite_protocol::write_varint(&mut bytes, id as i32);
    bytes.extend_from_slice(props);
    let mut r = bytes.as_slice();
    let p = ArgumentParser::decode(&mut r).ok()?;
    r.is_empty().then_some(p)
}

/// Reads the node list Java wrote.
pub(crate) fn parse_graft(blob: &[u8]) -> Option<Graft> {
    let mut r = WireReader::new(blob);
    let n = usize::try_from(r.int()?).ok().filter(|n| *n <= MAX_NODES)?;
    let mut nodes = Vec::with_capacity(n);
    for _ in 0..n {
        let flags = r.int()?;
        let kids = usize::try_from(r.int()?).ok()?;
        let mut children = Vec::with_capacity(kids.min(n));
        for _ in 0..kids {
            children.push(r.int().filter(|c| (0..n as i32).contains(c))?);
        }
        let redirect = if flags & 8 != 0 {
            Some(r.int().filter(|t| (-1..n as i32).contains(t))?)
        } else {
            None
        };
        let name = r.str()?.to_owned();
        let kind = match flags & 3 {
            1 => CommandNodeKind::Literal(name),
            2 => {
                let ty = r.str()?;
                let props = r.bytes()?;
                // A provider the client does not know becomes a question to the server.
                let suggestions = if flags & 16 != 0 {
                    let name = r.str()?;
                    Some(CustomSuggestion::from_name(name).unwrap_or(CustomSuggestion::AskServer))
                } else {
                    None
                };
                match parser(ty, props) {
                    Some(parser) => CommandNodeKind::Argument {
                        name,
                        parser,
                        suggestions,
                    },
                    // A type the client cannot know takes the rest of the line and asks the server.
                    None => CommandNodeKind::Argument {
                        name,
                        parser: ArgumentParser::String(StringKind::GreedyPhrase),
                        suggestions: Some(CustomSuggestion::AskServer),
                    },
                }
            }
            _ => return None,
        };
        nodes.push(CommandNode {
            executable: flags & 4 != 0,
            restricted: flags & 32 != 0,
            children,
            redirect,
            kind,
        });
    }
    let count = usize::try_from(r.int()?).ok()?;
    let mut roots = Vec::with_capacity(count.min(n));
    for _ in 0..count {
        let i = usize::try_from(r.int()?).ok().filter(|i| *i < n)?;
        if !matches!(nodes[i].kind, CommandNodeKind::Literal(_)) {
            return None;
        }
        roots.push(i);
    }
    Some(Graft {
        bytes: blob.to_vec(),
        nodes,
        roots,
    })
}

/// Sub operations of the signed message host call.
pub(crate) mod signed {
    pub const RESOLVE: i32 = 0;
    pub const SEND: i32 = 1;
}

/// Most signed messages plugins may hold at once.
const HELD: usize = 1024;

/// One send of a held message to one player.
pub(crate) struct SignedOut {
    ticket: i64,
    to: i32,
    chat_type: String,
    name: String,
    target: String,
    unsigned: String,
}

/// Signed command arguments plugins hold as tickets.
#[derive(Default)]
pub(crate) struct SignedStore {
    next: i64,
    held: VecDeque<(i64, i32, Verified)>,
    out: Vec<SignedOut>,
}

impl SignedStore {
    /// True when sends wait for the main window.
    pub(crate) fn waits(&self) -> bool {
        !self.out.is_empty()
    }
}

// Index of a chat type in the registry the clients got.
fn chat_type_index(key: &str) -> Option<i32> {
    magnetite_data::network::registries()
        .iter()
        .find(|r| r.registry == "minecraft:chat_type")
        .and_then(|r| r.entries.iter().position(|e| e.id == key))
        .map(|i| i as i32)
}

impl GameHost {
    /// The plugin nodes of one player.
    pub(crate) fn plugin_command_tree(&self, r: &mut WireReader<'_>) -> Result<(), i32> {
        let player = r.int().ok_or(-1)?;
        let count = r.int().ok_or(-1)?.max(0);
        let mut labels = Vec::new();
        for _ in 0..count {
            labels.push(r.str().ok_or(-1)?.to_owned());
        }
        let graft = parse_graft(r.bytes().ok_or(-1)?).ok_or(-1)?;
        if player >= 0 {
            self.command_grafts.lock().insert(player, Arc::new(graft));
            if !labels.is_empty() {
                self.command_lists.lock().push((player, labels));
            }
            return Ok(());
        }
        let mut tree = magnetite_command::Tree::vanilla(4).clone();
        for l in labels.iter().filter(|l| !l.is_empty() && !l.contains(' ')) {
            tree.add_greedy(l);
        }
        tree.graft(&graft.nodes, &graft.roots);
        *self.plugin_tree.write() = Some(Arc::new(tree));
        Ok(())
    }

    /// Top level commands Rust runs with who may use them and their help text.
    pub(crate) fn vanilla_commands(&self, w: &mut WireWriter) {
        const PLUGIN: i32 = 3;
        let roots = self.command_roots.get().map_or(&[][..], |r| &r[..]);
        let native = self.native_commands.get().map(|c| c.roots());
        let native = native.unwrap_or_default();
        let labels: usize = native.iter().map(|r| r.labels.len()).sum();
        w.int((labels + roots.len()) as i32);
        for r in &native {
            for label in &r.labels {
                w.str(label)
                    .int(PLUGIN)
                    .int(0)
                    .str(r.node.permission().unwrap_or_default())
                    .str(r.node.help().unwrap_or_default());
            }
        }
        for r in roots {
            let (gate, level) = match r.gate {
                magnetite_command::Gate::Vanilla(l) => (0, l),
                magnetite_command::Gate::Permission => (1, 0),
                magnetite_command::Gate::Open => (2, 0),
            };
            w.str(&r.label)
                .int(gate)
                .int(i32::from(level))
                .str(&r.permission)
                .str("");
        }
    }

    /// Takes the plugin nodes Java sent for a player while it listed the labels.
    pub(crate) fn take_graft(&self, id: i32) -> Option<Arc<Graft>> {
        self.command_grafts
            .lock()
            .remove(&id)
            .filter(|g| !g.roots.is_empty())
    }

    /// Resolves a signed command argument into a ticket or sends a held message.
    pub(crate) fn plugin_signed(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            signed::RESOLVE => {
                let id = r.int().ok_or(-1)?;
                let name = r.str().ok_or(-1)?;
                let content = r.str().ok_or(-1)?;
                let player = self.player(id).ok_or(-1)?;
                // Without a verified signature the argument is an unsigned player message.
                let v = player
                    .link
                    .chat
                    .lock()
                    .command_argument(name, content)
                    .unwrap_or_else(|| Verified::unsigned(content));
                let mut st = self.signed.lock();
                st.next += 1;
                let ticket = st.next;
                w.long(ticket)
                    .int(i32::from(v.signature.is_some()))
                    .long(v.timestamp)
                    .long(v.salt)
                    .bytes(v.signature.as_deref().map_or(&[][..], |s| &s[..]));
                if st.held.len() >= HELD {
                    st.held.pop_front();
                }
                st.held.push_back((ticket, id, v));
            }
            signed::SEND => {
                let out = SignedOut {
                    ticket: r.long().ok_or(-1)?,
                    to: r.int().ok_or(-1)?,
                    chat_type: r.str().ok_or(-1)?.to_owned(),
                    name: r.str().ok_or(-1)?.to_owned(),
                    target: r.str().ok_or(-1)?.to_owned(),
                    unsigned: r.str().ok_or(-1)?.to_owned(),
                };
                let mut st = self.signed.lock();
                if !st.held.iter().any(|(t, _, _)| *t == out.ticket) {
                    return Err(-1);
                }
                st.out.push(out);
            }
            _ => return Err(-1),
        }
        Ok(())
    }
}

impl Game {
    /// Lets the signed arguments of this command line be resolved while it runs.
    pub(crate) fn begin_signed(&self, id: i32, line: &str) {
        if let Some(v) = self.views.get(&id) {
            v.link.chat.lock().begin_command(line);
        }
    }

    /// Sends the signed messages plugins passed on.
    pub(crate) fn deliver_signed(&self) {
        let sends: Vec<(SignedOut, i32, Verified)> = {
            let mut st = self.host.signed.lock();
            if st.out.is_empty() {
                return;
            }
            let out = std::mem::take(&mut st.out);
            out.into_iter()
                .filter_map(|o| {
                    let (_, sender, v) = st.held.iter().find(|(t, _, _)| *t == o.ticket)?;
                    Some((o, *sender, v.clone()))
                })
                .collect()
        };
        for (o, sender, v) in sends {
            // The chat packet names the sender connection.
            let Some(link) = self.views.get(&sender).map(|v| v.link.clone()) else {
                continue;
            };
            let Some(index) = chat_type_index(&o.chat_type) else {
                continue;
            };
            let bound = BoundChatType {
                chat_type: Holder::Reference(index),
                name: Component::from_json_str(&o.name),
                target_name: (!o.target.is_empty()).then(|| Component::from_json_str(&o.target)),
            };
            let content = (!o.unsigned.is_empty()).then(|| Component::from_json_str(&o.unsigned));
            self.send_player_chat(&link, &v, &bound, &[(o.to, content)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(w: &mut WireWriter, flags: i32, children: &[i32], name: &str) {
        w.int(flags).int(children.len() as i32);
        for c in children {
            w.int(*c);
        }
        w.str(name);
    }

    #[test]
    fn graft_reads_literals_arguments_and_unknown_types() {
        let mut w = WireWriter::new();
        w.int(4);
        node(&mut w, 1 | 4, &[1, 2], "pmsg");
        node(&mut w, 2 | 4, &[], "message");
        w.str("minecraft:message").bytes(&[]);
        node(&mut w, 2 | 16, &[3], "count");
        w.str("minecraft:integer").bytes(&[1, 0, 0, 0, 2]);
        w.str("minecraft:ask_server");
        node(&mut w, 2 | 4, &[], "odd");
        w.str("plugin:thing").bytes(&[]);
        w.int(1).int(0);
        let g = parse_graft(&w.finish()).unwrap();
        assert_eq!(g.roots, vec![0]);
        assert!(matches!(
            &g.nodes[1].kind,
            CommandNodeKind::Argument {
                parser: ArgumentParser::Plain(
                    magnetite_protocol::types::command::PlainParser::Message
                ),
                ..
            }
        ));
        assert!(matches!(
            &g.nodes[2].kind,
            CommandNodeKind::Argument {
                parser: ArgumentParser::Integer {
                    min: Some(2),
                    max: None
                },
                suggestions: Some(_),
                ..
            }
        ));
        assert!(matches!(
            &g.nodes[3].kind,
            CommandNodeKind::Argument {
                parser: ArgumentParser::String(StringKind::GreedyPhrase),
                ..
            }
        ));
        let mut tree = magnetite_command::Tree::vanilla(0).clone();
        tree.graft(&g.nodes, &g.roots);
        assert!(tree.literal(tree.root, "pmsg").is_some());
    }

    #[test]
    fn graft_refuses_bad_indexes() {
        let mut w = WireWriter::new();
        w.int(1);
        node(&mut w, 1, &[5], "x");
        w.int(1).int(0);
        assert!(parse_graft(&w.finish()).is_none());
    }
}
