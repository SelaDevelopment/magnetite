// World saving and loading in the vanilla layout. All disk writes run on background threads.

use crate::game::{Game, GameEntity};
use crate::plugin_gen::Helper;
use crate::plugin_things::CLOUD_PARTICLE;
use crate::poi::PoiIndex;
use crate::skies;
use anyhow::Context;
use magnetite_anvil::{
    BiomeUpgrade, ChunkStorage, Compression, DATA_VERSION, Stage, files, read_chunk_in, snapshot,
    snapshot_owned, stage_of,
};
use magnetite_command::particle::{particle_from_tag, particle_tag};
use magnetite_command::state::WaypointLook;
use magnetite_command::{Difficulty, GameMode, SpawnPlace, WorldState};
use magnetite_entity::Gone;
use magnetite_entity::nbt::{entity_from_tag, entity_state_nbt, entity_to_nbt};
use magnetite_entity::{Vec3, item_from_nbt, item_to_nbt, spawned};
use magnetite_nbt::{Compound, Tag, read_named, write_named};
use magnetite_protocol::types::MetaValue;
use magnetite_world::ChunkPos;
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const OVERWORLD: &str = "minecraft:overworld";
// Tries until a world that stays locked counts as in use.
const LOCK_TRIES: u32 = 40;
const LOCK_PAUSE: Duration = Duration::from_millis(250);
// Ticket level of a forced chunk.
const FORCED_LEVEL: i32 = 31;
/// Ticks between automatic saves.
pub(crate) const AUTOSAVE_TICKS: u64 = 6000;
/// Ticks one automatic save is spread over.
const SPREAD_TICKS: usize = 600;
// Player files an automatic save builds per tick.
const PLAYER_SAVES_PER_TICK: usize = 64;
const LEVEL_VERSION: i32 = 19133;

struct Job {
    tag: Arc<Compound>,
    keep_old: bool,
}

#[derive(Default)]
struct Pending {
    queue: VecDeque<PathBuf>,
    jobs: HashMap<PathBuf, Job>,
    // Files whose last write failed.
    failed: HashSet<PathBuf>,
    busy: bool,
    closing: bool,
}

struct WriterShared {
    state: Mutex<Pending>,
    wake: Condvar,
    idle: Condvar,
}

/// Writes gzip NBT files on a background thread.
pub(crate) struct FileWriter {
    shared: Arc<WriterShared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

fn encode_file(tag: &Compound) -> Vec<u8> {
    let mut raw = Vec::new();
    write_named(&mut raw, "", tag);
    Compression::Gzip.encode(&raw).unwrap_or_default()
}

fn decode_file(bytes: &[u8]) -> Option<Compound> {
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        Compression::Gzip.decode(bytes).ok()?
    } else {
        bytes.to_vec()
    };
    read_named(&mut raw.as_slice()).ok().map(|(_, c)| c)
}

// The tag in a file. None when there is no such file.
fn read_tag(path: &Path) -> std::io::Result<Option<Compound>> {
    let Some(bytes) = files::read(path)? else {
        return Ok(None);
    };
    let tag = decode_file(&bytes);
    tag.map(Some)
        .ok_or_else(|| std::io::Error::new(ErrorKind::InvalidData, "the NBT does not read"))
}

/// Reads a gzip or plain NBT file. A damaged one is copied first.
pub(crate) fn read_file(path: &Path) -> Option<Compound> {
    try_file(path).unwrap_or_default()
}

/// Reads a file. An error means that another try may read it.
pub(crate) fn try_file(path: &Path) -> std::io::Result<Option<Compound>> {
    read_tag(path).or_else(|e| {
        tracing::error!("could not read {}: {e}", path.display());
        if !files::is_damage(&e) {
            return Err(e);
        }
        let _ = files::set_aside(path);
        Ok(None)
    })
}

/// Reads a file and takes the copy from before its last save when it is gone or damaged.
pub(crate) fn read_saved(path: &Path) -> std::io::Result<Option<Compound>> {
    match read_tag(path) {
        Ok(Some(tag)) => return Ok(Some(tag)),
        Ok(None) => {}
        Err(e) if files::is_damage(&e) => files::set_aside(path)?,
        Err(e) => return Err(e),
    }
    let old = files::beside(path, "_old");
    match read_tag(&old) {
        Ok(Some(tag)) => {
            tracing::warn!("{} is used", old.display());
            Ok(Some(tag))
        }
        Ok(None) => Ok(None),
        Err(e) if files::is_damage(&e) => files::set_aside(&old).map(|()| None),
        Err(e) => Err(e),
    }
}

