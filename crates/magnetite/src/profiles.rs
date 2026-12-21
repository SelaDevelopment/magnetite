// The name to UUID resolver. Lookups never block the tick.

use crate::game::Game;
use crate::host::GameHost;
use crate::management::Call;
use crate::plugin_profile::write_properties;
use crate::profile_events::ProfileEvents;
use crate::remote::RconCommand;
use magnetite_command::fetchprofile::ProfileAsk;
use magnetite_command::lists::{Profile, now_ms};
use magnetite_command::usercache::{NameLookup, UserCache, name_key, valid_player_name};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_net::profiles::ProfileRepository;
use magnetite_protocol::types::GameProfile;
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Sub operations of the cache read host call.
mod sub {
    /// The entry of a name.
    pub const BY_NAME: i32 = 0;
    /// The entry of a UUID.
    pub const BY_ID: i32 = 1;
    /// The entries the file keeps.
    pub const LIST: i32 = 2;
    /// The name a joining player had before.
    pub const FORMER_NAME: i32 = 3;
}

// Longest wait of a caller that blocks.
const MAX_WAIT: Duration = Duration::from_secs(30);
// Time a looked up profile stays after somebody last asked for it.
const KEEP: Duration = Duration::from_secs(600);
// Most looked up profiles kept at once.
const MOST_KEPT: usize = 256;
// Shortest time between two background writes of the file.
const SAVE_EVERY: Duration = Duration::from_secs(1);

/// One lookup in flight.
pub(crate) struct Flight<T> {
    result: Mutex<Option<Option<T>>>,
    done: Condvar,
}

impl<T: Clone> Flight<T> {
    fn new() -> Self {
        Self {
            result: Mutex::new(None),
            done: Condvar::new(),
        }
    }

    fn finish(&self, answer: Option<T>) {
        *self.result.lock() = Some(answer);
        self.done.notify_all();
    }

    /// The answer once the service gave one.
    pub(crate) fn finished(&self) -> Option<Option<T>> {
        self.result.lock().clone()
    }

    // Blocks until the answer came. A worker of the network runtime lets others take its tasks.
    fn wait(&self) -> Option<T> {
        let wait = || {
            let deadline = Instant::now() + MAX_WAIT;
            let mut r = self.result.lock();
            while r.is_none() {
                if self.done.wait_until(&mut r, deadline).timed_out() {
                    break;
                }
            }
            r.clone().flatten()
        };
        let worker = tokio::runtime::Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
        if worker {
            tokio::task::block_in_place(wait)
        } else {
            wait()
        }
    }
}

// The time of the last question for a profile and its answer.
type Kept = (Instant, Arc<Flight<GameProfile>>);

// The sources whose lines keep their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Queue {
    Console,
    Rcon(SocketAddr),
    Management(u32),
}

// What waits for lookups.
enum Who {
    Console(String),
    Player(i32, String),
    Rcon(RconCommand),
    Management(Call, u32),
}

impl Who {
    fn queue(&self) -> Option<Queue> {
        match self {
            Who::Console(_) => Some(Queue::Console),
            Who::Rcon(c) => Some(Queue::Rcon(c.peer)),
            Who::Management(_, caller) => Some(Queue::Management(*caller)),
            Who::Player(..) => None,
        }
    }
}

// Work waiting for the accounts of its names and UUIDs.
struct Parked {
    who: Who,
    names: Vec<(String, Arc<Flight<Profile>>)>,
    ids: Vec<(Uuid, Arc<Flight<GameProfile>>)>,
}

impl Parked {
    fn answered(&self) -> bool {
        self.names.iter().all(|(_, f)| f.finished().is_some())
            && self.ids.iter().all(|(_, f)| f.finished().is_some())
    }

    fn answers(&self) -> Answers {
        Answers {
            names: self
                .names
                .iter()
                .map(|(k, f)| (k.clone(), f.finished().flatten()))
                .collect(),
            ids: self
                .ids
                .iter()
                .map(|(id, f)| (*id, f.finished().flatten().map(|g| account(&g))))
                .collect(),
        }
    }
}

