// Game side of the ABI 2 slots. Commands, login, plugin messages and deferred plugin writes.

use crate::game::{Game, GameEntity, PlayerSim};
use crate::host::{BlockWrite, GameHost, field};
use crate::packets::PlayerCtx;
use crate::world_access;
use magnetite_command::GameMode;
use magnetite_command::complete::{Found, Suggestion};
use magnetite_command::server::changed;
use magnetite_jvm::{EventKind, Verdict};
use magnetite_net::Link;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{SetExperience, SetHeldSlot, SetPlayerInventory};
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn parse_item(bytes: &[u8]) -> magnetite_protocol::types::ItemStack {
    crate::plugin_events::parse_item(bytes)
}

/// Largest plugin message routed to Java.
const MAX_PAYLOAD: usize = 1 << 20;

/// Ticks a held chat line waits for Java before it is dropped.
const CHAT_HOLD_TICKS: u64 = 600;

/// A chat line the Java chat pipeline is working on.
pub(crate) struct HeldChat {
    id: i32,
    msg: String,
    signed: Option<magnetite_net::chat::Verified>,
    tick: u64,
}

/// What the Java chat pipeline decided for one line.
pub(crate) struct ChatOut {
    ticket: i32,
    deliver: bool,
    raw: bool,
    name: Component,
    recipients: Vec<(i32, Option<Component>)>,
}

impl crate::host::GameHost {
    // Links of the players in a world within range of a point.
    pub(crate) fn links_near(&self, dim: u8, at: [f64; 3], range: Option<f64>) -> Vec<Arc<Link>> {
        let dims = self.player_dims.read();
        let positions = self.positions.read();
        self.players
            .read()
            .iter()
            .filter(|(id, _)| dims.get(id).copied().unwrap_or(0) == dim)
            .filter(|(id, _)| {
                range.is_none_or(|r| {
                    positions.get(id).is_some_and(|p| {
                        let d = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
                        d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < r * r
                    })
                })
            })
            .map(|(_, p)| p.link.clone())
            .collect()
    }

    // One player.
    fn targets(&self, target: i32, dim: u8, at: [f64; 3], range: Option<f64>) -> Vec<Arc<Link>> {
        if target >= 0 {
            return self
                .player(target)
                .map(|p| p.link.clone())
                .into_iter()
                .collect();
        }
        self.links_near(dim, at, range)
    }

    /// Plays, follows or stops a sound. Mode 0 plays at a position.
    pub(crate) fn plugin_sound(
        &self,
        dim: u8,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
    ) -> Result<(), i32> {
        use magnetite_protocol::packets::play::{Sound, SoundEntity, StopSound};
        use magnetite_protocol::types::{Holder, SoundDef};
        let mode = r.int().ok_or(-1)?;
        let target = r.int().ok_or(-1)?;
        let name = r.str().ok_or(-1)?;
        let source = r.int().ok_or(-1)?;
        if mode == 2 {
            let packet = StopSound {
                source: (source >= 0).then_some(source),
                name: (!name.is_empty()).then(|| name.to_owned()),
            };
            for link in self.targets(target, dim, [0.0; 3], None) {
                link.send(&packet);
            }
            return Ok(());
        }
        let at = [
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
        ];
        let entity = r.int().ok_or(-1)?;
        let volume = r.float().ok_or(-1)?;
        let pitch = r.float().ok_or(-1)?;
        let seed = r.long().ok_or(-1)?;
        // Registry sounds go by id.
        let sound = match magnetite_entity::sound_id(name) {
            Some(id) => Holder::Reference(id),
            None => Holder::Direct(SoundDef {
                id: name.to_owned(),
                fixed_range: None,
            }),
        };
        let range = Some(if volume > 1.0 {
            16.0 * f64::from(volume)
        } else {
            16.0
        });
        let links = self.targets(target, dim, at, range);
        if mode == 1 {
            let packet = SoundEntity {
                sound,
                source,
                id: entity,
                volume,
                pitch,
                seed,
            };
            for link in links {
                link.send(&packet);
            }
        } else {
            let packet = Sound {
                sound,
                source,
                x: (at[0] * 8.0) as i32,
                y: (at[1] * 8.0) as i32,
                z: (at[2] * 8.0) as i32,
                volume,
                pitch,
                seed,
            };
            for link in links {
                link.send(&packet);
            }
        }
        Ok(())
    }

    /// Spawns particles within 32 blocks or 512 when forced.
    pub(crate) fn plugin_particle(
        &self,
        dim: u8,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
    ) -> Result<(), i32> {
        use magnetite_protocol::packets::play::LevelParticles;
        use magnetite_protocol::types::Particle;
        let target = r.int().ok_or(-1)?;
        let name = r.str().ok_or(-1)?;
        let kind = magnetite_data::registries::PARTICLE_TYPE
            .id(name)
            .ok_or(-1)? as i32;
        let options = particle_options(r).ok_or(-1)?;
        let at = [
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
            r.double().ok_or(-1)?,
        ];
        let mut f = [0f32; 6];
        for v in &mut f {
            *v = r.float().ok_or(-1)?;
        }
        let count = r.int().ok_or(-1)?;
        let force = r.int().ok_or(-1)? != 0;
        let randomization = r.int().ok_or(-1)?;
        let packet = LevelParticles {
            particle: Particle { kind, options },
            override_limiter: force,
            always_show: false,
            x: at[0],
            y: at[1],
            z: at[2],
            x_dist: f[0],
            y_dist: f[1],
            z_dist: f[2],
            x_max_speed: f[3],
            y_max_speed: f[4],
            z_max_speed: f[5],
            count,
            randomization,
        };
        let range = Some(if force { 512.0 } else { 32.0 });
        for link in self.targets(target, dim, at, range) {
            link.send(&packet);
        }
        Ok(())
    }

