// Server wide state plugins read and change.

use crate::game::Game;
use crate::host::GameHost;
use crate::plugin_events::{item, parse_item};
use crate::server_settings::Running;
use crate::survival::SpawnPoint;
use magnetite_command::rules::{RULES, Value as RuleValue, index_of};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::Packet;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Sub operations of the server host call.
pub(crate) mod sub {
    pub const TICK_GET: i32 = 0;
    pub const TICK_SET: i32 = 1;
    pub const UPDATE_RESOURCES: i32 = 2;
    pub const ADVANCEMENT_LOAD: i32 = 3;
    pub const ADVANCEMENT_REMOVE: i32 = 4;
    pub const MAP_CREATE: i32 = 5;
    pub const MAP_GET: i32 = 6;
    pub const MAP_SET: i32 = 7;
    pub const MAP_RENDER: i32 = 8;
    pub const MAP_EXPLORER: i32 = 9;
    pub const MAP_FRAMES: i32 = 10;
    pub const MERCHANT_TRADES: i32 = 11;
    pub const ENTITY_TYPE: i32 = 12;
    pub const DAMAGE_TYPE: i32 = 13;
    pub const MAP_LINK: i32 = 14;
    pub const MAP_SYNC: i32 = 15;
    pub const SETTINGS: i32 = 16;
    pub const ENTRY: i32 = 17;
    pub const TEXT: i32 = 18;
    pub const STATES: i32 = 19;
    pub const HOLD: i32 = 20;
    pub const SHARED: i32 = 21;
    pub const RESPAWN_SPOT: i32 = 22;
    pub const BOARD: i32 = 23;
    pub const LOOT_RULES: i32 = 24;
    pub const RUNNING: i32 = 25;
    pub const MOTD: i32 = 26;
    pub const SOFTWARE: i32 = 27;
    pub const BOOTSTRAP: i32 = 28;
    pub const CHANNELS: i32 = 29;
    pub const WORLD_DATA: i32 = 30;
    pub const KEPT: i32 = 31;
    pub const MAP_PUT: i32 = 32;
    pub const MAP_LAST: i32 = 33;
    /// Draws on a map. Id, x, y, width, height and the colors. Returns 1 when something changed.
    pub const MAP_DRAW: i32 = 34;
}

/// Server settings of a settings write.
pub(crate) mod setting {
    pub const NONE: i32 = -1;
    pub const MAX_PLAYERS: i32 = 0;
    pub const WHITELIST: i32 = 1;
    pub const ENFORCE_WHITELIST: i32 = 2;
    pub const RELOAD_WHITELIST: i32 = 3;
}

/// Flags of one map in a sync.
pub(crate) mod drawn {
    pub const UNSENT: i32 = 1;
    pub const SAVE: i32 = 2;
}

/// Map fields of a map write.
pub(crate) mod map {
    pub const CENTER_X: i32 = 0;
    pub const CENTER_Z: i32 = 1;
    pub const SCALE: i32 = 2;
    pub const TRACKING: i32 = 3;
    pub const UNLIMITED: i32 = 4;
    pub const LOCKED: i32 = 5;
}

/// Tick manager fields of a tick write.
pub(crate) mod tick {
    pub const RATE: i32 = 0;
    pub const FROZEN: i32 = 1;
    pub const STEP: i32 = 2;
    pub const STOP_STEP: i32 = 3;
    pub const SPRINT: i32 = 4;
    pub const STOP_SPRINT: i32 = 5;
}

/// Server writes plugins queued.
#[derive(Default)]
pub(crate) struct ServerOps {
    ticks: Vec<(i32, i64)>,
    settings: Vec<(i32, i32)>,
    motd: Option<String>,
    /// The server state as the main window last had it.
    running: Running,
    resources: bool,
    /// Advancements plugins loaded without a data pack.
    advancements: BTreeMap<String, serde_json::Value>,
    /// Last tick state a main window read saw.
    last_tick: Option<[i64; 5]>,
    /// The map store.
    maps: Option<crate::maps::Maps>,
}

impl ServerOps {
    /// True when changes wait for the main window.
    pub(crate) fn waits(&self) -> bool {
        !self.ticks.is_empty() || !self.settings.is_empty() || self.motd.is_some() || self.resources
    }

