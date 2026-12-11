use anyhow::{Result, bail};
use magnetite_data::packets::{configuration, login, play};
use magnetite_data::version::PROTOCOL_VERSION;
use magnetite_net::{Reader, Writer, split};
use magnetite_protocol::packets::config::{
    ClientInformation, FinishConfigurationIn, SelectKnownPacksIn,
};
use magnetite_protocol::packets::handshake::Intention;
use magnetite_protocol::packets::login::{LoginAcknowledged, LoginCompression, LoginHello};
use magnetite_protocol::packets::play::{
    AcceptTeleportation, AddEntity, Chat, DamageEvent, EntityEvent, EntityPositionSync, Login,
    MoveEntityPos, MoveEntityPosRot, MoveEntityRot, MovePlayer, PlayerPosition, RemoveEntities,
    RotateHead, SetEntityData, SetEntityMotion, SetPlayerInventory, SystemChat, TakeItemEntity,
};
use magnetite_protocol::packets::play::{
    BlockUpdate, CommandSuggestions, Commands, GameEvent, SetActionBarText, SetSubtitleText,
    SetTime, SetTitleText,
};
use magnetite_protocol::types::command::CommandNodeKind;
use magnetite_protocol::types::{DataValue, ItemStack, KnownPack, MetaValue};
use magnetite_protocol::{Decode, Encode, decode_exact, write_varint};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use uuid::Uuid;

pub mod advancements;
pub mod containers;
pub mod edge;
pub mod interact;
pub mod mobs;
pub mod observed;
pub mod signed;
pub mod survival;
pub mod ticking;
pub mod vanilla;
pub mod waypoints;

/// A headless client.
pub struct Bot {
    /// Player name.
    pub name: String,
    r: Reader,
    w: Writer,
    /// Own entity id.
    pub entity_id: i32,
    /// Own position.
    pub pos: [f64; 3],
    /// Other entities by id with their last known position.
    pub others: HashMap<i32, [f64; 3]>,
    /// Loaded chunks.
    pub chunks: HashSet<(i32, i32)>,
    /// Chat lines received.
    pub chat: Vec<String>,
    /// Player chat packets received.
    pub player_chats: Vec<magnetite_protocol::packets::play::PlayerChat>,
    /// Equipment slots seen per entity, by slot ordinal.
    pub equipment: HashMap<i32, Vec<(u8, ItemStack)>>,
    /// Entity type registry id per tracked entity.
    pub kinds: HashMap<i32, i32>,
    /// Latest synched data values per entity.
    pub meta: HashMap<i32, Vec<DataValue>>,
    /// Movement packets received per entity.
    pub moves: HashMap<i32, u32>,
    /// Entities removed, in order.
    pub removed: Vec<i32>,
    /// Entities that took damage, in order.
    pub damaged: Vec<i32>,
    /// Entity events as entity and event id.
    pub events: Vec<(i32, i8)>,
    /// Item pickups seen.
    pub taken: Vec<TakeItemEntity>,
    /// Own inventory slots set by the server.
    pub inventory: HashMap<i32, ItemStack>,
    /// Own yaw.
    pub yaw: f32,
    /// Own pitch.
    pub pitch: f32,
    /// Top level command names from the last command tree.
    pub commands: Vec<String>,
    /// The last command tree packet.
    pub command_tree: Option<Commands>,
    /// Last tab completion answer.
    pub suggestions: Vec<String>,
    /// Own game mode from game events.
    pub game_mode: Option<u8>,
    /// Overworld clock ticks from the last time packet.
    pub day_time: Option<i64>,
    /// Titles, subtitles and action bars received, prefixed by their kind.
    pub titles: Vec<String>,
    /// Block states from block updates by position.
    pub blocks: HashMap<[i32; 3], i32>,
    /// Health, effects, experience and death facts.
    pub survival: survival::SurvivalSeen,
    /// Scoreboard, border, boss bar and tick facts.
    pub vanilla: vanilla::VanillaSeen,
    /// Maps, statistics and camera facts.
    pub observed: observed::Observed,
    /// Advancement updates and recipe book additions.
    pub advancements: advancements::AdvSeen,
    /// Locator bar waypoint packets.
    pub waypoints: waypoints::WaypointSeen,
    /// Open windows, slots and the cursor.
    pub containers: containers::ContainerSeen,
    /// Dimension id from the login and respawn packets.
    pub dimension: String,
    /// Game events seen as event id and value.
    pub game_events: Vec<(u8, f32)>,
    /// Cookies the server stored, answered back when it asks like the vanilla client.
    pub cookies: HashMap<String, Vec<u8>>,
    /// Times echoed by pong responses to play pings.
    pub pongs: Vec<i64>,
    spawned: bool,
}

