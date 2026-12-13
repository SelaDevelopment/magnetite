use crate::args::GameMode;
use crate::lists::Lists;
use crate::selector::Target;
use magnetite_text::Component;
use uuid::Uuid;

/// Access to the server lists. Servers lock them per use, so plugins can read them meanwhile.
pub type ListsGuard<'a> = Box<dyn std::ops::DerefMut<Target = Lists> + 'a>;

/// World difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    /// All in id order.
    pub const ALL: [Difficulty; 4] = [Self::Peaceful, Self::Easy, Self::Normal, Self::Hard];

    /// Lower case name.
    pub fn name(self) -> &'static str {
        ["peaceful", "easy", "normal", "hard"][self as usize]
    }

    /// Difficulty for a name.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == s)
    }
}

/// Weather state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weather {
    /// No rain.
    Clear,
    Rain,
    /// Rain and thunder.
    Thunder,
}

/// Ticks of clear weather the weather command and the cycle pick, like ServerLevel RAIN_DELAY.
pub const RAIN_DELAY: (i32, i32) = (12000, 180000);
/// Ticks rain lasts, like RAIN_DURATION.
pub const RAIN_DURATION: (i32, i32) = (12000, 24000);
/// Ticks until thunder starts, like THUNDER_DELAY.
pub const THUNDER_DELAY: (i32, i32) = (12000, 180000);
/// Ticks thunder lasts, like THUNDER_DURATION.
pub const THUNDER_DURATION: (i32, i32) = (3600, 15600);

/// The timers and flags of vanilla WeatherData and the rain and thunder levels easing towards them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WeatherData {
    /// Ticks of forced clear weather left.
    pub clear_time: i32,
    /// Ticks until the raining flag flips.
    pub rain_time: i32,
    /// Ticks until the thundering flag flips.
    pub thunder_time: i32,
    /// The rain the cycle aims for.
    pub raining: bool,
    /// The thunder the cycle aims for.
    pub thundering: bool,
    /// Rain level now, from zero to one.
    pub rain_level: f32,
    /// Rain level of the last tick.
    pub o_rain_level: f32,
    /// Thunder level now, from zero to one.
    pub thunder_level: f32,
    /// Thunder level of the last tick.
    pub o_thunder_level: f32,
}

impl WeatherData {
    /// True when the sky rains, like Level isRaining.
    pub fn is_raining(&self) -> bool {
        self.rain_level > 0.2
    }

    /// True when the sky thunders, the thunder level weighed by the rain like Level isThundering.
    pub fn is_thundering(&self) -> bool {
        f64::from(self.thunder_level * self.rain_level) > 0.9
    }

    /// The weather the sky shows.
    pub fn shown(&self) -> Weather {
        match (self.is_raining(), self.is_thundering()) {
            (_, true) => Weather::Thunder,
            (true, false) => Weather::Rain,
            _ => Weather::Clear,
        }
    }

    /// Sets the timers and flags like MinecraftServer setWeatherParameters.
    pub fn set_parameters(&mut self, clear: i32, rain: i32, raining: bool, thundering: bool) {
        self.clear_time = clear;
        self.rain_time = rain;
        self.thunder_time = rain;
        self.raining = raining;
        self.thundering = thundering;
    }

    /// Levels that match the flags at once, like ServerLevel prepareWeather on load.
    pub fn prepare(&mut self) {
        let rain = if self.raining { 1.0 } else { 0.0 };
        let thunder = if self.raining && self.thundering {
            1.0
        } else {
            0.0
        };
        self.rain_level = rain;
        self.o_rain_level = rain;
        self.thunder_level = thunder;
        self.o_thunder_level = thunder;
    }
}

/// Bits of world state changed by commands.
pub mod changed {
    /// Time or clock rate.
    pub const TIME: u32 = 1;
    pub const WEATHER: u32 = 2;
    pub const DIFFICULTY: u32 = 4;
    /// World spawn.
    pub const SPAWN: u32 = 8;
}