    /// Queues a setting for the main window.
    pub(crate) fn queue_setting(&mut self, setting: i32, value: i32) {
        self.settings.push((setting, value));
    }

    /// Queues the server list message for the config.
    pub(crate) fn queue_motd(&mut self, raw: String) {
        self.motd = Some(raw);
    }

    /// The server state with the writes that still wait.
    pub(crate) fn running(
        &mut self,
        live: Option<Running>,
        note: impl Fn(&mut Running, i32, i32),
    ) -> Running {
        if let Some(live) = live {
            self.running = live;
        }
        let mut now = self.running;
        for &(setting, value) in &self.settings {
            note(&mut now, setting, value);
        }
        now
    }
}

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

// The file of an advancement in the bukkit data pack.
fn pack_file(root: &std::path::Path, id: &str) -> Option<std::path::PathBuf> {
    let (ns, path) = id.split_once(':')?;
    if ns.is_empty()
        || path.is_empty()
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return None;
    }
    Some(
        root.join("datapacks/bukkit/data")
            .join(ns)
            .join("advancement")
            .join(format!("{path}.json")),
    )
}

// Takes what plugins drew on maps they share and answers with what the server did meanwhile.
fn sync_maps(
    maps: &crate::maps::Maps,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    let mut store = maps.lock();
    for _ in 0..r.int().ok_or(-1)? {
        let id = r.int().ok_or(-1)?;
        let flags = r.int().ok_or(-1)?;
        let mut size = || usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1);
        let width = size()?;
        let drawn = if width > 0 {
            Some(crate::maps::Drawn {
                width,
                x: size()?,
                y: size()?,
                colors: r.bytes().ok_or(-1)?,
                unsent: flags & drawn::UNSENT != 0,
            })
        } else {
            None
        };
        let Some(m) = store.get(id) else {
            w.int(0);
            continue;
        };
        if let Some(d) = &drawn
            && !m.take_drawn(d)
        {
            return Err(-1);
        }
        if flags & drawn::SAVE != 0 {
            m.mark_dirty();
        }
        w.int(1).int(i32::from(m.scale)).int(i32::from(m.locked));
        match m.take_server_drawn() {
            Some(colors) => w.int(1).bytes(colors),
            None => w.int(0),
        };
        match m.take_viewers() {
            Some(ids) => {
                w.int(1).int(ids.len() as i32);
                for id in ids {
                    w.int(id);
                }
            }
            None => {
                w.int(0);
            }
        }
    }
    Ok(())
}

// Writes the bukkit data pack description once.
fn ensure_pack(root: &std::path::Path) -> std::io::Result<()> {
    let meta = root.join("datapacks/bukkit/pack.mcmeta");
    if meta.exists() {
        return Ok(());
    }
    if let Some(dir) = meta.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (major, minor) = magnetite_data::version::DATA_PACK_FORMAT;
    let text = serde_json::json!({
        "pack": {
            "description": "Data pack for resources provided by Bukkit plugins",
            "min_format": [major, minor],
            "max_format": [major, minor],
        }
    });
    std::fs::write(meta, format!("{text:#}\n"))
}

// The data file of a registry entry.
fn entry_json(registry: &str, key: &str) -> Option<serde_json::Value> {
    let name = key.strip_prefix("minecraft:").unwrap_or(key);
    if registry == "game_rule" {
        let rule = &RULES[index_of(name)?];
        return Some(match rule.default {
            RuleValue::Bool(v) => serde_json::json!({ "default": v }),
            RuleValue::Int(v) => serde_json::json!({ "default": v }),
        });
    }
    if registry == "game_event" {
        let event = magnetite_entity::gameevent::GameEvent::from_name(key)?;
        return Some(serde_json::json!({
            "range": event.radius(),
            "frequency": event.frequency(),
        }));
    }
    if registry == "point_of_interest_type" {
        let poi = magnetite_data::poi::by_name(key)?;
        return Some(serde_json::json!({
            "max_tickets": poi.max_tickets,
            "states": poi.states,
        }));
    }
    magnetite_data::facts::entry(registry, key)
        .or_else(|| magnetite_data::network::pack_json(&format!("minecraft:{registry}"), key))
        .cloned()
        .or_else(|| magnetite_data::files::data_json(&format!("{registry}/{name}.json")))
}