    /// Connection calls of one player. Sub 0 reads transferred.
    pub(crate) fn plugin_connection(
        &self,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
        w: &mut magnetite_jvm::wire::WireWriter,
    ) -> Result<(), i32> {
        use magnetite_protocol::packets::play::{StoreCookiePlay, TransferPlay};
        let id = r.int().ok_or(-1)?;
        let sub = r.int().ok_or(-1)?;
        let player = self.player(id).ok_or(-1)?;
        let link = &player.link;
        match sub {
            0 => {
                w.int(i32::from(link.transferred));
            }
            1 => {
                let host = r.str().ok_or(-1)?.to_owned();
                let port = r.int().ok_or(-1)?;
                link.send(&TransferPlay {
                    host,
                    port,
                    properties: Vec::new(),
                });
            }
            2 => {
                let key = r.str().ok_or(-1)?.to_owned();
                let payload = r.bytes().ok_or(-1)?;
                if payload.len() > 5120 {
                    return Err(-1);
                }
                link.send(&StoreCookiePlay {
                    key,
                    payload: magnetite_protocol::types::ByteArray(payload.to_vec()),
                });
            }
            3 => link.request_cookie(r.str().ok_or(-1)?),
            4 => {
                let answers = std::mem::take(&mut *link.cookies.lock());
                w.int(answers.len() as i32);
                for (key, payload) in &answers {
                    w.str(key);
                    match payload {
                        Some(p) => {
                            w.int(1).bytes(p);
                        }
                        None => {
                            w.int(0);
                        }
                    }
                }
            }
            5 => {
                let gone = link.reconfigure(|| {
                    // The player quits at once unless the game still works with them.
                    if world_access::free() {
                        world_access::game_mut(|g| g.quit_now(id));
                    }
                });
                w.int(i32::from(gone));
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// Shows fake block states to one player.
    pub(crate) fn plugin_block_change(
        &self,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
    ) -> Result<(), i32> {
        use magnetite_protocol::packets::play::BlockUpdate;
        use magnetite_protocol::types::BlockPos;
        let target = r.int().ok_or(-1)?;
        let Some(player) = self.player(target) else {
            return Err(-1);
        };
        let count = r.int().ok_or(-1)?.max(0);
        for _ in 0..count {
            let (x, y, z, state) = (
                r.int().ok_or(-1)?,
                r.int().ok_or(-1)?,
                r.int().ok_or(-1)?,
                r.int().ok_or(-1)?,
            );
            player.link.send(&BlockUpdate {
                pos: BlockPos { x, y, z },
                state,
            });
        }
        Ok(())
    }

    /// Queues a vanilla command a plugin dispatched. Minus one when there is no such command.
    pub(crate) fn queue_vanilla_command(
        &self,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
    ) -> Result<(), i32> {
        let sender = r.int().ok_or(-1)?;
        let line = r.str().ok_or(-1)?.trim().trim_start_matches('/');
        let label = line.split(' ').next().unwrap_or("");
        let label = label.strip_prefix("minecraft:").unwrap_or(label);
        let known = self
            .command_roots
            .get()
            .is_some_and(|roots| roots.iter().any(|r| r.label == label));
        let tree = magnetite_command::Tree::vanilla(4);
        let native = self.native_commands.get().is_some_and(|c| c.handles(line));
        if !known && !native && tree.literal(tree.root, label).is_none() {
            return Err(-1);
        }
        // The remote console.
        if sender == REMOTE_CONSOLE && crate::admin::rcon_defer(line) {
            return Ok(());
        }
        let who = (sender >= 0).then_some(sender);
        self.plugin_commands.lock().push((who, line.to_owned()));
        Ok(())
    }

    /// Reads a chat result from the host call and queues it for the next plugin sync.
    pub(crate) fn queue_plugin_chat(
        &self,
        r: &mut magnetite_jvm::wire::WireReader<'_>,
    ) -> Result<(), i32> {
        let ticket = r.int().ok_or(-1)?;
        let flags = r.int().ok_or(-1)?;
        let mut out = ChatOut {
            ticket,
            deliver: flags & 1 != 0,
            raw: flags & 2 != 0,
            name: Component::text(""),
            recipients: Vec::new(),
        };
        if out.deliver {
            out.name = Component::from_json_str(r.str().ok_or(-1)?);
            let count = r.int().ok_or(-1)?.max(0) as usize;
            out.recipients.reserve(count.min(4096));
            for _ in 0..count {
                let id = r.int().ok_or(-1)?;
                let json = r.str().ok_or(-1)?;
                let content = (!json.is_empty()).then(|| Component::from_json_str(json));
                out.recipients.push((id, content));
            }
        }
        self.chat_out.lock().push(out);
        Ok(())
    }
}

/// Sender id of the RCON remote console in calls between Java and Rust.
pub(crate) const REMOTE_CONSOLE: i32 = -2;
/// Marks a vanilla command label Java lets the player see in the label list.
const VISIBLE: char = '\u{1}';
/// Marks a vanilla command label the player may run.
const USABLE: char = '\u{2}';
/// Present when Java decided the vanilla commands of the player.
const DECIDED: char = '\u{3}';
/// Leads the rights of the player.
const RIGHTS: char = '\u{5}';
// The list comes later.
const WAITING: char = '\u{4}';
/// What Java answers when no plugin handled a completion.
const PASS: &str = "\u{3}";
/// Leads a completion request that only asks the plugin command.
const PLUGIN_ONLY: char = '\u{1}';
/// Leads a command line Java only shows to its listeners.
const NATIVE: char = '\u{1}';

/// True when a plugin took a label out of the list a player sees.
pub(crate) fn hidden(marks: &[String], label: &str) -> bool {
    let marked = |mark| marks.iter().any(|m| m.strip_prefix(mark) == Some(label));
    marked(USABLE) && !marked(VISIBLE)
}

// The vanilla commands with a mark.
fn root_set(
    dispatcher: &magnetite_command::Dispatcher,
    marks: &[String],
    mark: char,
) -> Option<magnetite_command::RootSet> {
    if !marks.iter().any(|m| m.starts_with(DECIDED)) {
        return None;
    }
    Some(dispatcher.root_set(marks.iter().filter_map(|m| m.strip_prefix(mark))))
}

/// Suggestions of a Java completion answer. Mark two gives the start in UTF-16 units.
pub(crate) fn plugin_answer(line: &str, base: usize, answer: &[String]) -> Vec<Suggestion> {
    let request = &line[base..];
    let mut start = base + request.rfind(' ').map_or(0, |i| i + 1);
    let mut rest = answer;
    if let Some(units) = answer
        .first()
        .and_then(|l| l.strip_prefix(USABLE))
        .and_then(|u| u.parse::<usize>().ok())
    {
        start = base + magnetite_command::complete::byte_of_units(request, units);
        rest = &answer[1..];
    }
    rest.iter()
        .map(|l| {
            let (text, tooltip) = match l.split_once(VISIBLE) {
                Some((t, tip)) => (t.to_owned(), Some(tip.to_owned())),
                None => (l.clone(), None),
            };
            Suggestion {
                start,
                end: line.len(),
                text,
                tooltip,
            }
        })
        .collect()
}

/// A console line trimmed and without its one optional leading slash.
pub(crate) fn console_text(line: &str) -> &str {
    let line = line.trim();
    line.strip_prefix('/').unwrap_or(line)
}

/// Asks Java to complete a plugin command that starts at label.
pub(crate) fn plugin_complete(
    bridge: Option<magnetite_jvm::Bridge>,
    id: i32,
    line: &str,
    label: usize,
) -> Option<Vec<Suggestion>> {
    let b = bridge?;
    let request = format!("{PLUGIN_ONLY}{}", &line[label..]);
    let answer = b.tab_complete(id, &request)?;
    if answer.first().is_some_and(|l| l == PASS) {
        return None;
    }
    Some(plugin_answer(line, label, &answer))
}

// Double bits as a float.
/// Key of a chunk as plugins see it.
pub(crate) fn chunk_key(at: magnetite_world::ChunkPos) -> i64 {
    i64::from(at.x as u32) | (i64::from(at.z) << 32)
}

fn float(v: i64) -> f32 {
    f64::from_bits(v as u64) as f32
}

impl Game {
    /// Encoded command tree for a player. None while plugins still change it on a worker.
    pub(crate) fn command_tree(&self, id: i32, level: u8) -> Option<Arc<Vec<u8>>> {
        let raw = self
            .bridge
            .as_ref()
            .and_then(|b| b.commands(id))
            .unwrap_or_default();
        if raw.iter().any(|l| l.starts_with(WAITING)) {
            return None;
        }
        Some(self.listed_tree(id, level, raw))
    }

    // The tree of the labels Java listed.
    fn listed_tree(&self, id: i32, level: u8, raw: Vec<String>) -> Arc<Vec<u8>> {
        let mut labels = Vec::new();
        let mut marks = Vec::new();
        let mut rights = 0;
        for l in raw {
            if let Some(told) = l.strip_prefix(RIGHTS) {
                rights = told.parse().unwrap_or(0);
            } else if l.starts_with([VISIBLE, USABLE, DECIDED]) {
                marks.push(l);
            } else if !l.is_empty() && !l.contains(' ') {
                labels.push(l);
            }
        }
        labels.sort();
        labels.dedup();
        marks.sort();
        marks.dedup();
        if let Some(p) = self.host.player(id) {
            let mut all = labels.clone();
            all.extend(marks.iter().cloned());
            *p.labels.lock() = all;
            p.rights.store(rights, Ordering::Relaxed);
        }
        let visible = root_set(&self.dispatcher, &marks, VISIBLE);
        let tree = self.dispatcher.player_tree(level, visible.as_ref());
        // Brigadier commands of Java plugins come as real nodes in place of their greedy form.
        let graft = self.host.take_graft(id);
        // Native plugin commands join the tree as real nodes.
        if let Some(bytes) = self.native_command_tree(id, &tree, &labels, graft.as_deref(), &marks)
        {
            return bytes;
        }
        if labels.is_empty() && graft.is_none() && visible.is_none() {
            return self.dispatcher.packet_bytes(level);
        }
        let mut key_labels = labels.clone();
        key_labels.extend(marks.iter().filter(|m| m.starts_with(VISIBLE)).cloned());
        let key = (
            level,
            key_labels,
            graft.as_ref().map_or_else(Vec::new, |g| g.bytes.clone()),
        );
        let mut trees = self.host.trees.lock();
        if let Some(bytes) = trees.get(&key) {
            return bytes.clone();
        }
        let packet = self.dispatcher.packet_in(
            &tree,
            &labels,
            graft.as_ref().map(|g| (&g.nodes[..], &g.roots[..])),
        );
        let bytes = Arc::new(packet.to_bytes());
        if trees.len() > 64 {
            trees.clear();
        }
        trees.insert(key, bytes.clone());
        bytes
    }

    /// Java labels of a player and the vanilla commands Java lets it run.
    fn player_commands(&self, id: i32) -> (Vec<String>, Option<magnetite_command::RootSet>) {
        let Some(p) = self.host.player(id) else {
            return (Vec::new(), None);
        };
        let all = p.labels.lock();
        let labels = all
            .iter()
            .filter(|l| !l.starts_with([VISIBLE, USABLE, DECIDED]))
            .cloned()
            .collect();
        (labels, root_set(&self.dispatcher, &all, USABLE))
    }

    /// Java command labels the console may use.
    pub(crate) fn console_labels(&self) -> Vec<String> {
        let raw = self
            .bridge
            .as_ref()
            .and_then(|b| b.commands(-1))
            .unwrap_or_default();
        let mut labels: Vec<String> = raw
            .into_iter()
            .filter(|l| {
                !l.is_empty() && !l.contains(' ') && !l.starts_with([VISIBLE, USABLE, DECIDED])
            })
            .collect();
        labels.extend(self.native.console_labels());
        labels.sort();
        labels.dedup();
        labels
    }

    /// Tree a player runs vanilla commands with.
    pub(crate) fn exec_tree(&self, id: i32, level: u8) -> Option<Arc<magnetite_command::Tree>> {
        self.bridge.as_ref()?;
        let (_, usable) = self.player_commands(id);
        let usable = usable?;
        Some(self.dispatcher.player_tree(level, Some(&usable)))
    }

    /// Tree that completes a player line.
    pub(crate) fn suggestion_tree(&self, id: i32, level: u8) -> Arc<magnetite_command::Tree> {
        let (labels, usable) = self.player_commands(id);
        let usable = usable.filter(|_| self.bridge.is_some());
        self.dispatcher
            .player_tree_with(level, usable.as_ref(), &labels)
    }

    /// Fires the login event before the player spawns. False when a plugin denied it.
    pub(crate) fn plugin_login(&self, id: i32, link: &Link) -> bool {
        let Some(why) = self.login_refusal(id, link.connection) else {
            return true;
        };
        tracing::info!("{} may not join", link.profile.name);
        link.disconnect(why);
        false
    }

    /// Fires the login event. Some when the player may not join.
    pub(crate) fn login_refusal(&self, id: i32, connection: i32) -> Option<Component> {
        let asked = self.bridge.as_ref().filter(|b| b.has(EventKind::Login));
        let said = asked.map_or(Verdict::Unknown, |b| b.login(id));
        let before = self.host.refused.lock().remove(&connection);
        match (said, before) {
            (Verdict::Refused(json), _) => Some(Component::from_json_str(&json)),
            // Only an answer of a plugin lets a refused player in.
            (Verdict::Unknown, Some(r)) => Some(r.why),
            _ => None,
        }
    }

    /// A command line for Java. A mark leads a line that Rust plugins run.
    pub(crate) fn java_line<'a>(&self, line: &'a str) -> std::borrow::Cow<'a, str> {
        if self.native.runs(line) {
            format!("{NATIVE}{line}").into()
        } else {
            line.into()
        }
    }

    /// Runs a console line. Only one leading slash goes.
    pub(crate) fn console_line(&mut self, line: &str) {
        let line = console_text(line);
        if line.is_empty() {
            return;
        }
        let ran = self.bridge.is_some_and(|b| {
            let told = self.java_line(line);
            crate::world_access::plugin_code(self, || b.console_command(&told))
        });
        if !ran {
            self.run_command(None, line);
        }
    }

    /// Fires the async tab complete event first. Some when a plugin handled it.
    pub(crate) fn plugin_async_suggest(&self, id: i32, text: &str) -> Option<Found> {
        let b = self
            .bridge
            .as_ref()
            .filter(|b| b.has(EventKind::TabComplete))?;
        let begin = usize::from(text.starts_with('/'));
        let line = &text[begin..];
        let answer = b.tab_complete(id, line)?;
        if answer.first().is_none_or(|l| l == PASS) {
            return None;
        }
        Some(magnetite_command::complete::merge(
            text,
            plugin_answer(text, begin, &answer),
        ))
    }

    /// Keeps a chat line and its signature until Java answers for its ticket.
    pub(crate) fn hold_plugin_chat(
        &self,
        ticket: i32,
        id: i32,
        msg: &str,
        signed: Option<magnetite_net::chat::Verified>,
    ) {
        let mut held = self.host.chat_held.lock();
        let tick = self.tick;
        held.retain(|_, h| tick.saturating_sub(h.tick) < CHAT_HOLD_TICKS);
        held.insert(
            ticket,
            HeldChat {
                id,
                msg: msg.to_owned(),
                signed,
                tick,
            },
        );
    }

    /// Sends the chat lines Java finished.
    fn deliver_plugin_chat(&mut self) {
        let outs = std::mem::take(&mut *self.host.chat_out.lock());
        for out in outs {
            let Some(held) = self.host.chat_held.lock().remove(&out.ticket) else {
                continue;
            };
            if !out.deliver {
                continue;
            }
            let Some(sender) = self.views.get(&held.id).map(|v| v.link.clone()) else {
                continue;
            };
            let message = held
                .signed
                .unwrap_or_else(|| magnetite_net::chat::Verified::unsigned(&held.msg));
            let bound = Game::plugin_chat_type(out.raw, out.name);
            self.send_player_chat(&sender, &message, &bound, &out.recipients);
        }
    }

    /// Fires PlayerTeleportEvent. None when cancelled.
    pub(crate) fn teleport_event(
        &self,
        id: i32,
        cause: i32,
        dim: u8,
        pos: [f64; 3],
        rot: Option<[f32; 2]>,
    ) -> Option<(u8, [f64; 3], [f32; 2])> {
        let from = self
            .entity_location(id)
            .unwrap_or([pos[0], pos[1], pos[2], 0.0, 0.0]);
        let rot = rot.unwrap_or([from[3] as f32, from[4] as f32]);
        if !self.views.contains_key(&id) {
            return self.entity_teleport_event(id, dim, from, pos, rot);
        }
        if !crate::plugin_events::listening(magnetite_jvm::events::TELEPORT) {
            return Some((dim, pos, rot));
        }
        let to = [pos[0], pos[1], pos[2], f64::from(rot[0]), f64::from(rot[1])];
        let (d, p) = crate::plugin_events::teleport(id, cause, (self.dim_of(id), from), (dim, to))?;
        Some((d, [p[0], p[1], p[2]], [p[3] as f32, p[4] as f32]))
    }

    // The teleport event of a non player entity. A cross world move names both.
    pub(crate) fn entity_teleport_event(
        &self,
        id: i32,
        dim: u8,
        from: [f64; 5],
        pos: [f64; 3],
        rot: [f32; 2],
    ) -> Option<(u8, [f64; 3], [f32; 2])> {
        use magnetite_entity::entity_events::{Who, listening_teleport, teleport, teleport_across};
        if !listening_teleport() {
            return Some((dim, pos, rot));
        }
        let Some(kind) = self.entities.published(id).map(|s| s.read().kind) else {
            return Some((dim, pos, rot));
        };
        let who = Who {
            id,
            kind: magnetite_data::entities::by_id(kind).map_or("", |k| k.name),
            pos: [from[0], from[1], from[2]],
        };
        let to = [pos[0], pos[1], pos[2], f64::from(rot[0]), f64::from(rot[1])];
        let here = self.dim_of(id);
        let (dim, p) = if here == dim {
            (dim, teleport(who, from, to)?)
        } else {
            teleport_across(who, from, to, [here, dim])?
        };
        Some((dim, [p[0], p[1], p[2]], [p[3] as f32, p[4] as f32]))
    }

    /// Lets plugins bring their data packs before a reload.
    pub(crate) fn plugins_bring_packs(&self) {
        let loaded = &self.host.packs_loaded;
        if loaded.load(std::sync::atomic::Ordering::Relaxed) {
            crate::plugin_events::fire(magnetite_jvm::events::DATA_RELOAD, |w| {
                w.int(1);
            });
        }
    }

    /// Tells plugins about a data pack reload and resends trees.
    pub(crate) fn plugin_data_reload(&mut self) {
        if !self
            .host
            .packs_loaded
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        if crate::plugin_events::fire(magnetite_jvm::events::DATA_RELOAD, |w| {
            w.int(0);
        })
        .is_some()
        {
            let ids: Vec<i32> = self.views.keys().copied().collect();
            self.host.refresh.lock().extend(ids);
        }
    }

    /// Hands queued plugin messages to Java in the main window.
    pub(crate) fn route_payloads(&self) {
        let listening = self
            .bridge
            .as_ref()
            .is_some_and(|b| b.has(EventKind::PluginMessage));
        while let Some((id, channel, data)) = self.host.inbox.pop() {
            let lists = channel == "minecraft:register" || channel == "minecraft:unregister";
            if let Some(b) = &self.bridge
                && (listening || lists)
                && data.len() <= MAX_PAYLOAD
                && self.views.contains_key(&id)
            {
                crate::world_access::plugin_code(self, || b.plugin_message(id, &channel, &data));
            }
        }
    }

    /// Applies plugin writes with the world paused. The main window runs work calling Java.
    pub(crate) fn sync_plugins(&mut self, commit: bool) {
        // Native plugins write through the same host queues as the Java bridge.
        if self.bridge.is_none() && !self.native.is_active() {
            if !commit {
                self.refresh_permissions(None);
            }
            return;
        }
        self.land_changes();
        if commit {
            self.land_batches(crate::block_batches::BUDGET);
        }
        self.plugin_worlds();
        self.deliver_plugin_chat();
        self.send_gathered();
        if commit {
            self.publish_for_plugins();
            return;
        }
        self.resend_recipes();
        self.land_commands();
        self.refresh_permissions(None);
        if let Some(msg) = self.host.shutdown.lock().take() {
            let reason = Component::from_json_str(&msg);
            for v in self.views.values() {
                v.link.disconnect(reason.clone());
            }
            self.stopping = true;
        }
    }

    /// Lands the changes plugins queued.
    pub(crate) fn land_changes(&mut self) {
        self.apply_state_writes();
        self.apply_inventory_writes();
        self.apply_block_writes();
        self.apply_menu_ops();
        self.apply_host_ops();
        self.apply_entity_writes();
        self.apply_player_ops();
        self.apply_server_ops();
        self.deliver_signed();
        let world = std::mem::take(&mut *self.host.world_writes.lock());
        if !world.is_empty() {
            self.apply_world_writes(world);
        }
    }

    // Sends new command trees to one player or to all whose permissions changed.
    fn refresh_permissions(&mut self, only: Option<i32>) {
        let mut ids: Vec<i32> = {
            let mut list = self.host.refresh.lock();
            let all = std::mem::take(&mut *list);
            let (now, later) = all
                .into_iter()
                .partition(|&id| only.is_none_or(|o| o == id));
            *list = later;
            now
        };
        self.land_command_lists(only);
        // Permission changes ask once per player and tick.
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            if let Some(link) = self.views.get(&id).map(|v| v.link.clone()) {
                self.send_permissions(id, &link);
            }
        }
    }