fn raw(id: i32, body: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    write_varint(&mut v, id);
    body(&mut v);
    v
}

impl Bot {
    /// Joins an offline mode server and waits until spawned.
    pub async fn connect(addr: SocketAddr, name: &str) -> Result<Self> {
        let (mut r, mut w) = split(TcpStream::connect(addr).await?);
        w.push(&Intention {
            protocol: PROTOCOL_VERSION,
            host: addr.ip().to_string(),
            port: addr.port(),
            intent: 2,
        });
        w.send(&LoginHello {
            name: name.into(),
            uuid: Uuid::nil(),
        })
        .await?;
        loop {
            let (id, body) = r.next().await?;
            match id {
                login::clientbound::LOGIN_COMPRESSION => {
                    let c: LoginCompression = decode_exact(&body)?;
                    r.set_threshold(Some(c.threshold as usize));
                    w.set_threshold(Some(c.threshold as usize));
                }
                login::clientbound::LOGIN_FINISHED => {
                    w.send(&LoginAcknowledged).await?;
                    break;
                }
                login::clientbound::HELLO => bail!("server is in online mode"),
                login::clientbound::LOGIN_DISCONNECT => bail!("login rejected"),
                _ => {}
            }
        }
        w.send(&ClientInformation {
            language: "en_us".into(),
            view_distance: 8,
            chat_visibility: 0,
            chat_colors: true,
            skin_parts: 0x7f,
            main_hand: 1,
            text_filtering: false,
            allows_listing: true,
            particle_status: 2,
        })
        .await?;
        loop {
            let (id, body) = r.next().await?;
            match id {
                configuration::clientbound::SELECT_KNOWN_PACKS => {
                    let packs: Vec<KnownPack> = Vec::decode(&mut body.as_slice())?;
                    w.send(&SelectKnownPacksIn { packs }).await?;
                }
                configuration::clientbound::CODE_OF_CONDUCT => {
                    w.push_raw(&raw(
                        configuration::serverbound::ACCEPT_CODE_OF_CONDUCT,
                        |_| {},
                    ));
                    w.flush().await?;
                }
                configuration::clientbound::KEEP_ALIVE => {
                    w.push_raw(&raw(configuration::serverbound::KEEP_ALIVE, |v| {
                        v.extend_from_slice(&body)
                    }));
                    w.flush().await?;
                }
                configuration::clientbound::FINISH_CONFIGURATION => {
                    w.send(&FinishConfigurationIn).await?;
                    break;
                }
                configuration::clientbound::DISCONNECT => bail!("kicked during configuration"),
                _ => {}
            }
        }
        let mut bot = Self {
            name: name.into(),
            r,
            w,
            entity_id: 0,
            pos: [0.0; 3],
            others: HashMap::new(),
            chunks: HashSet::new(),
            chat: Vec::new(),
            player_chats: Vec::new(),
            equipment: HashMap::new(),
            kinds: HashMap::new(),
            meta: HashMap::new(),
            moves: HashMap::new(),
            removed: Vec::new(),
            damaged: Vec::new(),
            events: Vec::new(),
            taken: Vec::new(),
            inventory: HashMap::new(),
            yaw: 0.0,
            pitch: 0.0,
            commands: Vec::new(),
            command_tree: None,
            suggestions: Vec::new(),
            game_mode: None,
            day_time: None,
            titles: Vec::new(),
            blocks: HashMap::new(),
            survival: Default::default(),
            vanilla: Default::default(),
            observed: Default::default(),
            advancements: Default::default(),
            waypoints: Default::default(),
            containers: Default::default(),
            dimension: String::new(),
            game_events: Vec::new(),
            cookies: HashMap::new(),
            pongs: Vec::new(),
            spawned: false,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !bot.spawned {
            if Instant::now() > deadline {
                bail!("{name} did not spawn");
            }
            let (id, body) = bot.r.next().await?;
            bot.handle(id, &body)?;
        }
        bot.w
            .push_raw(&raw(play::serverbound::PLAYER_LOADED, |_| {}));
        bot.w.flush().await?;
        Ok(bot)
    }

    fn handle(&mut self, id: i32, body: &[u8]) -> Result<()> {
        let b = &mut &body[..];
        match id {
            play::clientbound::PONG_RESPONSE => self.pongs.push(i64::decode(b)?),
            play::clientbound::LOGIN => {
                let l = Login::decode(b)?;
                self.entity_id = l.entity_id;
                self.dimension = l.spawn.dimension;
            }
            play::clientbound::RESPAWN => {
                let r = magnetite_protocol::packets::play::Respawn::decode(b)?;
                self.survival.respawns += 1;
                self.dimension = r.spawn.dimension;
                self.chunks.clear();
                self.blocks.clear();
                self.others.clear();
            }
            play::clientbound::PLAYER_POSITION => {
                let p = PlayerPosition::decode(b)?;
                self.pos = [p.pos.x, p.pos.y, p.pos.z];
                self.w.push(&AcceptTeleportation {
                    id: p.teleport_id,
                    x: p.pos.x,
                    y: p.pos.y,
                    z: p.pos.z,
                    yaw: p.pos.yaw,
                    pitch: p.pos.pitch,
                });
                self.spawned = self.entity_id != 0;
            }
            play::clientbound::KEEP_ALIVE => {
                let ka = i64::decode(b)?;
                self.w
                    .push_raw(&raw(play::serverbound::KEEP_ALIVE, |v| ka.encode(v)));
            }
            play::clientbound::ADD_ENTITY => {
                let e = AddEntity::decode(b)?;
                self.others.insert(e.id, [e.x, e.y, e.z]);
                self.kinds.insert(e.id, e.kind);
            }
            play::clientbound::MOVE_ENTITY_POS => {
                let m = MoveEntityPos::decode(b)?;
                self.apply_delta(m.id, m.delta);
                self.moved(m.id);
            }
            play::clientbound::MOVE_ENTITY_POS_ROT => {
                let m = MoveEntityPosRot::decode(b)?;
                self.apply_delta(m.id, m.delta);
                self.moved(m.id);
            }
            play::clientbound::MOVE_ENTITY_ROT => self.moved(MoveEntityRot::decode(b)?.id),
            play::clientbound::ROTATE_HEAD => self.moved(RotateHead::decode(b)?.id),
            play::clientbound::SET_ENTITY_MOTION => self.moved(SetEntityMotion::decode(b)?.id),
            play::clientbound::ENTITY_POSITION_SYNC => {
                let s = EntityPositionSync::decode(b)?;
                self.others.insert(s.id, [s.x, s.y, s.z]);
                self.moved(s.id);
            }
            play::clientbound::REMOVE_ENTITIES => {
                for id in RemoveEntities::decode(b)?.ids {
                    self.others.remove(&id.0);
                    self.removed.push(id.0);
                }
            }
            play::clientbound::SET_EQUIPMENT => {
                let d = magnetite_protocol::packets::play::SetEquipment::decode(b)?;
                let list = self.equipment.entry(d.entity_id).or_default();
                for (slot, stack) in d.slots {
                    list.retain(|(s, _)| *s != slot);
                    list.push((slot, stack));
                }
            }
            play::clientbound::SET_ENTITY_DATA => {
                let d = SetEntityData::decode(b)?;
                let values = self.meta.entry(d.id).or_default();
                for v in d.values {
                    values.retain(|o| o.index != v.index);
                    values.push(v);
                }
            }
            play::clientbound::DAMAGE_EVENT => self.damaged.push(DamageEvent::decode(b)?.entity_id),
            play::clientbound::ENTITY_EVENT => {
                let e = EntityEvent::decode(b)?;
                self.events.push((e.entity_id, e.event));
            }
            play::clientbound::TAKE_ITEM_ENTITY => self.taken.push(TakeItemEntity::decode(b)?),
            play::clientbound::SET_PLAYER_INVENTORY => {
                let s = SetPlayerInventory::decode(b)?;
                self.inventory.insert(s.slot, s.item);
            }
            play::clientbound::LEVEL_CHUNK_WITH_LIGHT => {
                self.chunks.insert((i32::decode(b)?, i32::decode(b)?));
            }
            play::clientbound::FORGET_LEVEL_CHUNK => {
                let v = i64::decode(b)?;
                self.chunks.remove(&(v as i32, (v >> 32) as i32));
            }
            play::clientbound::CHUNK_BATCH_FINISHED => {
                self.w
                    .push_raw(&raw(play::serverbound::CHUNK_BATCH_RECEIVED, |v| {
                        25.0f32.encode(v)
                    }));
            }
            play::clientbound::SYSTEM_CHAT => self.chat.push(magnetite_command::lang::render(
                &SystemChat::decode(b)?.message,
            )),
            play::clientbound::PLAYER_CHAT => {
                let p = magnetite_protocol::packets::play::PlayerChat::decode(b)?;
                let name = magnetite_command::lang::render(&p.chat_type.name);
                // Like the client, unsigned content replaces the text and an inline type is raw.
                let content = p
                    .unsigned_content
                    .as_ref()
                    .map_or_else(|| p.body.content.clone(), magnetite_command::lang::render);
                let raw = matches!(
                    p.chat_type.chat_type,
                    magnetite_protocol::types::Holder::Direct(_)
                );
                self.chat.push(if raw {
                    content
                } else {
                    format!("<{name}> {content}")
                });
                self.player_chats.push(p);
            }
            play::clientbound::DISCONNECT => bail!("{} was kicked", self.name),
            play::clientbound::STORE_COOKIE => {
                let c = magnetite_protocol::packets::play::StoreCookiePlay::decode(b)?;
                self.cookies.insert(c.key, c.payload.0);
            }
            play::clientbound::COOKIE_REQUEST => {
                let c = magnetite_protocol::packets::play::CookieRequestPlay::decode(b)?;
                let payload = self
                    .cookies
                    .get(&c.key)
                    .cloned()
                    .map(magnetite_protocol::types::ByteArray);
                let answer = magnetite_protocol::packets::play::CookieResponsePlay {
                    key: c.key,
                    payload,
                };
                self.w
                    .push_raw(&raw(play::serverbound::COOKIE_RESPONSE, |v| {
                        answer.encode(v)
                    }));
            }
            play::clientbound::COMMANDS => {
                let tree = Commands::decode(b)?;
                let root = &tree.nodes[tree.root as usize];
                self.commands = root
                    .children
                    .iter()
                    .filter_map(|&c| match &tree.nodes[c as usize].kind {
                        CommandNodeKind::Literal(l) => Some(l.clone()),
                        _ => None,
                    })
                    .collect();
                self.command_tree = Some(tree);
            }
            play::clientbound::COMMAND_SUGGESTIONS => {
                let s = CommandSuggestions::decode(b)?;
                self.suggestions = s.suggestions.into_iter().map(|e| e.text).collect();
            }
            play::clientbound::GAME_EVENT => {
                let e = GameEvent::decode(b)?;
                self.game_events.push((e.event, e.param));
                if e.event == 3 {
                    self.game_mode = Some(e.param as u8);
                }
            }
            play::clientbound::SET_TITLE_TEXT => {
                let t = SetTitleText::decode(b)?;
                self.titles.push(format!(
                    "title {}",
                    magnetite_command::lang::render(&t.text)
                ));
            }
            play::clientbound::SET_SUBTITLE_TEXT => {
                let t = SetSubtitleText::decode(b)?;
                self.titles.push(format!(
                    "subtitle {}",
                    magnetite_command::lang::render(&t.text)
                ));
            }
            play::clientbound::SET_ACTION_BAR_TEXT => {
                let t = SetActionBarText::decode(b)?;
                self.titles.push(format!(
                    "actionbar {}",
                    magnetite_command::lang::render(&t.text)
                ));
            }
            play::clientbound::BLOCK_UPDATE => {
                let u = BlockUpdate::decode(b)?;
                self.blocks.insert([u.pos.x, u.pos.y, u.pos.z], u.state);
            }
            play::clientbound::SECTION_BLOCKS_UPDATE => {
                let u = magnetite_protocol::packets::play::SectionBlocksUpdate::decode(b)?;
                let (sx, sy, sz) = (
                    u.section >> 42,
                    (u.section << 44) >> 44,
                    (u.section << 22) >> 42,
                );
                for c in u.changes {
                    let l = c.local as i32;
                    self.blocks.insert(
                        [
                            sx as i32 * 16 + (l >> 8),
                            sy as i32 * 16 + (l & 15),
                            sz as i32 * 16 + ((l >> 4) & 15),
                        ],
                        c.state,
                    );
                }
            }
            play::clientbound::SET_TIME => {
                let t = SetTime::decode(b)?;
                self.day_time = t.clocks.first().map(|c| c.total_ticks);
            }
            _ => {
                self.survival.record(id, body);
                self.vanilla.record(id, body);
                self.observed.record(id, body);
                self.containers.record(id, body);
                self.advancements.record(id, body);
                self.waypoints.record(id, body);
            }
        }
        Ok(())
    }

    fn apply_delta(&mut self, id: i32, d: magnetite_protocol::packets::play::Delta) {
        if let Some(p) = self.others.get_mut(&id) {
            // Same quantization as the server so positions do not drift, with Java rounding.
            let q = |v: f64, dv: i16| ((v * 4096.0 + 0.5).floor() + dv as f64) / 4096.0;
            *p = [q(p[0], d.dx), q(p[1], d.dy), q(p[2], d.dz)];
        }
    }

    fn moved(&mut self, id: i32) {
        *self.moves.entry(id).or_default() += 1;
    }

    /// Lowest tracked entity id of a type given by its namespaced id.
    pub fn entity_of_type(&self, name: &str) -> Option<i32> {
        let kind = magnetite_data::registries::ENTITY_TYPE.id(name)? as i32;
        self.kinds
            .iter()
            .filter(|&(id, &k)| k == kind && self.others.contains_key(id))
            .map(|(&id, _)| id)
            .min()
    }

    /// Item stack shown by an item entity.
    pub fn item_of(&self, id: i32) -> Option<&ItemStack> {
        self.meta.get(&id)?.iter().find_map(|v| match &v.value {
            MetaValue::ItemStack(s) if v.index == 8 => Some(s),
            _ => None,
        })
    }

    /// Faces a point from the eyes and tells the server.
    pub fn look_at(&mut self, target: [f64; 3]) {
        let eye = [self.pos[0], self.pos[1] + 1.62, self.pos[2]];
        let (dx, dy, dz) = (target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]);
        let flat = (dx * dx + dz * dz).sqrt();
        self.yaw = (dz.atan2(dx).to_degrees() - 90.0) as f32;
        self.pitch = (-(dy.atan2(flat).to_degrees())) as f32;
        let m = MovePlayer {
            pos: None,
            rot: Some([self.yaw, self.pitch]),
            on_ground: true,
            horizontal_collision: false,
        };
        self.w.push_raw(&m.to_bytes());
    }