// Writes a file through a temporary name.
fn replace_file(path: &Path, tag: &Compound, keep_old: bool) -> std::io::Result<()> {
    let bytes = encode_file(tag);
    if !keep_old || !path.exists() {
        return files::replace(path, &bytes);
    }
    let new = files::beside(path, "_new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(path, files::beside(path, "_old"))?;
    std::fs::rename(&new, path)
}

impl FileWriter {
    fn new() -> Self {
        let shared = Arc::new(WriterShared {
            state: Mutex::new(Pending::default()),
            wake: Condvar::new(),
            idle: Condvar::new(),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("io-files".into())
            .spawn(move || Self::run(&s))
            .expect("file io thread");
        Self {
            shared,
            thread: Mutex::new(Some(thread)),
        }
    }

    fn run(s: &WriterShared) {
        loop {
            let (path, job) = {
                let mut st = s.state.lock();
                loop {
                    if let Some(p) = st.queue.pop_front() {
                        let job = st.jobs.get(&p).map(|j| Job {
                            tag: j.tag.clone(),
                            keep_old: j.keep_old,
                        });
                        if let Some(job) = job {
                            st.busy = true;
                            break (p, job);
                        }
                        continue;
                    }
                    if st.closing {
                        return;
                    }
                    s.wake.wait(&mut st);
                }
            };
            let saved = replace_file(&path, &job.tag, job.keep_old);
            if let Err(e) = &saved {
                tracing::error!("saving {} failed: {e}", path.display());
            }
            let mut st = s.state.lock();
            st.busy = false;
            if saved.is_ok() {
                st.failed.remove(&path);
            } else {
                st.failed.insert(path.clone());
            }
            // A newer write for the same file stays queued.
            let same = |j: &Job| Arc::ptr_eq(&j.tag, &job.tag);
            if st.jobs.get(&path).is_some_and(same) && !st.queue.contains(&path) {
                st.jobs.remove(&path);
            }
            if st.jobs.is_empty() {
                s.idle.notify_all();
            }
        }
    }

    /// Queues a file write.
    pub(crate) fn write(&self, path: PathBuf, tag: Compound, keep_old: bool) {
        let tag = Arc::new(tag);
        let mut st = self.shared.state.lock();
        if st
            .jobs
            .insert(path.clone(), Job { tag, keep_old })
            .is_none()
            || !st.queue.contains(&path)
        {
            st.queue.push_back(path);
        }
        self.shared.wake.notify_one();
    }

    /// A queued write for a path.
    pub(crate) fn queued(&self, path: &Path) -> Option<Compound> {
        self.shared
            .state
            .lock()
            .jobs
            .get(path)
            .map(|j| j.tag.as_ref().clone())
    }

    /// True when the last version of a file is on the disk.
    pub(crate) fn wrote(&self, path: &Path) -> bool {
        let st = self.shared.state.lock();
        let open = st.jobs.contains_key(path) || st.failed.contains(path);
        drop(st);
        !open && path.exists()
    }

    /// Reads a file.
    pub(crate) fn read(&self, path: &Path) -> Option<Compound> {
        if let Some(j) = self.shared.state.lock().jobs.get(path) {
            return Some(j.tag.as_ref().clone());
        }
        read_file(path)
    }

    /// Waits until every queued file is written.
    pub(crate) fn flush(&self) {
        let mut st = self.shared.state.lock();
        while !st.jobs.is_empty() || st.busy {
            self.shared.idle.wait(&mut st);
        }
    }

    fn close(&self) {
        self.flush();
        self.shared.state.lock().closing = true;
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.lock().take() {
            let _ = t.join();
        }
    }
}

/// The saves of players for reads of any thread.
pub(crate) struct SavedPlayers {
    folder: PathBuf,
    files: Arc<FileWriter>,
    ahead: Ahead<Compound>,
}

impl SavedPlayers {
    /// The file of a player.
    pub(crate) fn path(&self, uuid: uuid::Uuid) -> PathBuf {
        self.folder.join(format!("{uuid}.dat"))
    }

    /// The save of a player.
    pub(crate) fn read(&self, uuid: uuid::Uuid) -> std::io::Result<Option<Compound>> {
        let path = self.path(uuid);
        match self.files.queued(&path) {
            Some(tag) => Ok(Some(tag)),
            None => read_saved(&path),
        }
    }

    /// Every player with a save.
    pub(crate) fn all(&self) -> BTreeSet<uuid::Uuid> {
        let waiting: Vec<PathBuf> = self
            .files
            .shared
            .state
            .lock()
            .jobs
            .keys()
            .cloned()
            .collect();
        let written = std::fs::read_dir(&self.folder).into_iter().flatten();
        written
            .flatten()
            .map(|file| file.path())
            .chain(waiting)
            .filter(|path| path.parent() == Some(&*self.folder))
            .filter_map(|path| {
                path.file_name()?
                    .to_str()?
                    .strip_suffix(".dat")?
                    .parse()
                    .ok()
            })
            .collect()
    }

    /// Queues the save of a player.
    pub(crate) fn write(&self, uuid: uuid::Uuid, tag: Compound) {
        self.files.write(self.path(uuid), tag, true);
        // What a login read before is old now.
        self.ahead.forget(uuid);
    }
}

/// Player files read ahead during login.
#[derive(Clone)]
pub(crate) struct Prefetch {
    files: Arc<FileWriter>,
    map: Ahead<Compound>,
    adv: Ahead<serde_json::Value>,
}

/// Files of one kind that were read ahead.
struct Ahead<T>(Arc<Mutex<HashMap<uuid::Uuid, Slot<T>>>>);

enum Slot<T> {
    Reading,
    Read(Option<T>),
}

impl<T> Clone for Ahead<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Ahead<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T> Ahead<T> {
    // Most players whose files are kept.
    const MOST: usize = 1024;

    fn put(&self, uuid: uuid::Uuid, slot: Slot<T>) {
        let mut slots = self.0.lock();
        if slots.len() > Self::MOST {
            slots.clear();
        }
        slots.insert(uuid, slot);
    }

    // Keeps what was read unless a newer save came in between.
    fn finish(&self, uuid: uuid::Uuid, value: Option<T>) {
        if let Some(slot @ Slot::Reading) = self.0.lock().get_mut(&uuid) {
            *slot = Slot::Read(value);
        }
    }

    fn take(&self, uuid: uuid::Uuid) -> Option<Option<T>> {
        let mut slots = self.0.lock();
        match slots.remove(&uuid)? {
            Slot::Read(value) => Some(value),
            reading => {
                slots.insert(uuid, reading);
                None
            }
        }
    }

    fn forget(&self, uuid: uuid::Uuid) {
        self.0.lock().remove(&uuid);
    }
}

impl Prefetch {
    /// Starts reading the file of a player on another thread.
    pub(crate) fn start(&self, root: &Path, uuid: uuid::Uuid) {
        let ahead = self.clone();
        ahead.map.put(uuid, Slot::Reading);
        ahead.adv.put(uuid, Slot::Reading);
        let adv_path = root.join(format!("players/advancements/{uuid}.json"));
        let path = root.join(format!("players/data/{uuid}.dat"));
        let _ = std::thread::Builder::new()
            .name("player-prefetch".into())
            .spawn(move || {
                ahead
                    .adv
                    .finish(uuid, crate::textsave::read_json(&adv_path));
                let queued = ahead.files.queued(&path);
                match queued.map_or_else(|| read_saved(&path), |tag| Ok(Some(tag))) {
                    Ok(read) => ahead.map.finish(uuid, read),
                    // The join tries again and tells the player.
                    Err(_) => ahead.map.forget(uuid),
                }
            });
    }

    // Whether the files of a player were asked for.
    #[cfg(test)]
    pub(crate) fn knows(&self, uuid: uuid::Uuid) -> bool {
        self.map.0.lock().contains_key(&uuid)
    }

    /// The advancement progress read ahead for a player.
    pub(crate) fn take_adv(&self, uuid: uuid::Uuid) -> Option<Option<serde_json::Value>> {
        self.adv.take(uuid)
    }

    /// Drops the advancements that are still being read.
    pub(crate) fn forget_adv(&self, uuid: uuid::Uuid) {
        self.adv.forget(uuid);
    }
}

/// Everything about one world folder that is saved and loaded.
pub(crate) struct WorldStore {
    pub root: PathBuf,
    pub chunks: Arc<ChunkStorage>,
    pub time: Arc<AtomicI64>,
    pub files: Arc<FileWriter>,
    /// Player files read ahead during login.
    pub prefetch: Prefetch,
    /// What is written for each player.
    pub saving: crate::config::SavingSettings,
    lock: Option<File>,
    /// True when level.dat was found at startup.
    pub existed: bool,
    level: Compound,
    /// Game rules as saved.
    pub game_rules: Compound,
    weather: Compound,
    clocks: Compound,
    gen_settings: Compound,
    /// The saved generators are those the world was made with.
    known_generators: bool,
    /// The main world keeps its level data in its own folder.
    own_data: bool,
    events: Compound,
    level_name: String,
    flat: bool,
    entity_chunks: HashSet<ChunkPos>,
    queue: VecDeque<ChunkPos>,
    // Online players whose automatic save has not run yet.
    player_queue: Vec<i32>,
    compression: Compression,
    // Saved entities of kinds this server cannot run.
    opaque: HashMap<(u8, ChunkPos), Vec<Compound>>,
    // The overworld forced chunks were read.
    tickets_read: bool,
    // Threads that write and close the files of unloaded worlds by folder.
    closing: Mutex<HashMap<String, JoinHandle<()>>>,
    /// Ender pearls in the world.
    pub pearls: HashSet<i32>,
    // Dimension.
    pearl_timers: HashMap<i32, (u8, ChunkPos, u64)>,
}

// Name Magnetite leaves in the worlds it saved last.
const BRAND: &str = "magnetite";
// Data folder of the main world.
const OWN_DATA: &str = "dimensions/minecraft/overworld/data";

fn saved_data(path: &Path) -> Option<Compound> {
    read_file(path)?.get("data")?.as_compound().cloned()
}

fn wrap_data(data: &Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("data".into(), Tag::Compound(data.clone()));
    c.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
    c
}

fn long(c: &Compound, k: &str) -> Option<i64> {
    c.get(k).and_then(Tag::as_i64)
}

fn text(s: &str) -> Tag {
    Tag::String(s.to_owned())
}

fn compound(pairs: Vec<(&str, Tag)>) -> Compound {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn default_dimensions(flat: bool) -> Compound {
    let overworld = if flat {
        compound(vec![
            ("type", text("minecraft:overworld")),
            (
                "generator",
                Tag::Compound(compound(vec![
                    ("type", text("minecraft:flat")),
                    (
                        "settings",
                        Tag::Compound(compound(vec![
                            ("biome", text("minecraft:plains")),
                            ("features", Tag::from(false)),
                            ("lakes", Tag::from(false)),
                            (
                                "layers",
                                Tag::List(
                                    [
                                        ("minecraft:bedrock", 1),
                                        ("minecraft:dirt", 2),
                                        ("minecraft:grass_block", 1),
                                    ]
                                    .into_iter()
                                    .map(|(b, h)| {
                                        Tag::Compound(compound(vec![
                                            ("block", text(b)),
                                            ("height", Tag::Int(h)),
                                        ]))
                                    })
                                    .collect(),
                                ),
                            ),
                            (
                                "structure_overrides",
                                Tag::List(vec![
                                    text("minecraft:strongholds"),
                                    text("minecraft:villages"),
                                ]),
                            ),
                        ])),
                    ),
                ])),
            ),
        ])
    } else {
        noise_dimension("minecraft:overworld", "minecraft:overworld", true)
    };
    compound(vec![
        ("minecraft:overworld", Tag::Compound(overworld)),
        (
            "minecraft:the_nether",
            Tag::Compound(noise_dimension(
                "minecraft:the_nether",
                "minecraft:nether",
                true,
            )),
        ),
        (
            "minecraft:the_end",
            Tag::Compound(noise_dimension("minecraft:the_end", "minecraft:end", false)),
        ),
    ])
}

fn noise_dimension(kind: &str, settings: &str, multi_noise: bool) -> Compound {
    let source = if multi_noise {
        compound(vec![
            ("type", text("minecraft:multi_noise")),
            ("preset", text(settings)),
        ])
    } else {
        compound(vec![("type", text("minecraft:the_end"))])
    };
    compound(vec![
        ("type", text(kind)),
        (
            "generator",
            Tag::Compound(compound(vec![
                ("type", text("minecraft:noise")),
                ("settings", text(settings)),
                ("biome_source", Tag::Compound(source)),
            ])),
        ),
    ])
}

fn epoch_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// True for a folder that still has the chunks of the layout before dimensions had their own folders.
fn old_layout(root: &Path) -> bool {
    let has_regions = |dir: PathBuf| {
        std::fs::read_dir(dir).is_ok_and(|mut d| {
            d.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|e| e == "mca")))
        })
    };
    has_regions(root.join("region"))
        && !has_regions(root.join("dimensions/minecraft/overworld/region"))
}

/// Refuses a world no server of a recent version upgraded.
pub(crate) fn check_world(config: &crate::Config) -> anyhow::Result<()> {
    let root = config.server_dir.join(&config.level_name);
    anyhow::ensure!(
        !old_layout(&root),
        "The world {} was saved by an older Minecraft version. Make a backup, start it once with the vanilla {} server and --forceUpgrade, then start Magnetite again.",
        root.display(),
        magnetite_data::version::VERSION_NAME
    );
    let level = root.join("level.dat");
    let saved = read_saved(&level)
        .with_context(|| format!("The file {} could not be read", level.display()))?;
    anyhow::ensure!(
        saved.is_some() || !level.exists(),
        "The file {} is damaged. Put a backup in its place or delete it to start with new world settings.",
        level.display()
    );
    wait_for_world(&root)
}

// Waits for another server that still stops and refuses a world that stays in use.
fn wait_for_world(root: &Path) -> anyhow::Result<()> {
    let path = root.join("session.lock");
    for _ in 0..LOCK_TRIES {
        let Ok(file) = File::options().write(true).open(&path) else {
            return Ok(());
        };
        if !matches!(file.try_lock(), Err(TryLockError::WouldBlock)) {
            return Ok(());
        }
        std::thread::sleep(LOCK_PAUSE);
    }
    anyhow::bail!("The world {} is in use by another server.", root.display())
}

impl WorldStore {
    /// Opens the world folder.
    pub(crate) fn open(config: &crate::Config) -> Self {
        let root = config.server_dir.join(&config.level_name);
        let _ = std::fs::create_dir_all(&root);
        let lock = File::create(root.join("session.lock"))
            .and_then(|mut f| {
                f.write_all("\u{2603}".as_bytes())?;
                f.try_lock()
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                Ok(f)
            })
            .map_err(|e| {
                tracing::error!(
                    "world {} may be in use by another server: {e}",
                    root.display()
                );
            })
            .ok();
        let compression = Compression::from_name(&config.region_compression).unwrap_or_else(|| {
            tracing::warn!(
                "unknown region-file-compression {}",
                config.region_compression
            );
            Compression::Zlib
        });
        let dimension = root.join("dimensions/minecraft/overworld");
        let chunks = Arc::new(ChunkStorage::open(&dimension, compression));
        let level_file = read_saved(&root.join("level.dat")).unwrap_or_default();
        let existed = level_file.is_some();
        let mut level = level_file
            .and_then(|f| f.get("Data").and_then(Tag::as_compound).cloned())
            .unwrap_or_default();
        if config.hardcore && !existed {
            let mut d = Compound::new();
            d.insert("hardcore".into(), Tag::from(true));
            level.insert("difficulty_settings".into(), Tag::Compound(d));
        }
        let main = |name: &str| saved_data(&root.join(format!("data/minecraft/{name}.dat")));
        // Paper keeps the level data of every world in the folder of that world.
        let own = |name: &str| saved_data(&dimension.join(format!("data/minecraft/{name}.dat")));
        let ours = level.get("ServerBrands") == Some(&Tag::List(vec![text(BRAND)]));
        let data = |name: &str| {
            if ours {
                main(name).or_else(|| own(name))
            } else {
                own(name).or_else(|| main(name))
            }
        };
        let own_settings = own("world_gen_settings");
        let own_data = own_settings.is_some();
        let gen_settings = own_settings.or_else(|| main("world_gen_settings"));
        let gen_settings = gen_settings.unwrap_or_default();
        // Older builds saved the default generators whatever the world was made with.
        let guessed = ours
            && !dimension
                .join("data/paper/persistent_data_container.dat")
                .exists()
            && [false, true].iter().any(|&flat| {
                gen_settings.get("dimensions") == Some(&Tag::Compound(default_dimensions(flat)))
            });
        let known_generators = gen_settings.contains_key("dimensions") && !guessed;
        let files = Arc::new(FileWriter::new());
        Self {
            saving: config.saving,
            game_rules: data("game_rules").unwrap_or_default(),
            weather: data("weather").unwrap_or_default(),
            clocks: data("world_clocks").unwrap_or_default(),
            gen_settings,
            known_generators,
            own_data,
            events: data("scheduled_events").unwrap_or_default(),
            level,
            existed,
            lock,
            root,
            chunks,
            time: Arc::new(AtomicI64::new(0)),
            prefetch: Prefetch {
                files: files.clone(),
                map: Ahead::default(),
                adv: Ahead::default(),
            },
            files,
            level_name: config.level_name.clone(),
            flat: config.level_type.trim_start_matches("minecraft:") == "flat",
            entity_chunks: HashSet::new(),
            queue: VecDeque::new(),
            player_queue: Vec::new(),
            compression,
            opaque: HashMap::new(),
            tickets_read: false,
            closing: Mutex::default(),
            pearls: HashSet::new(),
            pearl_timers: HashMap::new(),
        }
    }

    fn tickets_file(&self, dim: u8) -> PathBuf {
        self.root
            .join(crate::worlds::folder(dim))
            .join("data/minecraft/chunk_tickets.dat")
    }

    /// Forced chunks of a dimension from its vanilla chunk tickets.
    pub(crate) fn read_chunk_tickets(&self, dim: u8) -> BTreeSet<[i32; 2]> {
        let mut out = BTreeSet::new();
        let Some(Tag::List(list)) = self
            .files
            .read(&self.tickets_file(dim))
            .and_then(|t| t.get("data").and_then(Tag::as_compound).cloned())
            .and_then(|d| d.get("tickets").cloned())
        else {
            return out;
        };
        for t in list.iter().filter_map(Tag::as_compound) {
            let forced = t.get("type").and_then(Tag::as_str) == Some("minecraft:forced");
            if let (true, Some(Tag::IntArray(p))) = (forced, t.get("chunk_pos"))
                && p.len() == 2
            {
                out.insert([p[0], p[1]]);
            }
        }
        out
    }

    /// Queues the chunk tickets of a dimension.
    pub(crate) fn write_chunk_tickets(&self, dim: u8, forced: &BTreeSet<[i32; 2]>) {
        let path = self.tickets_file(dim);
        if forced.is_empty() && !path.exists() && self.files.queued(&path).is_none() {
            return;
        }
        let tickets = forced
            .iter()
            .map(|p| {
                Tag::Compound(compound(vec![
                    ("chunk_pos", Tag::IntArray(p.to_vec())),
                    ("type", text("minecraft:forced")),
                    ("level", Tag::Int(FORCED_LEVEL)),
                ]))
            })
            .collect();
        let data = compound(vec![("tickets", Tag::List(tickets))]);
        self.files.write(path, wrap_data(&data), false);
    }

    /// Opens the region files of another dimension by its folder.
    pub(crate) fn open_dimension(&self, folder: &str) -> Arc<ChunkStorage> {
        // Two writers must never share a file.
        let closing = self.closing.lock().remove(folder);
        if let Some(t) = closing {
            let _ = t.join();
        }
        let dir = self.root.join(folder);
        Arc::new(ChunkStorage::open(&dir, self.compression))
    }

    /// Writes and closes the files of an unloaded world without holding up the caller.
    pub(crate) fn close_dimension(
        &self,
        folder: String,
        chunks: Arc<ChunkStorage>,
        pois: PoiIndex,
    ) {
        let mut closing = self.closing.lock();
        closing.retain(|_, t| !t.is_finished());
        let work = move || {
            chunks.flush();
            drop(pois);
        };
        // The files close right here when no thread starts.
        if let Ok(t) = std::thread::Builder::new()
            .name("io-close".into())
            .spawn(work)
        {
            closing.insert(folder, t);
        }
    }

    // Waits until the files of every unloaded world are closed.
    fn wait_for_closed(&self) {
        let closing = std::mem::take(&mut *self.closing.lock());
        for t in closing.into_values() {
            let _ = t.join();
        }
    }

    /// Swaps the per world save state with another world.
    pub(crate) fn swap_world(
        &mut self,
        chunks: &mut Arc<ChunkStorage>,
        entity_chunks: &mut HashSet<ChunkPos>,
        queue: &mut VecDeque<ChunkPos>,
    ) {
        std::mem::swap(&mut self.chunks, chunks);
        std::mem::swap(&mut self.entity_chunks, entity_chunks);
        std::mem::swap(&mut self.queue, queue);
    }

    /// Forgets the unread entities kept for a world that unloads without saving.
    pub(crate) fn forget_kept(&mut self, dim: u8) {
        self.opaque.retain(|(d, _), _| *d != dim);
    }

    /// Sets the hardcore flag level.dat saves next time.
    pub(crate) fn set_saved_hardcore(&mut self, on: bool) {
        let entry = self
            .level
            .entry("difficulty_settings".into())
            .or_insert_with(|| Tag::Compound(Compound::new()));
        if let Tag::Compound(d) = entry {
            d.insert("hardcore".into(), Tag::from(on));
        }
    }

    /// True when level.dat says the world is hardcore.
    pub(crate) fn saved_hardcore(&self) -> bool {
        self.level
            .get("difficulty_settings")
            .and_then(Tag::as_compound)
            .and_then(|d| d.get("hardcore"))
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
    }

    /// The world seed saved with the world.
    pub(crate) fn saved_seed(&self) -> Option<i64> {
        long(&self.gen_settings, "seed")
    }

    /// How a saved world makes one of its dimensions.
    pub(crate) fn plan(&self, key: &str) -> Option<crate::worlds::Plan> {
        let folder = self.root.join(crate::worlds::folder_of_key(key));
        let own = saved_data(&folder.join("data/minecraft/world_gen_settings.dat"));
        let main = self.known_generators.then_some(&self.gen_settings);
        crate::worlds::Plan::read(own.as_ref().or(main)?, key)
    }

    /// Keeps how the dimensions of a world are made.
    pub(crate) fn set_generators(&mut self, worlds: &crate::worlds::Worlds) {
        if self.known_generators {
            return;
        }
        let mut dimensions = default_dimensions(false);
        for d in worlds.defs.values() {
            if d.source == crate::worlds::Source::Vanilla {
                dimensions.insert(d.key.clone(), d.stem_tag());
            }
            if d.id == 0 {
                let structures = Tag::from(d.structures);
                self.gen_settings
                    .insert("generate_structures".into(), structures);
            }
        }
        self.gen_settings
            .insert("dimensions".into(), Tag::Compound(dimensions));
    }

    /// The files of the worlds.
    pub(crate) fn world_files(&self) -> crate::world_identity::WorldFiles {
        crate::world_identity::WorldFiles {
            root: self.root.clone(),
            files: self.files.clone(),
        }
    }

    /// Moves saved level settings into the world state.
    pub(crate) fn apply(&self, w: &mut WorldState) {
        self.load_command_state(w);
        crate::borders::load(&self.root, &self.level, &mut w.cmd);
        let l = &self.level;
        if let Some(seed) = self.saved_seed() {
            w.seed = seed;
        }
        w.game_time = long(l, "Time").unwrap_or(0);
        if let Some(m) = long(l, "GameType").and_then(|v| GameMode::from_id(v as u8)) {
            w.default_game_mode = m;
        }
        if let Some(d) = l.get("difficulty_settings").and_then(Tag::as_compound)
            && let Some(d) = d
                .get("difficulty")
                .and_then(Tag::as_str)
                .and_then(Difficulty::parse)
        {
            w.difficulty = d;
        }
        w.difficulty_locked = l
            .get("difficulty_settings")
            .and_then(Tag::as_compound)
            .and_then(|d| d.get("locked"))
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0);
        if let Some(s) = l.get("spawn").and_then(Tag::as_compound) {
            if let Some(Tag::IntArray(p)) = s.get("pos")
                && p.len() == 3
            {
                w.spawn = [p[0], p[1], p[2]];
            }
            let f = |k: &str| s.get(k).and_then(Tag::as_f64).unwrap_or(0.0) as f32;
            w.spawn_rot = [f("yaw"), f("pitch")];
            let dim = s.get("dimension").and_then(Tag::as_str);
            if let Some(dim) = dim.filter(|d| *d != OVERWORLD) {
                w.respawn = Some(SpawnPlace {
                    dim: dim.to_owned(),
                    pos: w.spawn,
                    rot: w.spawn_rot,
                });
                // The overworld keeps its own spawn beside it.
                if let Some(Tag::IntArray(p)) = l.get("mm_spawn")
                    && p.len() == 3
                {
                    w.spawn = [p[0], p[1], p[2]];
                }
                w.spawn_rot = [0.0; 2];
            }
        }
        if self.clocks.contains_key(OVERWORLD) {
            w.clocks = skies::read_clocks(&self.clocks);
        } else {
            // Older worlds keep the time of day in the level data.
            w.set_day_time(long(l, "DayTime").unwrap_or(w.game_time));
        }
        // The weather saved data.
        w.weather = if self.weather.is_empty() {
            skies::read_weather(l, ["clearWeatherTime", "rainTime", "thunderTime"])
        } else {
            skies::read_weather(&self.weather, skies::TIMERS)
        };
    }

    fn put_level(&mut self, w: &WorldState) {
        let l = &mut self.level;
        l.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
        l.insert(
            "Version".into(),
            Tag::Compound(compound(vec![
                ("Name", text(magnetite_data::version::VERSION_NAME)),
                ("Id", Tag::Int(DATA_VERSION)),
                ("Snapshot", Tag::from(false)),
                ("Series", text("main")),
            ])),
        );
        l.insert("version".into(), Tag::Int(LEVEL_VERSION));
        let mut history = match l.get("version_history") {
            Some(Tag::List(h)) => h.clone(),
            _ => Vec::new(),
        };
        if history.last() != Some(&Tag::Int(DATA_VERSION)) {
            history.push(Tag::Int(DATA_VERSION));
        }
        l.insert("version_history".into(), Tag::List(history));
        l.insert("LevelName".into(), text(&self.level_name));
        l.insert("GameType".into(), Tag::Int(w.default_game_mode.id() as i32));
        l.insert("Time".into(), Tag::Long(w.game_time));
        l.insert("LastPlayed".into(), Tag::Long(epoch_millis()));
        l.insert("initialized".into(), Tag::from(true));
        l.insert("WasModded".into(), Tag::from(false));
        l.insert("ServerBrands".into(), Tag::List(vec![text(BRAND)]));
        l.entry("allowCommands".into()).or_insert(Tag::from(true));
        let hardcore = l
            .get("difficulty_settings")
            .and_then(Tag::as_compound)
            .and_then(|d| d.get("hardcore").cloned())
            .unwrap_or(Tag::from(false));
        l.insert(
            "difficulty_settings".into(),
            Tag::Compound(compound(vec![
                ("difficulty", text(w.difficulty.name())),
                ("hardcore", hardcore),
                ("locked", Tag::from(w.difficulty_locked)),
            ])),
        );
        let (dim, pos, [yaw, pitch]) = match &w.respawn {
            Some(r) => {
                l.insert("mm_spawn".into(), Tag::IntArray(w.spawn.to_vec()));
                (r.dim.as_str(), r.pos, r.rot)
            }
            None => {
                l.shift_remove("mm_spawn");
                (OVERWORLD, w.spawn, w.spawn_rot)
            }
        };
        l.insert(
            "spawn".into(),
            Tag::Compound(compound(vec![
                ("dimension", text(dim)),
                ("pos", Tag::IntArray(pos.to_vec())),
                ("yaw", Tag::Float(yaw)),
                ("pitch", Tag::Float(pitch)),
            ])),
        );
        if let Some(of) = l.get_mut("paperSpawnDimension") {
            *of = text(dim);
        }
        l.entry("DataPacks".into()).or_insert_with(|| {
            Tag::Compound(compound(vec![
                ("Enabled", Tag::List(vec![text("vanilla")])),
                (
                    "Disabled",
                    Tag::List(
                        [
                            "minecart_improvements",
                            "redstone_experiments",
                            "trade_rebalance",
                        ]
                        .iter()
                        .map(|s| text(s))
                        .collect(),
                    ),
                ),
            ]))
        });
    }

    fn put_saved_data(&mut self, w: &WorldState) {
        let (clocks, weather) = w.sky_of(OVERWORLD);
        skies::write_weather(&weather, &mut self.weather);
        skies::write_clocks(&clocks, &mut self.clocks);
        self.gen_settings.insert("seed".into(), Tag::Long(w.seed));
        self.gen_settings
            .entry("generate_structures".into())
            .or_insert(Tag::from(true));
        self.gen_settings
            .entry("bonus_chest".into())
            .or_insert(Tag::from(false));
        let flat = self.flat;
        self.gen_settings
            .entry("dimensions".into())
            .or_insert_with(|| Tag::Compound(default_dimensions(flat)));
        self.events
            .entry("events".into())
            .or_insert(Tag::List(Vec::new()));
    }

    // Loads game rules, scoreboard, boss bars, border, schedules and command storage.
    fn load_command_state(&self, w: &mut WorldState) {
        w.cmd.rules.load_nbt(&self.game_rules);
        let dir = self.root.join("data/minecraft");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return;
        };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = n.strip_suffix(".dat") else {
                continue;
            };
            let ours = matches!(
                stem,
                "scoreboard" | "custom_boss_events" | "random_sequences" | "magnetite_datapacks"
            ) || stem.starts_with("command_storage_");
            if let (true, Some(d)) = (ours, saved_data(&e.path())) {
                w.cmd.load_saved(stem, &d);
            }
        }
        if !self.events.is_empty() {
            w.cmd.load_saved("scheduled_events", &self.events);
        }
    }

    /// Queues level.dat and the saved data files for the current world state.
    pub(crate) fn save_level(&mut self, w: &WorldState) {
        crate::borders::save(&self.root, &self.files, &w.cmd);
        for (name, tag) in w.cmd.saved() {
            if name == "game_rules" {
                for (k, v) in tag {
                    self.game_rules.insert(k, v);
                }
            } else if name == "scheduled_events" {
                self.events = tag;
            } else {
                let path = self.root.join(format!("data/minecraft/{name}.dat"));
                self.files.write(path, wrap_data(&tag), false);
            }
        }
        self.time.store(w.game_time, Ordering::Relaxed);
        self.put_level(w);
        self.put_saved_data(w);
        let mut root = Compound::new();
        root.insert("Data".into(), Tag::Compound(self.level.clone()));
        self.files.write(self.root.join("level.dat"), root, true);
        let data = self.root.join("data/minecraft");
        for (name, tag) in [
            ("game_rules", &self.game_rules),
            ("weather", &self.weather),
            ("world_clocks", &self.clocks),
            ("world_gen_settings", &self.gen_settings),
            ("scheduled_events", &self.events),
        ] {
            let name = format!("{name}.dat");
            if self.own_data {
                let own = self.root.join(OWN_DATA).join("minecraft").join(&name);
                self.files.write(own, wrap_data(tag), false);
            }
            self.files.write(data.join(name), wrap_data(tag), false);
        }
        if self.own_data {
            self.put_overrides(w);
        }
    }

    // The settings Paper keeps beside the level data of the main world.
    fn put_overrides(&self, w: &WorldState) {
        let path = self.root.join(OWN_DATA).join("paper/level_overrides.dat");
        let saved = self.files.read(&path);
        let mut o = crate::worlds::unwrap(saved).unwrap_or_default();
        if let Some(d) = self.level.get("difficulty_settings") {
            o.insert("difficulty_settings".into(), d.clone());
        }
        o.insert(
            "spawn".into(),
            Tag::Compound(compound(vec![
                ("pos", Tag::IntArray(w.spawn.to_vec())),
                ("yaw", Tag::Float(w.spawn_rot[0])),
                ("pitch", Tag::Float(w.spawn_rot[1])),
            ])),
        );
        o.insert("game_time".into(), Tag::Long(w.game_time));
        o.insert(
            "game_type".into(),
            Tag::Int(w.default_game_mode.id() as i32),
        );
        o.insert("initialized".into(), Tag::from(true));
        self.files.write(path, wrap_data(&o), false);
    }

    fn player_path(&self, uuid: uuid::Uuid) -> PathBuf {
        self.root.join(format!("players/data/{uuid}.dat"))
    }

    /// Saved data of a player.
    pub(crate) fn read_player(&self, uuid: uuid::Uuid) -> std::io::Result<Option<Compound>> {
        let path = self.player_path(uuid);
        // A write still queued is newer than anything on disk.
        if let Some(t) = self.files.queued(&path) {
            return Ok(Some(t));
        }
        let read = match self.prefetch.map.take(uuid) {
            Some(read) => Ok(read),
            None => read_saved(&path),
        };
        if let Err(e) = &read {
            tracing::error!("could not read {}: {e}", path.display());
        }
        read
    }

    /// Saved data of a player that stays read ahead.
    pub(crate) fn peek_player(&self, uuid: uuid::Uuid) -> std::io::Result<Option<Compound>> {
        let saved = self.read_player(uuid)?;
        self.prefetch.map.put(uuid, Slot::Read(saved.clone()));
        Ok(saved)
    }

    /// The player saves for reads of any thread.
    pub(crate) fn saved_players(&self) -> SavedPlayers {
        SavedPlayers {
            folder: self.root.join("players/data"),
            files: self.files.clone(),
            ahead: self.prefetch.map.clone(),
        }
    }

    /// Queues the saved data of a player.
    pub(crate) fn write_player(&self, uuid: uuid::Uuid, tag: Compound) {
        self.saved_players().write(uuid, tag);
    }

    /// Waits for every queued write.
    pub(crate) fn flush(&self) {
        self.wait_for_closed();
        self.chunks.flush();
        self.files.flush();
        crate::textsave::flush();
    }

    /// Flushes and stops the IO threads.
    pub(crate) fn close(&mut self) {
        self.wait_for_closed();
        self.chunks.close();
        self.files.close();
        self.lock = None;
    }
}

