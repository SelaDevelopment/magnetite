use magnetite_entity::birth::SpawnReason;
use magnetite_nbt::Compound;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

/// Block position.
pub type Pos = [i32; 3];

/// The players a trigger of a block is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Audience {
    /// One player.
    Player(i32),
    /// Every player that touches an area.
    Area(magnetite_entity::Aabb),
}

/// The six directions in vanilla id order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    /// Negative y.
    Down,
    /// Positive y.
    Up,
    /// Negative z.
    North,
    /// Positive z.
    South,
    /// Negative x.
    West,
    /// Positive x.
    East,
}

impl Dir {
    /// All directions in id order.
    pub const ALL: [Dir; 6] = [
        Dir::Down,
        Dir::Up,
        Dir::North,
        Dir::South,
        Dir::West,
        Dir::East,
    ];
    /// Horizontal directions in vanilla 2D order.
    pub const HORIZONTAL: [Dir; 4] = [Dir::South, Dir::West, Dir::North, Dir::East];
    /// Horizontal directions in vanilla plane order.
    pub const PLANE: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];
    /// Order of shape updates around a changed block.
    pub const SHAPE_ORDER: [Dir; 6] = [
        Dir::West,
        Dir::East,
        Dir::North,
        Dir::South,
        Dir::Down,
        Dir::Up,
    ];
    /// Order of neighbour updates around a changed block.
    pub const UPDATE_ORDER: [Dir; 6] = [
        Dir::West,
        Dir::East,
        Dir::Down,
        Dir::Up,
        Dir::North,
        Dir::South,
    ];

    /// Vanilla id.
    pub fn id(self) -> usize {
        self as usize
    }

    /// Direction from a vanilla id.
    pub fn from_id(id: i32) -> Option<Dir> {
        Self::ALL.get(usize::try_from(id).ok()?).copied()
    }

    /// Unit step.
    pub fn step(self) -> Pos {
        match self {
            Dir::Down => [0, -1, 0],
            Dir::Up => [0, 1, 0],
            Dir::North => [0, 0, -1],
            Dir::South => [0, 0, 1],
            Dir::West => [-1, 0, 0],
            Dir::East => [1, 0, 0],
        }
    }

    /// Opposite direction.
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
            Dir::North => Dir::South,
            Dir::South => Dir::North,
            Dir::West => Dir::East,
            Dir::East => Dir::West,
        }
    }

    /// Property value name like north.
    pub fn name(self) -> &'static str {
        match self {
            Dir::Down => "down",
            Dir::Up => "up",
            Dir::North => "north",
            Dir::South => "south",
            Dir::West => "west",
            Dir::East => "east",
        }
    }

    /// Direction from a property value name.
    pub fn from_name(s: &str) -> Option<Dir> {
        Self::ALL.into_iter().find(|d| d.name() == s)
    }

    /// True for north south east west.
    pub fn is_horizontal(self) -> bool {
        !matches!(self, Dir::Down | Dir::Up)
    }

    /// Axis name.
    pub fn axis(self) -> &'static str {
        match self {
            Dir::Down | Dir::Up => "y",
            Dir::North | Dir::South => "z",
            Dir::West | Dir::East => "x",
        }
    }

    /// Clockwise turn around y.
    pub fn clockwise(self) -> Dir {
        match self {
            Dir::North => Dir::East,
            Dir::East => Dir::South,
            Dir::South => Dir::West,
            Dir::West => Dir::North,
            d => d,
        }
    }

    /// Counter clockwise turn around y.
    pub fn counter_clockwise(self) -> Dir {
        self.clockwise().opposite()
    }

    /// Horizontal direction a yaw faces.
    pub fn from_yaw(yaw: f32) -> Dir {
        let i = ((yaw as f64 / 90.0 + 0.5).floor() as i32) & 3;
        Self::HORIZONTAL[i as usize]
    }
}

/// Moves a position one step.
pub fn offset(pos: Pos, dir: Dir) -> Pos {
    let s = dir.step();
    [pos[0] + s[0], pos[1] + s[1], pos[2] + s[2]]
}

/// Middle of a block.
pub(crate) fn center(pos: Pos) -> [f64; 3] {
    [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ]
}