    /// Swings the arm, which is how a left click reaches the server.
    pub async fn swing(&mut self) -> Result<()> {
        self.w.push_raw(&raw(play::serverbound::PUNCH, |_| {}));
        self.w.flush().await?;
        Ok(())
    }

    /// Looks at the middle of a tracked entity and attacks it like a vanilla client.
    pub async fn attack(&mut self, id: i32, height: f64) -> Result<()> {
        let Some(p) = self.others.get(&id).copied() else {
            bail!("entity {id} is not tracked");
        };
        self.look_at([p[0], p[1] + height / 2.0, p[2]]);
        self.w
            .push_raw(&raw(play::serverbound::ATTACK, |b| write_varint(b, id)));
        self.swing().await
    }

    /// Walks toward a point until within a distance on the ground plane.
    pub async fn walk_near(&mut self, target: [f64; 3], within: f64, step: f64) -> Result<()> {
        let dx = target[0] - self.pos[0];
        let dz = target[2] - self.pos[2];
        let d = (dx * dx + dz * dz).sqrt();
        if d <= within {
            return Ok(());
        }
        let k = (d - within) / d;
        let goal = [self.pos[0] + dx * k, self.pos[1], self.pos[2] + dz * k];
        self.walk_to(goal, step).await
    }

    /// Handles packets for a while.
    pub async fn poll_for(&mut self, d: Duration) -> Result<()> {
        let end = tokio::time::Instant::now() + d;
        loop {
            match tokio::time::timeout_at(end, self.r.next()).await {
                Ok(p) => {
                    let (id, body) = p?;
                    self.handle(id, &body)?;
                    self.w.flush().await?;
                }
                Err(_) => {
                    self.w.flush().await?;
                    return Ok(());
                }
            }
        }
    }