// Places advancements of a player measure from.
const PLACES: [&str; 2] = ["entered_nether_pos", "last_explosion_impact_pos"];

fn doubles(v: [f64; 3]) -> Tag {
    Tag::List(v.iter().map(|&d| Tag::Double(d)).collect())
}

/// Equipment slots of the player inventory by index.
const EQUIPMENT: [(usize, &str); 5] = [
    (36, "feet"),
    (37, "legs"),
    (38, "chest"),
    (39, "head"),
    (40, "offhand"),
];

/// Saved data of a player.
pub(crate) fn player_to_nbt(e: &GameEntity) -> Option<Compound> {
    let p = e.player()?;
    let mut tag = Compound::new();
    tag.insert("DataVersion".into(), Tag::Int(DATA_VERSION));
    tag.insert("Pos".into(), doubles([e.pos.x, e.pos.y, e.pos.z]));
    tag.insert("Motion".into(), doubles([e.vel.x, e.vel.y, e.vel.z]));
    tag.insert(
        "Rotation".into(),
        Tag::List(vec![Tag::Float(e.yaw), Tag::Float(e.pitch)]),
    );
    tag.insert("UUID".into(), uuid_tag(&e.uuid));
    tag.insert("Dimension".into(), text(crate::dimension::name(e.dim)));
    tag.insert("OnGround".into(), Tag::from(e.on_ground));
    tag.insert("fall_distance".into(), Tag::Double(e.fall_distance));
    tag.insert("playerGameType".into(), Tag::Int(p.game_mode.id() as i32));
    let previous = p.host.record()[crate::host::field::PREVIOUS_GAME_MODE];
    tag.insert("previousPlayerGameType".into(), Tag::Int(previous as i32));
    let rec = p.host.record();
    let flags = rec[crate::host::field::FLAGS];
    let speed = |i: usize| f64::from_bits(rec[i] as u64) as f32;
    let mode = p.game_mode;
    tag.insert(
        "abilities".into(),
        Tag::Compound(compound(vec![
            (
                "invulnerable",
                Tag::from(matches!(mode, GameMode::Creative | GameMode::Spectator)),
            ),
            ("flying", Tag::from(flags & crate::host::flag::FLYING != 0)),
            (
                "mayfly",
                Tag::from(flags & crate::host::flag::ALLOW_FLIGHT != 0),
            ),
            ("instabuild", Tag::from(mode == GameMode::Creative)),
            (
                "mayBuild",
                Tag::from(mode != GameMode::Adventure && mode != GameMode::Spectator),
            ),
            ("flySpeed", Tag::Float(speed(crate::host::field::FLY_SPEED))),
            (
                "walkSpeed",
                Tag::Float(speed(crate::host::field::WALK_SPEED)),
            ),
        ])),
    );
    let mut items = Vec::new();
    for (i, stack) in p.inventory.slots.iter().enumerate().take(36) {
        if !stack.is_empty() {
            let mut c = item_to_nbt(stack);
            c.insert("Slot".into(), Tag::Byte(i as i8));
            items.push(Tag::Compound(c));
        }
    }
    tag.insert("Inventory".into(), Tag::List(items));
    let mut equipment = Compound::new();
    for (i, name) in EQUIPMENT {
        if let Some(stack) = p.inventory.slots.get(i).filter(|s| !s.is_empty()) {
            equipment.insert(name.into(), Tag::Compound(item_to_nbt(stack)));
        }
    }
    if !equipment.is_empty() {
        tag.insert("equipment".into(), Tag::Compound(equipment));
    }
    tag.insert(
        "SelectedItemSlot".into(),
        Tag::Int(p.inventory.selected as i32),
    );
    for (key, at) in PLACES.into_iter().zip(p.adv.saved_places()) {
        if let Some(at) = at {
            tag.insert(key.into(), doubles(at));
        }
    }
    crate::survival::save(e, &mut tag);
    crate::plugin_player::save(e, &mut tag);
    crate::containers::save(e, &mut tag);
    Some(tag)
}