/// Vanilla setBlock flags.
pub mod flags {
    /// Notify neighbours.
    pub const NEIGHBORS: u32 = 1;
    /// Send to clients.
    pub const CLIENTS: u32 = 2;
    /// No client rerender.
    pub const INVISIBLE: u32 = 4;
    /// Rerender on the main thread.
    pub const IMMEDIATE: u32 = 8;
    /// Skip shape updates of neighbours.
    pub const KNOWN_SHAPE: u32 = 16;
    /// No drops when a neighbour breaks from this change.
    pub const SUPPRESS_DROPS: u32 = 32;
    /// Moved by a piston.
    pub const MOVE_BY_PISTON: u32 = 64;
    /// Skip shape updates on redstone wire.
    pub const SKIP_SHAPE_UPDATE_ON_WIRE: u32 = 128;
    /// Keep the block entity untouched.
    pub const SKIP_BLOCK_ENTITY_SIDEEFFECTS: u32 = 256;
    /// Skip the on place call.
    pub const SKIP_ON_PLACE: u32 = 512;
    /// Neighbours and clients.
    pub const ALL: u32 = NEIGHBORS | CLIENTS;
    /// Tells neighbors and clients at once.
    pub const ALL_IMMEDIATE: u32 = ALL | IMMEDIATE;
    /// Depth limit of chained shape updates.
    pub const LIMIT: i32 = 512;
}

/// An entity as redstone blocks see it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityRef {
    /// Entity id.
    pub id: i32,
    /// Entity type name with its namespace.
    pub kind: String,
    /// Position of the feet.
    pub pos: [f64; 3],
    /// Living entity.
    pub living: bool,
    /// Spectating players trigger nothing.
    pub spectator: bool,
    /// Falling, flying or otherwise ignoring block triggers.
    pub ignores_triggers: bool,
    /// Stands on something.
    pub on_ground: bool,
}

/// An entity a block keeps track of by uuid.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackedEntity {
    /// Entity id.
    pub id: i32,
    /// Entity type name with its namespace.
    pub kind: String,
    /// Position of the feet.
    pub pos: [f64; 3],
    /// Alive.
    pub alive: bool,
    /// Never despawns on its own.
    pub persistent: bool,
}

/// What trial spawners need to know about a player.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerFacts {
    /// Player uuid.
    pub uuid: u128,
    /// In creative mode.
    pub creative: bool,
    /// In spectator mode.
    pub spectator: bool,
    /// Position of the eyes.
    pub eye: [f64; 3],
    /// Has trial omen.
    pub trial_omen: bool,
    /// Amplifier of a bad omen.
    pub bad_omen: Option<i32>,
}

/// Why bees come out of a hive.
#[derive(Debug, Clone, PartialEq)]
pub enum BeesOut {
    /// A player took the honey.
    Harvest(i32),
    /// A dispenser took the honey.
    Dispensed,
    /// Fire burns next to the hive.
    Fire,
    /// The hive broke.
    Broken {
        /// Player who broke it.
        player: Option<i32>,
        /// State of the hive.
        state: u32,
        /// Data with the bees that come out.
        data: Compound,
    },
}

/// What a dispenser asks of the entities in the cell in front of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntityUse {
    /// Cuts leads or shears a shearable mob.
    Shear,
    /// Puts the item on a living entity that may wear it.
    Equip,
    /// Gives a chest to a tamed donkey, mule or llama.
    Chest,
    /// Brushes a scute off an armadillo.
    Brush,
    /// Feeds an item to a sulfur cube.
    Swallow,
    /// Lights a sulfur cube that swallowed something explosive.
    Ignite,
}

/// One piston step that moves entities.
#[derive(Debug, Clone, PartialEq)]
pub struct PistonPush {
    /// Moving block position.
    pub pos: Pos,
    /// Collision boxes of the moving block at its current progress.
    pub boxes: Vec<[f64; 6]>,
    /// Direction the block moves.
    pub dir: Dir,
    /// Progress gained this step.
    pub delta: f64,
    /// A slime block sets the speed of entities along the movement axis.
    pub bounce: bool,
    /// A retracting piston keeps entities out of its base.
    pub fix_base: bool,
    /// Area above a honey block whose standing entities move along.
    pub sticky: Option<[f64; 6]>,
}

/// Items for a mob by vanilla equipment slot index.
pub type Gear = Vec<(usize, ItemStack, Option<f32>)>;

