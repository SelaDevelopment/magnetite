// The vanilla JSON-RPC management server, a websocket protocol for server panels.

mod dto;
mod methods;
mod rpc;
mod server;
#[cfg(test)]
mod tests;

use crate::Config;
use crate::game::Game;
use crossbeam::queue::SegQueue;
use magnetite_command::lists::{Ban, Lists, Profile};
use magnetite_command::rules::{GameRules, RULES, Value as RuleValue};
use magnetite_net::Net;
use magnetite_net::websocket::{self, Auth};
use magnetite_protocol::types::GameProfile;
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

/// Seconds between server activity notifications, like vanilla ServerActivityMonitor.
const ACTIVITY_SECONDS: u64 = 30;
/// Ticks between list checks for changes made outside the management server.
const LIST_CHECK_TICKS: u64 = 20;

/// A message for one connection writer.
pub(crate) enum Out {
    /// A JSON text, shared between connections.
    Text(Arc<str>),
    /// A ready frame.
    Frame(Vec<u8>),
}

/// A method call waiting for the game thread.
pub(crate) struct Call {
    method: &'static methods::Method,
    param: Option<Value>,
    caller: u32,
    reply: oneshot::Sender<Result<Value, rpc::RpcError>>,
}

/// Work queued for the game thread.
pub(crate) enum Job {
    Call(Call),
    Heartbeat,
}

/// State shared by the game thread and the connection tasks.
pub(crate) struct Shared {
    jobs: SegQueue<Job>,
    clients: Mutex<Vec<(u32, mpsc::UnboundedSender<Out>)>>,
    count: AtomicUsize,
    ready: AtomicBool,
    next_id: AtomicU32,
}

impl Shared {
    fn new() -> Self {
        Self {
            jobs: SegQueue::new(),
            clients: Mutex::new(Vec::new()),
            count: AtomicUsize::new(0),
            ready: AtomicBool::new(false),
            next_id: AtomicU32::new(0),
        }
    }

    fn next_id(&self) -> u32 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn has_clients(&self) -> bool {
        self.count.load(Ordering::Relaxed) > 0
    }

    fn join(&self, id: u32, tx: mpsc::UnboundedSender<Out>) {
        let mut c = self.clients.lock();
        c.push((id, tx));
        self.count.store(c.len(), Ordering::Relaxed);
    }

    fn leave(&self, id: u32) {
        let mut c = self.clients.lock();
        c.retain(|(i, _)| *i != id);
        self.count.store(c.len(), Ordering::Relaxed);
    }

    /// Sends a notification to every connection.
    fn notify(&self, name: &str, param: Option<Value>) {
        if !self.has_clients() {
            return;
        }
        let text: Arc<str> = rpc::notification(name, param).into();
        for (_, tx) in self.clients.lock().iter() {
            let _ = tx.send(Out::Text(text.clone()));
        }
    }

    // A heartbeat before the first tick goes out from here, later ones carry the players.
    fn heartbeat(&self) {
        if !self.has_clients() {
            return;
        }
        if self.ready.load(Ordering::Relaxed) {
            self.jobs.push(Job::Heartbeat);
        } else {
            self.notify(
                "server/status",
                Some(methods::status_json(false, Vec::new())),
            );
        }
    }
}

/// The state last seen by connected clients, to find changes made by commands and plugins.
struct Watch {
    ops: Vec<(Profile, u8, bool)>,
    whitelist: Vec<Profile>,
    bans: Vec<Ban>,
    ip_bans: Vec<Ban>,
    rules: Vec<RuleValue>,
}

impl Watch {
    fn take(lists: &Lists, rules: &GameRules) -> Self {
        Self {
            ops: operators(lists),
            whitelist: lists.whitelist.clone(),
            bans: lists.bans.clone(),
            ip_bans: lists.ip_bans.clone(),
            rules: (0..RULES.len()).map(|i| rules.get(i)).collect(),
        }
    }