// The answers of the lookups of the parked work that runs now.
#[derive(Default)]
struct Answers {
    names: HashMap<String, Option<Profile>>,
    ids: HashMap<Uuid, Option<Profile>>,
}

fn account(g: &GameProfile) -> Profile {
    Profile {
        uuid: g.id,
        name: g.name.clone(),
    }
}

/// The name cache.
pub(crate) struct Profiles {
    cache: Arc<Mutex<UserCache>>,
    repo: Mutex<ProfileRepository>,
    runtime: tokio::runtime::Handle,
    // Whether names go to the profile service.
    lookups: bool,
    // Whether a name without an account gets an offline one.
    offline: bool,
    flights: Mutex<HashMap<String, Arc<Flight<Profile>>>>,
    fetches: Mutex<HashMap<Uuid, Arc<Flight<GameProfile>>>>,
    // Profiles commands looked up with the time of the last question.
    kept: Mutex<HashMap<Uuid, Kept>>,
    dirty: AtomicBool,
    next_save: Mutex<Instant>,
    // Snapshot numbers.
    taken: Arc<AtomicU64>,
    written: Arc<Mutex<u64>>,
    parked: Mutex<VecDeque<Parked>>,
    answers: Mutex<Option<Answers>>,
    // Former names of joining players for the Java join message.
    former: Mutex<HashMap<Uuid, String>>,
    /// Plugins that watch the lookups.
    pub(crate) events: ProfileEvents,
}

impl Profiles {
    /// Loads usercache.json. Only offline mode falls back to offline accounts.
    pub(crate) fn open(
        dir: &Path,
        online: bool,
        proxied: bool,
        runtime: tokio::runtime::Handle,
    ) -> Arc<Self> {
        let path = dir.join("usercache.json");
        let (cache, warning) = UserCache::load(&path);
        if let Some(w) = warning {
            tracing::warn!("Failed to load profile cache {}: {w}", path.display());
        }
        Arc::new(Self {
            cache: Arc::new(Mutex::new(cache)),
            repo: Mutex::new(ProfileRepository::mojang()),
            runtime,
            lookups: online || proxied,
            offline: !online,
            flights: Mutex::default(),
            fetches: Mutex::default(),
            kept: Mutex::default(),
            dirty: AtomicBool::new(false),
            next_save: Mutex::new(Instant::now()),
            taken: Arc::default(),
            written: Arc::default(),
            parked: Mutex::default(),
            answers: Mutex::default(),
            former: Mutex::default(),
            events: ProfileEvents::default(),
        })
    }

    /// Sends later lookups to other services.
    #[cfg(test)]
    pub(crate) fn use_repository(&self, repo: ProfileRepository) {
        *self.repo.lock() = repo;
    }

    /// The cached account of a name.
    pub(crate) fn cached(&self, name: &str) -> Option<Profile> {
        let (found, changed) = self.cache.lock().get(name, now_ms());
        if changed {
            self.dirty.store(true, Ordering::Relaxed);
        }
        found
    }

    /// Adds an account for a month and saves soon after.
    pub(crate) fn add(&self, profile: Profile) {
        self.cache.lock().add(profile, now_ms());
        self.dirty.store(true, Ordering::Relaxed);
    }

    // What get answers with no lookup.
    fn without_lookup(&self, name: &str) -> Option<Option<Profile>> {
        if let Some(p) = self.cached(name) {
            return Some(Some(p));
        }
        if !self.lookups || !valid_player_name(&name_key(name)) {
            return Some(self.unknown(name));
        }
        None
    }

    // A name without an account.
    fn unknown(&self, name: &str) -> Option<Profile> {
        if !self.offline {
            return None;
        }
        let p = Profile {
            uuid: magnetite_net::offline_uuid(name),
            name: name.to_owned(),
        };
        self.add(p.clone());
        Some(p)
    }