/// A mob a trial spawner wants to make.
#[derive(Debug, Clone)]
pub struct TrialMob<'a> {
    /// Entity type name with its namespace.
    pub kind: &'a str,
    /// Position of the feet.
    pub at: [f64; 3],
    /// Saved data of the mob.
    pub data: magnetite_nbt::Compound,
    /// The entry names only the type and the mob rolls its own looks.
    pub plain: bool,
    /// Gear the entry hands out.
    pub gear: Gear,
}

/// The blocks a bone meal use set and the features it placed.
#[derive(Debug, Clone, Default)]
pub struct Fertilize {
    /// Blocks set directly.
    pub changes: Vec<(Pos, u32)>,
    /// Features with where they grow.
    pub features: Vec<(String, Pos)>,
}

/// The world as block behaviour sees it. Writes outside the available area are dropped or deferred.
pub trait Level {
    /// Block state, void air below and above the world.
    fn block(&self, pos: Pos) -> u32;
    /// Writes a state without side effects.
    fn write(&mut self, pos: Pos, state: u32) -> Option<u32>;
    /// True when the position is loaded and writable.
    fn is_loaded(&self, pos: Pos) -> bool;

    /// Block entity at a position.
    fn block_entity(&self, pos: Pos) -> Option<&BlockEntity>;
    /// Mutable block entity.
    fn block_entity_mut(&mut self, pos: Pos) -> Option<&mut BlockEntity>;
    /// Adds or replaces a block entity.
    fn set_block_entity(&mut self, pos: Pos, be: BlockEntity);
    /// Removes a block entity.
    fn remove_block_entity(&mut self, pos: Pos) -> Option<BlockEntity>;

    /// Game time in ticks.
    fn game_time(&self) -> i64;
    /// Neighbor updates one chain may run before the rest are skipped.
    fn max_chained_neighbor_updates(&self) -> i32 {
        1_000_000
    }
    /// Called once when a chain hits the limit.
    fn neighbor_chain_cut(&mut self, _first_skipped: Pos) {}
    /// True when an operator watches neighbor updates.
    fn watches_neighbor_updates(&self) -> bool {
        false
    }
    /// A position the next queued neighbor update touches.
    fn neighbor_update_seen(&mut self, _pos: Pos) {}
    /// Integer from zero up to the bound.
    fn next_int(&mut self, bound: i32) -> i32;
    /// Float from zero to one.
    fn next_float(&mut self) -> f32;
    /// Double from zero to one.
    fn next_double(&mut self) -> f64;