/// A uuid saved as four ints.
pub(crate) fn uuid_tag(id: &uuid::Uuid) -> Tag {
    let b = id.as_u128();
    Tag::IntArray(vec![
        (b >> 96) as i32,
        (b >> 64) as i32,
        (b >> 32) as i32,
        b as i32,
    ])
}

/// The uuid of four saved ints.
pub(crate) fn read_uuid(t: &Tag) -> Option<uuid::Uuid> {
    match t {
        Tag::IntArray(v) if v.len() == 4 => Some(uuid::Uuid::from_u128(
            v.iter()
                .fold(0u128, |a, &x| (a << 32) | u128::from(x as u32)),
        )),
        _ => None,
    }
}

/// A vanilla cloud may name a base potion.
pub(crate) fn resolve_cloud(
    e: &mut magnetite_entity::Entity<std::convert::Infallible>,
    tag: &Compound,
) {
    resolve_cloud_potion(e, tag);
    let Some(own) = tag.get("custom_particle").and_then(Tag::as_compound) else {
        return;
    };
    if let Some(magnetite_entity::Ext::Cloud(c)) = e.ext_mut() {
        // Without usable options the cloud shows its potion.
        let shown = particle_from_tag(own).unwrap_or_else(|| {
            let color = magnetite_protocol::types::ParticleOptions::Color(c.color);
            magnetite_protocol::types::Particle::named("minecraft:entity_effect", color)
        });
        c.particle = shown.kind;
        e.meta.init(CLOUD_PARTICLE, MetaValue::Particle(shown));
    }
}

fn resolve_cloud_potion(
    e: &mut magnetite_entity::Entity<std::convert::Infallible>,
    tag: &Compound,
) {
    let Some(Tag::Compound(pc)) = tag.get("potion_contents") else {
        return;
    };
    if !pc.contains_key("potion") || !matches!(e.ext(), Some(magnetite_entity::Ext::Cloud(_))) {
        return;
    }
    let mut item = Compound::new();
    item.insert("id".into(), Tag::from("minecraft:lingering_potion"));
    item.insert("count".into(), Tag::Int(1));
    let mut comps = Compound::new();
    comps.insert(
        "minecraft:potion_contents".into(),
        Tag::Compound(pc.clone()),
    );
    item.insert("components".into(), Tag::Compound(comps));
    let Some(stack) = item_from_nbt(&item) else {
        return;
    };
    let scale = tag
        .get("potion_duration_scale")
        .and_then(Tag::as_f64)
        .map_or(1.0, |v| v as f32);
    let mut specs = crate::vehicles::potions::effects_of(&stack);
    for s in &mut specs {
        let name = magnetite_data::registries::MOB_EFFECT
            .name(s.effect as u32)
            .unwrap_or("");
        if !matches!(
            name,
            "minecraft:instant_health" | "minecraft:instant_damage"
        ) {
            s.duration = (s.duration as f32 * scale) as i32;
        }
    }
    let color = crate::vehicles::potions::color_of(&stack, &specs);
    let particle = match e.ext_mut() {
        Some(magnetite_entity::Ext::Cloud(c)) => {
            c.effects = specs;
            c.color = color;
            c.particle
        }
        _ => return,
    };
    e.meta.init(
        magnetite_data::entity_data::area_effect_cloud::DATA_PARTICLE.index,
        magnetite_protocol::types::MetaValue::Particle(magnetite_protocol::types::Particle {
            kind: particle,
            options: magnetite_protocol::types::ParticleOptions::Color(color),
        }),
    );
}

fn read3(tag: &Compound, key: &str) -> Option<[f64; 3]> {
    let Tag::List(l) = tag.get(key)? else {
        return None;
    };
    let v = |i: usize| match l.get(i)? {
        Tag::Double(d) => Some(*d),
        Tag::Float(f) => Some(*f as f64),
        o => o.as_i64().map(|v| v as f64),
    };
    Some([v(0)?, v(1)?, v(2)?])
}

/// Dimension saved with a player.
pub(crate) fn saved_dimension(tag: &Compound) -> Option<u8> {
    crate::dimension::from_name(tag.get("Dimension")?.as_str()?)
}

/// Position saved with a player.
pub(crate) fn saved_pos(tag: &Compound) -> Option<[f64; 3]> {
    read3(tag, "Pos")
}

/// Yaw and pitch saved with a player.
pub(crate) fn saved_turn(tag: &Compound) -> Option<[f32; 2]> {
    let Tag::List(r) = tag.get("Rotation")? else {
        return None;
    };
    match r.as_slice() {
        [yaw, pitch] => Some([yaw.as_f64()? as f32, pitch.as_f64()? as f32]),
        _ => None,
    }
}

