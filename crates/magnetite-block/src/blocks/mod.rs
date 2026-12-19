// Placement, shape updates, survival and interactions of plain blocks.

use crate::behaviour::Behaviour;
use simple::Facing;

mod attached;
mod bed;
mod cauldron;
mod command;
mod containers;
mod creaking_heart;
mod cross;
mod game_master;
mod geyser;
mod golem_ghast;
mod infested;
mod item_slots;
mod multiface;
mod plants;
pub(crate) mod portal;
mod pumpkin;
mod shelf;
mod simple;
mod small;
mod sponge;
#[cfg(test)]
mod tests;
mod trial;
pub(crate) mod util;
mod vault;

pub use attached::{
    EDIT_RANGE, SIGN_EDITOR, douse, facing_front, lectern_turned, segment, sign_clicks,
    sign_editable, sign_entity, sign_written, wind_extinguish,
};
pub use bed::{blow_up_bed, break_straw_bed, is_bed, is_straw_bed};
pub use cauldron::{is_water_potion, quench, water_potion_stack};
pub use command::{
    COMMAND_BLOCK, CommandMode, command_conditional, command_facing, command_flags, command_mode,
    command_mode_switched, command_success, fresh_command_data, mark_condition_met,
    schedule_command_block, set_command_auto, set_command_success,
};
pub use containers::{
    block_entity_gone, chest_shut, chest_state_at, drop_items, jukebox_eject, jukebox_playing,
    jukebox_playlist_mode, jukebox_playlist_position, jukebox_reload, jukebox_start, jukebox_stop,
    saved_items, tick_jukebox, viewers_changed,
};
pub(crate) use containers::{cat_above, honeycomb};
pub use creaking_heart::{
    creaking_hurt, heart_exploded, remove_protector, set_creaking, spawn_creaking, spread_resin,
    tick_creaking_heart, twitch_protector,
};
pub use cross::{prevent_bottom_drop, set_door_open, wind_toggle};
pub use game_master::{
    MasterCall, STRUCTURE_MODES, TEST_MODES, jigsaw_defaults, jigsaw_orientation,
    structure_defaults, test_defaults, test_instance_defaults,
};
pub use geyser::{
    COUNTDOWN as GEYSER_COUNTDOWN, STATE as GEYSER_STATE, geyser_height, geyser_mouth,
};
pub use golem_ghast::{
    HYDRATION_TICK_DELAY, MAX_HYDRATION, POSES, dried_ghast_soaked, facing_yaw, next_pose,
    statue_name,
};
pub use infested::spawn_after_break;
pub use item_slots::{
    container_slot, item_container_size, plugin_slot, put_container_slot, set_container_slot,
    slot_count,
};
pub(crate) use plants::plant_of_pot;
pub use plants::{compost_chance, place_double};
#[cfg(test)]
pub(crate) use portal::portal_random_tick;
pub use portal::{light_portal, portal_waits};

/// True for shelf blocks.
pub fn util_is_shelf(s: u32) -> bool {
    magnetite_data::block_data::is_a(s, "ShelfBlock")
}
pub use shelf::{signal as shelf_signal, swap_hotbar as shelf_swap_hotbar};
pub use small::cracked_by;

