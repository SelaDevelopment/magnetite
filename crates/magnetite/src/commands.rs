use crate::Config;
use crate::game::{Game, GameEntity};
use crate::host::right;
use magnetite_command::advancement::{Advancement, Registry, names, set_registry};
use magnetite_command::dispatch::CommandError;
use magnetite_command::fetchprofile::ProfileAsk;
use magnetite_command::lang::{render, tr};
use magnetite_command::selector::{Brief, Facts};
use magnetite_command::server::{Scene, SlotHolder, TitleKind, changed};
use magnetite_command::{
    Difficulty, GameMode, ModeChange, Server, Source, Target, TpsReport, WorldState,
};
use magnetite_data::entities as entity_types;
use magnetite_entity::Vec3;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_nbt::Tag;
use magnetite_net::Link;
use magnetite_protocol::packets::play::{
    ClearTitles, CommandSuggestions, EntityEvent, EntityVec3, GameEvent, PlayerInfoEntry,
    PlayerInfoUpdate, SetActionBarText, SetSubtitleText, SetTitleText, SetTitlesAnimation,
    SuggestionEntry, SystemChat, TeleportEntity, TransferPlay, info_action, relative,
};
use magnetite_protocol::types::PosMoveRot;
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

/// Tick timing history for the tps command.
pub(crate) struct TpsTracker {
    starts: VecDeque<Instant>,
    mspt: VecDeque<f64>,
    pub(crate) started: Instant,
}

impl TpsTracker {
    pub(crate) fn new() -> Self {
        Self {
            starts: VecDeque::with_capacity(6001),
            mspt: VecDeque::with_capacity(101),
            started: Instant::now(),
        }
    }

    /// Records one finished tick.
    pub(crate) fn record(&mut self, start: Instant, ms: f64) {
        self.starts.push_back(start);
        if self.starts.len() > 6000 {
            self.starts.pop_front();
        }
        self.mspt.push_back(ms);
        if self.mspt.len() > 100 {
            self.mspt.pop_front();
        }
    }

    /// Ticks per second over a window in seconds.
    pub(crate) fn tps(&self, window: f64) -> f64 {
        let Some(&last) = self.starts.back() else {
            return 20.0;
        };
        let first = self
            .starts
            .iter()
            .position(|t| last.duration_since(*t).as_secs_f64() <= window)
            .unwrap_or(0);
        let count = self.starts.len() - first;
        if count < 2 {
            return 20.0;
        }
        let span = last.duration_since(self.starts[first]).as_secs_f64();
        ((count - 1) as f64 / span.max(1e-9)).min(20.0)
    }

    /// Average, lowest and highest tick time.
    pub(crate) fn mspt(&self) -> [f64; 3] {
        if self.mspt.is_empty() {
            return [0.0; 3];
        }
        let sum: f64 = self.mspt.iter().sum();
        let min = self.mspt.iter().copied().fold(f64::MAX, f64::min);
        let max = self.mspt.iter().copied().fold(0.0, f64::max);
        [sum / self.mspt.len() as f64, min, max]
    }

    /// Recent tick durations in nanoseconds.
    pub(crate) fn recent_ns(&self) -> Vec<i64> {
        self.mspt
            .iter()
            .rev()
            .map(|ms| (ms * 1.0e6) as i64)
            .collect()
    }

    /// Median, 95th and 99th percentile tick time.
    pub(crate) fn percentiles(&self) -> [f64; 3] {
        let mut v: Vec<f64> = self.mspt.iter().copied().collect();
        if v.is_empty() {
            return [0.0; 3];
        }
        v.sort_by(f64::total_cmp);
        let at = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        [at(0.5), at(0.95), at(0.99)]
    }
}

/// World settings from server.properties at startup.
pub(crate) fn initial_world(config: &Config, spawn: [f64; 3]) -> WorldState {
    let seed = match config.level_seed.trim() {
        "" => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as i64),
        s => s
            .parse::<i64>()
            .unwrap_or_else(|_| java_string_hash(s) as i64),
    };
    WorldState {
        seed,
        difficulty: Difficulty::parse(&config.difficulty).unwrap_or(Difficulty::Easy),
        default_game_mode: GameMode::parse(&config.game_mode).unwrap_or(GameMode::Survival),
        spawn: [
            spawn[0].floor() as i32,
            spawn[1] as i32,
            spawn[2].floor() as i32,
        ],
        ..WorldState::default()
    }
}

// Java String hashCode.
fn java_string_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// The suggestions plugins let a client see. None when they want none sent.
fn suggested(id: i32, typed: &str, mut packet: CommandSuggestions) -> Option<CommandSuggestions> {
    let asked = hooks::fire(ids::SUGGESTIONS, |p| {
        p.int(id).str(typed).int(packet.start).int(packet.length);
        p.int(packet.suggestions.len() as i32);
        for s in &packet.suggestions {
            let tip = s.tooltip.as_ref().map(|t| t.to_json().to_string());
            p.str(&s.text).str(tip.as_deref().unwrap_or_default());
        }
    });
    let Some(mut a) = asked else {
        return Some(packet);
    };
    if a.cancelled() {
        return None;
    }
    if a.has(2) {
        packet.start = a.int()?;
        packet.length = a.int()?;
        let n = a.int()?;
        packet.suggestions.clear();
        for _ in 0..n {
            let (text, tip) = (a.str()?, a.str()?);
            let tooltip = (!tip.is_empty()).then(|| Component::from_json_str(&tip));
            packet.suggestions.push(SuggestionEntry { text, tooltip });
        }
    }
    Some(packet)
}

impl Game {
    /// Builds the command source for a player.
    pub(crate) fn source_for(&self, id: i32) -> Option<Source> {
        let v = self.views.get(&id)?;
        let s = self.entities.published(id)?.read();
        Some(Source {
            player: Some(id),
            name: v.link.profile.name.clone(),
            uuid: Some(v.link.uuid()),
            level: self.lists.lock().level(v.link.uuid()),
            selectors: self.has_right(id, right::SELECTORS, false),
            pos: [s.x, s.y, s.z],
            rot: [s.yaw, s.pitch],
        })
    }

    /// True when plugins gave a player a right. The fallback holds until they told any.
    pub(crate) fn has_right(&self, player: i32, right: u32, otherwise: bool) -> bool {
        let p = self.host.player(player);
        p.map_or(otherwise, |p| p.may(right, otherwise))
    }