/// Game mode saved with a player.
pub(crate) fn saved_game_mode(tag: &Compound) -> Option<GameMode> {
    GameMode::from_id(long(tag, "playerGameType")? as u8)
}

/// Previous game mode id saved with a player.
pub(crate) fn saved_previous_mode(tag: &Compound) -> i32 {
    long(tag, "previousPlayerGameType").map_or(-1, |v| v as i32)
}

/// Puts a joining player where a plugin wants it.
pub(crate) fn put_player(e: &mut GameEntity, place: magnetite_net::configure::Place) {
    e.pos = Vec3::from_array(place.pos);
    e.start_way();
    e.chunk = e.chunk_of_pos();
    [e.yaw, e.pitch] = place.turn;
    e.head_yaw = e.yaw;
    e.body_yaw = e.yaw;
}

/// Applies saved player data to a new player entity.
pub(crate) fn apply_player(e: &mut GameEntity, tag: &Compound) {
    if let Some([x, y, z]) = read3(tag, "Pos") {
        e.pos = Vec3::new(x, y, z);
        e.start_way();
        e.chunk = e.chunk_of_pos();
    }
    if let Some([x, y, z]) = read3(tag, "Motion") {
        e.vel = Vec3::new(x, y, z);
    }
    if let Some([yaw, pitch]) = saved_turn(tag) {
        e.yaw = yaw;
        e.pitch = pitch;
        e.head_yaw = yaw;
        e.body_yaw = yaw;
    }
    e.on_ground = tag.get("OnGround").and_then(Tag::as_i64) == Some(1);
    if let Some(d) = tag.get("fall_distance").and_then(Tag::as_f64) {
        e.fall_distance = d;
    }
    if let Some(p) = e.player_mut()
        && let Some(a) = tag.get("abilities").and_then(Tag::as_compound)
    {
        let on = |k: &str| a.get(k).and_then(Tag::as_i64) == Some(1);
        let mut st = p.host.state.lock();
        for (i, k) in [
            (crate::host::field::FLY_SPEED, "flySpeed"),
            (crate::host::field::WALK_SPEED, "walkSpeed"),
        ] {
            if let Some(v) = a.get(k).and_then(Tag::as_f64) {
                st[i] = v.to_bits() as i64;
            }
        }
        drop(st);
        p.host.set_flag(crate::host::flag::FLYING, on("flying"));
        p.host
            .set_flag(crate::host::flag::ALLOW_FLIGHT, on("mayfly"));
    }
    if let Some(p) = e.player_mut() {
        p.inventory.selected = (long(tag, "SelectedItemSlot").unwrap_or(0) as usize).min(8);
        // Plugins read the slot from here.
        p.host
            .held
            .store(p.inventory.selected as i32, Ordering::Relaxed);
        p.adv.load_places(PLACES.map(|k| read3(tag, k)));
        if let Some(Tag::List(items)) = tag.get("Inventory") {
            for it in items {
                let Some(c) = it.as_compound() else { continue };
                let (Some(slot), Some(stack)) = (long(c, "Slot"), item_from_nbt(c)) else {
                    continue;
                };
                // Older saves keep armor and the off hand in the list with these slots.
                let index = match slot {
                    100..=103 => slot - 64,
                    -106 => 40,
                    s => s,
                };
                if let Some(dst) = usize::try_from(index)
                    .ok()
                    .and_then(|i| p.inventory.slots.get_mut(i))
                {
                    *dst = stack;
                }
            }
        }
        if let Some(Tag::Compound(eq)) = tag.get("equipment") {
            for (i, name) in EQUIPMENT {
                if let Some(stack) = eq
                    .get(name)
                    .and_then(Tag::as_compound)
                    .and_then(item_from_nbt)
                {
                    p.inventory.slots[i] = stack;
                }
            }
        }
        *p.host.inventory.lock() = p.inventory.slots.clone();
    }
    crate::survival::load(e, tag);
    crate::plugin_player::load(e, tag);
    crate::containers::load(e, tag);
}

/// Writes the command tags of an entity as the vanilla Tags list.
pub(crate) fn put_tags(tag: &mut Compound, tags: Vec<String>) {
    if !tags.is_empty() {
        tag.insert(
            "Tags".into(),
            Tag::List(tags.into_iter().map(Tag::String).collect()),
        );
    }
}

/// Reads the Tags list of saved entity data.
pub(crate) fn read_tags(tag: &Compound) -> std::collections::BTreeSet<String> {
    match tag.get("Tags") {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(|t| t.as_str().map(str::to_owned))
            .collect(),
        _ => Default::default(),
    }
}

/// Writes the locator bar icon of a player or mob.
pub(crate) fn put_icon(tag: &mut Compound, icon: Option<&WaypointLook>) {
    let Some((color, style)) = icon else {
        return;
    };
    let mut c = Compound::new();
    if let Some(rgb) = color {
        c.insert("color".into(), Tag::Int(rgb | !0xff_ffff));
    }
    let style = style.as_deref().unwrap_or(crate::waypoints::DEFAULT_STYLE);
    c.insert("style".into(), Tag::from(style));
    tag.insert("locator_bar_icon".into(), Tag::Compound(c));
}

/// Reads the locator bar icon of a player or mob.
pub(crate) fn read_icon(tag: &Compound) -> WaypointLook {
    let Some(c) = tag.get("locator_bar_icon").and_then(Tag::as_compound) else {
        return (None, None);
    };
    let color = c.get("color").and_then(Tag::as_i64);
    let style = c.get("style").and_then(Tag::as_str);
    (
        color.map(|v| v as i32 & 0xff_ffff),
        style
            .filter(|s| *s != crate::waypoints::DEFAULT_STYLE)
            .map(str::to_owned),
    )
}

/// Noise biomes a flat world gives a chunk that was never saved.
pub(crate) fn flat_noise(
    generator: &magnetite_world::FlatGenerator,
    dim: u8,
) -> impl Fn(ChunkPos) -> Option<Vec<u32>> + Sync + use<> {
    let (biome, height) = (generator.biome(), magnetite_data::dims::height_of(dim).1);
    move |_| Some(vec![biome; (height.max(0) as usize >> 2) * 16])
}

/// Reads a chunk of a dimension and its entities from disk.
pub(crate) fn load_or_generate(
    chunks: &ChunkStorage,
    (dim, seed): (u8, i64),
    pos: ChunkPos,
    time: i64,
    (make, fallback): (
        impl FnOnce() -> magnetite_world::Chunk,
        &dyn Fn(ChunkPos) -> Option<Vec<u32>>,
    ),
) -> (magnetite_world::Chunk, Vec<Compound>) {
    let saved = chunks.load_raw(pos).ok().flatten();
    if let Some(tag) = saved.as_ref().filter(|t| magnetite_anvil::is_ancient(t)) {
        chunks.set_aside(pos, tag);
    }
    if let Some(tag) = saved.filter(|t| stage_of(t) == Some(Stage::Full)) {
        let (min_y, height) = magnetite_data::dims::height_of(dim);
        // Chunks saved before block biomes read their neighbours.
        let neighbour = |p: ChunkPos| {
            chunks
                .neighbour_noise_biomes(p, min_y, height)
                .or_else(|| fallback(p))
        };
        let upgrade = BiomeUpgrade {
            zoom_seed: magnetite_worldgen::biome::obfuscate_seed(seed),
            neighbour: &neighbour,
        };
        match read_chunk_in(&tag, pos, time, dim, &upgrade) {
            Ok(c) => {
                chunks.trust(pos);
                let entities = chunks.load_entities(pos).unwrap_or_default();
                chunks.set_loaded_biomes(pos, Some(c.column_biomes()));
                return (c, entities);
            }
            Err(e) => {
                tracing::warn!("chunk {} {} is corrupt, making it again: {e}", pos.x, pos.z);
                chunks.set_aside(pos, &tag);
            }
        }
    }
    let c = make();
    chunks.set_loaded_biomes(pos, Some(c.column_biomes()));
    (c, Vec::new())
}

// Notes the blocks of a held chunk from before blending.
fn note_held_old(chunks: &ChunkStorage, c: &magnetite_world::Chunk) {
    if let Some(h) = magnetite_anvil::HeldOld::of(c) {
        chunks.set_held_old(c.pos, Some((c.border_edits(), Arc::new(h))));
    }
}

// Raider types that save a raid link.
fn is_raider(name: &str) -> bool {
    matches!(
        name,
        "minecraft:evoker"
            | "minecraft:illusioner"
            | "minecraft:pillager"
            | "minecraft:ravager"
            | "minecraft:vindicator"
            | "minecraft:witch"
    )
}

impl Game {
    /// Adds the entities saved with chunks that were just loaded.
    pub(crate) fn spawn_saved_entities(&mut self, list: Vec<(ChunkPos, Vec<Compound>)>) {
        let mut knots = Vec::new();
        for (pos, tags) in list {
            if tags.is_empty() {
                continue;
            }
            self.store.entity_chunks.insert(pos);
            let dim = self.dims.active;
            for tag in tags {
                if self.spawn_saved_entity(&tag, None, &mut knots).is_none() {
                    let kind = tag.get("id").and_then(Tag::as_str).unwrap_or("");
                    tracing::debug!("keeping saved entity {kind} that is not simulated");
                    self.store.opaque.entry((dim, pos)).or_default().push(tag);
                }
            }
        }
        self.restore_knots(knots);
    }

    // Adds one saved entity and the passengers saved inside it.
    pub(crate) fn spawn_saved_entity(
        &mut self,
        tag: &Compound,
        vehicle: Option<i32>,
        knots: &mut Vec<[i32; 3]>,
    ) -> Option<i32> {
        use magnetite_worldgen::structure::level::FRESH_KEY;
        let fresh = tag.contains_key(FRESH_KEY).then(|| {
            let mut t = tag.clone();
            t.shift_remove(FRESH_KEY);
            t
        });
        let tag = fresh.as_ref().unwrap_or(tag);
        let kind = tag.get("id").and_then(Tag::as_str).unwrap_or("");
        let id = self.entities.reserve_for(kind);
        let mut e = entity_from_tag(tag, id)?;
        resolve_cloud(&mut e, tag);
        e.guess_spawn_reason();
        let company = match fresh {
            Some(_) => crate::mob_world::finalize_mob(
                self,
                &mut e,
                crate::spawning::rules::Reason::Structure,
            ),
            None => Vec::new(),
        };
        if let Some(magnetite_entity::LeashSave::Knot(p)) = e.leash_save {
            knots.push(p);
        }
        let uuid = e.uuid;
        {
            // A saved entity that loads fires no item spawn or launch event.
            let _quiet = crate::spawn_hooks::loading();
            self.add_entity(spawned(e));
        }
        self.world.cmd.set_tags(uuid, read_tags(tag));
        self.world.cmd.set_icon(uuid, read_icon(tag));
        self.link_loaded(id, tag);
        if let Some(v) = vehicle {
            if let Some(e) = self.entities.get_mut(id) {
                e.vehicle = Some(v);
            }
            if let Some(v) = self.entities.get_mut(v) {
                v.passengers.push(id);
            }
        }
        if let Some(Tag::List(list)) = tag.get("Passengers") {
            for p in list.iter().filter_map(Tag::as_compound) {
                self.spawn_saved_entity(p, Some(id), knots);
            }
        }
        self.apply_effects(company);
        Some(id)
    }

    // Vanilla saves no leash knots.
    fn restore_knots(&mut self, mut knots: Vec<[i32; 3]>) {
        knots.sort_unstable();
        knots.dedup();
        for p in knots {
            let chunk = ChunkPos::new(p[0] >> 4, p[2] >> 4);
            let ids: Vec<i32> = match self.chunks.get_mut(&chunk) {
                Some(c) => c.inner_mut().entities.clone(),
                None => continue,
            };
            let found = ids.iter().any(|&id| {
                self.entities.get(id).is_some_and(|k| {
                    matches!(k.ext(), Some(magnetite_entity::Ext::Knot))
                        && [
                            k.pos.x.floor() as i32,
                            k.pos.y.floor() as i32,
                            k.pos.z.floor() as i32,
                        ] == p
                })
            });
            if !found {
                let id = self.entities.reserve_id();
                let k = magnetite_entity::new_knot(id, p, magnetite_entity::entity_rng());
                let _quiet = crate::spawn_hooks::loading();
                self.add_entity(spawned(k));
            }
        }
    }