    /// Walks in a straight line, one step per tick.
    pub async fn walk_to(&mut self, target: [f64; 3], step: f64) -> Result<()> {
        for _ in 0..10_000 {
            let d: Vec<f64> = (0..3).map(|i| target[i] - self.pos[i]).collect();
            let len = d.iter().map(|v| v * v).sum::<f64>().sqrt();
            if len < 1e-6 {
                return Ok(());
            }
            let k = (step / len).min(1.0);
            let next = [
                self.pos[0] + d[0] * k,
                self.pos[1] + d[1] * k,
                self.pos[2] + d[2] * k,
            ];
            self.pos = next;
            let m = MovePlayer {
                pos: Some(next),
                rot: Some([0.0, 0.0]),
                on_ground: true,
                horizontal_collision: false,
            };
            self.w.push_raw(&m.to_bytes());
            self.poll_for(Duration::from_millis(50)).await?;
        }
        bail!("{} could not reach target", self.name)
    }

    /// Walks toward a target for a number of ticks, even if the server holds the bot back.
    pub async fn walk_for(&mut self, target: [f64; 3], step: f64, ticks: usize) -> Result<()> {
        for _ in 0..ticks {
            let d: Vec<f64> = (0..3).map(|i| target[i] - self.pos[i]).collect();
            let len = d.iter().map(|v| v * v).sum::<f64>().sqrt();
            if len > 1e-6 {
                let k = (step / len).min(1.0);
                let next = [
                    self.pos[0] + d[0] * k,
                    self.pos[1] + d[1] * k,
                    self.pos[2] + d[2] * k,
                ];
                self.pos = next;
                let m = MovePlayer {
                    pos: Some(next),
                    rot: Some([0.0, 0.0]),
                    on_ground: true,
                    horizontal_collision: false,
                };
                self.w.push_raw(&m.to_bytes());
            }
            self.poll_for(Duration::from_millis(50)).await?;
        }
        Ok(())
    }