    /// Runs a command line for a player or the console.
    pub(crate) fn run_command(&mut self, player: Option<i32>, line: &str) {
        if self.native_line(player, line) {
            return;
        }
        // A line whose player names need the profile service runs once it answered.
        if self.defer_for_profiles(player, line) {
            return;
        }
        let source = match player {
            Some(id) => match self.source_for(id) {
                Some(s) => s,
                None => return,
            },
            None => self.console_source(),
        };
        let dispatcher = self.dispatcher.clone();
        // With plugins the player permissions pick the vanilla commands.
        let tree = player.and_then(|id| self.exec_tree(id, source.level));
        let mut host = Host {
            game: self,
            perms: Vec::new(),
        };
        match &tree {
            Some(t) => dispatcher.execute_in(&mut host, &source, line, t),
            None => dispatcher.execute(&mut host, &source, line),
        };
        let perms = std::mem::take(&mut host.perms);
        for uuid in perms {
            let found = self
                .views
                .iter()
                .find(|(_, v)| v.link.uuid() == uuid)
                .map(|(id, v)| (*id, v.link.clone()));
            if let Some((id, link)) = found {
                self.send_permissions(id, &link);
            }
        }
        self.apply_world_changes();
        self.flush_command_outbox();
    }

    /// Runs a console command and gives its result with what it printed.
    #[cfg(test)]
    pub(crate) fn run_console_capture(&mut self, line: &str) -> (i32, String) {
        let source = self.console_source();
        let dispatcher = self.dispatcher.clone();
        self.admin.capture = Some(String::new());
        let mut host = Host {
            game: self,
            perms: Vec::new(),
        };
        let r = dispatcher.execute(&mut host, &source, line);
        let out = self.admin.capture.take().unwrap_or_default();
        self.apply_world_changes();
        self.flush_command_outbox();
        (r, out)
    }

    /// Runs a command as a player with operator rights and no feedback.
    pub(crate) fn run_command_silent(&mut self, id: i32, line: &str) {
        let Some(mut source) = self.source_for(id) else {
            return;
        };
        source.level = source.level.max(2);
        self.run_silent(source, line);
    }

    /// Runs the command of a clicked sign as the player from the sign with level two.
    pub(crate) fn run_sign_command(&mut self, id: i32, sign: [i32; 3], line: &str) {
        let Some(mut source) = self.source_for(id) else {
            return;
        };
        source.level = 2;
        source.pos = sign.map(|v| f64::from(v) + 0.5);
        source.rot = [0.0, 0.0];
        self.run_silent(source, line);
    }

    // Runs a line without feedback.
    fn run_silent(&mut self, source: Source, line: &str) {
        let mut exec = magnetite_command::exec::ExecSource::new(source);
        exec.env.silent = true;
        let dispatcher = self.dispatcher.clone();
        let mut host = Host {
            game: self,
            perms: Vec::new(),
        };
        dispatcher.run_line(&mut host, exec, line);
        self.apply_world_changes();
        self.flush_command_outbox();
    }

    /// Runs a command as an entity from its own position with level two.
    pub(crate) fn run_entity_command(&mut self, id: i32, line: &str) {
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let key = format!("entity.{}", e.kind.name.replace(':', "."));
        let source = Source {
            player: Some(id),
            name: magnetite_command::lang::english(&key)
                .unwrap_or(e.kind.name)
                .to_owned(),
            uuid: Some(e.uuid),
            level: 2,
            selectors: true,
            pos: [e.pos.x, e.pos.y, e.pos.z],
            rot: [e.yaw, e.pitch],
        };
        self.run_silent(source, line);
    }

    /// Runs a command line for a command block or minecart at level two.
    pub(crate) fn run_block_command(
        &mut self,
        source: Source,
        line: &str,
        out: std::rc::Rc<std::cell::RefCell<magnetite_command::exec::BlockOutput>>,
    ) -> i32 {
        let dim = self.dims.active;
        let mut exec = magnetite_command::exec::ExecSource::new(source);
        exec.env.block = Some(out);
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = count.clone();
        exec.cb = Some(std::rc::Rc::new(move |_, ok, _| {
            if ok {
                counted.set(counted.get() + 1);
            }
        }));
        self.world.cmd.forceloaded = self.dims.cur.forced.clone();
        let dispatcher = self.dispatcher.clone();
        let mut host = Host {
            game: self,
            perms: Vec::new(),
        };
        dispatcher.execute_as(&mut host, exec, line);
        self.apply_world_changes();
        self.flush_command_outbox();
        self.enter(dim);
        count.get()
    }

    /// Completions of a console line.
    pub(crate) fn console_suggest(&mut self, text: &str) -> (usize, Vec<String>) {
        // Completion works on chat lines.
        let line = format!("/{text}");
        // The async event goes first.
        let found = match self
            .plugin_async_suggest(-1, &line)
            .or_else(|| self.native_suggest(None, &line))
        {
            Some(found) => found,
            None => {
                let source = self.console_source();
                let dispatcher = self.dispatcher.clone();
                let labels = self.console_labels();
                let tree = dispatcher.player_tree_with(source.level, None, &labels);
                let bridge = self.bridge;
                let mut host = Host {
                    game: self,
                    perms: Vec::new(),
                };
                let mut hook = |line: &str, label: usize| {
                    crate::plugins::plugin_complete(bridge, -1, line, label)
                };
                dispatcher.complete(&mut host, &source, &tree, &line, &mut hook)
            }
        };
        let s = magnetite_command::complete::to_packet(&line, &found);
        let mut units = 0;
        let start = line
            .char_indices()
            .find(|(_, c)| {
                let done = units >= s.start;
                units += c.len_utf16();
                done
            })
            .map_or(line.len(), |(i, _)| i);
        (start.saturating_sub(1).min(text.len()), s.list)
    }

    /// Completes a line against a tree that asks for every custom suggestion.
    pub(crate) fn complete_in(
        &mut self,
        player: Option<i32>,
        tree: &magnetite_command::Tree,
        line: &str,
        ask: &mut dyn FnMut(&str, usize) -> Option<Vec<magnetite_command::complete::Suggestion>>,
    ) -> Option<magnetite_command::complete::Found> {
        let source = match player {
            Some(id) => self.source_for(id)?,
            None => self.console_source(),
        };
        let mut host = Host {
            game: self,
            perms: Vec::new(),
        };
        let found = magnetite_command::complete::complete(&mut host, &source, tree, line, 0, ask);
        Some(found)
    }

    /// Answers a tab completion request.
    pub(crate) fn suggest(&mut self, id: i32, txn: i32, text: &str) {
        let found = match self
            .plugin_async_suggest(id, text)
            .or_else(|| self.native_suggest(Some(id), text))
        {
            Some(found) => found,
            None => {
                let Some(source) = self.source_for(id) else {
                    return;
                };
                let dispatcher = self.dispatcher.clone();
                let tree = self.suggestion_tree(id, source.level);
                let bridge = self.bridge;
                let mut host = Host {
                    game: self,
                    perms: Vec::new(),
                };
                let mut hook = |line: &str, label: usize| {
                    crate::plugins::plugin_complete(bridge, id, line, label)
                };
                dispatcher.complete(&mut host, &source, &tree, text, &mut hook)
            }
        };
        let s = magnetite_command::complete::to_packet(text, &found);
        let packet = CommandSuggestions {
            id: txn,
            start: s.start as i32,
            length: s.length as i32,
            suggestions: s
                .list
                .into_iter()
                .zip(s.tooltips)
                .map(|(text, tip)| SuggestionEntry {
                    text,
                    tooltip: tip.map(|t| Component::from_json_str(&t)),
                })
                .collect(),
        };
        if let Some(packet) = suggested(id, text, packet).filter(|p| !p.suggestions.is_empty())
            && let Some(v) = self.views.get(&id)
        {
            v.link.send(&packet);
        }
    }