    // Sends the command trees Java finished later.
    fn land_command_lists(&self, only: Option<i32>) {
        let lists: Vec<(i32, Vec<String>)> = self
            .host
            .command_lists
            .lock()
            .extract_if(.., |(id, _)| only.is_none_or(|o| o == *id))
            .collect();
        for (id, raw) in lists {
            if let Some(v) = self.views.get(&id) {
                let level = self.lists.lock().level(v.link.uuid());
                v.link.send_raw(self.listed_tree(id, level, raw));
            }
        }
    }

    /// Runs the vanilla command lines plugins dispatched.
    pub(crate) fn land_commands(&mut self) {
        let commands = std::mem::take(&mut *self.host.plugin_commands.lock());
        for (sender, line) in commands {
            match sender {
                Some(id) if !self.views.contains_key(&id) => {}
                Some(id) => {
                    self.refresh_permissions(Some(id));
                    let dim = self.dim_of(id);
                    self.with_dim(dim, |g| {
                        g.world.cmd.forceloaded = g.dims.cur.forced.clone();
                        g.run_command(Some(id), &line);
                    });
                }
                None => self.run_command(None, &line),
            }
        }
    }

    fn apply_state_writes(&mut self) {
        let writes = std::mem::take(&mut *self.host.state_writes.lock());
        for (id, f) in writes {
            let Some(hp) = self.host.player(id) else {
                continue;
            };
            let s = hp.record();
            match f {
                field::GAME_MODE => {
                    if let Some(mode) = GameMode::from_id(s[field::GAME_MODE] as u8) {
                        self.set_game_mode(id, mode);
                    }
                }
                field::HEALTH | field::FOOD | field::SATURATION => {
                    let mut gone = false;
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::survival::adopt_plugin_writes(e);
                        gone = crate::survival::state(e).is_some_and(|st| st.health <= 0.0);
                    }
                    if gone {
                        self.die(id);
                    }
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::survival::send_health(e);
                    }
                }
                field::LEVEL | field::EXP | field::TOTAL_EXP => {
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::survival::adopt_plugin_writes(e);
                    }
                    hp.link.send(&SetExperience {
                        progress: float(s[field::EXP]).clamp(0.0, 1.0),
                        level: s[field::LEVEL] as i32,
                        total: s[field::TOTAL_EXP] as i32,
                    })
                }
                field::EXHAUSTION => {
                    if let Some(e) = self.entities.get_mut(id) {
                        crate::survival::adopt_plugin_writes(e);
                    }
                }
                field::FLAGS | field::WALK_SPEED | field::FLY_SPEED => {
                    hp.link.send(&hp.abilities());
                    // The walk speed is also the base of the speed attribute.
                    if f == field::WALK_SPEED
                        && let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut())
                    {
                        let base = hp.abilities().walk_speed;
                        p.survival.attrs.set_base("movement_speed", f64::from(base));
                    }
                }
                field::HELD_SLOT => {
                    let slot = s[field::HELD_SLOT] as i32;
                    if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                        p.inventory.selected = slot as usize;
                    }
                    hp.link.send(&SetHeldSlot { slot });
                }
                _ => {}
            }
        }
    }

    fn apply_inventory_writes(&mut self) {
        let writes = std::mem::take(&mut *self.host.inventory_writes.lock());
        for (id, slot, stack) in writes {
            let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) else {
                continue;
            };
            put_slot(p, slot, stack);
        }
    }

    fn apply_menu_ops(&mut self) {
        let ops = std::mem::take(&mut *self.host.menu_ops.lock());
        for (id, op, data) in ops {
            if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
                p.menus.queue_plugin(op, data);
                if self.gathered.on {
                    self.gathered.players.push(id);
                }
            }
        }
    }

    /// Lands the blocks plugins changed in every world in order.
    pub(crate) fn apply_block_writes(&mut self) {
        let writes = std::mem::take(&mut *self.host.block_writes.lock());
        for run in writes.chunk_by(|a, b| a.dim == b.dim && a.flags.is_some() == b.flags.is_some())
        {
            let (dim, updates) = (run[0].dim, run[0].flags.is_some());
            self.with_dim(dim, |g| {
                let mut last = None;
                for w in run {
                    let c = crate::dimension::chunk_of(w.pos);
                    if last != Some(c) {
                        g.ensure_chunk(c);
                        last = Some(c);
                    }
                }
                if updates {
                    g.place_blocks(run);
                } else {
                    let list: Vec<_> = run.iter().map(|w| (w.pos, w.state)).collect();
                    g.apply_bulk_blocks(&list);
                }
            });
            // A newer pending write for the same block keeps its overlay entry.
            let mut overlay = self.host.block_overlay[dim].lock();
            for w in run {
                if overlay.get(&w.pos) == Some(&w.state) {
                    overlay.remove(&w.pos);
                }
            }
        }
    }

    // Sets blocks one by one with every neighbour update.
    fn place_blocks(&mut self, run: &[BlockWrite]) {
        self.with_level(|level| {
            for w in run {
                land_block(level, w);
            }
        });
    }

    fn apply_world_writes(&mut self, writes: Vec<(u8, usize, i64)>) {
        for (dim, f, v) in writes {
            // Bit one is the raining flag and bit two the thundering flag of the weather data.
            if f == 2 {
                self.plugin_weather(dim, v & 1 != 0, v & 2 != 0);
                continue;
            }
            if f == 3 {
                self.set_weather_time(dim, 1, v.clamp(0, i32::MAX as i64) as i32);
                continue;
            }
            if matches!(f, 1 | 12) {
                let own = magnetite_command::clock::default_of(crate::dimension::name(dim));
                if let Some(clock) = own {
                    self.change_clock(dim, clock, |c| match f {
                        1 => c.set(v),
                        _ => c.paused = v != 0,
                    });
                }
                continue;
            }
            if f == 4 {
                self.write_difficulty(v);
                continue;
            }
            let w = &mut self.world;
            match f {
                0 => w.game_time = v,
                5..=7 => {
                    w.spawn[f - 5] = v as i32;
                    w.changed |= changed::SPAWN;
                }
                _ => {}
            }
            if f == 0 {
                self.send_game_time();
            }
        }
        self.apply_world_changes();
        self.publish_world();
        self.publish_skies();
    }

    /// Publishes the clock and weather of the worlds beside the overworld.
    pub(crate) fn publish_skies(&self) {
        let dims = self.worlds.defs.keys().copied();
        let skies = dims.map(|d| (d, self.glance(d))).collect();
        self.host.ops.lock().skies = skies;
    }

    /// Publishes the world record of the overworld.
    pub(crate) fn publish_world(&self) {
        let w = &self.world;
        let main = crate::dimension::OVERWORLD;
        let [day_time, weather, rain_time, paused] = self.glance(main);
        let mut r = [0i64; magnetite_jvm::WORLD_INFO_LEN];
        r[0] = w.game_time;
        r[1] = day_time;
        r[2] = weather;
        r[3] = rain_time;
        r[4] = w.difficulty_of(crate::dimension::name(main)).0 as i64;
        r[5] = w.spawn[0] as i64;
        r[6] = w.spawn[1] as i64;
        r[7] = w.spawn[2] as i64;
        r[8] = w.seed;
        r[9] = 0f64.to_bits() as i64;
        r[10] = 0f64.to_bits() as i64;
        r[11] = 5.9999968e7f64.to_bits() as i64;
        r[12] = paused;
        r[13] = w.spawn_rot[0].to_bits() as i64;
        *self.host.world.lock() = r;
    }

    /// Keys of the loaded chunks of a world as plugins see them.
    pub(crate) fn loaded_keys(&self, dim: u8) -> Option<Vec<i64>> {
        let chunks = self.chunk_map_of(dim)?;
        Some(chunks.keys().map(|p| chunk_key(*p)).collect())
    }

    // Publishes the loaded chunks of every world for the other threads.
    fn publish_loaded(&self) {
        let mut mirror = self.host.loaded.write();
        let dims = self.loaded_dims();
        mirror.retain(|dim, _| dims.contains(dim));
        for dim in dims {
            let count = self.chunk_map_of(dim).map(|c| c.len());
            let stale = mirror.get(&dim).map(|keys| keys.len()) != count;
            if (stale || self.tick.is_multiple_of(20))
                && let Some(keys) = self.loaded_keys(dim)
            {
                mirror.insert(dim, Arc::new(keys));
            }
        }
    }

    /// Publishes world info.
    pub(crate) fn publish_for_plugins(&self) {
        self.publish_world();
        self.refresh_entity_mirrors();
        self.publish_ops();
        self.publish_loaded();
        *self.host.tick_times.lock() = self.tps.recent_ns();
    }
}