/// World wide settings that commands read and change.
#[derive(Debug, Clone)]
pub struct WorldState {
    /// World seed.
    pub seed: i64,
    /// Ticks since the world was created.
    pub game_time: i64,
    /// Overworld clock ticks.
    pub day_time: i64,
    /// Whether the clock stands still.
    pub clock_paused: bool,
    /// Clock speed.
    pub clock_rate: f32,
    /// Weather timers, flags and levels.
    pub weather: WeatherData,
    pub difficulty: Difficulty,
    /// Players may no longer change the difficulty.
    pub difficulty_locked: bool,
    /// Game mode for new players.
    pub default_game_mode: GameMode,
    /// World spawn block.
    pub spawn: [i32; 3],
    /// World spawn yaw and pitch.
    pub spawn_rot: [f32; 2],
    /// Idle kick minutes, zero for never.
    pub idle_timeout: i32,
    /// Whether autosave runs.
    pub autosave: bool,
    /// Whether players see command feedback.
    pub feedback: bool,
    /// Whether admin commands are logged.
    pub log_admin: bool,
    /// Change bits for the game to apply.
    pub changed: u32,
    /// Game rules, scoreboard, border and the other state of the command set.
    pub cmd: crate::state::CommandState,
}

impl Default for WorldState {
    fn default() -> Self {
        Self {
            seed: 0,
            game_time: 0,
            day_time: 6000,
            clock_paused: false,
            clock_rate: 1.0,
            weather: WeatherData::default(),
            difficulty: Difficulty::Easy,
            difficulty_locked: false,
            default_game_mode: GameMode::Survival,
            spawn: [0, 64, 0],
            spawn_rot: [0.0; 2],
            idle_timeout: 0,
            autosave: true,
            feedback: true,
            log_admin: true,
            changed: 0,
            cmd: Default::default(),
        }
    }
}

/// Live performance numbers for the tps command.
#[derive(Debug, Clone, Default)]
pub struct TpsReport {
    /// Ticks per second over 5 seconds, 1 minute and 5 minutes.
    pub tps: [f64; 3],
    /// Average, lowest and highest tick time over the last 5 seconds.
    pub mspt: [f64; 3],
    /// Median, 95th and 99th percentile tick time.
    pub percentiles: [f64; 3],
    /// Worker threads in the tile pool.
    pub workers: usize,
    /// Workers that ran tile work in the last tick.
    pub workers_busy: usize,
    /// Active tiles.
    pub tiles: usize,
    /// Slowest tiles with their tile coordinates and milliseconds.
    pub hot_tiles: Vec<([i32; 2], f32)>,
    /// Milliseconds per phase.
    pub phases: [f32; 8],
    /// Online players.
    pub players: usize,
    /// Loaded entities.
    pub entities: usize,
    /// Loaded chunks.
    pub chunks: usize,
    /// Milliseconds per tick spent in plugin code.
    pub plugin_ms: f32,
    /// Whether plugins run.
    pub plugins: bool,
    /// Seconds since start.
    pub uptime: u64,
}

/// Memory of the server process for the memory command, in bytes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryReport {
    /// Resident memory of the process as panels and top show it, None where unknown.
    pub resident: Option<u64>,
    /// Highest resident memory since start.
    pub peak: Option<u64>,
    /// What the Java side last reported, when plugins run.
    pub java: Option<JavaMemory>,
    /// Online players.
    pub players: usize,
    /// Loaded entities.
    pub entities: usize,
    /// Loaded chunks.
    pub chunks: usize,
}

/// Memory the Java side of the plugin bridge holds, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JavaMemory {
    /// Heap in use, live objects and garbage not collected yet.
    pub heap_used: u64,
    /// Heap the JVM holds from the system.
    pub heap_committed: u64,
    /// Largest heap allowed, the Xmx setting.
    pub heap_max: u64,
    /// Classes, compiled code and other JVM memory outside the heap.
    pub non_heap: u64,
    /// Direct and mapped buffers, such as Netty's.
    pub buffers: u64,
}

impl JavaMemory {
    /// Everything the Java side holds that the JVM counts.
    pub fn held(&self) -> u64 {
        self.heap_committed + self.non_heap + self.buffers
    }
}