    /// Sends the command tree and operator level to a player.
    pub(crate) fn send_permissions(&self, id: i32, link: &Link) {
        let level = self.lists.lock().level(link.uuid());
        if let Some(tree) = self.command_tree(id, level) {
            link.send_raw(tree);
        }
        link.send(&EntityEvent {
            entity_id: id,
            event: 24 + level as i8,
        });
    }

    /// Time, weather, difficulty and spawn for a joining player.
    pub(crate) fn send_level_info(&self, id: i32, link: &Link) {
        for bytes in self.world.cmd.join_packets() {
            link.send_raw(Arc::new(bytes));
        }
        link.send(&self.difficulty_packet(self.dims.active));
        self.send_sky(id, link, self.dims.active);
    }

    /// Advances the clocks and weather once per tick.
    pub(crate) fn tick_world(&mut self) {
        let mut c = crate::tick_detail::Clock::start();
        self.command_tick();
        c.lap(crate::tick_detail::Part::Commands);
        self.advancements_tick();
        c.lap(crate::tick_detail::Part::Advancements);
        self.waypoints_tick();
        c.lap(crate::tick_detail::Part::Waypoints);
        if self.world.cmd.tick.runs {
            self.world.game_time += 1;
            self.tick_skies();
        }
        if self.tick.is_multiple_of(20) {
            self.send_game_time();
        }
        self.apply_world_changes();
        c.lap(crate::tick_detail::Part::Clock);
    }

    /// Sends packets for world settings that changed.
    pub(crate) fn apply_world_changes(&mut self) {
        self.world_events_check();
        // Commands.
        crate::survival::rules::set_difficulty(self.world.difficulty as u8);
        self.settle_monsters();
        self.settle_clocks();
        let bits = std::mem::take(&mut self.world.changed);
        if bits & changed::DIFFICULTY != 0 {
            for v in self.views.values() {
                v.link.send(&self.difficulty_packet(v.dim));
            }
        }
        if bits & changed::SPAWN != 0 {
            let [x, y, z] = self.world.spawn;
            self.spawn = [x as f64 + 0.5, y as f64, z as f64 + 0.5];
            self.follow_respawn();
            self.broadcast_packet(&self.spawn_packet());
        }
    }

    /// Sends a packet to everyone.
    pub(crate) fn broadcast_packet<P: magnetite_protocol::Packet>(&self, p: &P) {
        let bytes = Arc::new(p.to_bytes());
        for v in self.views.values() {
            v.link.send_raw(bytes.clone());
        }
    }

    /// Changes a player game mode and tells every client.
    pub(crate) fn change_game_mode(&mut self, id: i32, mode: GameMode, cause: &str) -> ModeChange {
        let answer = crate::life_events::game_mode(id, mode, cause);
        if answer == ModeChange::Done {
            self.set_game_mode(id, mode);
        }
        answer
    }

    /// Changes a game mode without asking plugins.
    pub(crate) fn set_game_mode(&mut self, id: i32, mode: GameMode) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let uuid = e.uuid;
        let Some(p) = e.player_mut() else {
            return;
        };
        p.game_mode = mode;
        p.creative = mode == GameMode::Creative;
        let link = p.link.clone();
        let host = p.host.clone();
        host.change_mode(mode);
        link.send(&GameEvent {
            event: 3,
            param: mode.id() as f32,
        });
        link.send(&host.abilities());
        self.host.tab_dirty.lock().push(id);
        let update = PlayerInfoUpdate {
            actions: info_action::UPDATE_GAME_MODE,
            entries: vec![PlayerInfoEntry {
                uuid,
                game_mode: mode.id() as i32,
                ..Default::default()
            }],
        };
        self.tell_tab(id, &Arc::new(magnetite_protocol::Packet::to_bytes(&update)));
        if mode == GameMode::Spectator {
            let dim = self.dim_of(id);
            self.with_dim(dim, |g| g.fly_off(id));
        }
    }

    // What the teleport command does to the speed and the path of its target.
    fn land_teleported(&mut self, id: i32, keep: i32) {
        let Some(e) = self.entities.get_mut(id).filter(|e| !e.is_player()) else {
            return;
        };
        let glides = crate::player_pose::gliding(e);
        let part = |bit: i32, v: f64| if keep & bit != 0 { v } else { 0.0 };
        let up = part(relative::DELTA_Y, e.vel.y);
        e.vel = Vec3::new(
            part(relative::DELTA_X, e.vel.x),
            if glides { up } else { 0.0 },
            part(relative::DELTA_Z, e.vel.z),
        );
        e.on_ground |= !glides;
        e.plugin_stop_path();
    }

    /// Moves any entity with the world paused.
    pub(crate) fn move_entity(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>) {
        self.move_entity_keeping(id, pos, rot, 0);
    }

    /// Moves an entity while its client keeps what the relative flags name.
    pub(crate) fn move_entity_keeping(
        &mut self,
        id: i32,
        pos: [f64; 3],
        rot: Option<[f32; 2]>,
        keep: i32,
    ) {
        if self.views.contains_key(&id) {
            let r = rot.unwrap_or_else(|| {
                self.entity_location(id)
                    .map_or([0.0; 2], |l| [l[3] as f32, l[4] as f32])
            });
            self.host.pending.lock().push((
                id,
                [pos[0], pos[1], pos[2], r[0] as f64, r[1] as f64],
                keep,
            ));
            self.apply_teleports();
            return;
        }
        crate::vehicles::unseat(self, id);
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let by = Vec3::from_array(pos) - e.pos;
        let mut riders = e.passengers.clone();
        let [yaw, pitch] = rot.unwrap_or([e.yaw, e.pitch]);
        let turn = [yaw - e.yaw, pitch - e.pitch];
        let told = crate::game::relative_place(e, pos, [yaw, pitch], keep);
        e.pos = Vec3::from_array(pos);
        e.start_way();
        (e.yaw, e.pitch, e.head_yaw) = (yaw, pitch, yaw);
        e.needs_sync = true;
        e.teleported = true;
        self.rehome(id);
        if let (Some(state), Some(p)) = (
            self.entities.get(id).map(|e| e.pub_state()),
            self.entities.published(id),
        ) {
            p.publish(&state);
        }
        // The riders come along.
        while let Some(rider) = riders.pop() {
            let Some(e) = self.entities.get_mut(rider) else {
                continue;
            };
            e.pos = e.pos + by;
            e.start_way();
            if !e.is_player() {
                e.yaw += turn[0];
                e.pitch = (e.pitch + turn[1]).clamp(-90.0, 90.0);
                e.head_yaw = e.yaw;
            }
            riders.extend(e.passengers.iter().copied());
            let state = e.pub_state();
            self.rehome(rider);
            if let Some(p) = self.entities.published(rider) {
                p.publish(&state);
            }
            self.tell_rider(rider, id, &told, keep);
        }
    }

    // The client of a driver moves the vehicle itself and has to hear about a teleport.
    fn tell_rider(&self, rider: i32, vehicle: i32, to: &PosMoveRot, relatives: i32) {
        let (Some(view), Some(v)) = (self.views.get(&rider), self.ent(vehicle)) else {
            return;
        };
        let at = |x, y, z| EntityVec3 { x, y, z };
        let drives = self.controller_of(v) == Some(rider);
        view.link.send(&if drives {
            TeleportEntity {
                id: vehicle,
                pos: at(to.x, to.y, to.z),
                delta: at(0.0, 0.0, 0.0),
                yaw: to.yaw,
                pitch: to.pitch,
                relatives,
                on_ground: v.on_ground,
            }
        } else {
            TeleportEntity {
                id: vehicle,
                pos: at(v.pos.x, v.pos.y, v.pos.z),
                delta: at(v.vel.x, v.vel.y, v.vel.z),
                yaw: v.yaw,
                pitch: v.pitch,
                relatives: 0,
                on_ground: v.on_ground,
            }
        });
    }
}

