// The multiplexed ABI 4 host call. Reads answer from mirrors or readable chunks.

use crate::game::Game;
use crate::host::GameHost;
use crate::plugin_events::{item, parse_item};
use crate::world_access;
use magnetite_block::blocks::{plugin_slot, slot_count};
use magnetite_block::redstone::container::{container_size, read_items};
use magnetite_command::rules::{self, GameRules, Kind, RULES, Value};
use magnetite_entity::birth::SpawnReason;
use magnetite_jvm::Host as _;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::{HashMap, HashSet};

/// Operation numbers of the host call.
pub(crate) mod op {
    pub const RULE_GET: i32 = 1;
    pub const RULE_SET: i32 = 2;
    pub const RULE_LIST: i32 = 3;
    pub const BORDER_GET: i32 = 4;
    pub const BORDER_SET: i32 = 5;
    pub const BLOCK_ITEMS: i32 = 6;
    pub const BLOCK_SLOT_SET: i32 = 7;
    pub const BLOCK_DROPS: i32 = 8;
    pub const BLOCK_BREAK: i32 = 9;
    pub const WORLD_LIST: i32 = 10;
    pub const WORLD_CREATE: i32 = 31;
    pub const WORLD_UNLOAD: i32 = 32;
    pub const SPAWNER: i32 = 35;
    pub const PLAYER_WORLD: i32 = 11;
    pub const PLAYER_TRAVEL: i32 = 12;
    pub const ITEM_META_GET: i32 = 13;
    pub const ITEM_META_SET: i32 = 14;
    pub const MOB_LIST: i32 = 15;
    pub const MOB_GET: i32 = 16;
    pub const MOB_WRITE: i32 = 17;
    pub const BLOCK_SOUND: i32 = 18;
    pub const BLOCK_SHAPE: i32 = 19;
    pub const BLOCK_ENTITY_GET: i32 = 20;
    pub const BLOCK_ENTITY_SET: i32 = 21;
    pub const MOB_SPAWN: i32 = 22;
    pub const BLOCK_ENTITY_LIST: i32 = 23;
    pub const BIOME_GET: i32 = 24;
    pub const BIOME_SET: i32 = 25;
    pub const TABLE: i32 = 26;
    pub const MOB_DATA: i32 = 27;
    pub const LIGHT_GET: i32 = 28;
    pub const PLAYER_CHANNEL: i32 = 30;
    pub const CHAT_DELIVER: i32 = 40;
    pub const QUIT_REASON: i32 = 41;
    pub const NOTICE: i32 = 181;
    pub const VANILLA_COMMAND: i32 = 42;
    pub const SOUND: i32 = 43;
    pub const PARTICLE: i32 = 44;
    pub const BLOCK_CHANGE: i32 = 45;
    pub const CONNECTION: i32 = 46;
    pub const ENTITY: i32 = 47;
    pub const PLAYER_DATA: i32 = 48;
    pub const RECIPE: i32 = 49;
    pub const COMMAND_TREE: i32 = 50;
    pub const SIGNED: i32 = 51;
    pub const VANILLA_COMMANDS: i32 = 53;
    pub const GENERATOR: i32 = 60;
    pub const RAIDS: i32 = 61;
    pub const REMOTE_CONSOLE: i32 = 70;
    pub const PLAYER_ENTITY: i32 = 71;
    pub const PLAYER_CLIENT: i32 = 72;
    pub const STATISTIC: i32 = 73;
    pub const OFFLINE_PLAYER: i32 = 74;
    pub const ITEM: i32 = 75;
    pub const SERVER: i32 = 76;
    pub const PLAYER_LINK: i32 = 143;
    /// Reads the name cache of usercache.json without a lookup.
    pub const PROFILE_CACHE: i32 = 145;
    /// Resolves a name.
    pub const PROFILE_LOOKUP: i32 = 146;
    /// Fetches the signed profile of a UUID from the session server.
    pub const PROFILE_FETCH: i32 = 147;
    pub const PAPER_INFO: i32 = 100;
    pub const MOB_STATE: i32 = 105;
    pub const MOB_ACTION: i32 = 125;
    pub const MOB_OFFERS: i32 = 126;
    pub const MOB_ITEMS: i32 = 127;
    pub const THING_STATE: i32 = 129;
    pub const THING_ITEMS: i32 = 130;
    pub const MOB_GOALS: i32 = 140;
    pub const DATAPACK: i32 = 141;
    pub const BREWING: i32 = 142;
    /// The open menu of a player for typed views.
    pub const MENU_VIEW: i32 = 148;
    /// Rolls a loot table for the Java loot table API.
    pub const LOOT: i32 = 149;
    /// What block entities do at once.
    pub const TILE_ACT: i32 = 151;
    /// Who sees which entity.
    pub const SIGHT: i32 = 152;
}