    /// Starts the lookup of a name on the network runtime.
    pub(crate) fn start(self: &Arc<Self>, name: &str) -> Arc<Flight<Profile>> {
        let key = name_key(name);
        let mut flights = self.flights.lock();
        if let Some(f) = flights.get(&key) {
            return f.clone();
        }
        let flight = Arc::new(Flight::new());
        flights.insert(key.clone(), flight.clone());
        drop(flights);
        let repo = self.repo.lock().clone();
        let (me, f, typed) = (self.clone(), flight.clone(), name.to_owned());
        self.runtime.spawn(async move {
            let mut found = me.events.before_lookup(&typed).await;
            if found.is_none()
                && let Some((uuid, name)) = repo.find_profile_by_name(&key).await
            {
                let p = Profile { uuid, name };
                me.events.looked_up(&p).await;
                found = Some(p);
            }
            if let Some(p) = &found {
                me.add(p.clone());
            }
            let found = found.or_else(|| me.unknown(&typed));
            f.finish(found);
            me.flights.lock().remove(&key);
        });
        flight
    }

    /// Starts the session server fetch of a UUID.
    pub(crate) fn fetch(self: &Arc<Self>, id: Uuid) -> Arc<Flight<GameProfile>> {
        let mut fetches = self.fetches.lock();
        if let Some(f) = fetches.get(&id) {
            return f.clone();
        }
        let flight = Arc::new(Flight::new());
        fetches.insert(id, flight.clone());
        drop(fetches);
        let repo = self.repo.lock().clone();
        let (me, f) = (self.clone(), flight.clone());
        self.runtime.spawn(async move {
            let name = me.cache.lock().by_id(id).map(|p| p.name);
            let mut found = me.events.before_fill(id, name.as_deref()).await;
            if found.is_none()
                && let Some(profile) = repo.fetch_profile(id).await
            {
                found = Some(me.events.filled(profile).await);
            }
            f.finish(found);
            me.fetches.lock().remove(&id);
        });
        flight
    }

    /// Resolves a name.
    pub(crate) fn resolve_blocking(self: &Arc<Self>, name: &str) -> Option<Profile> {
        match self.without_lookup(name) {
            Some(known) => known,
            None => self.start(name).wait(),
        }
    }

    /// Fetches the profile of a UUID with signed textures.
    pub(crate) fn fetch_blocking(self: &Arc<Self>, id: Uuid) -> Option<GameProfile> {
        let found = self.fetch(id).wait()?;
        self.add(account(&found));
        Some(found)
    }

    // Fetches a profile unless somebody asked for it a short while ago.
    fn fetch_once(self: &Arc<Self>, id: Uuid) -> Arc<Flight<GameProfile>> {
        let now = Instant::now();
        let mut kept = self.kept.lock();
        kept.retain(|_, (asked, _)| now.duration_since(*asked) < KEEP);
        if let Some((asked, found)) = kept.get_mut(&id) {
            *asked = now;
            return found.clone();
        }
        if kept.len() >= MOST_KEPT {
            let oldest = kept.iter().min_by_key(|(_, (asked, _))| *asked);
            if let Some(id) = oldest.map(|(id, _)| *id) {
                kept.remove(&id);
            }
        }
        let found = self.fetch(id);
        kept.insert(id, (now, found.clone()));
        found
    }

    /// Looks up a profile with its textures.
    pub(crate) fn whole(self: &Arc<Self>, ask: &ProfileAsk) -> Arc<Flight<GameProfile>> {
        let name = match ask {
            ProfileAsk::Id(id) => return self.fetch_once(*id),
            ProfileAsk::Name(n) => n.clone(),
        };
        let flight = Arc::new(Flight::new());
        let (me, f) = (self.clone(), flight.clone());
        self.runtime.spawn_blocking(move || {
            let valid = valid_player_name(&name);
            let id = valid.then(|| me.resolve_blocking(&name)).flatten();
            f.finish(id.and_then(|p| me.fetch_once(p.uuid).wait()));
        });
        flight
    }

    // A name for work that cannot wait.
    fn resolve_now(self: &Arc<Self>, name: &str) -> Option<Profile> {
        if let Some(answer) = self.answer_name(name) {
            return answer;
        }
        self.without_lookup(name).unwrap_or_else(|| {
            self.start(name);
            None
        })
    }