/// Name of an entity.
pub(crate) fn entity_name(e: &GameEntity) -> Component {
    use magnetite_data::{blocks, entity_data, registries};
    use magnetite_entity::Body;
    use magnetite_protocol::types::MetaValue;
    if let Some(p) = e.player() {
        return Component::text(p.link.profile.name.clone());
    }
    let custom = e.meta.get(entity_data::entity::DATA_CUSTOM_NAME.index);
    if let Some(MetaValue::OptionalComponent(Some(c))) = custom {
        return c.clone();
    }
    match &e.body {
        Body::Item(i) => magnetite_entity::item_names::own_name(&i.stack),
        Body::Falling(f) => {
            let block = blocks::block_of_state(f.state).map_or("minecraft:air", |b| b.name);
            let block = tr(&format!("block.{}", block.replace(':', ".")), vec![]);
            tr("entity.minecraft.falling_block_type", vec![block])
        }
        _ => {
            let mut key = format!("entity.{}", e.kind.name.replace(':', "."));
            if e.kind.name == "minecraft:villager"
                && let Some(MetaValue::VillagerData(d)) =
                    e.meta.get(entity_data::villager::DATA_VILLAGER_DATA.index)
                && let Some(job) = registries::VILLAGER_PROFESSION.name(d.profession as u32)
            {
                key = format!("{key}.{}", job.strip_prefix("minecraft:").unwrap_or(job));
            }
            tr(&key, vec![])
        }
    }
}

/// The game as commands see it.
struct Host<'a> {
    game: &'a mut Game,
    perms: Vec<Uuid>,
}

impl Host<'_> {
    fn target(&self, id: i32) -> Option<Target> {
        self.game.command_target(id)
    }
}

impl Game {
    /// An entity as selectors see it. Runs in the main window.
    pub(crate) fn command_target(&self, id: i32) -> Option<Target> {
        let g = self;
        let s = g.entities.published(id)?.read();
        // Safe because commands run in the main window while no stage touches entities.
        let e = unsafe { g.entities.get_shared(id) }?;
        let (name, kind, mode) = match (g.views.get(&id), e.player()) {
            (Some(v), Some(p)) => (
                v.link.profile.name.clone(),
                "minecraft:player".to_owned(),
                Some(p.game_mode),
            ),
            _ => {
                let kind = entity_types::by_id(s.kind).map_or("minecraft:unknown", |t| t.name);
                (render(&entity_name(e)), kind.to_owned(), None)
            }
        };
        Some(Target {
            id,
            uuid: e.uuid,
            name,
            kind,
            pos: [s.x, s.y, s.z],
            rot: [s.yaw, s.pitch],
            game_mode: mode,
        })
    }

    /// Saved data of an entity as selectors and data commands see it.
    pub(crate) fn command_nbt(&self, id: i32) -> Option<magnetite_nbt::Compound> {
        // Safe because commands run in the main window while no stage touches entities.
        let e = unsafe { self.entities.get_shared(id) }?;
        if e.is_player() {
            let mut tag = crate::storage::player_to_nbt(e)?;
            let held = e
                .player()
                .and_then(|p| p.inventory.slots.get(p.inventory.selected));
            if let Some(held) = held.filter(|i| !i.is_empty()) {
                let item = magnetite_entity::item_to_nbt(held);
                tag.insert("SelectedItem".into(), magnetite_nbt::Tag::Compound(item));
            }
            return Some(tag);
        }
        // Commands also read entities no save keeps.
        self.entity_any_nbt(id)
    }
}

impl Game {
    /// The name messages show for an entity.
    pub(crate) fn shown_name_of(&self, who: &Target) -> Component {
        let teams = &self.world.cmd.scoreboard;
        self.ent(who.id).map_or_else(
            || Component::text(&who.name),
            |e| crate::names::display_name(Some(teams), e),
        )
    }

    /// A copy of a block entity in the active world.
    pub(crate) fn block_entity_at(&self, pos: [i32; 3]) -> Option<magnetite_world::BlockEntity> {
        let cell = self.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        let key = magnetite_world::local_key(pos[0], pos[1], pos[2]);
        chunk.block_entities.get(&key).cloned()
    }

    /// Saved data of a block entity in the active world.
    pub(crate) fn saved_block_entity(&self, pos: [i32; 3]) -> Option<magnetite_nbt::Compound> {
        let be = self.block_entity_at(pos)?;
        let mut d = be.data;
        d.insert("id".into(), magnetite_nbt::Tag::String(be.kind));
        for (key, v) in ["x", "y", "z"].into_iter().zip(pos) {
            d.insert(key.into(), magnetite_nbt::Tag::Int(v));
        }
        Some(d)
    }

    /// Changes the saved data of a block entity in the active world.
    pub(crate) fn change_block_entity(
        &mut self,
        pos: [i32; 3],
        change: impl FnOnce(&mut magnetite_nbt::Compound),
    ) {
        if let Some(chunk) = self
            .chunks
            .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
        {
            let chunk = chunk.inner_mut();
            let key = magnetite_world::local_key(pos[0], pos[1], pos[2]);
            if let Some(be) = chunk.block_entities.get_mut(&key) {
                change(&mut be.data);
                chunk.unsaved = true;
            }
        }
    }
}

