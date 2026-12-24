// Login checks and the plugin events of connections before and after their players play.

use crate::game::Game;
use crate::host::{GameHost, HostPlayer};
use crate::play_times::PlayTimes;
use crate::plugin_profile::{read_properties, write_properties};
use crate::ui;
use magnetite_command::Lists;
use magnetite_command::lang::tr;
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_jvm::events as ev;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_jvm::{Bridge, EventKind};
use magnetite_net::configure::{Answer, Caller, Configuring, ConnectionHook, Place, Shake, Shaken};
use magnetite_net::{Account, Claim, Link, LoginGate};
use magnetite_protocol::packets::{ServerLinkEntry, ServerLinkKind};
use magnetite_protocol::types::GameProfile;
use magnetite_text::Component;
use parking_lot::Mutex;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Longest wait of a login for the server thread.
const PATIENCE: Duration = Duration::from_secs(30);
/// Pause between looks for a double that has to leave.
const LOOK_AGAIN: Duration = Duration::from_millis(50);
const DOUBLE: &str = "multiplayer.disconnect.duplicate_login";

/// Work a network thread hands to the server thread.
pub(crate) type Errand = Box<dyn FnOnce(&mut Game) + Send>;

impl GameHost {
    /// Runs work on the server thread and waits for it. None when the server stopped.
    pub(crate) fn on_server<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Game) -> R + Send + 'static,
    ) -> Option<R> {
        let (tx, rx) = sync_channel(1);
        self.errands.push(Box::new(move |g| {
            let _ = tx.send(work(g));
        }));
        rx.recv_timeout(PATIENCE).ok()
    }

    // Runs listeners on the server thread and waits for their answer.
    fn ask_server(&self, id: u16, payload: Vec<u8>) -> Option<Vec<u8>> {
        self.on_server(move |_| hooks::fire_raw(id, payload))?
    }

    fn hears(&self, id: u16) -> bool {
        self.bridge.get().is_some_and(|b| b.listening(id))
    }

    // Plugins may hold on to this connection from now on.
    fn meet(&self, connection: i32) {
        self.met.lock().insert(connection);
    }
}

/// Why a player may not join and the result of the login event for it.
#[derive(Debug)]
pub(crate) struct Refusal {
    pub(crate) kind: String,
    pub(crate) why: Component,
}

impl Refusal {
    fn new(kind: &str, why: Component) -> Self {
        Self {
            kind: kind.into(),
            why,
        }
    }

    /// The result and the reason as two lines.
    pub(crate) fn told(&self) -> String {
        format!("{}\n{}", self.kind, json(Some(&self.why)))
    }
}

/// A player the login event let in before the client configured.
pub(crate) struct Early {
    pub(crate) id: i32,
    /// The result the listener overruled.
    pub(crate) over: Option<String>,
    pub(crate) player: Arc<HostPlayer>,
    /// The event loaded the plugin data of the player.
    pub(crate) own_data: bool,
}

// The payload of an event. It starts with the world.
fn payload(world: i32) -> WireWriter {
    let mut w = WireWriter::new();
    w.int(world);
    w
}

fn write_address(w: &mut WireWriter, a: Option<SocketAddr>) {
    match a {
        Some(a) => w.int(1).str(&a.ip().to_string()).int(i32::from(a.port())),
        None => w.int(0),
    };
}

fn write_uuid(w: &mut WireWriter, id: Uuid) {
    let (hi, lo) = id.as_u64_pair();
    w.long(hi as i64).long(lo as i64);
}

/// Everything plugins can read from a connection that logs in.
pub(crate) fn write_caller(w: &mut WireWriter, c: &Caller) {
    w.int(c.id).str(&c.profile.name);
    write_uuid(w, c.profile.id);
    write_properties(w, &c.profile.properties);
    write_address(w, Some(c.addr));
    write_address(w, Some(c.socket));
    write_address(w, c.haproxy);
    w.str(&c.virtual_host).int(i32::from(c.transferred));
    w.str(&c.claimed.0);
    write_uuid(w, c.claimed.1);
    w.long(c.pipe as i64);
}