    // Online player with a uuid.
    fn player_by_uuid(&self, uuid: uuid::Uuid) -> Option<i32> {
        self.views.keys().copied().find(|&id| {
            // Safe because loading runs in a phase where no stage touches entities.
            unsafe { self.entities.get_shared(id) }.is_some_and(|e| e.uuid == uuid)
        })
    }

    // Links a loaded entity to its owner and its raid.
    fn link_loaded(&mut self, id: i32, tag: &Compound) {
        let Some((name, thing, tamable)) = self.entities.get(id).map(|e| {
            (
                e.kind.name,
                e.thing().is_some(),
                magnetite_entity::mob::nbt::is_tamable(e.kind.name),
            )
        }) else {
            return;
        };
        let key = if name == "minecraft:tnt" {
            "owner"
        } else {
            "Owner"
        };
        let owner = tag
            .get(key)
            .and_then(read_uuid)
            .and_then(|u| self.player_by_uuid(u));
        if let (Some(o), Some(e)) = (owner, self.entities.get_mut(id)) {
            if thing && let Some(t) = e.thing_mut() {
                t.owner = Some(o);
                t.owner_is_player = true;
            } else if tamable && let Some(m) = e.mob_mut() {
                m.x.owner = Some(o);
            }
        }
        if name == "minecraft:ender_pearl" {
            self.store.pearls.insert(id);
        }
        if is_raider(name)
            && let Some(raid) = tag.get("RaidId").and_then(Tag::as_i64)
        {
            let wave = tag.get("Wave").and_then(Tag::as_i64).unwrap_or(0) as i32;
            let leader = tag
                .get("PatrolLeader")
                .and_then(Tag::as_i64)
                .is_some_and(|v| v != 0);
            let dim = self.dim_of(id);
            if self.raids.rejoin(dim, raid as i32, wave, id, leader)
                && let Some(m) = self.entities.get_mut(id).and_then(|e| e.mob_mut())
            {
                m.x.raid = Some(Default::default());
            }
        }
    }

    // Uuid of a live entity.
    fn uuid_of(&self, id: i32) -> Option<uuid::Uuid> {
        // Safe because saving runs in a phase where no stage touches entities.
        unsafe { self.entities.get_shared(id) }.map(|e| e.uuid)
    }

    /// Saved form of one entity with its tags, owner and raid.
    pub(crate) fn entity_save_nbt(&self, id: i32) -> Option<Compound> {
        // Safe because saving and commands run where no stage touches entities.
        let e = unsafe { self.entities.get_shared(id) }?;
        Some(self.finish_save(e, entity_to_nbt(e)?))
    }

    /// Data of any entity with its tags, owner and raid.
    pub(crate) fn entity_any_nbt(&self, id: i32) -> Option<Compound> {
        // Safe because the callers run in the main window with no stage running.
        let e = unsafe { self.entities.get_shared(id) }?;
        if e.is_player() {
            return self.command_nbt(id);
        }
        Some(self.finish_save(e, entity_state_nbt(e)))
    }

    // Adds the tags, owner and raid of an entity.
    pub(crate) fn finish_save(&self, e: &GameEntity, mut tag: Compound) -> Compound {
        put_tags(&mut tag, self.world.cmd.tags_of(&e.uuid));
        put_icon(&mut tag, self.world.cmd.waypoint_icons.get(&e.uuid));
        if tag.contains_key("custom_particle")
            && let Some(MetaValue::Particle(p)) = e.meta.get(CLOUD_PARTICLE)
            && let Some(own) = particle_tag(p)
        {
            tag.insert("custom_particle".into(), Tag::Compound(own));
        }
        if let Some(o) = e.thing().and_then(|t| t.owner)
            && let Some(u) = self.uuid_of(o)
        {
            let key = if e.kind.name == "minecraft:tnt" {
                "owner"
            } else {
                "Owner"
            };
            tag.insert(key.into(), uuid_tag(&u));
        }
        if let Some(m) = e.mob() {
            if magnetite_entity::mob::nbt::is_tamable(e.kind.name)
                && !tag.contains_key("Owner")
                && let Some(u) = m.x.owner.and_then(|o| self.uuid_of(o))
            {
                tag.insert("Owner".into(), uuid_tag(&u));
            }
            if e.kind.name == "minecraft:vex"
                && let Some(u) = m.x.owner.and_then(|o| self.uuid_of(o))
            {
                tag.insert("owner".into(), uuid_tag(&u));
            }
            if is_raider(e.kind.name)
                && let Some((raid, wave, leader)) = self.raids.membership(e.id)
            {
                tag.insert("RaidId".into(), Tag::Int(raid));
                tag.insert("Wave".into(), Tag::Int(wave));
                tag.insert("CanJoinRaid".into(), Tag::from(true));
                if leader {
                    tag.insert("PatrolLeader".into(), Tag::from(true));
                }
            }
        }
        tag
    }

    // Shared read of an entity.
    fn held(&self, id: i32) -> Option<&GameEntity> {
        // Safe because saving, joins and quits run where no stage touches entities.
        unsafe { self.entities.get_shared(id) }
    }

    // Players among the passengers of an entity.
    fn player_riders(&self, id: i32) -> usize {
        self.held(id).map_or(0, |e| {
            e.passengers
                .iter()
                .map(|&p| {
                    usize::from(self.held(p).is_some_and(|r| r.is_player())) + self.player_riders(p)
                })
                .sum()
        })
    }

    // The entity at the bottom of a stack of riders.
    fn root_vehicle(&self, id: i32) -> i32 {
        let mut root = id;
        while let Some(v) = self.held(root).and_then(|e| e.vehicle) {
            root = v;
        }
        root
    }

    // True for a mount with one player aboard and for an ender pearl of an online player.
    fn saved_with_player(&self, id: i32) -> bool {
        let Some(e) = self.held(id) else {
            return false;
        };
        if e.kind.name == "minecraft:ender_pearl" {
            return e
                .thing()
                .and_then(|t| t.owner)
                .is_some_and(|o| self.views.contains_key(&o));
        }
        e.vehicle.is_none() && !e.passengers.is_empty() && self.player_riders(id) == 1
    }

    // Dimension whose chunks list an entity.
    fn dim_holding(&self, id: i32) -> u8 {
        let Some(chunk) = self.held(id).map(|e| e.chunk) else {
            return self.dims.active;
        };
        for d in self.loaded_dims() {
            let listed = self
                .chunk_map_of(d)
                .and_then(|m| m.get(&chunk))
                .is_some_and(|c| {
                    // Safe because this runs where no stage holds chunks.
                    unsafe { c.get() }.entities.contains(&id)
                });
            if listed {
                return d;
            }
        }
        self.dims.active
    }

    // The vehicle stack a player rides with exactly one player aboard.
    fn put_root_vehicle(&self, e: &GameEntity, tag: &mut Compound) {
        let Some(vehicle) = e.vehicle else {
            return;
        };
        let root = self.root_vehicle(vehicle);
        if self.player_riders(root) != 1 {
            return;
        }
        let (Some(attach), Some(entity)) = (self.uuid_of(vehicle), self.entity_tree_nbt(root))
        else {
            return;
        };
        let mut rv = Compound::new();
        rv.insert("Attach".into(), uuid_tag(&attach));
        rv.insert("Entity".into(), Tag::Compound(entity));
        tag.insert("RootVehicle".into(), Tag::Compound(rv));
    }

    // Ender pearls a player threw that are still flying.
    fn put_pearls(&self, player: i32, tag: &mut Compound) {
        let mut ids: Vec<i32> = self.store.pearls.iter().copied().collect();
        ids.sort_unstable();
        let list: Vec<Tag> = ids
            .into_iter()
            .filter(|&p| {
                self.held(p).is_some_and(|e| {
                    !e.removed
                        && e.kind.name == "minecraft:ender_pearl"
                        && e.thing().and_then(|t| t.owner) == Some(player)
                })
            })
            .filter_map(|p| {
                let mut t = self.entity_save_nbt(p)?;
                let dim = crate::dimension::name(self.dim_holding(p));
                t.insert("ender_pearl_dimension".into(), text(dim));
                Some(Tag::Compound(t))
            })
            .collect();
        if !list.is_empty() {
            tag.insert("ender_pearls".into(), Tag::List(list));
        }
    }

    // Places vanilla ender pearl tickets for pearls of online owners.
    fn pearl_tickets(&mut self) {
        if self.store.pearls.is_empty() {
            self.store.pearl_timers.clear();
            return;
        }
        let tick = self.tick;
        let mut ids: Vec<i32> = self.store.pearls.iter().copied().collect();
        ids.sort_unstable();
        for p in ids {
            let Some(e) = self.held(p) else {
                continue;
            };
            if e.removed {
                continue;
            }
            let (owner, uuid) = e.thing().map_or((None, None), |t| (t.owner, t.owner_uuid));
            let online = owner.filter(|o| self.views.contains_key(o));
            // A pearl finds its owner by uuid anywhere among the online players.
            match (online, uuid) {
                (Some(_), _) => {}
                (None, Some(u)) if tick.is_multiple_of(20) => {
                    let Some(o) = self.player_by_uuid(u) else {
                        continue;
                    };
                    if let Some(t) = self.entities.get_mut(p).and_then(|e| e.thing_mut()) {
                        t.owner = Some(o);
                        t.owner_is_player = true;
                    }
                }
                _ => continue,
            }
            let Some(chunk) = self.held(p).map(|e| e.chunk) else {
                continue;
            };
            let dim = self.dim_holding(p);
            let due = self
                .store
                .pearl_timers
                .get(&p)
                .is_none_or(|&(d, c, next)| d != dim || c != chunk || next <= tick);
            if due {
                self.store.pearl_timers.insert(p, (dim, chunk, tick + 39));
                if let Some(x) = self.extra_of(dim) {
                    x.pearl_tickets.insert(chunk, tick + 40);
                }
            }
        }
        let pearls = &self.store.pearls;
        self.store.pearl_timers.retain(|p, _| pearls.contains(p));
    }

    // Forgets pearls that landed or left the world.
    fn prune_pearls(&mut self) {
        let gone: Vec<i32> = self
            .store
            .pearls
            .iter()
            .copied()
            .filter(|&p| {
                self.held(p)
                    .is_none_or(|e| e.removed || e.kind.name != "minecraft:ender_pearl")
            })
            .collect();
        for p in gone {
            self.store.pearls.remove(&p);
        }
    }

    // An entity with a uuid in the chunk at a position.
    fn loaded_with_uuid(&mut self, pos: Vec3, uuid: uuid::Uuid) -> Option<i32> {
        let chunk = ChunkPos::of_block(pos.x, pos.z);
        self.ensure_chunk(chunk);
        let ids = self.chunks.get_mut(&chunk)?.inner_mut().entities.clone();
        ids.into_iter()
            .find(|&id| self.held(id).is_some_and(|e| e.uuid == uuid))
    }

    // An entity with a uuid in a stack of riders.
    fn in_stack(&self, root: i32, uuid: uuid::Uuid) -> Option<i32> {
        let e = self.held(root)?;
        if e.uuid == uuid {
            return Some(root);
        }
        e.passengers.iter().find_map(|&p| self.in_stack(p, uuid))
    }

    // Removes a stack of riders without drops.
    fn remove_stack(&mut self, root: i32) {
        let riders = self
            .held(root)
            .map(|e| e.passengers.clone())
            .unwrap_or_default();
        for r in riders {
            if !self.held(r).is_some_and(|e| e.is_player()) {
                self.remove_stack(r);
            }
        }
        self.remove_entity(root, Gone::PlayerQuit);
    }