impl Server for Host<'_> {
    fn known_names(&self, source: &Source) -> Vec<String> {
        let viewer = source
            .player
            .and_then(|id| self.game.views.get(&id).map(|v| (id, v)));
        let players = self.players();
        // Operators complete hidden players as well.
        let Some((viewer, _)) =
            viewer.filter(|(_, v)| self.game.lists.lock().level(v.link.uuid()) == 0)
        else {
            return players.into_iter().map(|p| p.name).collect();
        };
        let sight = &self.game.host.sight;
        let seen = players.into_iter().filter(|p| sight.sees(viewer, p.id));
        seen.map(|p| p.name).collect()
    }

    fn players(&self) -> Vec<Target> {
        let mut ids: Vec<i32> = self.game.views.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter().filter_map(|id| self.target(id)).collect()
    }

    fn look(&self, players_only: bool, keep: &dyn Fn(&Brief) -> bool) -> Vec<Target> {
        self.game.command_look(players_only, keep)
    }

    fn body(&self, t: &Target) -> [[f64; 3]; 2] {
        Facts::body(&*self.game, t)
    }

    fn xp_level(&self, player: i32) -> i32 {
        self.game.level(player)
    }

    fn adv_earned(&self, player: i32, advancement: &Advancement, criterion: Option<&str>) -> bool {
        self.game.earned(player, advancement, criterion)
    }

    fn is_living(&self, id: i32) -> bool {
        let e = self.game.entities.published(id);
        e.is_some_and(|e| e.read().alive)
    }

    fn entities(&self) -> Vec<Target> {
        self.game
            .entities
            .ids()
            .into_iter()
            .filter(|&id| self.is_living(id))
            .filter_map(|id| self.target(id))
            .collect()
    }

    fn tell(&mut self, player: i32, msg: Component) {
        if let Some(v) = self.game.views.get(&player) {
            v.link.send(&SystemChat {
                message: msg,
                overlay: false,
            });
        }
    }

    fn console(&mut self, line: String) {
        // RCON gets the replies of its command.
        if let Some(out) = &mut self.game.admin.capture {
            out.push_str(&line);
            return;
        }
        self.log(line);
    }

    fn log(&mut self, line: String) {
        for l in line.lines() {
            tracing::info!("{l}");
        }
    }

    fn console_informs_admins(&self) -> bool {
        if self.game.admin.capture.is_some() {
            self.game.config.broadcast_rcon_to_ops
        } else {
            self.game.config.broadcast_console_to_ops
        }
    }

    fn remote_console(&self) -> bool {
        self.game.admin.capture.is_some()
    }

    fn kick_unlisted(&mut self) {
        self.game.kick_unlisted();
    }

    fn enforce_game_mode(&mut self) -> i32 {
        let forced = self.game.forced_game_mode();
        self.game.enforce_game_mode(forced)
    }

    fn plugin_help(&self, source: &Source, label: Option<&str>) -> Vec<String> {
        self.game.native.help(source.player, label)
    }

    fn ping(&self, player: i32) -> Option<i32> {
        let v = self.game.views.get(&player)?;
        Some(v.link.latency.load(std::sync::atomic::Ordering::Relaxed))
    }

    fn kick(&mut self, player: i32, reason: Component, cause: &str) {
        if let Some(v) = self.game.views.get(&player) {
            let (name, why) = (v.link.profile.name.clone(), render(&reason));
            if crate::logins::kick(player, &v.link, reason, cause) {
                tracing::info!("Kicked {name}: {why}");
            }
        }
    }

    fn set_game_mode(&mut self, player: i32, mode: GameMode) -> ModeChange {
        let cause = if self.game.admin.switching {
            "GAMEMODE_SWITCHER"
        } else {
            "COMMAND"
        };
        self.game.change_game_mode(player, mode, cause)
    }

    fn dimensions(&self) -> Vec<String> {
        self.game.world_keys()
    }

    fn dimension_of(&self, id: i32) -> String {
        crate::dimension::name(self.game.dim_of(id)).to_owned()
    }

    fn teleport_to_dimension(
        &mut self,
        id: i32,
        dim: &str,
        pos: [f64; 3],
        rot: Option<[f32; 2]>,
    ) -> bool {
        self.game.set_camera(id, None);
        let cause = crate::plugin_events::cause::COMMAND;
        let target = crate::dimension::from_name(dim).unwrap_or(0);
        // A plugin may cancel or redirect the teleport.
        match self.game.teleport_event(id, cause, target, pos, rot) {
            Some((d, p, r)) => {
                self.game
                    .teleport_dimension(id, crate::dimension::name(d), p, Some(r))
            }
            None => true,
        }
    }

    fn relative_teleport(&mut self, axes: [bool; 3], turns: [bool; 2]) {
        crate::plugin_events::relative_axes(axes, turns);
    }

    fn rotate(&mut self, id: i32, pos: [f64; 3], rot: [f32; 2]) {
        self.game.move_entity(id, pos, Some(rot));
    }

    fn teleport(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>) {
        self.game.set_camera(id, None);
        let dim = self.game.dim_of(id);
        let cause = crate::plugin_events::cause::COMMAND;
        match self.game.teleport_event(id, cause, dim, pos, rot) {
            Some((d, p, r)) if d == dim => {
                // A listener that moved the target leaves nothing relative.
                let same = p == pos && rot.is_none_or(|rot| rot == r);
                let keep = if same {
                    crate::plugin_events::relative_bits()
                } else {
                    0
                };
                self.game.move_entity_keeping(id, p, Some(r), keep);
                self.game.land_teleported(id, keep);
            }
            Some((d, p, r)) => {
                self.game
                    .teleport_dimension(id, crate::dimension::name(d), p, Some(r));
            }
            None => {}
        }
    }

    fn summon(&mut self, kind: &str, pos: [f64; 3]) -> Result<Target, CommandError> {
        let id = self
            .game
            .spawn_kind(kind, pos, SpawnReason::Command)
            .ok_or_else(|| tr("commands.summon.failed", vec![]))?;
        self.target(id)
            .ok_or_else(|| tr("commands.summon.failed", vec![]).into())
    }

    fn kill(&mut self, id: i32) {
        if self.game.entities.get(id).is_some_and(|e| e.is_player()) {
            crate::survival::command::kill_player(self.game, id);
            return;
        }
        self.game.kill(id);
    }

    fn set_block(&mut self, pos: [i32; 3], state: u32) -> bool {
        // With block entities and neighbour updates.
        self.game
            .with_level(|level| magnetite_block::command_set_block(level, pos, state, false))
    }

    fn write_block(&mut self, pos: [i32; 3], state: u32, flags: u32) -> bool {
        self.game
            .with_level(|level| magnetite_block::set_block(level, pos, state, flags))
    }

    fn place_block(&mut self, pos: [i32; 3], state: u32, strict: bool) -> bool {
        self.game
            .with_level(|level| magnetite_block::command_place_block(level, pos, state, strict))
    }

    fn block_placed(&mut self, pos: [i32; 3], old: u32) {
        self.game
            .with_level(|level| magnetite_block::command_block_placed(level, pos, old));
    }

    fn destroy_block(&mut self, pos: [i32; 3]) -> bool {
        let limit = magnetite_block::flags::LIMIT;
        self.game
            .with_level(|level| magnetite_block::destroy_block(level, pos, true, limit))
    }

    fn block(&self, pos: [i32; 3]) -> Option<u32> {
        let cpos = ChunkPos::new(pos[0] >> 4, pos[2] >> 4);
        let cell = self.game.chunks.get(&cpos)?;
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get() };
        Some(chunk.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize))
    }

    fn set_spawn(&mut self, player: i32, pos: [i32; 3], rot: [f32; 2]) {
        let point = crate::survival::SpawnPoint {
            pos,
            angle: magnetite_entity::mth::wrap_degrees(rot[0]),
            pitch: rot[1].clamp(-90.0, 90.0),
            forced: true,
            dim: self.game.dims.active,
        };
        let Some(change) = crate::life_events::set_spawn(player, "COMMAND", Some(point), false)
        else {
            return;
        };
        let Some(e) = self.game.entities.get_mut(player) else {
            return;
        };
        crate::life_events::apply_spawn(e, change);
    }

    fn transfer(&mut self, player: i32, host: &str, port: i32) {
        if let Some(v) = self.game.views.get(&player) {
            v.link.send(&TransferPlay {
                host: host.to_owned(),
                port,
                properties: Vec::new(),
            });
        }
    }

    fn title(&mut self, player: i32, kind: TitleKind) {
        let Some(v) = self.game.views.get(&player) else {
            return;
        };
        match kind {
            TitleKind::Title(text) => v.link.send(&SetTitleText { text }),
            TitleKind::Subtitle(text) => v.link.send(&SetSubtitleText { text }),
            TitleKind::ActionBar(text) => v.link.send(&SetActionBarText { text }),
            TitleKind::Times(fade_in, stay, fade_out) => v.link.send(&SetTitlesAnimation {
                fade_in,
                stay,
                fade_out,
            }),
            TitleKind::Clear => v.link.send(&ClearTitles { reset_times: false }),
            TitleKind::Reset => v.link.send(&ClearTitles { reset_times: true }),
        }
    }

    fn stop(&mut self) {
        self.game.stopping = true;
    }

    fn restart(&mut self) {
        crate::restart::ask();
        self.game.stopping = true;
    }

    fn save(&mut self, flush: bool) -> bool {
        self.game.save_everything(flush)
    }

    fn max_players(&self) -> usize {
        self.game.config.max_players
    }

    fn online_mode(&self) -> bool {
        self.game.config.online_mode
    }

    fn ip(&self, player: i32) -> Option<String> {
        self.game
            .views
            .get(&player)
            .map(|v| v.link.addr.ip().to_string())
    }

    fn permissions_changed(&mut self, uuid: Uuid) {
        self.perms.push(uuid);
    }

    fn set_property(&mut self, key: &str, value: &str) {
        let path = self.game.config.server_dir.join("server.properties");
        if let Err(e) = crate::properties::Properties::update_file(&path, key, value) {
            tracing::warn!("could not update {}: {e}", path.display());
        }
    }

    fn world(&mut self) -> &mut WorldState {
        &mut self.game.world
    }

    fn time_skip(&mut self, clock: usize, ticks: i64) -> Option<i64> {
        let reason = crate::world_events::skip_reason::COMMAND;
        crate::world_events::time_skip(self.game.dims.active, clock, reason, ticks)
    }

    fn set_weather(&mut self, clear: i32, rain: i32, raining: bool, thundering: bool) {
        self.game.command_weather(clear, rain, raining, thundering);
    }

    fn world_ref(&self) -> &WorldState {
        &self.game.world
    }

    fn entity_nbt(&self, id: i32) -> Option<magnetite_nbt::Compound> {
        self.game.command_nbt(id)
    }

    fn set_entity_nbt(&mut self, id: i32, tag: &magnetite_nbt::Compound) -> bool {
        self.game.cmd_set_entity_nbt(id, tag)
    }

    fn height(&self, heightmap: &str, x: i32, z: i32) -> Option<i32> {
        self.game.cmd_height(heightmap, x, z)
    }

    fn biome_at(&self, pos: [i32; 3]) -> Option<String> {
        self.game.cmd_biome_at(pos)
    }

    fn test_condition(&self, condition: &serde_json::Value, at: &Scene) -> bool {
        let dim = self.game.dims.active;
        self.game.command_condition(dim, condition, at)
    }

    fn shown_name(&self, who: &Target) -> Component {
        self.game.shown_name_of(who)
    }

    fn hears_admins(&mut self, player: &Target) -> bool {
        let op = self.game.lists.lock().level(player.uuid) > 0;
        self.game.has_right(player.id, right::FEEDBACK, op)
    }

    fn attribute_number(&self, id: &str, pos: [f64; 3]) -> Option<f32> {
        self.game.attribute_number(id, pos)
    }

    fn summon_with(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        nbt: &magnetite_nbt::Compound,
    ) -> Result<Target, CommandError> {
        if self.game.names_known_uuid(nbt) {
            return Err(tr("commands.summon.failed.uuid", vec![]).into());
        }
        let id = self
            .game
            .cmd_summon_with(kind, pos, nbt)
            .ok_or_else(|| tr("commands.summon.failed", vec![]))?;
        self.target(id)
            .ok_or_else(|| tr("commands.summon.failed", vec![]).into())
    }

    fn slot_names(&self, holder: &SlotHolder, slots: &str) -> Option<Vec<String>> {
        self.game.cmd_slot_names(holder, slots)
    }

    fn get_slot(&self, holder: &SlotHolder, slot: &str) -> Option<magnetite_nbt::Compound> {
        self.game.cmd_get_slot(holder, slot)
    }

    fn put_slot(
        &mut self,
        holder: &SlotHolder,
        slot: &str,
        item: Option<&magnetite_nbt::Compound>,
    ) -> bool {
        self.game.cmd_put_slot(holder, slot, item)
    }

    fn give_stack(&mut self, player: i32, item: &magnetite_nbt::Compound) -> bool {
        self.game.cmd_give_stack(player, item)
    }

    fn open_slots(&mut self, owner: magnetite_entity::slot_source::SlotOwner) {
        self.game.open_slots(owner);
    }

    fn item_slot(
        &self,
        owner: magnetite_entity::slot_source::SlotOwner,
        slot: i32,
    ) -> Option<magnetite_nbt::Compound> {
        self.game.slot_nbt(owner, slot)
    }

    fn set_item_slot(
        &mut self,
        owner: magnetite_entity::slot_source::SlotOwner,
        slot: i32,
        item: &magnetite_nbt::Compound,
    ) -> bool {
        self.game.set_slot_nbt(owner, slot, item)
    }

    fn put_item_slot(
        &mut self,
        owner: magnetite_entity::slot_source::SlotOwner,
        slot: i32,
        item: &magnetite_nbt::Compound,
    ) {
        self.game.put_slot_nbt(owner, slot, item);
    }

    fn is_container(&self, pos: [i32; 3]) -> bool {
        self.game.is_container_at(pos)
    }

    fn spawn_item(&mut self, pos: [f64; 3], item: &magnetite_nbt::Compound) -> bool {
        match magnetite_entity::item_from_nbt(item) {
            Some(s) => {
                self.game.drop_stack(pos, s);
                true
            }
            None => false,
        }
    }

    fn adv_award(&mut self, player: i32, advancement: &str, criterion: Option<&str>) -> bool {
        self.game.adv_award(player, advancement, criterion)
    }

    fn adv_revoke(&mut self, player: i32, advancement: &str, criterion: Option<&str>) -> bool {
        self.game.adv_revoke(player, advancement, criterion)
    }

    fn fill_biome(
        &mut self,
        min: [i32; 3],
        max: [i32; 3],
        biome: &str,
        filter: Option<&str>,
    ) -> Result<i32, &'static str> {
        self.game.cmd_fill_biome(min, max, biome, filter)
    }

    fn locate(&self, kind: &str, id: &str, origin: [i32; 3]) -> Option<([i32; 3], String)> {
        self.game.cmd_locate(kind, id, origin)
    }

    fn environment_attribute(
        &self,
        id: &str,
        pos: [f64; 3],
    ) -> Option<magnetite_command::server::AttributeLayers> {
        self.game.cmd_environment_attribute(id, pos)
    }

    fn roll_loot(
        &mut self,
        table: &serde_json::Value,
        req: &magnetite_command::server::LootReq,
    ) -> Vec<magnetite_nbt::Compound> {
        self.game.cmd_loot(table, req)
    }

    fn place(&mut self, op: &magnetite_command::server::PlaceOp) -> Result<(), &'static str> {
        self.game.cmd_place(op)
    }

    fn current_dimension(&self) -> String {
        crate::dimension::name(self.game.dims.active).to_owned()
    }

    fn level_seed(&self) -> i64 {
        self.game.world_seed(self.game.dims.active)
    }

    fn enter_dimension(&mut self, dim: &str) -> bool {
        let entered = crate::dimension::from_name(dim).is_some_and(|d| self.game.enter(d));
        if entered {
            // Each dimension has its own forced chunks.
            self.game.world.cmd.forceloaded = self.game.dims.cur.forced.clone();
        }
        entered
    }

    fn mount(&mut self, passenger: i32, vehicle: i32) -> Result<(), &'static str> {
        self.game.cmd_mount(passenger, vehicle)
    }

    fn dismount(&mut self, passenger: i32) -> bool {
        self.game.cmd_dismount(passenger)
    }

    fn swing(&mut self, id: i32, offhand: bool) {
        self.game.cmd_swing(id, offhand);
    }

    fn spectate(&mut self, player: i32, target: Option<i32>) -> bool {
        self.game.set_camera(player, target)
    }

    fn block_entity_nbt(&self, pos: [i32; 3]) -> Option<magnetite_nbt::Compound> {
        self.game.saved_block_entity(pos)
    }

    fn set_block_entity_nbt(&mut self, pos: [i32; 3], tag: &magnetite_nbt::Compound) -> bool {
        let Some(cell) = self
            .game
            .chunks
            .get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
        else {
            return false;
        };
        // Safe because commands run in the main window while no stage holds chunks.
        let chunk = unsafe { cell.get_mut() };
        let key = magnetite_world::local_key(pos[0], pos[1], pos[2]);
        let Some(be) = chunk.block_entities.get_mut(&key) else {
            return false;
        };
        let mut d = tag.clone();
        for k in ["id", "x", "y", "z"] {
            d.shift_remove(k);
        }
        let old = std::mem::replace(&mut be.data, d);
        chunk.unsaved = true;
        crate::command_blocks::loaded(self.game, pos, &old);
        self.game.fill_block_texts(pos, None);
        true
    }

    fn relation(&self, id: i32, rel: &str) -> Vec<i32> {
        self.game.cmd_relation(id, rel)
    }

    fn entity(&self, id: i32) -> Option<Target> {
        self.target(id)
    }

    fn is_loaded(&self, pos: [i32; 3]) -> bool {
        self.game
            .chunks
            .contains_key(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))
    }

    fn rule_changed(&mut self, id: &str, _value: &str) {
        if let Some(i) = magnetite_command::rules::index_of(id) {
            self.game.rule_changed(i);
        }
    }

    fn world_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.game.store.root.clone())
    }

    fn server_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.game.config.server_dir.clone())
    }

    fn reload_datapacks(&mut self) {
        self.game.world.cmd.loaded = false;
        // The template manager forgets every template on a reload.
        magnetite_worldgen::structure::template::Template::clear_cache();
    }

    fn forceload_changed(&mut self) {
        self.game.dims.cur.forced = self.game.world.cmd.forceloaded.clone();
        self.game.world.cmd.dirty = true;
    }

    fn lists(&mut self) -> magnetite_command::ListsGuard<'_> {
        Box::new(self.game.lists.lock())
    }

    fn fetch_profile(&mut self, ask: ProfileAsk, to: Option<i32>) {
        self.game.ask_profile(ask, to);
    }

    fn avatar_profile(&self, who: &Target) -> Option<Tag> {
        self.game.avatar_profile(who.id)
    }

    fn profile_by_name(&mut self, name: &str) -> magnetite_command::usercache::NameLookup {
        self.game.command_profile(name)
    }

    fn survival(&mut self, op: magnetite_command::SurvivalOp) -> Result<f64, CommandError> {
        crate::survival::command::run(self.game, op)
    }

    fn attribute_modifiers(&mut self, id: i32, attribute: &str) -> Vec<String> {
        let name = attribute.strip_prefix("minecraft:").unwrap_or(attribute);
        self.game
            .entities
            .get(id)
            .and_then(|e| e.player())
            .and_then(|p| p.survival.attrs.all().iter().find(|a| a.name == name))
            .map(|a| a.modifiers.iter().map(|m| m.id.clone()).collect())
            .unwrap_or_default()
    }

    fn give_item(&mut self, player: i32, item: &magnetite_nbt::Compound) {
        if let Some(stack) = magnetite_entity::item_from_nbt(item) {
            self.game.hand_over(player, stack, true);
        }
    }

    fn clear_items(&mut self, player: i32, item: Option<&str>, max: i32) -> i32 {
        let Some(e) = self.game.entities.get_mut(player) else {
            return 0;
        };
        let total = crate::containers::clear_items(e, item, max);
        // Listeners may choose the result of the grid that is left.
        if max != 0
            && let Some(grid) = crate::containers::own_grid(e).cloned()
            && let Some(result) = crate::plugin_events::prepare_craft(player, &grid)
            && let Some(e) = self.game.entities.get_mut(player)
            && let Some(grid) = crate::containers::own_grid(e)
        {
            grid.put(0, result);
        }
        total
    }

    fn set_slot(&mut self, player: i32, slot: &str, item: &str, count: i32) -> bool {
        let Some(id) = magnetite_data::registries::ITEM.id(item) else {
            return false;
        };
        let stack = magnetite_protocol::types::ItemStack::new(id as i32, count.max(1));
        self.game
            .entities
            .get_mut(player)
            .is_some_and(|e| crate::containers::set_slot(e, slot, stack))
    }

    fn recipes(&mut self, player: i32, unlock: bool, names: &[String]) -> i32 {
        self.game
            .entities
            .get_mut(player)
            .map_or(0, |e| crate::containers::set_recipes(e, unlock, names))
    }

    fn memory(&self) -> magnetite_command::MemoryReport {
        let g = &self.game;
        let (resident, peak) = crate::memory::process();
        magnetite_command::MemoryReport {
            resident,
            peak,
            java: g.bridge.as_ref().and(*g.host.java_memory.lock()),
            players: g.views.len(),
            entities: g.entities.len(),
            chunks: g.chunks.len(),
        }
    }

    fn tps(&self) -> TpsReport {
        let g = &self.game;
        let mut hot: Vec<_> = g.lattice.tile_mspt().into_iter().collect();
        hot.sort_by(|a, b| b.1.total_cmp(&a.1));
        TpsReport {
            tps: [g.tps.tps(5.0), g.tps.tps(60.0), g.tps.tps(300.0)],
            mspt: g.tps.mspt(),
            percentiles: g.tps.percentiles(),
            workers: g.lattice.threads(),
            workers_busy: g.busy_last,
            tiles: g.timings.active_tiles,
            hot_tiles: hot
                .into_iter()
                .take(3)
                .map(|(t, ms)| ([t.x, t.z], ms))
                .collect(),
            phases: g.timings.phases,
            players: g.views.len(),
            entities: g.entities.len(),
            chunks: g.chunks.len(),
            plugin_ms: g.server_ms,
            plugins: g.bridge.is_some(),
            uptime: g.tps.started.elapsed().as_secs(),
        }
    }
}