/// The status of a call that needs the main window while the game is not bound to this thread.
pub(crate) const NOT_NOW: i32 = -2;

// Asks only whether a world may unload now.
const ASK_UNLOAD: i32 = 2;

/// Work queued for the main window.
pub(crate) enum Pending {
    Rule(u8, usize, Value),
    Difficulty(u8, i64),
    Border(u8, i32, f64, f64),
    Slot {
        dim: u8,
        pos: [i32; 3],
        slot: usize,
        item: ItemStack,
    },
    Mob(i32, crate::host_mobs::MobWrite),
    Spawn(u8, Box<crate::game::GameEntity>),
    /// The place of a waiting entity while a change holds it and how it joins after that.
    Away(i32, Option<(u8, SpawnReason)>),
    /// Saved passengers to load onto an entity spawned just before.
    Riders {
        dim: u8,
        vehicle: i32,
        tags: Vec<magnetite_nbt::Compound>,
    },
    /// Riders and mounts that come with a mob spawned just before.
    Company {
        dim: u8,
        of: i32,
        effects: Vec<magnetite_entity::Effect>,
    },
    BlockEntity {
        dim: u8,
        pos: [i32; 3],
        be: magnetite_world::BlockEntity,
    },
    Travel {
        id: i32,
        dim: u8,
        pos: [f64; 3],
        rot: [f32; 2],
        /// Relative flags of the position packet.
        keep: i32,
    },
    /// A plugin restarted a spawner timer.
    SpawnerDelay {
        dim: u8,
        pos: [i32; 3],
    },
    /// A species or riding property a plugin set outside the main window.
    MobState(i32, String, crate::host_species::Val),
    /// A property of a non living entity a plugin set outside the main window.
    Thing(i32, String, crate::plugin_things::Prop),
    /// Records for the scoreboard of the server.
    Board(Vec<u8>),
    /// The criteria that objectives of plugins follow.
    Follow(Vec<String>),
    /// Whether a player sees the scoreboard of the server.
    BoardView(i32, bool),
    /// Scoreboard records for one player.
    BoardPackets(i32, Vec<u8>),
}

/// Mirrors plugins read and the writes they queue.
#[derive(Default)]
pub(crate) struct Ops {
    /// Rule values of every world as text.
    pub rules: HashMap<u8, Vec<String>>,
    /// Difficulty of every world.
    pub difficulties: HashMap<u8, i64>,
    /// What plugins read of the sky of every world.
    pub skies: HashMap<u8, crate::skies::Glance>,
    /// Border centre, size, target size, resize ticks, damage, safe zone, warning blocks and ticks.
    pub border: HashMap<u8, [f64; 9]>,
    pub pending: Vec<Pending>,
    /// Entities whose spawn event runs and those no world has yet.
    pub asking: Vec<i32>,
    /// Entities a plugin made that wait until it adds them.
    pub kept: HashSet<i32>,
    /// Waiting entities that stand in the store while an action runs on them.
    pub visiting: Vec<i32>,
    /// Waiting entities whose uuid a copy of them has too.
    pub twins: HashSet<i32>,
    /// Non player entities as of the last refresh.
    pub mobs: crate::host_mobs::Mirror,
    /// How many entities had joined when the mirror was built.
    pub mobs_joined: Option<u64>,
    /// A plugin asked for entities.
    pub mobs_queried: bool,
    /// Biome and relight writes.
    pub world: crate::host_world::WorldOps,
    /// Queued changes and mirrors of the general World, Block and Chunk API.
    pub level: crate::host_level::LevelOps,
    /// Queued changes and mirrors of ops 136 to 139.
    pub world_queries: crate::host_world_queries::WorldQueries,
}

// Border record of a world that never had one.
fn default_border() -> [f64; 9] {
    let b = magnetite_command::border::WorldBorder::default();
    [
        b.center_x,
        b.center_z,
        b.size(),
        b.lerp_target(),
        b.lerp_time() as f64,
        b.damage_per_block,
        b.safe_zone,
        f64::from(b.warning_blocks),
        f64::from(b.warning_time),
    ]
}