    /// Puts back the mount and the flying ender pearls saved with a joining player.
    pub(crate) fn restore_player_links(&mut self, id: i32, saved: &Compound, mount: bool) {
        let uuid = self.held(id).map(|e| e.uuid);
        if mount
            && let Some(Tag::Compound(rv)) = saved.get("RootVehicle")
            && let Some(Tag::Compound(entity)) = rv.get("Entity")
        {
            let attach = rv.get("Attach").and_then(read_uuid);
            let pos = magnetite_entity::nbt::entity_pos(entity);
            // A world saved by an older server may still hold the mount in its chunk.
            let existing = match (pos, entity.get("UUID").and_then(read_uuid)) {
                (Some(p), Some(u)) => self.loaded_with_uuid(p, u),
                _ => None,
            };
            let root = existing.or_else(|| {
                let mut knots = Vec::new();
                let r = self.spawn_saved_entity(entity, None, &mut knots);
                self.restore_knots(knots);
                r
            });
            if let Some(root) = root {
                let target = attach.and_then(|u| self.in_stack(root, u));
                if let Some(v) = target {
                    crate::vehicles::apply(
                        self,
                        magnetite_entity::VehicleOp::Mount {
                            passenger: id,
                            vehicle: v,
                            force: true,
                        },
                    );
                }
                if self.held(id).and_then(|e| e.vehicle).is_none() {
                    tracing::warn!("could not put a player back on its saved mount");
                    self.remove_stack(root);
                }
            }
        }
        let Some(Tag::List(list)) = saved.get("ender_pearls") else {
            return;
        };
        for t in list.iter().filter_map(Tag::as_compound) {
            let Some(dim) = t
                .get("ender_pearl_dimension")
                .and_then(Tag::as_str)
                .and_then(crate::dimension::from_name)
            else {
                continue;
            };
            let mut tag = t.clone();
            tag.shift_remove("ender_pearl_dimension");
            let spawned = self
                .with_dim(dim, |g| {
                    let mut knots = Vec::new();
                    g.spawn_saved_entity(&tag, None, &mut knots)
                })
                .flatten();
            let Some(p) = spawned else {
                tracing::warn!(
                    "could not spawn a saved ender pearl in {}",
                    crate::dimension::name(dim)
                );
                continue;
            };
            if let Some(th) = self.entities.get_mut(p).and_then(|e| e.thing_mut()) {
                th.owner = Some(id);
                th.owner_is_player = true;
                th.owner_uuid = uuid;
            }
            self.store.pearls.insert(p);
        }
    }

    /// Takes the mount and the flying pearls of a leaving player out of the world.
    pub(crate) fn drop_player_links(&mut self, id: i32) {
        if let Some(v) = self.held(id).and_then(|e| e.vehicle) {
            let root = self.root_vehicle(v);
            if self.player_riders(root) == 1 {
                crate::vehicles::apply(
                    self,
                    magnetite_entity::VehicleOp::Dismount { passenger: id },
                );
                self.remove_stack(root);
            }
        }
        let mine: Vec<i32> = self
            .store
            .pearls
            .iter()
            .copied()
            .filter(|&p| self.held(p).and_then(|e| e.thing()).and_then(|t| t.owner) == Some(id))
            .collect();
        for p in mine {
            let dim = self.dim_holding(p);
            self.with_dim(dim, |g| g.remove_entity(p, Gone::PlayerQuit));
            self.store.pearls.remove(&p);
        }
        self.prune_pearls();
    }

    // Saved form of an entity with its passengers nested inside.
    pub(crate) fn entity_tree_nbt(&self, id: i32) -> Option<Compound> {
        // Safe because saving runs in a phase where no stage touches entities.
        let e = unsafe { self.entities.get_shared(id) }?;
        let mut tag = self.entity_save_nbt(id)?;
        let riders: Vec<Tag> = e
            .passengers
            .iter()
            .filter_map(|&p| self.entity_tree_nbt(p))
            .map(Tag::Compound)
            .collect();
        if !riders.is_empty() {
            tag.insert("Passengers".into(), Tag::List(riders));
        }
        Some(tag)
    }

    /// Entities of a loaded chunk in the saved format.
    fn chunk_entities_nbt(&mut self, pos: ChunkPos, unloading: bool) -> Vec<Compound> {
        let ids: Vec<i32> = match self.chunks.get_mut(&pos) {
            Some(c) => c.inner_mut().entities.clone(),
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for id in ids {
            // Riders are saved in their vehicle. Safe as no stage runs while saving.
            if unsafe { self.entities.get_shared(id) }.is_none_or(|e| e.vehicle.is_some()) {
                continue;
            }
            // A mount and the pearls of an online player are saved with the player.
            if !unloading && self.saved_with_player(id) {
                continue;
            }
            if let Some(tag) = self.entity_tree_nbt(id) {
                out.push(tag);
            }
        }
        if let Some(kept) = self.store.opaque.get(&(self.dims.active, pos)) {
            out.extend(kept.iter().cloned());
        }
        out
    }

    /// Queues the entity file of a chunk.
    fn save_chunk_entities(&mut self, pos: ChunkPos, unloading: bool) {
        let list = self.chunk_entities_nbt(pos, unloading);
        if list.is_empty() {
            if self.store.entity_chunks.remove(&pos) {
                self.store.chunks.save_entities(pos, list);
            }
        } else {
            self.store.entity_chunks.insert(pos);
            self.store.chunks.save_entities(pos, list);
        }
    }

    /// Saves one loaded chunk and its entities without unloading it.
    fn save_loaded_chunk(&mut self, pos: ChunkPos) {
        // Light a large plugin edit still owes lands before the chunk is written.
        self.flush_light();
        self.keep_blend_heights(pos);
        let time = self.world.game_time;
        if let Some(cell) = self.chunks.get_mut(&pos) {
            let chunk = cell.inner_mut();
            if chunk.unsaved {
                chunk.unsaved = false;
                self.store.chunks.save_chunk(snapshot(chunk, time));
            }
        }
        self.save_chunk_entities(pos, false);
    }

    /// Notes changed block biomes of held chunks.
    pub(crate) fn biomes_changed<'a>(&self, touched: impl IntoIterator<Item = &'a ChunkPos>) {
        for pos in touched {
            if let Some(c) = self.chunks.get(pos) {
                // Safe because biome edits run where no stage holds chunks.
                let biomes = unsafe { c.get() }.column_biomes();
                self.store.chunks.set_loaded_biomes(*pos, Some(biomes));
            }
        }
    }

    // Writes the ores new neighbours left in held chunks.
    pub(crate) fn land_ores(&mut self) {
        let Some(cg) = &self.chunkgen else { return };
        for (pos, ores) in cg.take_ores() {
            let Some(cell) = self.chunks.get_mut(&pos) else {
                continue;
            };
            let chunk = cell.inner_mut();
            for ([x, y, z], state) in ores {
                chunk.land_block((x & 15) as usize, y, (z & 15) as usize, state);
            }
        }
    }

    /// Saves changed chunks at the edge of the world.
    pub(crate) fn sync_edge_chunks(&mut self, wanted: &[ChunkPos]) {
        let Some(cg) = self.chunkgen.clone() else {
            return;
        };
        let mut near: Vec<ChunkPos> = wanted
            .iter()
            .flat_map(|c| {
                (-2..=2).flat_map(move |x| (-2..=2).map(move |z| ChunkPos::new(c.x + x, c.z + z)))
            })
            .collect();
        near.sort_unstable_by_key(|p| (p.x, p.z));
        near.dedup();
        near.retain(|p| {
            let cell = self.chunks.get_mut(p);
            cell.is_some_and(|c| c.inner_mut().unsaved)
        });
        if near.is_empty() {
            return;
        }
        let edge = cg.beside_missing(near);
        if edge.is_empty() {
            return;
        }
        self.land_ores();
        for p in edge {
            self.save_loaded_chunk(p);
        }
    }

    /// Copies the blocks of changed chunks from before blending.
    pub(crate) fn sync_old_chunks(&mut self) {
        for (pos, edits) in self.store.chunks.held_old_list() {
            let Some(cell) = self.chunks.get_mut(&pos) else {
                self.store.chunks.set_held_old(pos, None);
                continue;
            };
            let chunk = cell.inner_mut();
            if chunk.border_edits() != edits {
                note_held_old(&self.store.chunks, chunk);
            }
        }
    }

    // Puts the heights blending found for a held old chunk into its save data.
    fn keep_blend_heights(&mut self, pos: ChunkPos) {
        let Some(h) = self.chunkgen.as_ref().and_then(|cg| cg.blend_heights(pos)) else {
            return;
        };
        if let Some(cell) = self.chunks.get_mut(&pos)
            && let Some(b) = cell.inner_mut().meta.blending_data.as_mut()
        {
            magnetite_anvil::set_blend_heights(b, &h);
        }
    }

    /// Unloads a chunk after telling plugins. They may leave its blocks unsaved.
    pub(crate) fn drop_chunk(&mut self, pos: ChunkPos, save: bool) {
        self.chunk_entities_event(pos, false);
        let kept = crate::plugin_events::chunk_unload(self.dims.active, pos.x, pos.z);
        if !(save && kept)
            && let Some(c) = self.chunks.get_mut(&pos)
        {
            c.inner_mut().unsaved = false;
        }
        self.unload_chunk(pos);
    }

    /// Saves and drops a chunk that left the view of every player.
    pub(crate) fn unload_chunk(&mut self, pos: ChunkPos) {
        self.flush_light_near(pos);
        let ids: Vec<i32> = match self.chunks.get_mut(&pos) {
            Some(c) => c.inner_mut().entities.clone(),
            None => return,
        };
        if ids
            .iter()
            .any(|&id| self.entities.get(id).is_some_and(|e| e.is_player()))
        {
            return;
        }
        self.save_chunk_entities(pos, true);
        self.store.opaque.remove(&(self.dims.active, pos));
        for id in ids {
            self.remove_entity(id, Gone::Unload);
        }
        self.keep_blend_heights(pos);
        self.beacons_go_out(pos);
        let Some(mut cell) = self.chunks.remove(&pos) else {
            return;
        };
        self.dims.cur.pois.remove_chunk(pos);
        let time = self.world.game_time;
        let chunk = std::mem::replace(cell.inner_mut(), magnetite_world::Chunk::new(pos, 0));
        if let Some(cg) = &self.chunkgen {
            cg.release(&chunk);
        }
        if chunk.unsaved {
            self.store.chunks.save_chunk(snapshot_owned(chunk, time));
        }
        // Generation reads the save from here on.
        self.store.chunks.set_loaded_biomes(pos, None);
        self.store.chunks.set_held_old(pos, None);
    }

    // Every beacon of a chunk goes out when the chunk does.
    fn beacons_go_out(&mut self, pos: ChunkPos) {
        let Some(cell) = self.chunks.get_mut(&pos) else {
            return;
        };
        let c = cell.inner_mut();
        let all = c.block_entities.iter();
        let beacons = all.filter(|(_, be)| be.kind == "minecraft:beacon");
        for at in beacons.map(|(&key, _)| c.key_pos(key)) {
            magnetite_block::asks::beacon_state(at, false);
        }
    }

    /// Saves one online player unless a plugin keeps it from the disk.
    pub(crate) fn save_player(&self, id: i32) {
        // Safe because this runs in a phase where no stage touches entities.
        let e = unsafe { self.entities.get_shared(id) };
        if e.is_some_and(|e| e.persists()) {
            self.write_player(id);
        }
    }