impl Game {
    /// Loads the data packs when they are not loaded.
    pub(crate) fn load_data_packs(&mut self) {
        if self.world.cmd.loaded {
            return;
        }
        self.plugins_bring_packs();
        self.world.cmd.loaded = true;
        crate::world_tick::forget_flowers();
        let lib = magnetite_command::function::FunctionLibrary::load_with(
            &self.store.root,
            self.world.cmd.pack_choice.as_ref(),
        );
        for e in &lib.errors {
            tracing::warn!("{e}");
        }
        let extra = lib.json.get("advancement").cloned().unwrap_or_default();
        let off = &self.config.advancements.disabled;
        let advancements = Registry::load(&extra, &Default::default(), off);
        for name in off {
            if name != "*" && !advancements.off.iter().any(|id| names(name, id)) {
                tracing::warn!("There is no advancement {name} to turn off");
            }
        }
        set_registry(advancements);
        // Advancements plugins loaded without saving them go with a reload.
        self.host.clear_plugin_advancements();
        magnetite_entity::set_pack_loot_tables(
            lib.json
                .get("loot_table")
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default(),
        );
        magnetite_entity::slot_source::set_pack_sources(
            lib.json
                .get("slot_source")
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default(),
        );
        self.apply_pack_data(&lib);
        self.install_loot_sequences();
        self.world.cmd.library = lib;
        self.plugin_data_reload();
        self.world.cmd.pending_load = true;
        for (id, v) in self.world.cmd.rules.all_text() {
            crate::survival::rules::set_rule(&id, &v);
        }
    }