/// Everything plugins can read from a connection in configuration.
pub(crate) fn write_configuring(w: &mut WireWriter, c: &Configuring) {
    write_caller(w, &c.caller);
    w.str(&c.brand)
        .str(&c.info.language)
        .int(i32::from(c.info.view_distance))
        .int(c.info.chat_visibility)
        .int(i32::from(c.info.chat_colors))
        .int(i32::from(c.info.skin_parts))
        .int(c.info.main_hand)
        .int(i32::from(c.info.text_filtering))
        .int(i32::from(c.info.allows_listing))
        .int(c.info.particle_status)
        .int(c.channels.len() as i32);
    for channel in &c.channels {
        w.str(channel);
    }
}

fn json(reason: Option<&Component>) -> String {
    reason.map_or_else(String::new, |r| r.to_json().to_string())
}

// Reads an optional text whose empty form means nothing.
fn reason(r: &mut WireReader<'_>) -> Option<Component> {
    let json = r.str()?;
    (!json.is_empty()).then(|| Component::from_json_str(json))
}

fn flagged(r: &mut WireReader<'_>) -> bool {
    r.byte().is_some_and(|b| b & 1 != 0)
}

/// Login checks of vanilla with the plugin events around them.
pub(crate) struct Gate {
    pub(crate) lists: Arc<Mutex<Lists>>,
    pub(crate) online: Arc<AtomicUsize>,
    pub(crate) host: Arc<GameHost>,
    /// World folder.
    pub(crate) world_dir: PathBuf,
    pub(crate) prefetch: crate::storage::Prefetch,
}

/// What the checks of a login found.
struct Facts {
    ban: Option<Component>,
    // The whitelist is on.
    listed: bool,
    op: bool,
    welcome: bool,
    ip_ban: Option<Component>,
    full: bool,
}

impl Facts {
    // The reason vanilla refuses the player with.
    fn refusal(self) -> Option<Refusal> {
        if let Some(why) = self.ban {
            return Some(Refusal::new("KICK_BANNED", why));
        }
        if !self.welcome {
            let why = tr("multiplayer.disconnect.not_whitelisted", vec![]);
            return Some(Refusal::new("KICK_WHITELIST", why));
        }
        if let Some(why) = self.ip_ban {
            return Some(Refusal::new("KICK_BANNED", why));
        }
        let why = || tr("multiplayer.disconnect.server_full", vec![]);
        self.full.then(|| Refusal::new("KICK_FULL", why()))
    }

    fn write(&self, w: &mut WireWriter) {
        w.str(&json(self.ban.as_ref()))
            .int(i32::from(self.listed))
            .int(i32::from(self.op))
            .int(i32::from(self.welcome))
            .str(&json(self.ip_ban.as_ref()))
            .int(i32::from(self.full));
    }
}

impl Gate {
    fn facts(&self, id: Uuid, ip: IpAddr) -> Facts {
        let lists = self.lists.lock();
        let op = lists.level(id) > 0;
        let room = self.host.max_players.load(Ordering::Relaxed);
        Facts {
            ban: lists.banned(id).map(|b| crate::admin::ban_reason(b, false)),
            listed: lists.whitelist_on,
            op,
            welcome: !lists.whitelist_on || op || lists.whitelisted(id),
            ip_ban: lists
                .ip_banned(&ip.to_string())
                .map(|b| crate::admin::ban_reason(b, true)),
            full: self.online.load(Ordering::Relaxed) >= room && !lists.bypasses_limit(id),
        }
    }

    // The reason to send a player away who logs in. A login listener has the last word.
    fn first_check(&self, caller: &Caller) -> Option<Component> {
        let refusal = self.verdict(caller, None);
        let (id, refused) = (caller.profile.id, refusal.is_some());
        // Nothing is read for players who may not join.
        if !refused {
            self.prefetch.start(&self.world_dir, id);
        }
        if !self.host.hears(EventKind::Login as u16) {
            return refusal.map(|r| r.why);
        }
        let caller = caller.clone();
        let answer = self
            .host
            .on_server(move |g| g.early_login(&caller, refusal));
        let why = answer.unwrap_or_else(|| Some(kicked()));
        if refused && why.is_none() {
            self.prefetch.start(&self.world_dir, id);
        }
        why
    }