// The map colors and the support, tick, light and color bits of every block state.
fn state_facts(w: &mut WireWriter) {
    use magnetite_data::{block_data, blocks, facts, map_colors};
    for color in 0..64 {
        w.int(map_colors::rgb(color) as i32);
    }
    w.int(blocks::STATE_COUNT as i32);
    for s in 0..blocks::STATE_COUNT {
        let bits = facts::state_bits(s)
            | u32::from(block_data::is_randomly_ticking(s)) << 19
            | u32::from(blocks::light_emission(s)) << 20
            | u32::from(map_colors::of_state(s)) << 24;
        w.int(bits as i32);
    }
}

impl GameHost {
    // Writes one server setting. Reads see it at once.
    fn set_setting(&self, setting: i32, value: i32) -> Result<(), i32> {
        match setting {
            setting::NONE => return Ok(()),
            setting::MAX_PLAYERS => {
                self.max_players
                    .store(value.max(0) as usize, Ordering::Relaxed);
            }
            setting::WHITELIST => self.lists.lock().whitelist_on = value != 0,
            setting::ENFORCE_WHITELIST => {
                self.enforce_whitelist.store(value != 0, Ordering::Relaxed);
            }
            setting::RELOAD_WHITELIST => {
                self.lists.lock().reload();
                return Ok(());
            }
            _ => return self.set_running(setting, value),
        }
        self.server_ops.lock().settings.push((setting, value));
        Ok(())
    }