fn pos3(r: &mut WireReader<'_>) -> Option<[i32; 3]> {
    Some([r.int()?, r.int()?, r.int()?])
}

impl GameHost {
    /// Handles one host call from Java.
    pub(crate) fn host_call(&self, op: i32, world: i32, input: &[u8]) -> Result<Vec<u8>, i32> {
        let mut r = WireReader::new(input);
        let mut w = WireWriter::new();
        match op {
            op::RULE_GET => {
                let name = r.str().ok_or(-1)?;
                let i = rules::index_of(name).ok_or(-1)?;
                let dim = self.world_dim(world).ok_or(-1)?;
                let ops = self.ops.lock();
                let waits = ops.pending.iter().rev().find_map(|p| match p {
                    Pending::Rule(d, n, v) if (*d, *n) == (dim, i) => Some(v.text()),
                    _ => None,
                });
                let key = crate::dimension::name(dim);
                let live = || world_access::game(|g| g.world.cmd.rules_of(key).get(i).text());
                let known = || ops.rules.get(&dim)?.get(i).cloned();
                w.str(&waits.or_else(live).or_else(known).unwrap_or_default());
            }
            op::RULE_SET => {
                let (name, value) = (r.str().ok_or(-1)?, r.str().ok_or(-1)?);
                let i = rules::index_of(name).ok_or(-1)?;
                let v = GameRules::parse(i, value).ok_or(-2)?;
                let dim = self.world_dim(world).ok_or(-1)?;
                let mut ops = self.ops.lock();
                if let Some(slot) = ops.rules.get_mut(&dim).and_then(|r| r.get_mut(i)) {
                    *slot = v.text();
                }
                ops.pending.push(Pending::Rule(dim, i, v));
            }
            op::RULE_LIST => {
                for rule in RULES.iter().filter(|r| r.enabled()) {
                    w.str(rule.id)
                        .int(i32::from(matches!(rule.kind, Kind::Int { .. })));
                }
            }
            op::BORDER_GET => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let rec = self.ops.lock().border.get(&dim).copied();
                for v in rec.unwrap_or_else(default_border) {
                    w.double(v);
                }
            }
            op::BORDER_SET => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let field = r.int().ok_or(-1)?;
                let (a, b) = (r.double().ok_or(-1)?, r.double().ok_or(-1)?);
                let mut ops = self.ops.lock();
                let rec = ops.border.entry(dim).or_insert_with(default_border);
                match field {
                    0 => {
                        rec[0] = a;
                        rec[1] = b;
                    }
                    1 => {
                        rec[2] = a;
                        rec[3] = a;
                        rec[4] = 0.0;
                    }
                    2 => rec[3] = a,
                    3 => rec[5] = a,
                    4 => rec[6] = a,
                    5 => rec[7] = a,
                    6 => rec[8] = a,
                    _ => {}
                }
                ops.pending.push(Pending::Border(dim, field, a, b));
            }
            op::BLOCK_ITEMS => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let pos = pos3(&mut r).ok_or(-1)?;
                // How the plugin reads and which slot.
                let how = (r.int().unwrap_or(0), r.int().unwrap_or(0));
                self.block_items(dim, pos, how, &mut w)?;
            }
            op::BLOCK_SLOT_SET => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let pos = pos3(&mut r).ok_or(-1)?;
                let slot = usize::try_from(r.int().ok_or(-1)?).map_err(|_| -1)?;
                let stack = parse_item(r.bytes().ok_or(-1)?);
                self.ops.lock().pending.push(Pending::Slot {
                    dim,
                    pos,
                    slot,
                    item: stack,
                });
            }
            op::BLOCK_DROPS => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let pos = pos3(&mut r).ok_or(-1)?;
                let tool = parse_item(r.bytes().ok_or(-1)?);
                let entity = r.int().filter(|&e| e >= 0);
                let shown = self.shown_block(dim, pos);
                let drops = world_access::drops(dim, pos, &tool, entity, shown).ok_or(NOT_NOW)?;
                w.int(drops.len() as i32);
                for d in &drops {
                    item(&mut w, d);
                }
            }
            op::BLOCK_BREAK => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let pos = pos3(&mut r).ok_or(-1)?;
                let tool = r.bytes().ok_or(-1)?;
                let how = r.int().ok_or(-1)?;
                let breaking = magnetite_block::Breaking {
                    tool: (how & 8 != 0).then(|| crate::plugin_events::parse_item(tool)),
                    effect: how & 1 != 0,
                    xp: how & 2 != 0,
                    force: how & 4 != 0,
                };
                w.int(i32::from(self.break_block(dim, pos, breaking)?));
            }
            op::WORLD_LIST => {
                for rec in self.world_list.read().iter() {
                    rec.write(&mut w, self.worlds_loaded.contains(rec.id));
                }
            }
            op::WORLD_CREATE => {
                let c = crate::worlds::read_creator(&mut r).ok_or(-1)?;
                let rec =
                    world_access::game_mut(|g| g.plugin_create_world(&c)).ok_or(NOT_NOW)??;
                rec.write(&mut w, self.worlds_loaded.contains(rec.id));
                // A plugin generator world waits for Java to set its spawn.
                w.int(i32::from(rec.spawn.is_none()));
            }
            op::GENERATOR => crate::plugin_gen::host_op(self, world, &mut r, &mut w)?,
            op::SPAWNER => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let queued = crate::spawning::mob_spawner::host_op(self, dim, &mut r, &mut w)?;
                if let Some(p) = queued {
                    self.ops.lock().pending.push(p);
                }
            }
            op::RAIDS => {
                let dim = self.world_dim(world).ok_or(-1)?;
                crate::world_access::game_mut(|g| g.raids.host_op(dim, &mut r, &mut w))
                    .ok_or(-2)??;
            }
            op::WORLD_UNLOAD => {
                let dim = self.world_dim(world).ok_or(-1)?;
                let how = r.int().unwrap_or(1);
                if world_access::in_use(dim) || !world_access::in_main_window() {
                    return Err(NOT_NOW);
                }
                if how != ASK_UNLOAD {
                    world_access::game_mut(|g| g.plugin_unload_world(dim, how != 0))
                        .ok_or(NOT_NOW)??;
                }
            }
            op::PLAYER_WORLD => {
                let world_of = |id: i32| {
                    let live = world_access::in_main_window()
                        .then(|| world_access::entity(id, |_, e| e.dim).flatten())
                        .flatten();
                    live.or_else(|| self.player_dims.read().get(&id).copied())
                };
                let id = r.int().ok_or(-1)?;
                if id < 0 {
                    let players: Vec<i32> = self.players.read().keys().copied().collect();
                    let worlds = players.iter().filter_map(|&p| Some((p, world_of(p)?)));
                    let worlds: Vec<(i32, u8)> = worlds.collect();
                    w.int(worlds.len() as i32);
                    for (player, dim) in worlds {
                        w.int(player).int(i32::from(dim));
                    }
                } else {
                    w.int(i32::from(world_of(id).ok_or(-1)?));
                }
            }
            op::PLAYER_TRAVEL => {
                let id = r.int().ok_or(-1)?;
                let dim = self.world_dim(world).ok_or(-1)?;
                let pos = [
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                    r.double().ok_or(-1)?,
                ];
                let rot = [r.double().ok_or(-1)? as f32, r.double().ok_or(-1)? as f32];
                let keep = r.int().unwrap_or(0);
                if self.player(id).is_none() {
                    return Err(-1);
                }
                let to = Pending::Travel {
                    id,
                    dim,
                    pos,
                    rot,
                    keep,
                };
                self.ops.lock().pending.push(to);
            }
            op::ITEM_META_GET => {
                let stack = parse_item(r.bytes().ok_or(-1)?);
                crate::item_meta::get(&stack, &mut w);
            }
            op::ITEM_META_SET => {
                let stack = parse_item(r.bytes().ok_or(-1)?);
                let stack = crate::item_meta::set(&stack, &mut r).ok_or(-1)?;
                item(&mut w, &stack);
            }
            op::MOB_LIST => {
                let dim = self.world_dim(world).ok_or(-1)?;
                match crate::near::area(&mut r) {
                    Some(area) => self.near(dim, &area, &mut w),
                    None => self.mob_list(dim, &mut w),
                }
            }
            op::MOB_GET => self.mob_get(&mut r, &mut w)?,
            op::MOB_WRITE => self.mob_write(self.world_dim(world).ok_or(-1)?, &mut r)?,
            op::MOB_SPAWN => self.mob_spawn(self.world_dim(world).ok_or(-1)?, &mut r, &mut w)?,
            op::BLOCK_SOUND => crate::host_blocks::sound(&mut r, &mut w)?,
            op::BLOCK_SHAPE => crate::host_blocks::shape(&mut r, &mut w)?,
            op::BLOCK_ENTITY_GET => {
                self.block_entity_get(self.world_dim(world).ok_or(-1)?, &mut r, &mut w)?
            }
            op::BLOCK_ENTITY_SET => {
                let p = crate::host_blocks::entity_set(self.world_dim(world).ok_or(-1)?, &mut r)?;
                self.ops.lock().pending.push(p);
            }
            op::BLOCK_ENTITY_LIST => crate::host_world::block_entity_list(
                self.world_dim(world).ok_or(-1)?,
                &mut r,
                &mut w,
            )?,
            op::BIOME_GET => {
                crate::host_world::biome_get(self.world_dim(world).ok_or(-1)?, &mut r, &mut w)?
            }
            op::BIOME_SET => self.biome_set(self.world_dim(world).ok_or(-1)?, &mut r)?,
            op::TABLE => crate::host_world::table(&mut r, &mut w)?,
            op::MOB_DATA => crate::host_world::mob_data(&mut r, &mut w)?,
            op::LIGHT_GET => self.light_get(self.world_dim(world).ok_or(-1)?, &mut r, &mut w)?,
            op::CHAT_DELIVER => self.queue_plugin_chat(&mut r)?,
            op::VANILLA_COMMAND => self.queue_vanilla_command(&mut r)?,
            op::SOUND => self.plugin_sound(self.world_dim(world).ok_or(-1)?, &mut r)?,
            op::PARTICLE => self.plugin_particle(self.world_dim(world).ok_or(-1)?, &mut r)?,
            op::BLOCK_CHANGE => self.plugin_block_change(&mut r)?,
            op::CONNECTION => self.plugin_connection(&mut r, &mut w)?,
            op::ENTITY => self.plugin_entity(&mut r, &mut w)?,
            op::PLAYER_DATA => self.plugin_player_data(&mut r, &mut w)?,
            op::RECIPE => self.plugin_recipe(&mut r, &mut w)?,
            op::COMMAND_TREE => self.plugin_command_tree(&mut r)?,
            op::SIGNED => self.plugin_signed(&mut r, &mut w)?,
            op::VANILLA_COMMANDS => self.vanilla_commands(&mut w),
            op::PLAYER_CHANNEL => {
                let id = r.int().ok_or(-1)?;
                let player = self.player(id).ok_or(-1)?;
                w.long(player.link.pipe_id() as i64);
            }
            op::REMOTE_CONSOLE => crate::admin::remote_console_op(&mut r, &mut w)?,
            op::MOB_STATE => self.mob_state(&mut r, &mut w)?,
            op::MOB_ACTION => self.mob_action(&mut r, &mut w)?,
            op::MOB_OFFERS => self.mob_offers(&mut r, &mut w)?,
            op::MOB_ITEMS => self.mob_items(&mut r, &mut w)?,
            op::THING_STATE => self.thing_state(&mut r, &mut w)?,
            op::THING_ITEMS => self.thing_items(&mut r, &mut w)?,
            crate::plugin_entity_api::READ..=crate::plugin_entity_api::QUERY => {
                self.entity_api(op, &mut r, &mut w)?
            }
            op if crate::host_level::OPS.contains(&op) => {
                self.level_call(op, world, &mut r, &mut w)?
            }
            op if crate::host_world_queries::OPS.contains(&op) => {
                self.world_entity_call(op, world, &mut r, &mut w)?
            }
            op::PLAYER_ENTITY => self.plugin_player(&mut r, &mut w)?,
            op::PLAYER_CLIENT => self.plugin_client(&mut r)?,
            op::SIGHT => self.plugin_sight(&mut r, &mut w)?,
            op::STATISTIC => self.plugin_stat(&mut r, &mut w)?,
            op::OFFLINE_PLAYER => self.plugin_offline(&mut r, &mut w)?,
            op::ITEM => self.plugin_item(&mut r, &mut w)?,
            op::SERVER => self.plugin_server(&mut r, &mut w)?,
            op::PLAYER_LINK => self.plugin_link(&mut r, &mut w)?,
            op::PROFILE_CACHE => self.profile_cache(&mut r, &mut w)?,
            op::PROFILE_LOOKUP => self.profile_lookup(&mut r, &mut w)?,
            op::PROFILE_FETCH => self.profile_fetch(&mut r, &mut w)?,
            crate::plugin_packets::PACKET_SEND => self.plugin_packet_send(&mut r)?,
            crate::plugin_packets::REGISTRY_DATA => self.plugin_registry_data(&mut r, &mut w)?,
            crate::sections::SECTIONS => {
                let dim = self.world_dim(world).ok_or(-1)?;
                self.section_call(dim, &mut r, &mut w)?
            }
            crate::plugin_packets::PACKETS_WAIT => crate::plugin_packets::note_waiting(),
            crate::plugin_ears::PACKET_SERVICE => self.packet_service(&mut r, &mut w)?,
            crate::block_batches::BLOCK_BATCH => self.batch_call(world, &mut r, &mut w)?,
            crate::plugin_snapshots::SNAPSHOTS => self.snapshot_call(world, &mut r, &mut w)?,
            crate::plugin_metrics::METRICS => self.metrics_call(&mut r, &mut w)?,
            crate::plugin_tiles::TILES => self.tile_call(world, &mut r, &mut w)?,
            crate::plugin_packets::PACKETS_FORGET => self.kept_frames.lock().clear(),
            crate::plugin_packets::ENTITY_DATA => self.plugin_entity_data(&mut r, &mut w)?,
            crate::configuring::CONFIGURING => self.plugin_configuring(&mut r, &mut w)?,
            crate::memory::JAVA_MEMORY => self.java_memory_report(&mut r)?,
            crate::logs::PLUGIN_LOG => {
                let level = r.int().ok_or(-1)?;
                let thread = r.str().ok_or(-1)?;
                let line = r.str().ok_or(-1)?;
                crate::logs::from_java_thread(thread, || self.log(level, line));
            }
            crate::pipelines::PLAYER_PIPELINE => self.player_pipeline(&mut r, &mut w)?,
            op::BREWING => self.plugin_brewing(&mut r, &mut w)?,
            op::MENU_VIEW => {
                let id = r.int().ok_or(-1)?;
                crate::plugin_menus::read(self.player(id).as_deref(), &mut w)?;
            }
            op::TILE_ACT => self.tile_act(self.world_dim(world).ok_or(-1)?, &mut r, &mut w)?,
            op::LOOT => crate::host_loot::call(self.world_dim(world), &mut r, &mut w)?,
            op::DATAPACK => self.plugin_datapacks(&mut r, &mut w)?,
            op::MOB_GOALS => self.plugin_goals(&mut r, &mut w)?,
            op::PAPER_INFO => self.paper_info(world, &mut r, &mut w)?,
            op::NOTICE => self.plugin_notice(&mut r, &mut w)?,
            op::QUIT_REASON => {
                let id = r.int().ok_or(-1)?;
                w.int(
                    self.player(id)
                        .map_or(0, |p| i32::from(p.link.quit_reason())),
                );
            }
            _ => return Err(-1),
        }
        Ok(w.finish())
    }
}