static FACING_OPPOSITE: simple::FacingBlock = simple::FacingBlock(Facing::HorizontalOpposite);
static COMMAND: command::CommandBlock = command::CommandBlock;
static SPAWNER: command::SpawnerBlock = command::SpawnerBlock;
static PILLAR: simple::Pillar = simple::Pillar;
static WATERLOGGED: simple::Waterlogged = simple::Waterlogged;
static LIGHT: simple::Light = simple::Light;
static CONDUIT: simple::Conduit = simple::Conduit;
static SLAB: simple::Slab = simple::Slab;
static STAIRS: simple::Stairs = simple::Stairs;
static CARPET: simple::Carpet = simple::Carpet;
static SNOWY: simple::Snowy = simple::Snowy;
static END_ROD: simple::EndRod = simple::EndRod;
static FENCE: cross::Fence = cross::Fence;
static BARS: cross::Bars = cross::Bars;
static WALL: cross::Wall = cross::Wall;
static FENCE_GATE: cross::FenceGate = cross::FenceGate;
static TRAPDOOR: cross::Trapdoor = cross::Trapdoor;
static DOOR: cross::Door = cross::Door;
static TORCH: attached::Torch = attached::Torch;
static WALL_ATTACHED: attached::WallAttached = attached::WallAttached;
static LADDER: attached::Ladder = attached::Ladder;
static LANTERN: attached::Lantern = attached::Lantern;
static CHAIN: attached::Chain = attached::Chain;
static SIGN: attached::Sign = attached::Sign;
static BANNER: attached::Banner = attached::Banner;
static WALL_BANNER: attached::WallBanner = attached::WallBanner;
static SKULL: attached::Skull = attached::Skull;
static CANDLE: attached::Candle = attached::Candle;
static CAKE: attached::Cake = attached::Cake;
static CANDLE_CAKE: attached::CandleCake = attached::CandleCake;
static CAMPFIRE: attached::Campfire = attached::Campfire;
static LECTERN: attached::Lectern = attached::Lectern;
static CHEST: containers::Container = containers::Container(containers::Kind::Chest);
static ENDER_CHEST: containers::Container = containers::Container(containers::Kind::EnderChest);
static BARREL: containers::Container = containers::Container(containers::Kind::Barrel);
static FURNACE: containers::Container = containers::Container(containers::Kind::Furnace);
static BREWING: containers::Container = containers::Container(containers::Kind::Brewing);
static SHULKER: containers::Container = containers::Container(containers::Kind::Shulker);
static BEACON: containers::Container = containers::Container(containers::Kind::Beacon);
static BENCH_PLAIN: containers::Workbench = containers::Workbench(containers::Bench::Plain);
static BENCH_OPPOSITE: containers::Workbench = containers::Workbench(containers::Bench::Opposite);
static BENCH_FACE: containers::Workbench = containers::Workbench(containers::Bench::FaceAttached);
static JUKEBOX: containers::Jukebox = containers::Jukebox;
static BEEHIVE: containers::Beehive = containers::Beehive;
static PUMPKIN: pumpkin::Pumpkin = pumpkin::Pumpkin;
static VAULT: vault::Vault = vault::Vault;
static STRUCTURE_BLOCK: game_master::StructureBlock = game_master::StructureBlock;
static JIGSAW_BLOCK: game_master::JigsawBlock = game_master::JigsawBlock;
static TEST_BLOCK: game_master::TestBlock = game_master::TestBlock;
static TEST_INSTANCE_BLOCK: game_master::TestInstanceBlock = game_master::TestInstanceBlock;
static ENTITY_ONLY: containers::EntityOnly = containers::EntityOnly;
static STATUE: golem_ghast::Statue = golem_ghast::Statue;
static POTENT_SULFUR: geyser::PotentSulfur = geyser::PotentSulfur;
static DRIED_GHAST: golem_ghast::DriedGhast = golem_ghast::DriedGhast;
static CREAKING_HEART: creaking_heart::CreakingHeart = creaking_heart::CreakingHeart;
static BED: bed::Bed = bed::Bed;
static CAULDRON: cauldron::Cauldron = cauldron::Cauldron;
static MULTIFACE: multiface::Multiface = multiface::Multiface;
static NETHER_PORTAL: portal::NetherPortal = portal::NetherPortal;
static END_FRAME: portal::EndPortalFrame = portal::EndPortalFrame;
static SHELF: small::Shelf = small::Shelf;
static BOOKSHELF: small::ChiseledBookshelf = small::ChiseledBookshelf;
static DECORATED_POT: small::DecoratedPot = small::DecoratedPot;
static RESPAWN_ANCHOR: small::RespawnAnchor = small::RespawnAnchor;
static FLOWER_POT: plants::FlowerPot = plants::FlowerPot;
static COMPOSTER: plants::Composter = plants::Composter;