/// Puts a stack a plugin wrote into its slot and tells the client.
pub(crate) fn put_slot(p: &mut PlayerSim, slot: usize, stack: ItemStack) {
    if slot == crate::settle::CURSOR {
        crate::containers::set_carried(p, stack);
        return;
    }
    let Some(old) = p.inventory.slots.get_mut(slot) else {
        if let Some(worn) = slot
            .checked_sub(41)
            .and_then(|i| p.menus.worn_extra.get_mut(i))
        {
            *worn = stack;
        }
        return;
    };
    old.clone_from(&stack);
    p.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: stack,
    });
}

// Puts one block a plugin changed into a level.
fn land_block(level: &mut dyn magnetite_block::Level, w: &BlockWrite) {
    if let Some(how) = &w.breaking {
        magnetite_block::break_naturally(level, w.pos, how);
    } else {
        let flags = w.flags.unwrap_or(magnetite_block::flags::ALL);
        magnetite_block::set_block(level, w.pos, w.state, flags);
    }
}

/// Lands the states plugins gave one block while an event about it ran.
pub(crate) fn adopt_writes(
    host: &GameHost,
    dim: u8,
    level: &mut dyn magnetite_block::Level,
    pos: [i32; 3],
) {
    for w in host.written_blocks(dim, pos) {
        land_block(level, &w);
    }
}