/// Position of the other half of a double chest.
pub(crate) fn chest_partner(state: u32, pos: [i32; 3]) -> Option<[i32; 3]> {
    use magnetite_block::{Dir, offset, state::prop};
    let facing = prop(state, "facing").and_then(Dir::from_name)?;
    match prop(state, "type")? {
        "left" => Some(offset(pos, facing.clockwise())),
        "right" => Some(offset(pos, facing.counter_clockwise())),
        _ => None,
    }
}

/// How a plugin reads a container.
mod reach {
    /// Every slot as stored.
    pub const CONTENTS: i32 = 1;
    /// Whether anything is inside.
    pub const EMPTY: i32 = 2;
    /// The half that holds it rolls.
    pub const SLOT: i32 = 3;
    /// Every slot one by one.
    pub const EVERY: i32 = 4;
}

// Slots plugins see in a block entity.
fn slots_of(be: &BlockEntity) -> Option<Vec<ItemStack>> {
    if let Some(n) = container_size(&be.kind) {
        return Some(read_items(be, n));
    }
    let n = slot_count(&be.kind)?;
    Some((0..n).filter_map(|i| plugin_slot(be, i)).collect())
}

impl GameHost {
    /// The halves of a container in slot order.
    pub(crate) fn container_halves(&self, dim: u8, pos: [i32; 3]) -> Result<Vec<[i32; 3]>, i32> {
        let (state, kind) = self.tile_kind(dim, pos)?.ok_or(-1)?;
        slot_count(&kind).ok_or(-1)?;
        if kind.ends_with("chest")
            && let Some(other) = chest_partner(state, pos)
            && let Ok(Some((ostate, _))) = self.tile_kind(dim, other)
            && magnetite_block::state::block_id(ostate) == magnetite_block::state::block_id(state)
        {
            let first = magnetite_block::state::prop(state, "type") == Some("right");
            return Ok(if first {
                vec![pos, other]
            } else {
                vec![other, pos]
            });
        }
        Ok(vec![pos])
    }