    // The reason to send a configured player away. An earlier login event has decided.
    fn last_check(&self, settled: &Configuring) -> Option<Component> {
        let id = settled.caller.id;
        let refusal = self.verdict(&settled.caller, Some(settled))?;
        if let Some(early) = self.host.early.lock().get(&id) {
            // The listener only knew what was wrong back then.
            let known = early.over.as_ref() == Some(&refusal.kind);
            return (!known).then_some(refusal.why);
        }
        if !self.host.hears(EventKind::Login as u16) {
            return Some(refusal.why);
        }
        self.host.refused.lock().insert(id, refusal);
        None
    }

    // The checks and what plugins say about them.
    fn verdict(&self, caller: &Caller, settled: Option<&Configuring>) -> Option<Refusal> {
        let facts = self.facts(caller.profile.id, caller.addr.ip());
        if !self.host.hears(ids::CHECK_LOGIN) {
            return facts.refusal();
        }
        self.host.meet(caller.id);
        let mut w = payload(0);
        match settled {
            Some(c) => write_configuring(w.int(1), c),
            None => write_caller(w.int(0), caller),
        }
        facts.write(&mut w);
        match self.host.ask_server(ids::CHECK_LOGIN, w.finish()) {
            Some(answer) if !answer.is_empty() => {
                let mut r = WireReader::new(&answer);
                let refused = flagged(&mut r);
                let why = reason(&mut r);
                let kind = r.str().unwrap_or("KICK_OTHER");
                refused.then(|| Refusal::new(kind, why.unwrap_or_else(kicked)))
            }
            _ => facts.refusal(),
        }
    }

    // Kicks an online player with the same id and waits until it left.
    fn displace(&self, id: Uuid) {
        let started = Instant::now();
        let mut was_online = false;
        while started.elapsed() < PATIENCE {
            let players = self.host.players.read();
            let double = players.iter().find(|(_, p)| p.link.uuid() == id);
            let player = double.map(|(&player, _)| player);
            drop(players);
            let Some(player) = player else {
                if was_online {
                    // The files are read again once the last save is through.
                    self.host.on_server(|_| ());
                    self.prefetch.start(&self.world_dir, id);
                }
                return;
            };
            was_online = true;
            self.host.on_server(move |g| {
                if let Some(v) = g.views.get(&player).filter(|v| !v.link.is_closed()) {
                    kick(
                        player,
                        &v.link.clone(),
                        tr(DOUBLE, vec![]),
                        "DUPLICATE_LOGIN",
                    );
                }
            });
            std::thread::sleep(LOOK_AGAIN);
        }
    }
}

/// Tells a player that joining now would lose what is saved.
pub(crate) fn unread() -> Component {
    Component::text("Your saved data could not be read. Please try again later.")
}

fn kicked() -> Component {
    tr("multiplayer.disconnect.kicked", vec![])
}

impl LoginGate for Gate {
    fn account(&self, claim: &Claim) -> Account {
        let Some(bridge) = self.host.bridge.get() else {
            return Account::Unasked;
        };
        match bridge.event(ev::ACCOUNT, &pack_claim(claim)) {
            Some(answer) if !answer.is_empty() => {
                read_account(&answer).unwrap_or(Account::Unreachable)
            }
            _ => Account::Unasked,
        }
    }