/// Lands what plugins made of a block a player works on and of its data. False when it is gone.
pub(crate) fn adopt_block(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) -> bool {
    let shared = ctx.shared;
    let mut level = crate::interact::level_of(ctx);
    adopt_writes(shared.host, shared.world.dim, &mut level, pos);
    for p in shared.host.written_tiles(shared.world.dim, pos) {
        crate::host_tiles::land_in(&mut level, p);
    }
    !magnetite_block::state::is_air(magnetite_block::Level::block(&level, pos))
}

/// Takes what plugins wrote for a player while an event ran.
pub(crate) fn adopt(ctx: &mut PlayerCtx<'_, '_, '_>) {
    adopt_player(ctx.shared.host, ctx.player);
}

/// Takes what plugins wrote for a player while an event about an entity ran.
pub(crate) fn adopt_hit(e: &mut GameEntity) {
    match crate::fresh::host() {
        Some(host) => adopt_player(host, e),
        None if e.is_player() => crate::survival::adopt_plugin_writes(e),
        None => {}
    }
}

/// Takes what plugins wrote for a player entity while an event ran.
pub(crate) fn adopt_player(host: &GameHost, e: &mut GameEntity) {
    if !e.is_player() {
        return;
    }
    crate::survival::adopt_plugin_writes(e);
    let written = host.written_slots(e.id);
    if let Some(p) = e.player_mut() {
        for (slot, stack) in written {
            put_slot(p, slot, stack);
        }
    }
}