/// What the game offers to commands.
pub trait Server {
    /// Online players.
    fn players(&self) -> Vec<Target>;
    /// Smoothed latency of a player in milliseconds.
    fn ping(&self, _player: i32) -> Option<i32> {
        None
    }
    /// Every entity, players included.
    fn entities(&self) -> Vec<Target>;
    /// Sends a system message to a player.
    fn tell(&mut self, player: i32, msg: Component);
    /// Writes a line to the console.
    fn console(&mut self, line: String);
    /// Writes a line to the server log, even while the console source is RCON.
    fn log(&mut self, line: String) {
        self.console(line);
    }
    /// Whether the console source running now tells operators about its commands.
    fn console_informs_admins(&self) -> bool {
        true
    }
    /// Whether the console source running now is RCON rather than the server itself.
    fn remote_console(&self) -> bool {
        false
    }
    /// Kicks players off the whitelist when it is enforced.
    fn kick_unlisted(&mut self) {}
    /// Puts players in the default game mode when it is forced, returns how many changed.
    fn enforce_game_mode(&mut self) -> i32 {
        0
    }
    /// Disconnects a player.
    fn kick(&mut self, player: i32, reason: Component);
    /// Changes a player game mode.
    fn set_game_mode(&mut self, player: i32, mode: GameMode);
    /// Moves an entity, keeping its rotation when none is given.
    fn teleport(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>);
    /// Spawns an entity.
    fn summon(
        &mut self,
        kind: &str,
        pos: [f64; 3],
    ) -> Result<Target, crate::dispatch::CommandError>;
    /// Kills an entity.
    fn kill(&mut self, id: i32);
    /// Sets a block, false outside the loaded world.
    fn set_block(&mut self, pos: [i32; 3], state: u32) -> bool;
    /// Block state at a position.
    fn block(&self, pos: [i32; 3]) -> Option<u32>;
    /// Sets a player respawn point.
    fn set_spawn(&mut self, player: i32, pos: [i32; 3], rot: [f32; 2]);
    /// Sends a player to another server.
    fn transfer(&mut self, player: i32, host: &str, port: i32);
    /// Shows a title, subtitle or action bar.
    fn title(&mut self, player: i32, kind: TitleKind);
    /// Stops the server.
    fn stop(&mut self);
    /// Saves the world, false on failure.
    fn save(&mut self, flush: bool) -> bool;
    /// Player slots.
    fn max_players(&self) -> usize;
    /// Whether players are checked with Mojang.
    fn online_mode(&self) -> bool;
    /// Remote IP of a player.
    fn ip(&self, player: i32) -> Option<String>;
    /// Called when a player permission level changes.
    fn permissions_changed(&mut self, uuid: Uuid);
    /// Updates a key in server.properties.
    fn set_property(&mut self, key: &str, value: &str);
    /// World settings.
    fn world(&mut self) -> &mut WorldState;
    /// Asks plugins about a clock jump of the time command. None when cancelled, else the ticks.
    fn time_skip(&mut self, ticks: i64) -> Option<i64> {
        Some(ticks)
    }
    /// Operators, whitelist and bans, held only while the guard lives.
    fn lists(&mut self) -> ListsGuard<'_>;
    /// The account a profile argument name stands for, like the vanilla name cache.
    fn profile_by_name(&mut self, name: &str) -> crate::usercache::NameLookup {
        use crate::usercache::NameLookup;
        if let Some(p) = self
            .players()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        {
            return NameLookup::Found(crate::lists::Profile {
                uuid: p.uuid,
                name: p.name,
            });
        }
        let known = {
            let lists = self.lists();
            lists
                .ops
                .iter()
                .map(|(p, _)| p)
                .chain(lists.whitelist.iter())
                .chain(lists.bans.iter().filter_map(|b| b.profile.as_ref()))
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .cloned()
        };
        if let Some(p) = known {
            return NameLookup::Found(p);
        }
        if !self.online_mode() && !name.is_empty() {
            return NameLookup::Found(crate::lists::Profile {
                uuid: crate::args::offline_uuid(name),
                name: name.to_owned(),
            });
        }
        NameLookup::Unknown
    }
    /// Performance numbers.
    fn tps(&self) -> TpsReport;
    /// Memory numbers.
    fn memory(&self) -> MemoryReport {
        MemoryReport::default()
    }
    /// Gives items to a player, what does not fit is dropped.
    fn give_item(&mut self, _player: i32, _item: &str, _count: i32) {}
    /// Counts or removes items by id or tag, a negative max only counts, zero tests.
    fn clear_items(&mut self, _player: i32, _item: Option<&str>, _max: i32) -> i32 {
        0
    }
    /// Sets a slot by vanilla slot name such as hotbar.0, false for an invalid slot.
    fn set_slot(&mut self, _player: i32, _slot: &str, _item: &str, _count: i32) -> bool {
        false
    }
    /// Unlocks or locks recipes, no names means all, returns how many changed.
    fn recipes(&mut self, _player: i32, _unlock: bool, _names: &[String]) -> i32 {
        0
    }
    /// Carries out an effect, experience, damage or attribute request, answering with a value.
    fn survival(
        &mut self,
        _op: crate::survival::SurvivalOp,
    ) -> Result<f64, crate::dispatch::CommandError> {
        Err(crate::lang::text("Not supported by this server").into())
    }
    /// World settings, read only.
    fn world_ref(&self) -> &WorldState;
    /// The command state, read only.
    fn cmd(&self) -> &crate::state::CommandState {
        &self.world_ref().cmd
    }
    /// The command state.
    fn cmd_mut(&mut self) -> &mut crate::state::CommandState {
        &mut self.world().cmd
    }
    /// Saved data of an entity, none for unknown entities.
    fn entity_nbt(&self, _id: i32) -> Option<magnetite_nbt::Compound> {
        None
    }
    /// Replaces saved data of an entity, false when not possible.
    fn set_entity_nbt(&mut self, _id: i32, _tag: &magnetite_nbt::Compound) -> bool {
        false
    }
    /// Saved data of a block entity.
    fn block_entity_nbt(&self, _pos: [i32; 3]) -> Option<magnetite_nbt::Compound> {
        None
    }
    /// Replaces the saved data of a block entity, false when there is none.
    fn set_block_entity_nbt(&mut self, _pos: [i32; 3], _tag: &magnetite_nbt::Compound) -> bool {
        false
    }
    /// Eye height of an entity.
    fn eye_height(&self, _id: i32) -> f64 {
        1.62
    }
    /// Height of a heightmap at a column, none when the chunk is not loaded.
    fn height(&self, _heightmap: &str, _x: i32, _z: i32) -> Option<i32> {
        None
    }
    /// Whether the chunk of a block position is loaded.
    fn is_loaded(&self, pos: [i32; 3]) -> bool {
        self.block(pos).is_some()
    }
    /// Biome id at a position.
    fn biome_at(&self, _pos: [i32; 3]) -> Option<String> {
        None
    }
    /// Tests an environment attribute check at a position, false when it cannot be read.
    fn attribute_check(&self, _check: &serde_json::Value, _pos: [f64; 3]) -> bool {
        false
    }
    /// One entity by id, none when it is not loaded or dead.
    fn entity(&self, id: i32) -> Option<Target> {
        self.entities().into_iter().find(|t| t.id == id)
    }
    /// Entities related to an entity, such as vehicle, passengers, owner or target.
    fn relation(&self, _id: i32, _relation: &str) -> Vec<i32> {
        Vec::new()
    }
    /// Dimension id of an entity.
    fn dimension_of(&self, _id: i32) -> String {
        "minecraft:overworld".to_owned()
    }
    /// Moves an entity to a position in another dimension, false when it cannot.
    fn teleport_to_dimension(
        &mut self,
        _id: i32,
        _dim: &str,
        _pos: [f64; 3],
        _rot: Option<[f32; 2]>,
    ) -> bool {
        false
    }
    /// Dimension ids of the server.
    fn dimensions(&self) -> Vec<String> {
        vec!["minecraft:overworld".to_owned()]
    }
    /// Spawns an entity with saved data merged in.
    fn summon_with(
        &mut self,
        kind: &str,
        pos: [f64; 3],
        _nbt: &magnetite_nbt::Compound,
    ) -> Result<Target, crate::dispatch::CommandError> {
        self.summon(kind, pos)
    }
    /// Rolls the loot an owner still holds back, before a command reads its slots.
    fn open_slots(&mut self, _owner: magnetite_entity::slot_source::SlotOwner) {}
    /// Saved form of the stack in a numbered slot, empty for an empty slot, none when there is no such slot, like getSlot.
    fn item_slot(
        &self,
        _owner: magnetite_entity::slot_source::SlotOwner,
        _slot: i32,
    ) -> Option<magnetite_nbt::Compound> {
        None
    }
    /// Puts a saved stack into a numbered slot, false when the slot refuses it, like SlotAccess set.
    fn set_item_slot(
        &mut self,
        _owner: magnetite_entity::slot_source::SlotOwner,
        _slot: i32,
        _item: &magnetite_nbt::Compound,
    ) -> bool {
        false
    }
    /// Writes back a saved stack whose contents changed where it lies, a plain set by default.
    fn put_item_slot(
        &mut self,
        owner: magnetite_entity::slot_source::SlotOwner,
        slot: i32,
        item: &magnetite_nbt::Compound,
    ) {
        self.set_item_slot(owner, slot, item);
    }
    /// True when the block entity at a position is a container, like the item command checks.
    fn is_container(&self, _pos: [i32; 3]) -> bool {
        false
    }
    /// Concrete slot names a slot or wildcard such as container.* stands for, none when invalid.
    fn slot_names(&self, _holder: &SlotHolder, _slots: &str) -> Option<Vec<String>> {
        None
    }
    /// Saved form of the stack in a slot, empty for an empty slot, none for an invalid one.
    fn get_slot(&self, _holder: &SlotHolder, _slot: &str) -> Option<magnetite_nbt::Compound> {
        None
    }
    /// Puts a saved stack into a slot, none empties it, false for an invalid slot.
    fn put_slot(
        &mut self,
        _holder: &SlotHolder,
        _slot: &str,
        _item: Option<&magnetite_nbt::Compound>,
    ) -> bool {
        false
    }
    /// Gives a saved stack to a player, what does not fit drops, false when the item is invalid.
    fn give_stack(&mut self, _player: i32, _item: &magnetite_nbt::Compound) -> bool {
        false
    }
    /// Drops a saved stack as an item entity.
    fn spawn_item(&mut self, _pos: [f64; 3], _item: &magnetite_nbt::Compound) -> bool {
        false
    }
    /// Makes an entity ride another, errors with the language key of the failure.
    fn mount(&mut self, _passenger: i32, _vehicle: i32) -> Result<(), &'static str> {
        Err("commands.ride.mount.failure.generic")
    }
    /// Makes an entity leave its vehicle, false when it rides nothing.
    fn dismount(&mut self, _passenger: i32) -> bool {
        false
    }
    /// Plays the arm swing of an entity.
    fn swing(&mut self, _id: i32, _offhand: bool) {}
    /// Puts a spectator in the view of an entity, none returns it to its own view, false when the target is gone.
    fn spectate(&mut self, _player: i32, _target: Option<i32>) -> bool {
        true
    }
    /// Folder of the world on disk.
    fn world_dir(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// Folder of the server, where the debug reports go.
    fn server_dir(&self) -> Option<std::path::PathBuf> {
        None
    }
    /// Earns one criterion or all remaining ones of an advancement, false when nothing changed.
    fn adv_award(&mut self, _player: i32, _advancement: &str, _criterion: Option<&str>) -> bool {
        false
    }
    /// Loses one criterion or all earned ones of an advancement, false when nothing changed.
    fn adv_revoke(&mut self, _player: i32, _advancement: &str, _criterion: Option<&str>) -> bool {
        false
    }
    /// Sets the biome of every quart cell inside a block box, optionally only where the filter matches.
    fn fill_biome(
        &mut self,
        _min: [i32; 3],
        _max: [i32; 3],
        _biome: &str,
        _filter: Option<&str>,
    ) -> Result<i32, &'static str> {
        Err("commands.fillbiome.no_changes")
    }
    /// Finds the nearest structure, biome or point of interest of an id or tag from a position.
    fn locate(&self, _kind: &str, _id: &str, _origin: [i32; 3]) -> Option<([i32; 3], String)> {
        None
    }
    /// Every layer of an environment attribute at a position in the current dimension, none when unknown.
    fn environment_attribute(&self, _id: &str, _pos: [f64; 3]) -> Option<AttributeLayers> {
        None
    }
    /// Rolls a loot table and returns the stacks in saved form.
    fn roll_loot(&mut self, _table: &str, _req: &LootReq) -> Vec<magnetite_nbt::Compound> {
        Vec::new()
    }
    /// Places a feature, structure or template, errors with the language key of the failure.
    fn place(&mut self, _op: &PlaceOp) -> Result<(), &'static str> {
        Err("commands.place.feature.failed")
    }
    /// Dimension id commands currently act on.
    fn current_dimension(&self) -> String {
        "minecraft:overworld".to_owned()
    }
    /// Makes commands act on the chunks of a dimension, false when it does not exist.
    fn enter_dimension(&mut self, _dim: &str) -> bool {
        true
    }
    /// Reloads data packs from the world folder.
    fn reload_datapacks(&mut self) {}
    /// Ids of the attribute modifiers an entity has on an attribute.
    fn attribute_modifiers(&mut self, _id: i32, _attribute: &str) -> Vec<String> {
        Vec::new()
    }
    /// Called after the forced chunks changed.
    fn forceload_changed(&mut self) {}
    /// Called after a game rule changed with its short id and text value.
    fn rule_changed(&mut self, _id: &str, _value: &str) {}
}