    fn login(&self, caller: &Caller) -> Result<GameProfile, Box<Component>> {
        let mut profile = caller.profile.clone();
        let mut verdict = Verdict::default();
        if let Some(bridge) = self
            .host
            .bridge
            .get()
            .filter(|b| b.listening(ids::PRE_LOGIN))
        {
            self.host.meet(caller.id);
            let mut w = payload(0);
            write_caller(&mut w, caller);
            let answer = bridge.event(ids::PRE_LOGIN, &w.finish());
            if let Some((given, said)) = answer.as_deref().and_then(read_pre_login) {
                (profile, verdict) = (given, said);
            }
        }
        if self.host.hears(ids::SYNC_PRE_LOGIN) {
            let mut w = payload(0);
            w.str(&profile.name);
            write_uuid(&mut w, profile.id);
            write_address(&mut w, Some(caller.addr));
            w.str(&verdict.result).str(&json(verdict.reason.as_ref()));
            let answer = self.host.ask_server(ids::SYNC_PRE_LOGIN, w.finish());
            if let Some(said) = answer
                .as_deref()
                .and_then(|a| Verdict::read(&mut WireReader::new(a)))
            {
                verdict = said;
            }
        }
        if !verdict.result.is_empty() {
            return Err(Box::new(verdict.reason.unwrap_or_else(kicked)));
        }
        Ok(profile)
    }

    fn admit(&self, caller: &Caller) -> Option<Component> {
        let refused = self.first_check(caller);
        if refused.is_none() {
            self.displace(caller.profile.id);
        }
        refused
    }

    fn enter(&self, connection: &Configuring) -> Option<Component> {
        self.last_check(connection)
    }
}

/// What login listeners decided.
#[derive(Debug, Default)]
struct Verdict {
    // Empty when the player may join.
    result: String,
    reason: Option<Component>,
}

impl Verdict {
    fn read(r: &mut WireReader<'_>) -> Option<Self> {
        Some(Self {
            result: r.str()?.to_owned(),
            reason: reason(r),
        })
    }
}

// The question about an account. The address is empty when nobody checks it.
fn pack_claim(claim: &Claim) -> Vec<u8> {
    let ip = claim.ip.map(|ip| ip.to_string()).unwrap_or_default();
    let mut w = WireWriter::new();
    w.str(&claim.name).str(&claim.digest).str(&ip);
    w.finish()
}

fn read_profile(r: &mut WireReader<'_>) -> Option<GameProfile> {
    Some(GameProfile {
        name: r.str()?.to_owned(),
        id: Uuid::from_u64_pair(r.long()? as u64, r.long()? as u64),
        properties: read_properties(r).ok()?,
    })
}

// What the session service of a plugin answered.
fn read_account(answer: &[u8]) -> Option<Account> {
    let mut r = WireReader::new(answer);
    Some(match r.int()? {
        1 => Account::Known(read_profile(&mut r)?),
        2 => Account::Refused,
        _ => Account::Unreachable,
    })
}

// The profile to join with and the verdict.
fn read_pre_login(answer: &[u8]) -> Option<(GameProfile, Verdict)> {
    let mut r = WireReader::new(answer);
    let profile = read_profile(&mut r)?;
    Some((profile, Verdict::read(&mut r)?))
}

/// Runs the connection listeners of plugins for the network layer.
pub(crate) struct Hook {
    pub(crate) bridge: Bridge,
    pub(crate) host: Arc<GameHost>,
}

impl ConnectionHook for Hook {
    fn reads_handshakes(&self) -> bool {
        self.bridge.listening(ids::HANDSHAKE)
    }

    fn handshake(&self, shake: &Shake) -> Option<Result<Shaken, Component>> {
        let mut w = payload(0);
        w.str(&shake.host)
            .str(&shake.socket.ip().to_string())
            .int(i32::from(shake.proxied));
        read_shaken(&self.bridge.event(ids::HANDSHAKE, &w.finish())?)
    }

    fn begin(&self, connection: &Configuring) {
        if self.bridge.listening(ids::BEGIN_CONFIGURE) {
            self.host.meet(connection.caller.id);
            let mut w = payload(0);
            write_configuring(&mut w, connection);
            self.host.ask_server(ids::BEGIN_CONFIGURE, w.finish());
        }
    }