/// Options of a particle a plugin wrote.
pub(crate) fn particle_options(
    r: &mut magnetite_jvm::wire::WireReader<'_>,
) -> Option<magnetite_protocol::types::ParticleOptions> {
    use magnetite_protocol::types::{BlockPos, ItemStackTemplate, ParticleOptions, PositionSource};
    Some(match r.int()? {
        0 => ParticleOptions::None,
        1 => ParticleOptions::BlockState(r.int()?),
        2 => ParticleOptions::Dust {
            color: r.int()?,
            scale: r.float()?,
        },
        3 => ParticleOptions::DustTransition {
            from: r.int()?,
            to: r.int()?,
            scale: r.float()?,
        },
        4 => ParticleOptions::Color(r.int()?),
        5 => {
            let stack = parse_item(r.bytes()?);
            if stack.is_empty() {
                return None;
            }
            ParticleOptions::Item(ItemStackTemplate {
                item: stack.item,
                count: stack.count,
                components: stack.components,
            })
        }
        6 => ParticleOptions::SculkCharge(r.float()?),
        7 => ParticleOptions::Shriek(r.int()?),
        8 => ParticleOptions::Power(r.float()?),
        9 => ParticleOptions::Spell {
            color: r.int()?,
            power: r.float()?,
        },
        10 => ParticleOptions::Trail {
            x: r.double()?,
            y: r.double()?,
            z: r.double()?,
            color: r.int()?,
            duration: r.int()?,
        },
        11 => {
            let arrival_ticks = r.int()?;
            let source = match r.int()? {
                0 => PositionSource::Block(BlockPos {
                    x: r.int()?,
                    y: r.int()?,
                    z: r.int()?,
                }),
                _ => PositionSource::Entity {
                    id: r.int()?,
                    y_offset: r.float()?,
                },
            };
            ParticleOptions::Vibration {
                source,
                arrival_ticks,
            }
        }
        _ => return None,
    })
}