    /// Puts a joining player in the cache.
    pub(crate) fn joined(&self, uuid: Uuid, name: &str) -> Option<String> {
        let old = self.cache.lock().by_id(uuid).map(|p| p.name);
        self.add(Profile {
            uuid,
            name: name.to_owned(),
        });
        old.filter(|old| !old.eq_ignore_ascii_case(name))
    }

    fn answer_name(&self, name: &str) -> Option<Option<Profile>> {
        self.answers
            .lock()
            .as_ref()?
            .names
            .get(&name_key(name))
            .cloned()
    }

    fn answer_id(&self, id: Uuid) -> Option<Option<Profile>> {
        self.answers.lock().as_ref()?.ids.get(&id).cloned()
    }

    fn resuming(&self) -> bool {
        self.answers.lock().is_some()
    }

    fn park(&self, job: Parked) {
        self.parked.lock().push_back(job);
    }

    fn queued(&self, queue: Queue) -> bool {
        self.parked
            .lock()
            .iter()
            .any(|p| p.who.queue() == Some(queue))
    }

    // Parked work whose lookups all answered.
    fn take_ready(&self) -> Vec<Parked> {
        let mut parked = self.parked.lock();
        let mut ready = Vec::new();
        let mut held: Vec<Queue> = Vec::new();
        let mut i = 0;
        while i < parked.len() {
            let queue = parked[i].who.queue();
            let blocked = queue.is_some_and(|q| held.contains(&q));
            if parked[i].answered() && !blocked {
                ready.extend(parked.remove(i));
                continue;
            }
            if let Some(q) = queue {
                held.push(q);
            }
            i += 1;
        }
        ready
    }

    /// Writes the file on a blocking thread when changed.
    pub(crate) fn flush(&self) {
        let now = Instant::now();
        let mut next = self.next_save.lock();
        if now < *next || !self.dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        *next = now + SAVE_EVERY;
        let (cache, taken, written) =
            (self.cache.clone(), self.taken.clone(), self.written.clone());
        self.runtime
            .spawn_blocking(move || save(&cache, &taken, &written));
    }

    /// Writes the file now.
    pub(crate) fn save_now(&self) {
        self.dirty.store(false, Ordering::Relaxed);
        save(&self.cache, &self.taken, &self.written);
    }
}

// Writes a snapshot of the cache unless a newer snapshot was written already.
fn save(cache: &Mutex<UserCache>, taken: &AtomicU64, written: &Mutex<u64>) {
    let (n, path, text) = {
        let c = cache.lock();
        let n = taken.fetch_add(1, Ordering::Relaxed) + 1;
        (n, c.path().to_owned(), c.to_json())
    };
    let mut last = written.lock();
    if *last >= n {
        return;
    }
    if let Err(e) = std::fs::write(&path, text) {
        tracing::warn!("Could not save {}: {e}", path.display());
    }
    *last = n;
}

/// Installs the resolver of a server folder.
pub(crate) fn install(game: &Game, runtime: &tokio::runtime::Handle) {
    let p = Profiles::open(
        &game.config.server_dir,
        game.config.online_mode,
        game.config.proxy.mode != magnetite_net::ProxyMode::None,
        runtime.clone(),
    );
    let _ = game.host.profiles.set(p);
}

impl Game {
    fn profiles(&self) -> Option<Arc<Profiles>> {
        self.host.profiles.get().cloned()
    }

    /// The account of a game profile argument name. A miss without waiting starts a lookup.
    pub(crate) fn command_profile(&mut self, name: &str) -> NameLookup {
        self.profiles()
            .and_then(|p| p.resolve_now(name))
            .map_or(NameLookup::Unknown, NameLookup::Found)
    }

    /// A management player by name.
    pub(crate) fn user_by_name(&self, name: &str) -> Option<Profile> {
        self.profiles()?.resolve_now(name)
    }

    /// A management player by UUID.
    pub(crate) fn user_by_id(&self, id: Uuid) -> Option<Profile> {
        let p = self.profiles()?;
        let cached = p.cache.lock().by_id(id);
        cached.or_else(|| p.answer_id(id).flatten())
    }