    fn links(&self, connection: &Configuring, links: Vec<ServerLinkEntry>) -> Vec<ServerLinkEntry> {
        if !self.bridge.listening(ids::LINKS) {
            return links;
        }
        self.host.meet(connection.caller.id);
        let mut w = payload(0);
        write_configuring(&mut w, connection);
        write_links(&mut w, &links);
        let answer = self.host.ask_server(ids::LINKS, w.finish());
        let chosen = answer.filter(|a| !a.is_empty());
        chosen.and_then(|a| ui::links(&a)).unwrap_or(links)
    }

    fn conduct(&self, connection: &Configuring, text: Option<String>) -> Option<String> {
        if !self.bridge.listening(ids::CONDUCT) {
            return text;
        }
        self.host.meet(connection.caller.id);
        let mut w = payload(0);
        write_configuring(&mut w, connection);
        w.int(i32::from(text.is_some()))
            .str(text.as_deref().unwrap_or_default());
        let Some(answer) = self.host.ask_server(ids::CONDUCT, w.finish()) else {
            return text;
        };
        let mut r = WireReader::new(&answer);
        match r.int() {
            Some(0) => None,
            Some(_) => r.str().map(str::to_owned),
            None => text,
        }
    }

    fn holds(&self) -> bool {
        self.bridge.listening(ev::CONFIGURE) || self.places()
    }

    fn hold(&self, connection: &Configuring) -> Option<Place> {
        self.host.meet(connection.caller.id);
        if self.bridge.listening(ev::CONFIGURE) {
            let mut w = WireWriter::new();
            write_configuring(&mut w, connection);
            self.bridge.event(ev::CONFIGURE, &w.finish());
        }
        self.place(connection)
    }

    fn came_back(&self, connection: &Configuring) {
        if self.bridge.listening(ids::RECONFIGURE) {
            self.host.meet(connection.caller.id);
            let mut w = payload(0);
            write_configuring(&mut w, connection);
            self.bridge.event(ids::RECONFIGURE, &w.finish());
        }
    }

    fn places(&self) -> bool {
        self.bridge.listening(ids::ENTRY_PLACE)
    }

    fn place(&self, connection: &Configuring) -> Option<Place> {
        if !self.places() {
            return None;
        }
        self.host.meet(connection.caller.id);
        let player = connection.caller.profile.id;
        let (place, known) = self.host.on_server(move |g| g.entry_place(player))?;
        let mut w = payload(place.world);
        write_configuring(&mut w, connection);
        write_place(&mut w, place);
        w.int(i32::from(!known));
        let answer = self.bridge.event(ids::ENTRY_PLACE, &w.finish())?;
        read_place(&mut WireReader::new(&answer)).filter(|p| *p != place)
    }

    fn hears_messages(&self, connection: i32) -> bool {
        // Connections plugins hold on to show the channels and the brand.
        self.bridge.has(EventKind::PluginMessage) || self.host.met.lock().contains(&connection)
    }

    fn message(&self, connection: &Configuring, channel: &str, data: &[u8]) {
        self.host.meet(connection.caller.id);
        let mut w = WireWriter::new();
        w.int(connection.caller.id).int(4);
        write_configuring(&mut w, connection);
        w.str(channel).bytes(data);
        let told = w.finish();
        self.host.on_server(move |_| {
            crate::plugin_events::fire_payload(ev::CONFIGURE_ANSWER, &told);
        });
    }

    fn answer(&self, connection: i32, answer: Answer) {
        if !self.host.met.lock().contains(&connection) {
            return;
        }
        let mut w = WireWriter::new();
        w.int(connection);
        match answer {
            Answer::Pack { id, action } => {
                write_uuid(w.int(0), id);
                w.int(action);
            }
            Answer::Cookie { key, data } => {
                w.int(1).str(&key).int(i32::from(data.is_some()));
                if let Some(d) = data {
                    w.bytes(&d);
                }
            }
            Answer::Click { id, payload } => {
                crate::admin::write_click(w.int(3), &id, payload.as_ref());
                // Clicks reach plugins on the server thread. The next packet waits for that.
                self.host.on_server(move |_| {
                    crate::plugin_events::fire_payload(ev::CONFIGURE_ANSWER, &w.finish());
                });
                return;
            }
            Answer::Closed => {
                w.int(2);
                self.host.met.lock().remove(&connection);
            }
        }
        self.bridge.event(ev::CONFIGURE_ANSWER, &w.finish());
    }
}