    // The slots of a container with the writes plugins queued earlier in this tick.
    fn container_slots(&self, dim: u8, halves: &[[i32; 3]]) -> Vec<ItemStack> {
        halves
            .iter()
            .filter_map(|&p| self.tile_now(dim, p).ok()?)
            .flat_map(|(_, be)| slots_of(&be).unwrap_or_default())
            .collect()
    }
}

impl GameHost {
    // Rolls the loot a read reaches like the container method behind it.
    fn open_for_read(&self, dim: u8, halves: &[[i32; 3]], how: i32, slot: i32) {
        let half = 27;
        let reached = match (how, halves.len()) {
            (reach::CONTENTS, 2) | (reach::EMPTY | reach::EVERY, _) => 0..halves.len(),
            (reach::SLOT, 2) => {
                let at = usize::from(slot >= half);
                at..at + 1
            }
            (reach::SLOT, _) => 0..1,
            _ => return,
        };
        for i in reached {
            let p = halves[i];
            let sealed = world_access::with_chunk(dim, [p[0] >> 4, p[2] >> 4], |c| {
                let key = magnetite_world::local_key(p[0], p[1], p[2]);
                let be = c.block_entities.get(&key);
                be.is_some_and(|be| magnetite_entity::loot_refill::sealed(&be.data))
            });
            // The loot event may call back into the queue.
            if sealed == Ok(true) {
                world_access::game_mut(|g| {
                    g.with_dim(dim, |g| {
                        g.with_level(|l| magnetite_block::container_loot::unpack(l, p, None))
                    })
                });
            }
            let seen = (i + 1) * half as usize;
            if how == reach::EMPTY
                && i + 1 < halves.len()
                && self
                    .container_slots(dim, halves)
                    .iter()
                    .take(seen)
                    .any(|s| !s.is_empty())
            {
                return;
            }
        }
    }