    fn rules(&mut self, rules: &GameRules, out: &mut Vec<(&'static str, Value)>) {
        for (i, seen) in self.rules.iter_mut().enumerate() {
            let now = rules.get(i);
            if *seen != now {
                *seen = now;
                out.push(("gamerules/updated", dto::rule_json(i, now)));
            }
        }
    }

    // Removals come first, then additions and changes, like the order of a set call.
    fn lists(&mut self, lists: &Lists, out: &mut Vec<(&'static str, Value)>) {
        let ops = operators(lists);
        if self.ops != ops {
            for (p, level, bypass) in self
                .ops
                .iter()
                .filter(|(p, ..)| !ops.iter().any(|(q, ..)| q.uuid == p.uuid))
            {
                out.push(("operators/removed", dto::operator_json(p, *level, *bypass)));
            }
            for (p, level, bypass) in ops.iter().filter(|o| !self.ops.contains(o)) {
                out.push(("operators/added", dto::operator_json(p, *level, *bypass)));
            }
            self.ops = ops;
        }
        if self.whitelist != lists.whitelist {
            for p in self
                .whitelist
                .iter()
                .filter(|p| !lists.whitelist.iter().any(|q| q.uuid == p.uuid))
            {
                out.push(("allowlist/removed", dto::player_json(p.uuid, &p.name)));
            }
            for p in lists
                .whitelist
                .iter()
                .filter(|p| !self.whitelist.contains(p))
            {
                out.push(("allowlist/added", dto::player_json(p.uuid, &p.name)));
            }
            self.whitelist = lists.whitelist.clone();
        }
        if self.bans != lists.bans {
            let key = |b: &Ban| b.profile.as_ref().map(|p| p.uuid);
            for b in self
                .bans
                .iter()
                .filter(|b| !lists.bans.iter().any(|c| key(c) == key(b)))
            {
                if let Some(p) = &b.profile {
                    out.push(("bans/removed", dto::player_json(p.uuid, &p.name)));
                }
            }
            for b in lists.bans.iter().filter(|b| !self.bans.contains(b)) {
                out.extend(dto::user_ban_json(b).map(|v| ("bans/added", v)));
            }
            self.bans = lists.bans.clone();
        }
        if self.ip_bans != lists.ip_bans {
            for b in self
                .ip_bans
                .iter()
                .filter(|b| !lists.ip_bans.iter().any(|c| c.ip == b.ip))
            {
                out.extend(
                    b.ip.clone()
                        .map(|ip| ("ip_bans/removed", Value::String(ip))),
                );
            }
            for b in lists.ip_bans.iter().filter(|b| !self.ip_bans.contains(b)) {
                out.extend(dto::ip_ban_json(b).map(|v| ("ip_bans/added", v)));
            }
            self.ip_bans = lists.ip_bans.clone();
        }
    }
}

// Operators with their level and limit bypass.
fn operators(lists: &Lists) -> Vec<(Profile, u8, bool)> {
    lists
        .ops
        .iter()
        .map(|(p, level)| (p.clone(), *level, lists.bypasses_limit(p.uuid)))
        .collect()
}

/// A running management server, it stops when dropped.
pub(crate) struct Management {
    /// Bound port.
    pub port: u16,
    shared: Arc<Shared>,
    heartbeat: watch::Sender<u64>,
    shutdown: watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    started: bool,
    watch: Option<Box<Watch>>,
    last_activity: Option<Instant>,
}

impl Management {
    /// Starts the server when management-server-enabled is on.
    pub(crate) fn start(
        config: &Config,
        _net: &Arc<Net>,
        runtime: &tokio::runtime::Runtime,
    ) -> anyhow::Result<Option<Self>> {
        let r = &config.remote;
        if !r.management_enabled {
            return Ok(None);
        }
        if !websocket::valid_secret(&r.management_secret) {
            anyhow::bail!("Invalid management server secret, must be 40 alphanumeric characters");
        }
        let port = u16::try_from(r.management_port)
            .map_err(|_| anyhow::anyhow!("Port out of range: {}", r.management_port))?;
        let shown = if r.management_host.contains(':') {
            format!("[{}]:{port}", r.management_host)
        } else {
            format!("{}:{port}", r.management_host)
        };
        tracing::info!("Starting json RPC server on {shown}");
        if r.management_tls {
            print_tls_instructions();
            anyhow::bail!(
                "Failed to configure TLS for the server management protocol: TLS keystores are not supported by Magnetite yet, set management-server-tls-enabled=false or use a TLS proxy"
            );
        }
        let listener = runtime.block_on(async {
            let addr = server::resolve(&r.management_host, port).await?;
            tokio::net::TcpListener::bind(addr).await
        })?;
        let shared = Arc::new(Shared::new());
        let auth = Arc::new(Auth::new(
            &r.management_secret,
            &r.management_allowed_origins,
        ));
        let (heartbeat, period) = watch::channel(0u64);
        let (shutdown, stop) = watch::channel(false);
        let m = Self {
            port: listener.local_addr()?.port(),
            shared: shared.clone(),
            heartbeat,
            shutdown,
            tasks: vec![
                runtime.spawn(server::accept(listener, shared.clone(), auth, stop)),
                runtime.spawn(server::heartbeat(shared, period)),
            ],
            started: false,
            watch: None,
            last_activity: None,
        };
        tracing::info!(
            "Json-RPC Management connection listening on {}:{}",
            r.management_host,
            m.port
        );
        m.schedule_heartbeat(config.status_heartbeat_interval);
        Ok(Some(m))
    }

    /// Replaces the heartbeat period in seconds, zero or less stops it.
    pub(crate) fn schedule_heartbeat(&self, seconds: i32) -> bool {
        self.heartbeat
            .send(u64::try_from(seconds).unwrap_or(0))
            .is_ok()
    }
}

impl Drop for Management {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
        let _ = self.shutdown.send(true);
        // Connections flush what they have and close.
        self.shared.clients.lock().clear();
        self.shared.count.store(0, Ordering::Relaxed);
        while self.shared.jobs.pop().is_some() {}
    }
}

fn print_tls_instructions() {
    tracing::info!("To use TLS for the management server, please follow these steps:");
    tracing::info!(
        "1. Set the server property 'management-server-tls-enabled' to 'true' to enable TLS"
    );
    tracing::info!(
        "2. Create a keystore file of type PKCS12 containing your server certificate and private key"
    );
    tracing::info!(
        "3. Set the server property 'management-server-tls-keystore' to the path of your keystore file"
    );
    tracing::info!(
        "4. Set the keystore password via the environment variable 'MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD', or system property 'management.tls.keystore.password', or server property 'management-server-tls-keystore-password'"
    );
    tracing::info!("5. Restart the server to apply the changes.");
}

impl Game {
    /// Runs queued requests and sends notifications, in the main window.
    pub(crate) fn management_tick(&mut self) {
        let Some(m) = self.admin.management.as_mut() else {
            return;
        };
        if !m.started {
            m.started = true;
            m.shared.ready.store(true, Ordering::Relaxed);
            m.shared.notify("server/started", None);
        }
        if !m.shared.has_clients() {
            m.watch = None;
            while m.shared.jobs.pop().is_some() {}
            return;
        }
        if self.world.autosave && self.tick.is_multiple_of(crate::storage::AUTOSAVE_TICKS) {
            m.shared.notify("server/saving", None);
            m.shared.notify("server/saved", None);
        }
        self.management_watch();
        while let Some(job) = self
            .admin
            .management
            .as_ref()
            .and_then(|m| m.shared.jobs.pop())
        {
            match job {
                Job::Call(c) => {
                    // A call needing a player lookup runs once answered, so the tick never waits.
                    let players = methods::player_refs(c.method, c.param.as_ref());
                    let caller = c.caller;
                    if let Some(c) = self.defer_management(c, caller, &players) {
                        self.management_call(c);
                    }
                }
                Job::Heartbeat => {
                    let status = methods::status(self);
                    if let Some(m) = &self.admin.management {
                        m.shared.notify("server/status", Some(status));
                    }
                }
            }
        }
        self.management_changes(self.tick.is_multiple_of(LIST_CHECK_TICKS));
    }