    /// Runs the vanilla command state once per tick.
    pub(crate) fn command_tick(&mut self) {
        let sig = self.views.values().fold((0usize, 0u128, 0u128), |a, v| {
            let u = v.link.uuid().as_u128();
            (
                a.0 + 1,
                a.1 ^ u,
                a.2.wrapping_add(u.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
            )
        });
        let views = &self.views;
        self.world
            .cmd
            .bossbars
            .sync_if_changed(sig, || views.values().map(|v| v.link.uuid()).collect());
        self.load_data_packs();
        let runs = self.world.cmd.tick.runs;
        if runs {
            self.world.cmd.tick_borders();
        }
        let dispatcher = self.dispatcher.clone();
        {
            let mut host = Host {
                game: self,
                perms: Vec::new(),
            };
            if std::mem::take(&mut host.game.world.cmd.pending_load) {
                dispatcher.run_load(&mut host);
            }
            if runs {
                dispatcher.run_tick(&mut host);
            }
        }
        self.border_damage();
        let reports = std::mem::take(&mut self.world.cmd.tick.reports);
        for (tps, ms) in reports {
            let msg = tr(
                "commands.tick.sprint.report",
                vec![Component::text(tps.to_string()), Component::text(ms)],
            );
            for v in self.views.values() {
                v.link.send(&SystemChat {
                    message: msg.clone(),
                    overlay: false,
                });
            }
        }
        self.settle_scores();
        self.flush_command_outbox();
    }

    /// Sends the packets that commands queued.
    pub(crate) fn flush_command_outbox(&mut self) {
        self.flush_border_packets();
        self.flush_board();
        let out = self.world.cmd.drain_outbox();
        for b in out.all {
            let bytes = Arc::new(b);
            for v in self.views.values() {
                v.link.send_raw(bytes.clone());
            }
        }
        for (u, b) in out.to {
            if let Some(v) = self.views.values().find(|v| v.link.uuid() == u) {
                v.link.send_raw(Arc::new(b));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tps_from_tick_spacing() {
        let mut t = TpsTracker::new();
        let base = Instant::now();
        for i in 0..101 {
            t.record(base + std::time::Duration::from_millis(i * 100), 2.0);
        }
        assert!((t.tps(5.0) - 10.0).abs() < 0.01);
        assert_eq!(t.mspt(), [2.0, 2.0, 2.0]);
    }
}