    // Reads one container block.
    fn block_items(
        &self,
        dim: u8,
        pos: [i32; 3],
        (how, slot): (i32, i32),
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        let halves = self.container_halves(dim, pos)?;
        self.open_for_read(dim, &halves, how, slot);
        let (_, kind) = self.tile_kind(dim, pos)?.ok_or(-1)?;
        let items = self.container_slots(dim, &halves);
        w.str(&kind).int(items.len() as i32);
        for s in &items {
            item(w, s);
        }
        Ok(())
    }
}

impl Game {
    /// Publishes the mirrors plugins read.
    pub(crate) fn publish_ops(&self) {
        self.publish_mobs();
        self.publish_level();
        self.publish_skies();
        let mut ops = self.host.ops.lock();
        if self.tick.is_multiple_of(20) || ops.rules.is_empty() {
            let of = |d: &u8| {
                let rules = self.world.cmd.rules_of(crate::dimension::name(*d));
                let all = rules.all_text().into_iter().map(|(_, v)| v);
                (*d, all.collect())
            };
            ops.rules = self.worlds.defs.keys().map(of).collect();
        }
        let difficulty = |d: &u8| {
            let of = self.world.difficulty_of(crate::dimension::name(*d));
            (*d, of.0 as i64)
        };
        ops.difficulties.clear();
        let all = self.worlds.defs.keys().map(difficulty);
        ops.difficulties.extend(all);
        let fallback = magnetite_command::border::WorldBorder::default();
        ops.border.retain(|d, _| self.worlds.contains(*d));
        for &d in self.worlds.defs.keys() {
            let b = self
                .world
                .cmd
                .border_of(crate::dimension::name(d))
                .unwrap_or(&fallback);
            ops.border.insert(
                d,
                [
                    b.center_x,
                    b.center_z,
                    b.size(),
                    b.lerp_target(),
                    b.lerp_time() as f64,
                    b.damage_per_block,
                    b.safe_zone,
                    f64::from(b.warning_blocks),
                    f64::from(b.warning_time),
                ],
            );
        }
    }