    /// Saved data of one online player.
    pub(crate) fn write_player(&self, id: i32) {
        // Safe because this runs in a phase where no stage touches entities.
        let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
            return;
        };
        let saving = self.store.saving;
        if saving.player_data
            && let Some(mut tag) = player_to_nbt(e)
        {
            put_tags(&mut tag, self.world.cmd.tags_of(&e.uuid));
            put_icon(&mut tag, self.world.cmd.waypoint_icons.get(&e.uuid));
            self.host.put_pdc(&e.uuid, &mut tag);
            self.put_root_vehicle(e, &mut tag);
            self.put_pearls(id, &mut tag);
            self.store.write_player(e.uuid, tag);
        }
        if saving.stats {
            crate::stats::save(&self.store.root, e);
        }
        if saving.advancements {
            crate::advancements::save(&self.store.root, e);
        }
    }

    /// Queues everything that is not saved yet for a full save.
    pub(crate) fn save_everything(&mut self, flush: bool) -> bool {
        // Each world fires its save event before it saves.
        crate::plugin_events::world_save(self.dims.active);
        self.management_save(false);
        let ids: Vec<i32> = self.views.keys().copied().collect();
        for id in ids {
            self.save_player(id);
        }
        self.store.save_level(&self.world);
        self.dims.cur.pois.save_all();
        self.save_maps();
        let all: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        for pos in all {
            self.save_loaded_chunk(pos);
        }
        self.store.queue.clear();
        if let Some(cg) = &self.chunkgen {
            cg.save_frontier();
        }
        self.save_portal_index();
        self.store
            .write_chunk_tickets(self.dims.active, &self.dims.cur.forced);
        self.save_other_worlds(flush);
        self.save_world_data();
        if flush {
            self.store.flush();
        }
        self.management_save(true);
        true
    }

    // Saves the nether and the end.
    fn save_other_worlds(&mut self, flush: bool) {
        if self.dims.active != 0 {
            return;
        }
        for d in self.loaded_dims() {
            if d == 0 || !self.enter(d) {
                continue;
            }
            crate::plugin_events::world_save(d);
            self.dims.cur.pois.save_all();
            let all: Vec<ChunkPos> = self.chunks.keys().copied().collect();
            for pos in all {
                self.save_loaded_chunk(pos);
            }
            if let Some(cg) = &self.chunkgen {
                cg.save_frontier();
            }
            self.save_portal_index();
            self.store
                .write_chunk_tickets(self.dims.active, &self.dims.cur.forced);
            if flush {
                self.store.flush();
            }
        }
        self.enter(0);
    }

    pub(crate) fn save_on_stop(&mut self) {
        self.save_everything(false);
        for d in self.loaded_dims() {
            if d != 0 && self.enter(d) {
                if let Some(cg) = &self.chunkgen {
                    cg.finish(&mut Helper::new(self, cg));
                }
                self.store.chunks.flush();
            }
        }
        self.enter(0);
        if let Some(cg) = &self.chunkgen {
            cg.finish(&mut Helper::new(self, cg));
        }
        self.store.flush();
        self.store.close();
        tracing::info!("world saved");
    }

    /// Runs the automatic save.
    pub(crate) fn save_tick(&mut self) {
        self.store
            .time
            .store(self.world.game_time, Ordering::Relaxed);
        if self.dims.active == 0 {
            self.pearl_tickets();
        }
        if !self.store.tickets_read && self.dims.active == 0 {
            self.store.tickets_read = true;
            let forced = self.store.read_chunk_tickets(0);
            if !forced.is_empty() {
                self.world.cmd.forceloaded = forced.clone();
                self.dims.cur.forced = forced;
            }
            // Worlds with forced chunks load at startup and stay loaded.
            let others: Vec<u8> = self
                .worlds
                .defs
                .keys()
                .copied()
                .filter(|&d| d != 0)
                .collect();
            for d in others {
                if !self.store.read_chunk_tickets(d).is_empty() {
                    self.enter(d);
                }
            }
            self.enter(0);
        }
        if self.tick.is_multiple_of(AUTOSAVE_TICKS) && self.autosaves_here() {
            self.dims.cur.pois.save_all();
            if self.dims.active == 0 {
                self.store.player_queue = self.views.keys().copied().collect();
                self.store.save_level(&self.world);
                self.save_maps();
                self.prune_pearls();
            } else {
                self.save_portal_index();
            }
            // Every world fires its own save event.
            crate::plugin_events::world_save(self.dims.active);
            self.store
                .write_chunk_tickets(self.dims.active, &self.dims.cur.forced);
            if let Some(cg) = &self.chunkgen {
                cg.save_frontier();
            }
            let mut all: Vec<ChunkPos> = self.chunks.keys().copied().collect();
            all.sort_unstable();
            self.store.queue = all.into();
        }
        if self.dims.active == 0 && !self.store.player_queue.is_empty() {
            let at = self
                .store
                .player_queue
                .len()
                .saturating_sub(PLAYER_SAVES_PER_TICK);
            let ids = self.store.player_queue.split_off(at);
            // Each player's files only read the world.
            let game = &*self;
            let save = |i: usize| game.save_player(ids[i]);
            self.lattice.pool().each(ids.len(), save);
        }
        let n = self.store.queue.len();
        if n == 0 {
            return;
        }
        for _ in 0..n.div_ceil(SPREAD_TICKS).max(4).min(n) {
            let Some(pos) = self.store.queue.pop_front() else {
                break;
            };
            self.save_loaded_chunk(pos);
        }
    }
}

#[cfg(test)]
#[path = "storage_paper_tests.rs"]
mod paper_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_command::clock::Clock;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("magnetite-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_file_that_did_not_save_does_not_count_as_written() {
        let dir = temp("failed");
        let w = FileWriter::new();
        let tag = || compound(vec![("v", Tag::Int(1))]);
        let path = dir.join("a.dat");
        // A folder in its place keeps the file from being written.
        std::fs::create_dir_all(path.join("inside")).unwrap();
        w.write(path.clone(), tag(), false);
        w.flush();
        assert!(!w.wrote(&path));
        std::fs::remove_dir_all(&path).unwrap();
        w.write(path.clone(), tag(), false);
        w.flush();
        assert!(w.wrote(&path));
        w.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_writer_replaces_and_reads_queued() {
        let dir = temp("files");
        let w = FileWriter::new();
        let path = dir.join("a/b.dat");
        let t1 = compound(vec![("v", Tag::Int(1))]);
        let t2 = compound(vec![("v", Tag::Int(2))]);
        w.write(path.clone(), t1, true);
        w.write(path.clone(), t2.clone(), true);
        assert_eq!(w.read(&path), Some(t2.clone()));
        w.flush();
        assert_eq!(read_file(&path).as_ref(), Some(&t2));
        // A damaged save gives way to the one before it and stays beside it.
        replace_file(&path, &t2, true).unwrap();
        std::fs::write(&path, b"cut").unwrap();
        assert_eq!(read_saved(&path).unwrap().as_ref(), Some(&t2));
        assert_eq!(
            std::fs::read(files::beside(&path, ".damaged")).unwrap(),
            b"cut"
        );
        std::fs::remove_file(&path).unwrap();
        assert!(read_saved(&path).unwrap().is_some());
        assert!(
            read_saved(&path.with_file_name("other.dat"))
                .unwrap()
                .is_none()
        );
        w.write(path.clone(), compound(vec![("v", Tag::Int(3))]), true);
        w.flush();
        assert!(dir.join("a/b.dat_old").exists());
        w.close();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_login_never_loads_data_older_than_the_last_save() {
        let dir = temp("ahead");
        let config = crate::Config {
            server_dir: dir.clone(),
            ..Default::default()
        };
        let store = WorldStore::open(&config);
        let id = uuid::Uuid::from_u128(7);
        let data = |v: i32| compound(vec![("v", Tag::Int(v))]);
        store.write_player(id, data(1));
        store.flush();
        store.prefetch.start(&store.root, id);
        let read = |s: &Slot<Compound>| matches!(s, Slot::Read(_));
        while !store.prefetch.map.0.lock().get(&id).is_some_and(read) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // The player who was still online is saved after the read.
        store.write_player(id, data(2));
        store.flush();
        assert_eq!(store.read_player(id).unwrap(), Some(data(2)));
        // A read that ends after the save counts for nothing.
        store.prefetch.map.put(id, Slot::Reading);
        store.write_player(id, data(3));
        store.prefetch.map.finish(id, Some(data(2)));
        store.flush();
        assert_eq!(store.read_player(id).unwrap(), Some(data(3)));
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_number_that_equals_nothing_still_counts_as_written() {
        let dir = temp("nan");
        let w = FileWriter::new();
        let path = dir.join("a.dat");
        w.write(
            path.clone(),
            compound(vec![("v", Tag::Double(f64::NAN))]),
            false,
        );
        w.close();
        assert!(path.exists());
        assert!(w.queued(&path).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn level_settings_roundtrip() {
        let dir = temp("level");
        let config = crate::Config {
            server_dir: dir.clone(),
            ..Default::default()
        };
        let mut store = WorldStore::open(&config);
        assert!(!store.existed);
        let nether = SpawnPlace {
            dim: "minecraft:the_nether".to_owned(),
            pos: [1, 64, 2],
            rot: [90.0, 0.0],
        };
        let w = WorldState {
            seed: -77,
            game_time: 1234,
            clocks: [
                Clock {
                    ticks: 5678,
                    rate: 0.5,
                    paused: true,
                    ..Clock::default()
                },
                Clock {
                    ticks: 91,
                    partial: 0.25,
                    ..Clock::default()
                },
            ],
            weather: magnetite_command::WeatherData {
                clear_time: 7,
                rain_time: 999,
                thunder_time: 321,
                raining: true,
                thundering: true,
                ..Default::default()
            },
            difficulty: Difficulty::Hard,
            default_game_mode: GameMode::Creative,
            spawn: [10, 70, -20],
            respawn: Some(nether.clone()),
            ..Default::default()
        };
        store
            .game_rules
            .insert("minecraft:some_future_rule".into(), Tag::Int(7));
        store.save_level(&w);
        store.close();
        let again = WorldStore::open(&config);
        assert!(again.existed);
        let mut back = WorldState::default();
        again.apply(&mut back);
        assert_eq!(back.seed, -77);
        assert_eq!(back.game_time, 1234);
        assert_eq!(back.clocks, w.clocks);
        let wd = back.weather;
        assert_eq!(
            (
                wd.clear_time,
                wd.rain_time,
                wd.thunder_time,
                wd.raining,
                wd.thundering
            ),
            (7, 999, 321, true, true)
        );
        // The sky starts where the flags point.
        assert_eq!((wd.rain_level, wd.thunder_level), (1.0, 1.0));
        assert_eq!(wd.shown(), magnetite_command::Weather::Thunder);
        assert_eq!(back.difficulty, Difficulty::Hard);
        assert_eq!(back.default_game_mode, GameMode::Creative);
        assert_eq!(back.spawn, [10, 70, -20]);
        assert_eq!(back.respawn, Some(nether));
        assert_eq!(
            again.game_rules.get("minecraft:some_future_rule"),
            Some(&Tag::Int(7))
        );
        drop(again);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_world_of_an_older_layout_is_refused() {
        let dir = std::env::temp_dir().join(format!("magnetite-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = crate::Config {
            server_dir: dir.clone(),
            ..Default::default()
        };
        let world = dir.join(&config.level_name);
        assert!(check_world(&config).is_ok(), "a new world");
        let region = |at: &str| {
            let folder = world.join(at);
            std::fs::create_dir_all(&folder).expect("folder");
            std::fs::write(folder.join("r.0.0.mca"), []).expect("file");
        };
        region("region");
        let told = check_world(&config).expect_err("an old world").to_string();
        assert!(told.contains("--forceUpgrade"), "{told}");
        region("dimensions/minecraft/overworld/region");
        assert!(check_world(&config).is_ok(), "an upgraded world");
        let level = config.server_dir.join(&config.level_name).join("level.dat");
        std::fs::write(&level, b"cut").expect("file");
        let told = check_world(&config).expect_err("damaged").to_string();
        assert!(told.contains("is damaged"), "{told}");
        std::fs::write(files::beside(&level, "_old"), encode_file(&Compound::new())).expect("file");
        assert!(check_world(&config).is_ok(), "the copy before it");
        let _ = std::fs::remove_dir_all(dir);
    }
}