/// One layer of an environment attribute value, like EnvironmentAttributeLayerValues.LayerValue.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeLayer {
    /// Position among the layers, none for the base value.
    pub index: Option<usize>,
    /// What the layer is, such as Biome or Timeline.
    pub kind: String,
    /// The modifier with its argument, when the layer describes one.
    pub modifier: Option<String>,
    /// The value once this layer applied, as debug text.
    pub value: String,
    /// Whether the layer is switched off.
    pub disabled: bool,
}

/// An environment attribute value and the layers that made it, like EnvironmentAttributeLayerValues.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeLayers {
    /// The final value as debug text.
    pub value: String,
    /// The base value first, then every layer in order.
    pub layers: Vec<AttributeLayer>,
}

/// What a loot command rolls the table for.
#[derive(Debug, Clone, PartialEq)]
pub enum LootReq {
    /// A plain table at a position.
    Plain {
        /// Origin of the roll.
        pos: [f64; 3],
        /// Entity running the command, the this entity of the roll.
        by: Option<i32>,
    },
    /// The drops of an entity.
    Entity {
        /// Entity id.
        id: i32,
        /// Entity running the command, the killer like vanilla, none for the console.
        killer: Option<i32>,
    },
    /// The drops of a block broken with a tool.
    Block {
        /// Block position.
        pos: [i32; 3],
        /// Tool in saved form.
        tool: Option<magnetite_nbt::Compound>,
        /// Entity running the command, the this entity of the roll.
        by: Option<i32>,
    },
    /// A fishing catch.
    Fish {
        /// Hook position.
        pos: [i32; 3],
        /// Entity running the command, the this entity of the roll.
        by: Option<i32>,
    },
}