    /// Runs a command without the slash.
    pub async fn command(&mut self, cmd: &str) -> Result<()> {
        self.w
            .push_raw(&raw(play::serverbound::CHAT_COMMAND, |v| cmd.encode(v)));
        self.w.flush().await?;
        Ok(())
    }

    /// Asks the server to complete a command line.
    pub async fn suggest(&mut self, line: &str) -> Result<()> {
        self.w
            .push_raw(&raw(play::serverbound::COMMAND_SUGGESTION, |v| {
                write_varint(v, 1);
                line.encode(v);
            }));
        self.w.flush().await?;
        Ok(())
    }

    /// Sends a packet given as id and body bytes.
    pub async fn send_raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.w.push_raw(bytes);
        self.w.flush().await?;
        Ok(())
    }

    /// Sends any typed packet.
    pub async fn send_packet<P: magnetite_protocol::Packet>(&mut self, p: &P) -> Result<()> {
        self.w.send(p).await?;
        Ok(())
    }

    /// Sends a chat message.
    pub async fn say(&mut self, msg: &str) -> Result<()> {
        let c = Chat {
            message: msg.into(),
            timestamp: 0,
        };
        self.w.push_raw(&c.to_bytes());
        self.w.flush().await?;
        Ok(())
    }
}

/// Fresh folder for a test server, so list files never land in the source tree.
pub fn temp_server_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("magnetite-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}