    /// Handles the server host call.
    pub(crate) fn plugin_server(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let op = r.int().ok_or(-1)?;
        match op {
            sub::TICK_GET => {
                // Rate as float bits.
                let live = crate::world_access::game(|g| {
                    let t = &g.world.cmd.tick;
                    [
                        i64::from(t.rate.to_bits()),
                        i64::from(t.frozen),
                        i64::from(t.steps),
                        i64::from(t.runs),
                        i64::from(t.sprinting()),
                    ]
                });
                let mut ops = self.server_ops.lock();
                let mut rec = match live {
                    Some(v) => {
                        ops.last_tick = Some(v);
                        v
                    }
                    None => ops.last_tick.ok_or(-2)?,
                };
                for &(f, v) in &ops.ticks {
                    match f {
                        tick::RATE => rec[0] = v,
                        tick::FROZEN => rec[1] = v,
                        tick::STEP => rec[2] = v,
                        tick::STOP_STEP => rec[2] = 0,
                        tick::SPRINT => rec[4] = 1,
                        tick::STOP_SPRINT => rec[4] = 0,
                        _ => {}
                    }
                }
                for v in rec {
                    w.long(v);
                }
            }
            sub::TICK_SET => {
                let field = r.int().ok_or(-1)?;
                let value = r.long().ok_or(-1)?;
                if !(tick::RATE..=tick::STOP_SPRINT).contains(&field) {
                    return Err(-1);
                }
                self.server_ops.lock().ticks.push((field, value));
            }
            sub::UPDATE_RESOURCES => self.server_ops.lock().resources = true,
            sub::RUNNING => self.write_running(w),
            sub::MOTD => self.set_server_motd(r)?,
            sub::SOFTWARE => *self.software.lock() = text(r)?,
            sub::BOOTSTRAP => self.bootstrap_data(r, w)?,
            sub::CHANNELS => {
                let names = text(r)?;
                if let Some(net) = self.net.get() {
                    net.live
                        .set_channels(names.split('\0').filter(|n| !n.is_empty()));
                }
            }
            sub::WORLD_DATA => self.world_data(r, w)?,
            sub::SETTINGS => {
                let (setting, value) = (r.int().ok_or(-1)?, r.int().ok_or(-1)?);
                self.set_setting(setting, value)?;
                w.int(self.max_players.load(Ordering::Relaxed) as i32)
                    .int(i32::from(self.lists.lock().whitelist_on))
                    .int(i32::from(self.enforce_whitelist.load(Ordering::Relaxed)));
            }
            sub::ADVANCEMENT_LOAD => {
                let persist = r.int().ok_or(-1)? != 0;
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut list = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    list.push((text(r)?, text(r)?));
                }
                let loaded =
                    crate::world_access::game(|g| self.load_advancements(g, list, persist))
                        .ok_or(-2)?;
                w.int(loaded.len() as i32);
                for id in &loaded {
                    w.str(id);
                }
            }
            sub::ADVANCEMENT_REMOVE => {
                let id = text(r)?;
                let removed = crate::world_access::game(|g| {
                    let file = pack_file(&g.store.root, &id)?;
                    std::fs::remove_file(file).ok()
                })
                .ok_or(-2)?
                .is_some();
                w.int(i32::from(removed));
            }
            sub::MAP_EXPLORER => {
                // A map of the place a structure search found.
                let maps = self.map_store().ok_or(-2)?;
                let dim = self.world_dim(r.int().ok_or(-1)?).ok_or(-1)?;
                let at = [r.int().ok_or(-1)?, r.int().ok_or(-1)?];
                let decoration = text(r)?;
                let mut map = magnetite_inventory::stack::make("minecraft:filled_map", 1);
                crate::maps::point_at(&maps, &mut map, dim, at, 2, decoration);
                crate::plugin_events::item(w, &map);
            }
            sub::MAP_CREATE
            | sub::MAP_GET
            | sub::MAP_SET
            | sub::MAP_RENDER
            | sub::MAP_LINK
            | sub::MAP_PUT
            | sub::MAP_LAST
            | sub::MAP_DRAW => {
                let maps = self.map_store().ok_or(-2)?;
                self.plugin_map(op, &maps, r, w)?;
            }
            sub::MAP_SYNC => {
                let maps = self.map_store().ok_or(-2)?;
                sync_maps(&maps, r, w)?;
            }
            sub::MAP_FRAMES => {
                // Item frames holding these maps with their tracking players.
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut wanted = std::collections::HashSet::new();
                for _ in 0..n {
                    wanted.insert(r.int().ok_or(-1)?);
                }
                let frames =
                    crate::world_access::game_mut(|g| g.frame_viewers(&wanted)).ok_or(-2)?;
                w.int(frames.len() as i32);
                for (frame, map, viewers) in frames {
                    w.int(frame).int(map).int(viewers.len() as i32);
                    for v in viewers {
                        w.int(v);
                    }
                }
            }
            sub::MERCHANT_TRADES => {
                // Trades in plugin merchant menus since the last call.
                let n = r.int().ok_or(-1)?.clamp(0, 4096);
                let mut ids = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    ids.push(r.int().ok_or(-1)?);
                }
                let list = crate::world_access::game_mut(|g| {
                    ids.iter()
                        .map(|&id| {
                            let p = g.entities.get_mut(id).and_then(|e| e.player_mut());
                            match p {
                                Some(p) => (
                                    id,
                                    p.menus.plugin_merchant_open(),
                                    std::mem::take(&mut p.plugin.merchant_trades),
                                ),
                                None => (id, false, Vec::new()),
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .ok_or(-2)?;
                w.int(list.len() as i32);
                for (id, open, trades) in list {
                    w.int(id).int(i32::from(open)).int(trades.len() as i32);
                    for (offer, counts, max) in trades {
                        w.int(offer).int(i32::from(counts)).int(max);
                    }
                }
            }
            sub::ENTITY_TYPE => {
                // Spawn category and default attributes of an entity type.
                let Some(info) = magnetite_data::entities::by_name(&text(r)?) else {
                    w.int(0);
                    return Ok(());
                };
                w.int(1).str(info.category).int(i32::from(info.is_living()));
                let attributes = magnetite_entity::Attributes::of_defaults(info.attributes);
                w.int(attributes.all().len() as i32);
                for a in attributes.all() {
                    w.str(&format!("minecraft:{}", a.name))
                        .double(a.base)
                        .double(attributes.value(a.name));
                }
            }
            sub::DAMAGE_TYPE => {
                // The data of a damage type.
                let Some(info) = crate::survival::info::damage_info_named(&text(r)?) else {
                    w.int(0);
                    return Ok(());
                };
                w.int(1)
                    .str(&info.effects)
                    .str(&info.scaling)
                    .str(&info.death_type)
                    .double(f64::from(info.exhaustion));
            }
            sub::ENTRY => {
                let (registry, key) = (text(r)?, text(r)?);
                let json = entry_json(&registry, &key).map(|j| j.to_string());
                w.str(json.as_deref().unwrap_or_default());
            }
            sub::STATES => state_facts(w),
            sub::HOLD => match r.int().ok_or(-1)? {
                1 => crate::world_access::hold(),
                _ => {
                    // A spawn that failed half way never reaches the world.
                    if let Some(id) = r.int() {
                        self.drop_spawn(id);
                    }
                    crate::world_access::release();
                }
            },
            sub::SHARED => shared_slots(&self.shared_menus, r, w)?,
            sub::KEPT => self.kept_op(r, w)?,
            sub::RESPAWN_SPOT => respawn_spot(r, w)?,
            sub::BOARD => self.board_op(r, w)?,
            sub::LOOT_RULES => {
                let rules = magnetite_entity::loot_refill::rules();
                w.int(i32::from(rules.refill))
                    .int(i32::from(rules.once))
                    .long(rules.again_after.unwrap_or(-1));
            }
            sub::TEXT => {
                let text = magnetite_command::lang::english(&text(r)?);
                w.int(i32::from(text.is_some()))
                    .str(text.unwrap_or_default());
            }
            _ => return Err(-1),
        }
        Ok(())
    }

    // The shared map store.
    fn map_store(&self) -> Option<crate::maps::Maps> {
        let mut ops = self.server_ops.lock();
        if ops.maps.is_none() {
            ops.maps = crate::world_access::game(|g| g.maps.clone());
        }
        ops.maps.clone()
    }

    // Map data for MapView.
    fn plugin_map(
        &self,
        op: i32,
        maps: &crate::maps::Maps,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        if op == sub::MAP_CREATE {
            // A fresh map at the origin with scale three.
            let dim = text(r)?;
            let id = maps
                .lock()
                .add(crate::maps::MapData::fresh(0.0, 0.0, 3, false, false, &dim));
            crate::maps::announce(maps);
            w.int(id);
            return Ok(());
        }
        let id = r.int().ok_or(-1)?;
        if op == sub::MAP_LAST {
            w.int(maps.lock().raise(id));
            return Ok(());
        }
        if op == sub::MAP_PUT {
            let dim = text(r)?;
            let mut data = crate::maps::MapData::fresh(0.0, 0.0, 0, false, false, &dim);
            data.cx = r.int().ok_or(-1)?;
            data.cz = r.int().ok_or(-1)?;
            data.scale = r.int().ok_or(-1)?.clamp(0, 4) as u8;
            data.tracking = r.int().ok_or(-1)? != 0;
            data.unlimited = r.int().ok_or(-1)? != 0;
            data.locked = r.int().ok_or(-1)? != 0;
            let stored = maps.lock().put(id, data);
            crate::maps::announce(maps);
            w.int(i32::from(stored));
            return Ok(());
        }
        let mut store = maps.lock();
        let Some(m) = store.get(id) else {
            w.int(0);
            return Ok(());
        };
        match op {
            sub::MAP_DRAW => {
                let mut size = || usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1);
                let (x, y, width, height) = (size()?, size()?, size()?, size()?);
                let colors = r.bytes().ok_or(-1)?;
                let fits = |at: usize, len: usize| len > 0 && at <= 128 && len <= 128 - at;
                if !fits(x, width) || !fits(y, height) || colors.len() != width * height {
                    return Err(-1);
                }
                let drawn = m.draw(id, (x, y), width, colors);
                w.int(i32::from(drawn.is_some()));
                let Some((update, players)) = drawn else {
                    return Ok(());
                };
                let packet = Arc::new(update.to_bytes());
                for player in players {
                    if let Some(p) = self.player(player) {
                        p.link.send_raw(packet.clone());
                    }
                }
            }
            sub::MAP_GET | sub::MAP_LINK => {
                if op == sub::MAP_LINK {
                    // The first sync brings the colors and the players.
                    m.show_all();
                }
                w.int(1)
                    .str(&m.dimension)
                    .int(m.cx)
                    .int(m.cz)
                    .int(i32::from(m.scale))
                    .int(i32::from(m.tracking))
                    .int(i32::from(m.unlimited))
                    .int(i32::from(m.locked));
            }
            sub::MAP_SET => {
                let field = r.int().ok_or(-1)?;
                match field {
                    map::CENTER_X => m.cx = r.int().ok_or(-1)?,
                    map::CENTER_Z => m.cz = r.int().ok_or(-1)?,
                    map::SCALE => m.scale = r.int().ok_or(-1)?.clamp(0, 4) as u8,
                    map::TRACKING => m.tracking = r.int().ok_or(-1)? != 0,
                    map::UNLIMITED => m.unlimited = r.int().ok_or(-1)? != 0,
                    map::LOCKED => m.locked = r.int().ok_or(-1)? != 0,
                    _ => m.dimension = text(r)?,
                }
                m.mark_dirty();
                w.int(1);
            }
            _ => {
                // The saved colors and markers.
                w.int(1).bytes(&m.colors);
                let decos = m.decorations();
                w.int(decos.len() as i32);
                for d in decos {
                    let kind = magnetite_data::registries::MAP_DECORATION_TYPE
                        .name(d.kind as u32)
                        .unwrap_or("minecraft:player");
                    w.str(kind)
                        .int(i32::from(d.x))
                        .int(i32::from(d.y))
                        .int(i32::from(d.rot))
                        .str(&d.name.map_or_else(String::new, |n| n.to_json().to_string()));
                }
            }
        }
        Ok(())
    }

    // Loads advancements next to the data pack ones.
    fn load_advancements(
        &self,
        g: &Game,
        list: Vec<(String, String)>,
        persist: bool,
    ) -> Vec<String> {
        let mut ops = self.server_ops.lock();
        let mut loaded = Vec::new();
        for (id, json) in list {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else {
                continue;
            };
            if magnetite_command::advancement::Advancement::parse(&id, &v).is_none() {
                continue;
            }
            if persist && let Some(file) = pack_file(&g.store.root, &id) {
                let wrote = ensure_pack(&g.store.root).and_then(|()| {
                    if let Some(dir) = file.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(&file, &json)
                });
                if let Err(e) = wrote {
                    tracing::warn!("could not save advancement {id}: {e}");
                }
            }
            ops.advancements.insert(id.clone(), v);
            loaded.push(id);
        }
        if !loaded.is_empty() {
            let mut extra = g
                .world
                .cmd
                .library
                .json
                .get("advancement")
                .cloned()
                .unwrap_or_default();
            extra.extend(ops.advancements.clone());
            // A new registry generation makes every player load its tree again.
            magnetite_command::advancement::set_registry(
                magnetite_command::advancement::Registry::vanilla_with(&extra),
            );
        }
        loaded
    }

    /// Forgets the advancements plugins loaded.
    pub(crate) fn clear_plugin_advancements(&self) {
        self.server_ops.lock().advancements.clear();
    }
}

impl Game {
    /// Item frames of loaded worlds holding these maps.
    pub(crate) fn frame_viewers(
        &mut self,
        wanted: &std::collections::HashSet<i32>,
    ) -> Vec<(i32, i32, Vec<i32>)> {
        let mut dims: Vec<u8> = self.views.values().map(|v| v.dim).collect();
        dims.sort_unstable();
        dims.dedup();
        let mut out = Vec::new();
        for dim in dims {
            let scan = |g: &mut Game| {
                let mut found = Vec::new();
                for id in g.entities.ids() {
                    let map = g.entities.get(id).and_then(|e| match e.ext() {
                        Some(magnetite_entity::Ext::Frame(f)) => crate::maps::map_id(&f.item),
                        _ => None,
                    });
                    let Some(map) = map.filter(|m| wanted.contains(m)) else {
                        continue;
                    };
                    let viewers: Vec<i32> = g
                        .views
                        .iter()
                        .filter(|(_, v)| v.dim == dim && v.tracks(id))
                        .map(|(&p, _)| p)
                        .collect();
                    found.push((id, map, viewers));
                }
                found
            };
            let found = if dim == self.dims.active {
                scan(self)
            } else {
                self.with_dim(dim, scan).unwrap_or_default()
            };
            out.extend(found);
        }
        out
    }

    /// Applies the server writes plugins queued.
    pub(crate) fn apply_server_ops(&mut self) {
        let running = self.running();
        let (ticks, settings, resources, motd) = {
            let mut ops = self.host.server_ops.lock();
            ops.running = running;
            if !ops.waits() {
                drop(ops);
                if !running.autosave {
                    // Turning the save on again covers every world.
                    self.host.ops.lock().level.unsaved.clear();
                }
                return;
            }
            (
                std::mem::take(&mut ops.ticks),
                std::mem::take(&mut ops.settings),
                std::mem::take(&mut ops.resources),
                ops.motd.take(),
            )
        };
        if let Some(raw) = motd {
            self.keep_motd(raw);
        }
        for (setting, value) in settings {
            match setting {
                setting::MAX_PLAYERS => self.config.max_players = value.max(0) as usize,
                setting::WHITELIST => {
                    self.config.white_list = value != 0;
                    self.persist("white-list", if value != 0 { "true" } else { "false" });
                }
                setting::ENFORCE_WHITELIST => self.config.enforce_whitelist = value != 0,
                _ => self.apply_setting(setting, value),
            }
            self.sync_live();
        }
        let t = &mut self.world.cmd.tick;
        for (f, v) in ticks {
            match f {
                tick::RATE => t.set_rate(f32::from_bits(v as u32)),
                tick::FROZEN => t.set_frozen(v != 0),
                tick::STEP => {
                    t.step(v.clamp(0, i64::from(i32::MAX)) as i32);
                }
                tick::STOP_STEP => {
                    t.stop_step();
                }
                tick::SPRINT => {
                    t.start_sprint(v.clamp(0, i64::from(i32::MAX)) as i32);
                }
                tick::STOP_SPRINT => {
                    t.stop_sprint();
                }
                _ => {}
            }
        }
        if resources {
            // Tags and recipes go out again to everyone.
            let links: Vec<_> = self.views.values().map(|v| v.link.clone()).collect();
            for link in links {
                self.send_pack_tags(&link);
                crate::containers::send_recipes(&link);
            }
        }
    }
}

// Where the respawn point of a player leads now.
fn respawn_spot(r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
    let dim = crate::dimension::from_name(&text(r)?).ok_or(-1)?;
    let mut int = || r.int().ok_or(-1);
    let pos = [int()?, int()?, int()?];
    let mut float = || Ok::<_, i32>(f64::from_bits(r.long().ok_or(-1)? as u64) as f32);
    let (angle, pitch) = (float()?, float()?);
    let point = SpawnPoint {
        pos,
        angle,
        pitch,
        forced: r.int().ok_or(-1)? != 0,
        dim,
    };
    let spot = crate::world_access::game_mut(|g| g.with_dim(dim, |g| g.own_spot(&point)).flatten())
        .ok_or(-2)?;
    let Some(spot) = spot else {
        w.int(0);
        return Ok(());
    };
    w.int(1);
    for v in spot.pos {
        w.double(v);
    }
    w.double(f64::from(spot.yaw)).double(f64::from(spot.pitch));
    Ok(())
}

// Shares, reads, sets and forgets the slots of a plugin inventory.
fn shared_slots(
    all: &crate::shared_slots::SharedMenus,
    r: &mut WireReader<'_>,
    w: &mut WireWriter,
) -> Result<(), i32> {
    let op = r.int().ok_or(-1)?;
    if op == 0 {
        let n = r.int().ok_or(-1)?.clamp(0, 256);
        let mut slots = Vec::new();
        for _ in 0..n {
            slots.push(parse_item(r.bytes().ok_or(-1)?));
        }
        w.long(all.add(slots));
        return Ok(());
    }
    let key = r.long().ok_or(-1)?;
    let slots = all.get(key).ok_or(-1)?;
    match op {
        1 => {
            let (version, slots) = slots.read(r.long().ok_or(-1)?);
            w.long(version);
            w.int(slots.as_ref().map_or(-1, |s| s.len() as i32));
            for s in slots.iter().flatten() {
                item(w, s);
            }
        }
        2 => {
            let slot = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
            let stack = parse_item(r.bytes().ok_or(-1)?);
            w.long(slots.write(slot, stack).ok_or(-1)?);
        }
        _ => all.remove(key),
    }
    Ok(())
}