    /// Applies the work plugins queued through the host call.
    pub(crate) fn apply_host_ops(&mut self) {
        self.apply_attribute_writes();
        let pending = self.host.ops.lock().take_ready();
        for p in pending {
            match p {
                Pending::Rule(dim, i, v) => {
                    self.with_dim(dim, |g| g.set_rule(i, v));
                }
                Pending::Difficulty(dim, v) => {
                    self.with_dim(dim, |g| g.write_difficulty(v));
                }
                Pending::Border(dim, field, a, b) => self.apply_border(dim, field, a, b),
                Pending::Board(records) => self.apply_board(&records),
                Pending::Follow(names) => self.follow_criteria(names),
                Pending::BoardView(id, shown) => self.show_board(id, shown),
                Pending::BoardPackets(id, records) => {
                    self.host.scoreboard_ops(id, &records);
                }
                p @ (Pending::Slot { .. } | Pending::BlockEntity { .. }) => self.land_tile(p),
                Pending::Mob(id, w) => {
                    self.on_entities(&[id], |g| g.apply_mob_write(id, w));
                }
                Pending::Spawn(dim, e) => self.spawn_pending(dim, e),
                Pending::Away(..) => {}
                Pending::Riders { dim, vehicle, tags } => {
                    self.with_dim(dim, |g| {
                        // A cancelled spawn leaves nothing to ride.
                        if g.entities.get(vehicle).is_none() {
                            return;
                        }
                        let mut knots = Vec::new();
                        for t in &tags {
                            g.spawn_saved_entity(t, Some(vehicle), &mut knots);
                        }
                    });
                }
                Pending::Company { dim, of, effects } => {
                    self.with_dim(dim, |g| {
                        if g.entities.get(of).is_some() {
                            g.apply_effects(effects);
                        }
                    });
                }
                Pending::Travel {
                    id,
                    dim,
                    pos,
                    rot,
                    keep,
                } => {
                    if self.dim_of(id) == dim {
                        self.with_dim(dim, |g| g.move_entity_keeping(id, pos, Some(rot), keep));
                    } else {
                        self.teleport_dimension(id, crate::dimension::name(dim), pos, Some(rot));
                    }
                }
                Pending::SpawnerDelay { dim, pos } => {
                    self.with_dim(dim, |g| {
                        g.with_level(|level| crate::spawning::mob_spawner::delay_event(level, pos));
                    });
                }
                Pending::MobState(id, key, v) => {
                    self.visiting(&[id], |g| crate::host_species::apply(g, id, &key, &v));
                }
                Pending::Thing(id, key, v) => {
                    self.visiting(&[id], |g| {
                        crate::plugin_things::apply_pending(g, id, &key, &v);
                    });
                }
            }
        }
        self.apply_world_ops();
        self.apply_level_ops();
        self.apply_world_query_ops();
        self.apply_entity_api_ops();
    }