// Behaviour by Java class name.
fn by_class(class: &str) -> Option<&'static dyn Behaviour> {
    Some(match class {
        "RotatedPillarBlock" | "InfestedRotatedPillarBlock" => &PILLAR,
        "GlazedTerracottaBlock" | "CarvedPumpkinBlock" => &FACING_OPPOSITE,
        "CopperGolemStatueBlock" => &STATUE,
        "DriedGhastBlock" => &DRIED_GHAST,
        "PotentSulfurBlock" => &POTENT_SULFUR,
        "SpongeBlock" => &sponge::SPONGE,
        "WetSpongeBlock" => &sponge::WET_SPONGE,
        "ShelfBlock" => &SHELF,
        "DecoratedPotBlock" => &DECORATED_POT,
        "ChiseledBookShelfBlock" => &BOOKSHELF,
        "NetherPortalBlock" => &NETHER_PORTAL,
        "EndPortalFrameBlock" => &END_FRAME,
        "RespawnAnchorBlock" => &RESPAWN_ANCHOR,
        "CommandBlock" => &COMMAND,
        "SpawnerBlock" => &SPAWNER,
        "BarrierBlock"
        | "HeavyCoreBlock"
        | "WaterloggedTransparentBlock"
        | "MangroveRootsBlock" => &WATERLOGGED,
        "LightBlock" => &LIGHT,
        "ConduitBlock" => &CONDUIT,
        "SlabBlock" => &SLAB,
        "StairBlock" => &STAIRS,
        "CarpetBlock" => &CARPET,
        "SnowyBlock" => &SNOWY,
        "EndRodBlock" => &END_ROD,
        "FenceBlock" => &FENCE,
        "IronBarsBlock" => &BARS,
        "WallBlock" => &WALL,
        "FenceGateBlock" => &FENCE_GATE,
        "TrapDoorBlock" => &TRAPDOOR,
        "DoorBlock" => &DOOR,
        "BaseTorchBlock" => &TORCH,
        "WallTorchBlock" => &WALL_ATTACHED,
        "LadderBlock" => &LADDER,
        "LanternBlock" => &LANTERN,
        "ChainBlock" => &CHAIN,
        "SignBlock" => &SIGN,
        "BannerBlock" => &BANNER,
        "WallBannerBlock" => &WALL_BANNER,
        "AbstractSkullBlock" => &SKULL,
        "CandleBlock" => &CANDLE,
        "CakeBlock" => &CAKE,
        "CandleCakeBlock" => &CANDLE_CAKE,
        "CampfireBlock" => &CAMPFIRE,
        "LecternBlock" => &LECTERN,
        "ChestBlock" => &CHEST,
        "EnderChestBlock" => &ENDER_CHEST,
        "BarrelBlock" => &BARREL,
        "AbstractFurnaceBlock" => &FURNACE,
        "BrewingStandBlock" => &BREWING,
        "ShulkerBoxBlock" => &SHULKER,
        "BeaconBlock" => &BEACON,
        "CraftingTableBlock"
        | "CartographyTableBlock"
        | "SmithingTableBlock"
        | "EnchantingTableBlock" => &BENCH_PLAIN,
        "StonecutterBlock" | "LoomBlock" => &BENCH_OPPOSITE,
        "GrindstoneBlock" => &BENCH_FACE,
        "JukeboxBlock" => &JUKEBOX,
        "CreakingHeartBlock" => &CREAKING_HEART,
        "BeehiveBlock" => &BEEHIVE,
        "PumpkinBlock" => &PUMPKIN,
        "VaultBlock" => &VAULT,
        "StructureBlock" => &STRUCTURE_BLOCK,
        "JigsawBlock" => &JIGSAW_BLOCK,
        "TestBlock" => &TEST_BLOCK,
        "TestInstanceBlock" => &TEST_INSTANCE_BLOCK,
        "AbstractBedBlock" => &BED,
        "CauldronBlock" | "LayeredCauldronBlock" | "LavaCauldronBlock" => &CAULDRON,
        "MultifaceBlock" => &MULTIFACE,
        "FlowerPotBlock" => &FLOWER_POT,
        "ComposterBlock" => &COMPOSTER,
        _ => return None,
    })
}

pub use trial::{TRIAL_SPAWNER, override_trial_spawner, tick_trial_spawner, trial_config};
pub use util::is_water_source;
pub use vault::tick_vault;

pub(crate) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    let data = magnetite_data::block_data::of_name(name)?;
    std::iter::once(data.class())
        .chain(data.supers())
        .find_map(by_class)
        .or_else(|| data.block_entity().map(|_| &ENTITY_ONLY as &dyn Behaviour))
}