/// What the place command puts into the world.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaceOp {
    /// A configured feature.
    Feature {
        /// Feature id.
        id: String,
        /// Block position.
        pos: [i32; 3],
    },
    /// A structure start of a chunk.
    Structure {
        /// Structure id.
        id: String,
        /// Block position.
        pos: [i32; 3],
    },
    /// A jigsaw pool assembled at a position.
    Jigsaw {
        /// Template pool id.
        pool: String,
        /// Name of the start connector.
        target: String,
        /// Maximum depth.
        depth: i32,
        /// Block position.
        pos: [i32; 3],
    },
    /// A structure template.
    Template {
        /// Template id.
        id: String,
        /// Block position.
        pos: [i32; 3],
        /// Rotation, none, 90, 180 and minus 90 clockwise as zero to three.
        rotation: u8,
        /// Mirror, none, left right and front back as zero to two.
        mirror: u8,
        /// Share of blocks kept.
        integrity: f32,
        /// Random seed.
        seed: Option<i64>,
    },
}

/// Whose slots a command reads.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotHolder {
    /// An entity by id.
    Entity(i32),
    /// A container block.
    Block([i32; 3]),
}

/// Title packets the title command sends.
#[derive(Debug, Clone, PartialEq)]
pub enum TitleKind {
    /// Main title.
    Title(Component),
    Subtitle(Component),
    ActionBar(Component),
    /// Fade in, stay and fade out ticks.
    Times(i32, i32, i32),
    /// Hides the title.
    Clear,
    /// Hides it and resets times.
    Reset,
}