// Cancelled means the server reads the handshake itself.
fn read_shaken(answer: &[u8]) -> Option<Result<Shaken, Component>> {
    let mut r = WireReader::new(answer);
    if r.byte()? & 1 != 0 {
        return None;
    }
    if r.int()? != 0 {
        return Some(Err(reason(&mut r).unwrap_or_else(kicked)));
    }
    let mut text = || -> Option<Option<String>> {
        let there = r.int()? != 0;
        let s = r.str()?.to_owned();
        Some(there.then_some(s))
    };
    let (host, address, id, properties) = (text()?, text()?, text()?, text()?);
    Some(Ok(Shaken {
        host,
        address,
        id: id.and_then(|i| Uuid::parse_str(&i).ok()),
        properties,
    }))
}

fn write_links(w: &mut WireWriter, links: &[ServerLinkEntry]) {
    w.int(links.len() as i32);
    for link in links {
        match &link.kind {
            ServerLinkKind::Known(id) => w.int(*id).str(""),
            ServerLinkKind::Custom(name) => w.int(-1).str(&name.to_json().to_string()),
        };
        w.str(&link.url);
    }
}

fn write_place(w: &mut WireWriter, p: Place) {
    p.pos.iter().for_each(|&v| {
        w.double(v);
    });
    p.turn.iter().for_each(|&v| {
        w.double(f64::from(v));
    });
}

fn read_place(r: &mut WireReader<'_>) -> Option<Place> {
    let world = r.int()?;
    let pos = [r.double()?, r.double()?, r.double()?];
    let turn = [r.double()? as f32, r.double()? as f32];
    let sane = pos.iter().all(|v| v.is_finite()) && turn.iter().all(|v| v.is_finite());
    sane.then_some(Place { world, pos, turn })
}

/// Kicks a player unless a plugin objects. False when one did.
pub(crate) fn kick(id: i32, link: &Link, reason: Component, cause: &str) -> bool {
    let mut reason = reason;
    if hooks::listening(ids::KICK) {
        let mut w = payload(0);
        w.int(id).str(&reason.to_json().to_string()).str(cause);
        let answer = hooks::fire_raw(ids::KICK, w.finish());
        if let Some(answer) = answer.filter(|a| !a.is_empty()) {
            let mut r = WireReader::new(&answer);
            if flagged(&mut r) {
                return false;
            }
            if let Some(json) = r.str() {
                reason = Component::from_json_str(json);
            }
        }
    }
    link.disconnect_for(reason, cause);
    true
}

impl Game {
    /// Runs what network threads wait for.
    pub(crate) fn run_errands(&mut self) {
        // Errands that come while these run wait for the next tick.
        for _ in 0..self.host.errands.len() {
            let Some(errand) = self.host.errands.pop() else {
                break;
            };
            errand(self);
        }
        let heard = hooks::listening(ids::KICK);
        self.net.kicks.heard.store(heard, Ordering::Relaxed);
        while let Some((id, reason, cause, _asked)) = self.net.kicks.waiting.pop() {
            if let Some(v) = self.views.get(&id).filter(|v| !v.link.is_closed()) {
                kick(id, &v.link, reason, cause);
            }
        }
        while let Some(caller) = self.net.lost.pop() {
            self.host.refused.lock().remove(&caller.id);
            self.forget_early(caller.id);
            self.closed(&caller.profile, caller.addr);
        }
    }