    /// Runs one call and sends its answer.
    pub(crate) fn management_call(&mut self, c: Call) {
        self.management_watch();
        let result = methods::run(self, c.method, c.param.as_ref(), c.caller);
        // Notifications of the call go out before its answer, like vanilla.
        self.management_changes(true);
        let _ = c.reply.send(result);
    }

    // Takes the first snapshot once a client is connected.
    fn management_watch(&mut self) {
        if let Some(m) = self.admin.management.as_mut()
            && m.watch.is_none()
            && m.shared.has_clients()
        {
            m.watch = Some(Box::new(Watch::take(
                &self.lists.lock(),
                &self.world.cmd.rules,
            )));
        }
    }

    // Sends notifications for rule changes, and list changes when asked.
    fn management_changes(&mut self, lists: bool) {
        let Some(m) = self.admin.management.as_mut() else {
            return;
        };
        let Some(w) = m.watch.as_mut() else {
            return;
        };
        let mut out = Vec::new();
        w.rules(&self.world.cmd.rules, &mut out);
        if lists {
            w.lists(&self.lists.lock(), &mut out);
        }
        for (name, v) in out {
            m.shared.notify(name, Some(v));
        }
    }

    /// Tells clients a player joined or left, and reports login activity like vanilla.
    pub(crate) fn management_player(&mut self, profile: &GameProfile, joined: bool) {
        let Some(m) = self.admin.management.as_mut() else {
            return;
        };
        let name = if joined {
            "players/joined"
        } else {
            "players/left"
        };
        if m.shared.has_clients() {
            m.shared
                .notify(name, Some(dto::player_json(profile.id, &profile.name)));
        }
        // Vanilla reports activity when an online mode login is verified.
        if joined && self.config.online_mode {
            let now = Instant::now();
            let due = m
                .last_activity
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(ACTIVITY_SECONDS));
            if due {
                m.shared.notify("server/activity", None);
                m.last_activity = Some(now);
            }
        }
    }

    /// Tells clients a save started, or finished when done.
    pub(crate) fn management_save(&self, done: bool) {
        if let Some(m) = &self.admin.management {
            m.shared.notify(
                if done {
                    "server/saved"
                } else {
                    "server/saving"
                },
                None,
            );
        }
    }

    /// Tells clients the server is shutting down.
    pub(crate) fn management_stopping(&self) {
        if let Some(m) = &self.admin.management {
            m.shared.notify("server/stopping", None);
        }
    }
}