    // Lookups the game profile names of a line need.
    fn lookups_for(
        &self,
        p: &Arc<Profiles>,
        player: Option<i32>,
        line: &str,
    ) -> Vec<(String, Arc<Flight<Profile>>)> {
        if !p.lookups {
            return Vec::new();
        }
        let names = match player {
            Some(id) => {
                let Some(uuid) = self.views.get(&id).map(|v| v.link.uuid()) else {
                    return Vec::new();
                };
                let level = self.lists.lock().level(uuid);
                match self.exec_tree(id, level) {
                    Some(t) => magnetite_command::dispatch::profile_names(&t, line),
                    None => magnetite_command::dispatch::profile_names(
                        self.dispatcher.tree(level),
                        line,
                    ),
                }
            }
            None => magnetite_command::dispatch::profile_names(self.dispatcher.tree(4), line),
        };
        name_flights(p, names.iter().map(String::as_str))
    }

    /// Parks a line whose names need the profile service. Console lines keep their order.
    pub(crate) fn defer_for_profiles(&mut self, player: Option<i32>, line: &str) -> bool {
        let Some(p) = self.profiles() else {
            return false;
        };
        if p.resuming() {
            return false;
        }
        let names = self.lookups_for(&p, player, line);
        let behind = player.is_none() && p.queued(Queue::Console);
        if names.is_empty() && !behind {
            return false;
        }
        let who = match player {
            Some(id) => Who::Player(id, line.to_owned()),
            None => Who::Console(line.to_owned()),
        };
        p.park(Parked {
            who,
            names,
            ids: Vec::new(),
        });
        true
    }

    /// Holds an RCON command whose names need the profile service. Returns it if it may run.
    pub(crate) fn defer_rcon(&mut self, c: RconCommand) -> Option<RconCommand> {
        let Some(p) = self.profiles() else {
            return Some(c);
        };
        let line = crate::plugins::console_text(&c.line).to_owned();
        let names = self.lookups_for(&p, None, &line);
        if names.is_empty() && !p.queued(Queue::Rcon(c.peer)) {
            return Some(c);
        }
        p.park(Parked {
            who: Who::Rcon(c),
            names,
            ids: Vec::new(),
        });
        None
    }

    /// Holds a management call whose players need a lookup. Returns it if it may run now.
    pub(crate) fn defer_management(
        &mut self,
        call: Call,
        caller: u32,
        players: &[(Option<Uuid>, Option<String>)],
    ) -> Option<Call> {
        let Some(p) = self.profiles() else {
            return Some(call);
        };
        let mut names = Vec::new();
        let mut ids = Vec::new();
        for (id, name) in players {
            match (id, name) {
                (Some(id), _) => {
                    let cached = p.cache.lock().by_id(*id).is_some();
                    // Offline mode asks Mojang for nothing.
                    if !cached && p.lookups && !ids.iter().any(|(i, _)| i == id) {
                        ids.push((*id, p.fetch(*id)));
                    }
                }
                (None, Some(name)) => names.extend(name_flights(&p, [name.as_str()])),
                (None, None) => {}
            }
        }
        if names.is_empty() && ids.is_empty() && !p.queued(Queue::Management(caller)) {
            return Some(call);
        }
        p.park(Parked {
            who: Who::Management(call, caller),
            names,
            ids,
        });
        None
    }

    /// Runs parked work whose lookups answered.
    pub(crate) fn profile_lookups(&mut self) {
        let Some(p) = self.profiles() else {
            return;
        };
        for job in p.take_ready() {
            *p.answers.lock() = Some(job.answers());
            match job.who {
                Who::Console(line) => self.run_command(None, &line),
                Who::Player(id, line) => {
                    if self.views.contains_key(&id) {
                        let dim = self.dim_of(id);
                        self.enter(dim);
                        self.world.cmd.forceloaded = self.dims.cur.forced.clone();
                        self.begin_signed(id, &line);
                        self.run_command(Some(id), &line);
                        self.enter(crate::dimension::OVERWORLD);
                    }
                }
                Who::Rcon(c) => {
                    let out = self.rcon_command(&c.line, c.peer);
                    let _ = c.reply.send(out);
                }
                Who::Management(call, _) => self.management_call(call),
            }
            *p.answers.lock() = None;
        }
        self.tell_profiles();
        p.flush();
    }