    /// Puts an entity a plugin spawned into its world.
    pub(crate) fn spawn_pending(&mut self, dim: u8, e: Box<crate::game::GameEntity>) {
        self.with_dim(dim, |g| g.add_entity(*e));
    }

    /// Puts entities plugins spawned earlier in this window into the world at once.
    pub(crate) fn land_spawns(&mut self, ids: &[i32]) {
        let taken: Vec<Pending> = {
            let mut ops = self.host.ops.lock();
            let all = std::mem::take(&mut ops.pending);
            let now = |id: &i32| ids.contains(id) && !ops.kept.contains(id);
            let (mine, rest): (Vec<Pending>, Vec<Pending>) = all
                .into_iter()
                .partition(|p| matches!(p, Pending::Spawn(_, e) if now(&e.id)));
            ops.pending = rest;
            mine
        };
        for p in taken {
            if let Pending::Spawn(dim, e) = p {
                self.spawn_pending(dim, e);
            }
        }
    }

    fn apply_border(&mut self, dim: u8, field: i32, a: f64, b: f64) {
        use magnetite_command::border::{MAX_CENTER, MAX_SIZE};
        let border = self.world.cmd.border_of_mut(crate::dimension::name(dim));
        match field {
            0 => {
                border.set_center(
                    a.clamp(-MAX_CENTER, MAX_CENTER),
                    b.clamp(-MAX_CENTER, MAX_CENTER),
                );
            }
            1 => {
                border.set_size(a.clamp(1.0, MAX_SIZE));
            }
            2 => {
                let from = border.size();
                border.lerp_size(from, a.clamp(1.0, MAX_SIZE), b as i64);
            }
            3 => border.set_damage_per_block(a),
            4 => border.set_safe_zone(a),
            5 => border.set_warning_blocks(a as i32),
            6 => border.set_warning_time(a as i32),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "host_ops_tests.rs"]
mod tests;