    /// Schedules a block tick for a block id after a delay in ticks.
    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8);
    /// Schedules a fluid tick for a fluid id after a delay in ticks.
    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32);
    /// True when a block tick for this block is pending at the position.
    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool;

    /// Level event such as block break particles.
    fn level_event(&mut self, event: i32, pos: Pos, data: i32);
    /// Block event such as a chest lid or a note.
    fn block_event(&mut self, pos: Pos, block: u32, b0: u8, b1: u8);
    /// Sound at a point by sound event name.
    fn sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32);
    /// Sound for everyone but the player who caused it and already heard it.
    fn sound_by(&mut self, _by: Option<i32>, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.sound(pos, sound, volume, pitch);
    }
    /// Sound for the music slider that may be a custom one.
    fn record_sound(&mut self, pos: [f64; 3], sound: &str, volume: f32, pitch: f32) {
        self.sound(pos, sound, volume, pitch);
    }
    /// Level event for everyone but the player who caused it and already saw it.
    fn level_event_by(&mut self, _by: Option<i32>, event: i32, pos: Pos, data: i32) {
        self.level_event(event, pos, data);
    }
    /// Asks plugins about a block a player changes with an item. True when they refuse it.
    fn refuses_item(
        &mut self,
        _by: (i32, u8),
        _item: &ItemStack,
        _clicked: Pos,
        _at: Pos,
        _state: u32,
    ) -> bool {
        false
    }
    /// The saved texts of a block entity changed and need their parts filled in.
    fn texts_changed(&mut self, _pos: Pos, _by: Option<i32>) {}
    /// Drops an item entity.
    fn spawn_item(&mut self, pos: [f64; 3], item: ItemStack);
    /// Spawns an entity by type name with saved data. The data may name the spawn reason.
    fn spawn_entity(&mut self, kind: &str, pos: [f64; 3], data: magnetite_nbt::Compound);
    /// Turns experience into orbs.
    fn award_xp(&mut self, mut award: magnetite_entity::Award) {
        while let Some((value, count)) = award.next_orb() {
            let mut data = magnetite_nbt::Compound::new();
            let value = magnetite_nbt::Tag::Short(value as i16);
            data.insert("Value".into(), value);
            data.insert("Count".into(), magnetite_nbt::Tag::Int(count));
            self.spawn_entity("minecraft:experience_orb", award.pos.to_array(), data);
        }
    }
    /// Queues an advancement trigger.
    fn trigger(
        &mut self,
        _who: Audience,
        _trigger: &'static str,
        _args: Vec<(&'static str, magnetite_entity::TArg)>,
    ) {
    }
    /// Places a configured feature.
    fn place_feature(&mut self, feature: &str, pos: Pos) -> bool;
    /// Takes the blocks of one bone meal use to ask the fertilize event once.
    fn place_fertilized(
        &mut self,
        _pos: Pos,
        _by: crate::plugin::Grower,
        grown: Fertilize,
    ) -> Result<(), Fertilize> {
        Err(grown)
    }
    /// True when a block is inside the world border.
    fn in_border(&self, _pos: Pos) -> bool {
        true
    }
    /// Asks plugins about a block event.
    fn plugin_event(&mut self, _kind: u16, _pos: Pos, _other: Pos) -> bool {
        false
    }
    /// Asks plugins about an item a hopper moves.
    fn plugin_move_item(
        &mut self,
        _from: crate::asks::Holder,
        _to: crate::asks::Holder,
        _by_source: bool,
        item: &ItemStack,
    ) -> Option<ItemStack> {
        Some(item.clone())
    }
    /// Asks plugins about a piston move of the listed blocks.
    fn plugin_piston(&mut self, _piston: Pos, _dir: Dir, _extending: bool, _moved: &[Pos]) -> bool {
        false
    }
    /// Dimension properties such as ultrawarm or has skylight.
    fn dimension(&self) -> &str {
        "minecraft:overworld"
    }
    /// Dimension type of the level.
    fn dim_type(&self) -> &'static magnetite_data::dims::DimType {
        use magnetite_data::dims;
        dims::type_of(dims::id_of(self.dimension()).unwrap_or(dims::OVERWORLD))
    }
    /// True when a block y is inside the build height of the dimension.
    fn in_build_height(&self, y: i32) -> bool {
        let ty = self.dim_type();
        (ty.min_y..=ty.max_y()).contains(&y)
    }
    /// Block light plus sky light at a position.
    fn raw_brightness(&self, pos: Pos) -> i32;
    /// True when rain falls at the position.
    fn is_raining_at(&self, pos: Pos) -> bool;

    /// Outline of a block in its cell.
    fn outline(&self, state: u32, _pos: Pos) -> Vec<[f64; 6]> {
        magnetite_data::blocks::collision_boxes(state).to_vec()
    }
    /// Entities whose box touches the given box.
    fn entities_in_box(&self, _min: [f64; 3], _max: [f64; 3]) -> Vec<EntityRef> {
        Vec::new()
    }
    /// True when the side of an open shulker box holds nothing.
    fn lid_up(&self, _pos: Pos, _side: Dir) -> bool {
        false
    }
    /// True when a cat sits in a box.
    fn cat_sits_in(&self, _min: [f64; 3], _max: [f64; 3]) -> bool {
        false
    }
    /// Game mode, eyes and omens of a player.
    fn player_facts(&self, _id: i32) -> Option<PlayerFacts> {
        None
    }
    /// An entity with its gear and slots as loot conditions see it.
    fn loot_party(&self, _id: i32) -> Option<magnetite_entity::loot::KillerGear> {
        None
    }
    /// Tells that a wither skull was placed.
    fn skull_placed(&mut self, _pos: Pos) {}
    /// Turns the bad omen of a player into trial omen.
    fn trial_omen(&mut self, _player: i32) {}
    /// Counts a custom statistic for a player.
    fn award_stat(&mut self, _player: i32, _stat: &'static str) {}
    /// The entity with a uuid under an id it had before. None once it is gone.
    fn tracked_entity(&self, _id: i32, _uuid: u128) -> Option<TrackedEntity> {
        None
    }
    /// Loaded entities of this world with these uuids.
    fn find_uuids(&self, uuids: &[u128]) -> Vec<Option<TrackedEntity>> {
        vec![None; uuids.len()]
    }
    /// True when the spawn rules of a type let a trial spawner use a block.
    fn trial_spot(&mut self, _kind: &str, _block: Pos) -> bool {
        true
    }
    /// Makes the mob of a trial spawner and returns its id. None when it can not join the world.
    fn spawn_trial_mob(&mut self, mob: TrialMob<'_>) -> Option<i32> {
        self.spawn_entity(mob.kind, mob.at, mob.data);
        Some(0)
    }
    /// Makes a mob with rolled looks. The item that made it may change it.
    fn spawn_mob(&mut self, kind: &str, at: [f64; 3], reason: SpawnReason, egg: &ItemStack) {
        let data = crate::items::egg::egg_data(kind, reason, egg);
        self.spawn_entity(kind, at, data);
    }
    /// Makes the creaking of a heart and returns its id and uuid. None when something is in its way.
    fn spawn_creaking(&mut self, _at: [f64; 3], _heart: Pos) -> Option<(i32, u128)> {
        None
    }
    /// Drops the gear a mob keeps on death.
    fn drop_preserved_equipment(&mut self, _id: i32) {}
    /// Seed of the world.
    fn world_seed(&self) -> i64 {
        0
    }
    /// Removes an entity without drops.
    fn discard_entity(&mut self, _id: i32, _why: magnetite_entity::Gone) {}
    /// Makes the creaking of a broken heart twitch to death.
    fn creaking_twitch(&mut self, _id: i32, _cause: Option<i32>, _explosion: bool) {}
    /// Finishes a map a crafter made.
    fn finish_map(&mut self, _item: &mut ItemStack) {}
    /// How often the last command of a command block minecart worked.
    fn cart_success(&self, _id: i32) -> i32 {
        0
    }
    /// True when a container entity still has to roll its loot.
    fn unpack_container_entity(&mut self, _id: i32) -> bool {
        false
    }
    /// Container entities such as minecarts with chests inside a box.
    fn container_entities_in_box(
        &self,
        _min: [f64; 3],
        _max: [f64; 3],
    ) -> Vec<(i32, Vec<ItemStack>)> {
        Vec::new()
    }
    /// True when a player that is not spectating is nearer to a block than a distance.
    fn player_within(&self, _pos: Pos, _distance: i32) -> bool {
        true
    }
    /// True when a player that is not spectating is close enough to a chunk for spawning.
    fn player_near_for_spawning(&self, _pos: Pos) -> bool {
        true
    }
    /// Replaces the items of a container entity.
    fn set_container_entity(&mut self, _id: i32, _items: Vec<ItemStack>) {}
    /// Comparator signal of an item frame in a cell facing a direction.
    fn item_frame_signal(&self, _pos: Pos, _dir: Dir) -> Option<i32> {
        None
    }
    /// Item entities whose box touches the given box with their stacks.
    fn item_entities_in_box(&self, _min: [f64; 3], _max: [f64; 3]) -> Vec<(i32, ItemStack)> {
        Vec::new()
    }
    /// Replaces the stack of an item entity.
    fn set_item_entity(&mut self, _id: i32, _stack: Option<ItemStack>) {}
    /// Moves entities a piston step touches.
    fn piston_push(&mut self, _push: PistonPush) {}
    /// Lets the bees out of a hive.
    fn release_bees(&mut self, _pos: Pos, _out: BeesOut) {}
    /// The entity in a cell a dispenser would use an item on.
    fn entity_to_use_on(&self, _pos: Pos, _item: &ItemStack, _how: EntityUse) -> Option<i32> {
        None
    }
    /// Uses an item of a dispenser on the first fitting entity in a cell.
    fn use_on_entity(&mut self, _from: Pos, _pos: Pos, _item: &ItemStack, _how: EntityUse) -> bool {
        false
    }
    /// The explosion of a block that is gone by now. A shielded cell resists like water.
    fn explode(
        &mut self,
        _at: [f64; 3],
        _power: f32,
        _fire: bool,
        _damage: &'static str,
        _shield: Option<Pos>,
        _gone: (Pos, u32),
    ) {
    }
    /// Sky light at a position without time of day darkening.
    fn sky_light(&self, _pos: Pos) -> i32 {
        0
    }
    /// Sky light lost to night and weather.
    fn sky_darken(&self) -> i32 {
        0
    }
    /// Sun angle in radians.
    fn sun_angle(&self) -> f32 {
        0.0
    }
    /// True when a block tick of this block is due this tick and has not run yet.
    fn will_tick_this_tick(&self, _pos: Pos, _block: u32) -> bool {
        false
    }
    /// True while the world runs its block ticks and block events.
    fn handling_tick(&self) -> bool {
        false
    }
    /// True when it thunders.
    fn is_thundering(&self) -> bool {
        false
    }
    /// Emits a game event.
    fn game_event(&mut self, _event: magnetite_entity::gameevent::Emission) {}
    /// Sends particles to players near a point.
    fn particles(
        &mut self,
        _particle: magnetite_protocol::types::Particle,
        _pos: [f64; 3],
        _count: i32,
        _spread: [f32; 3],
        _speed: f32,
    ) {
    }
    /// Block entity data that clients never see.
    fn block_entity_quiet(&mut self, pos: Pos) -> Option<&mut BlockEntity> {
        self.block_entity_mut(pos)
    }
    /// Work for the game from a sculk block.
    fn sculk(&mut self, _call: crate::sculk::SculkCall) {}
    /// Work for the game from a game master block.
    fn master(&mut self, _call: crate::blocks::MasterCall) {}
    /// Lifts entities out of a block that grew taller.
    fn push_entities_up(&mut self, _pos: Pos, _old: u32, _new: u32) {}
    /// Runs the scheduled tick of a command block where commands may run.
    fn run_command_block(&mut self, _pos: Pos) {}

    /// Time of day in ticks.
    fn day_time(&self) -> i64 {
        6000
    }
    /// Game rule value, booleans as zero or one.
    fn rule(&self, name: &str) -> i32 {
        default_rule(name)
    }
    /// True when the biome at the position has rain or snow.
    fn has_precipitation(&self, _pos: Pos) -> bool {
        true
    }
    /// True when the temperature at the position is warm enough for rain instead of snow.
    fn warm_enough_to_rain(&self, _pos: Pos) -> bool {
        true
    }
    /// Block light only.
    fn block_light(&self, pos: Pos) -> i32 {
        self.raw_brightness(pos)
    }
    /// True while it rains anywhere in the world.
    fn is_raining(&self) -> bool {
        false
    }
    /// Configured flower feature of the biome at a position for bone meal.
    fn flower_feature(&mut self, _pos: Pos) -> Option<String> {
        None
    }
    /// Name of the biome at a position.
    fn biome(&self, _pos: Pos) -> Option<String> {
        None
    }
    /// True while someone has the container at a position open.
    fn container_open(&self, _pos: Pos) -> bool {
        false
    }
    /// Tests an environment attribute check at a point.
    fn attribute_check(&self, _check: &serde_json::Value, _at: [f64; 3]) -> Option<bool> {
        None
    }
    /// Environment attribute that is a number at a point.
    fn attribute_number(&self, _name: &str, _at: [f64; 3]) -> Option<f32> {
        None
    }
    /// True in biomes where fire burns out faster.
    fn increased_fire_burnout(&self, _pos: Pos) -> bool {
        false
    }
    /// Sea level of the dimension.
    fn sea_level(&self) -> i32 {
        63
    }
    /// One above the highest block that stops motion or holds fluid in a column.
    fn motion_blocking_y(&self, x: i32, z: i32) -> i32 {
        use magnetite_data::blocks::{Fluid, fluid, is_solid};
        let ty = self.dim_type();
        let bottom = ty.min_y;
        let mut y = ty.max_y();
        while y >= bottom {
            let s = self.block([x, y, z]);
            if is_solid(s) || fluid(s) != Fluid::None {
                return y + 1;
            }
            y -= 1;
        }
        bottom
    }
}

/// Vanilla default of a game rule by name.
pub fn default_rule(name: &str) -> i32 {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "random_tick_speed" => 3,
        "fire_spread_radius_around_player" => 128,
        "max_snow_accumulation_height" => 1,
        "difficulty" => 2,
        "lava_source_conversion" => 0,
        "water_source_conversion"
        | "entity_drops"
        | "mob_drops"
        | "fire_damage"
        | "mob_griefing"
        | "block_drops"
        | "spread_vines"
        | "tnt_explodes"
        | "spawn_mobs"
        | "spawn_monsters"
        | "spawner_blocks_work"
        | "send_command_feedback"
        | "command_blocks_work"
        | "do_fire_tick" => 1,
        _ => 0,
    }
}