    /// Fires the login event while the client still logs in. Some when the player may not join.
    pub(crate) fn early_login(
        &mut self,
        caller: &Caller,
        refusal: Option<Refusal>,
    ) -> Option<Component> {
        // Nobody would clean up after a client that left.
        if caller.gone.load(Ordering::Acquire) {
            return Some(kicked());
        }
        let link = Link::of_caller(caller);
        let uuid = link.uuid();
        let Ok(saved) = self.store.peek_player(uuid) else {
            return Some(unread());
        };
        let id = self.entities.reserve_id();
        link.entity_id.store(id, Ordering::Relaxed);
        // The data of a player who is still online stays.
        let own_data = !self.view_uuids.contains(&uuid);
        if own_data {
            self.host.load_pdc(uuid, saved.as_ref());
        }
        let usual = saved.as_ref().and_then(crate::storage::saved_game_mode);
        let mode = self
            .forced_game_mode()
            .or(usual)
            .unwrap_or(self.world.default_game_mode);
        let inbox = self.host.inbox.clone();
        let view = self.config.view_distance;
        let player = HostPlayer::new(link, mode, view, "en_us", inbox);
        *player.times.lock() = PlayTimes::join(saved.as_ref());
        let at = self.saved_place(saved.as_ref()).pos;
        let spot = [at[0], at[1], at[2], 0.0, 0.0];
        let player = Arc::new(player);
        self.host.players.write().insert(id, player.clone());
        self.host.positions.write().insert(id, spot);
        let over = refusal.as_ref().map(|r| r.kind.clone());
        if let Some(r) = refusal {
            self.host.refused.lock().insert(caller.id, r);
        }
        let refused = self.login_refusal(id, caller.id);
        self.host.players.write().remove(&id);
        self.host.positions.write().remove(&id);
        if refused.is_none() {
            let early = Early {
                id,
                over,
                player,
                own_data,
            };
            self.host.early.lock().insert(caller.id, early);
        } else if own_data {
            self.host.pdc.lock().remove(&uuid);
        }
        refused
    }

    /// Drops the player of a connection that was let in and never joined.
    pub(crate) fn forget_early(&self, connection: i32) {
        let Some(early) = self.host.early.lock().remove(&connection) else {
            return;
        };
        let uuid = early.player.link.uuid();
        if early.own_data && !self.view_uuids.contains(&uuid) {
            self.host.pdc.lock().remove(&uuid);
        }
        if let Some(b) = &self.bridge {
            b.player_quit(early.id);
        }
    }

    /// Tells plugins that the connection of a player is gone.
    pub(crate) fn closed(&self, profile: &GameProfile, addr: SocketAddr) {
        if !hooks::listening(ids::CONNECTION_CLOSE) {
            return;
        }
        let mut w = payload(0);
        w.str(&profile.name);
        write_uuid(&mut w, profile.id);
        write_address(&mut w, Some(addr));
        hooks::fire_raw(ids::CONNECTION_CLOSE, w.finish());
    }

    /// Where a player enters and whether it played here before.
    pub(crate) fn entry_place(&mut self, player: Uuid) -> (Place, bool) {
        let saved = self.store.peek_player(player).unwrap_or_default();
        let place = self.saved_place(saved.as_ref());
        (place, saved.is_some())
    }

    /// The place saved with a player. New players start around the world spawn.
    pub(crate) fn saved_place(&mut self, saved: Option<&magnetite_nbt::Compound>) -> Place {
        let pos = saved.and_then(crate::storage::saved_pos);
        let Some(pos) = pos else {
            let here = self.dims.active;
            let (dim, spot) = self.common_spot();
            self.enter(here);
            return Place {
                world: i32::from(dim),
                pos: spot.pos,
                turn: [spot.yaw, spot.pitch],
            };
        };
        let world = saved.and_then(crate::storage::saved_dimension);
        Place {
            world: i32::from(world.unwrap_or(crate::dimension::OVERWORLD)),
            pos,
            turn: saved
                .and_then(crate::storage::saved_turn)
                .unwrap_or_default(),
        }
    }

    /// Lets plugins move a joining player before it enters its world.
    pub(crate) fn join_place(&self, id: i32, place: Place) -> Place {
        if !hooks::listening(ids::JOIN_PLACE) {
            return place;
        }
        let mut w = payload(place.world);
        w.int(id);
        write_place(&mut w, place);
        let answer = hooks::fire_raw(ids::JOIN_PLACE, w.finish());
        answer
            .and_then(|a| read_place(&mut WireReader::new(&a)))
            .unwrap_or(place)
    }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;