    /// Puts a joining player in the name cache and gives its former name when it renamed.
    pub(crate) fn remember_profile(&self, uuid: Uuid, name: &str) -> Option<String> {
        self.host.profiles.get()?.joined(uuid, name)
    }

    /// Keeps the former name of a joining player for the Java join message.
    pub(crate) fn keep_former_name(&self, uuid: Uuid, former: String) {
        if let Some(p) = self.host.profiles.get() {
            p.former.lock().insert(uuid, former);
        }
    }

    /// Writes the name cache at the server stop.
    pub(crate) fn save_profiles(&self) {
        if let Some(p) = self.host.profiles.get() {
            p.save_now();
        }
    }
}

// Lookups the names need.
fn name_flights<'a>(
    p: &Arc<Profiles>,
    names: impl IntoIterator<Item = &'a str>,
) -> Vec<(String, Arc<Flight<Profile>>)> {
    let mut out: Vec<(String, Arc<Flight<Profile>>)> = Vec::new();
    for n in names {
        let key = name_key(n);
        if out.iter().any(|(k, _)| *k == key) || p.without_lookup(n).is_some() {
            continue;
        }
        out.push((key, p.start(n)));
    }
    out
}

fn write_found(w: &mut WireWriter, found: Option<Profile>) {
    match found {
        Some(p) => {
            let (hi, lo) = p.uuid.as_u64_pair();
            w.int(1).str(&p.name).long(hi as i64).long(lo as i64);
        }
        None => {
            w.int(0);
        }
    }
}

fn read_uuid(r: &mut WireReader<'_>) -> Result<Uuid, i32> {
    let hi = r.long().ok_or(-1)? as u64;
    let lo = r.long().ok_or(-1)? as u64;
    Ok(Uuid::from_u64_pair(hi, lo))
}

impl GameHost {
    /// The cache read call.
    pub(crate) fn profile_cache(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let p = self.profiles.get().ok_or(-1)?;
        match r.int().ok_or(-1)? {
            sub::BY_NAME => {
                let name = r.str().ok_or(-1)?;
                write_found(w, p.cache.lock().get_if_cached(name));
            }
            sub::BY_ID => {
                let id = read_uuid(r)?;
                write_found(w, p.cache.lock().by_id(id));
            }
            sub::LIST => {
                let all = p.cache.lock().entries();
                w.int(all.len() as i32);
                for e in all {
                    let (hi, lo) = e.uuid.as_u64_pair();
                    w.str(&e.name).long(hi as i64).long(lo as i64);
                }
            }
            sub::FORMER_NAME => {
                let id = read_uuid(r)?;
                match p.former.lock().remove(&id) {
                    Some(name) => {
                        w.int(1).str(&name);
                    }
                    None => {
                        w.int(0);
                    }
                }
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    /// The lookup call. It blocks while the service answers.
    pub(crate) fn profile_lookup(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let p = self.profiles.get().ok_or(-1)?;
        let name = r.str().ok_or(-1)?;
        write_found(w, p.resolve_blocking(name));
        Ok(())
    }

    /// The Paper complete call with textures. It blocks and caches the account found.
    pub(crate) fn profile_fetch(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let p = self.profiles.get().ok_or(-1)?;
        let id = read_uuid(r)?;
        let Some(found) = p.fetch_blocking(id) else {
            w.int(0);
            return Ok(());
        };
        let (hi, lo) = found.id.as_u64_pair();
        w.int(1).str(&found.name).long(hi as i64).long(lo as i64);
        write_properties(w, &found.properties);
        Ok(())
    }
}

#[cfg(test)]
#[path = "profiles_tests.rs"]
pub(crate) mod tests;
