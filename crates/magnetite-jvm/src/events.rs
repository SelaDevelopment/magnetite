// Game event ids for the ABI 3 up_event slot. The payload layouts are in jvm-abi.md.

use crate::wire::WireReader;

/// Block broken by a player.
pub const BLOCK_BREAK: u8 = 16;
/// Block placed by a player.
pub const BLOCK_PLACE: u8 = 17;
/// Player clicked a block or the air.
pub const PLAYER_INTERACT: u8 = 18;
/// Player dropped an item.
pub const DROP_ITEM: u8 = 19;
/// Entity took damage.
pub const ENTITY_DAMAGE: u8 = 20;
/// Player died.
pub const PLAYER_DEATH: u8 = 21;
/// Player clicked in a menu.
pub const INVENTORY_CLICK: u8 = 22;
/// Menu closed.
pub const INVENTORY_CLOSE: u8 = 23;
/// Menu about to open.
pub const INVENTORY_OPEN: u8 = 24;
/// Sign text edited.
pub const SIGN_CHANGE: u8 = 25;
/// Player toggled sneaking.
pub const TOGGLE_SNEAK: u8 = 26;
/// Player toggled sprinting.
pub const TOGGLE_SPRINT: u8 = 27;
/// Player respawned.
pub const RESPAWN: u8 = 28;
/// Player changed the held slot.
pub const ITEM_HELD: u8 = 29;
/// Player swapped hands.
pub const SWAP_HANDS: u8 = 30;
/// Food level changes.
pub const FOOD_LEVEL: u8 = 31;
/// Player picks up an item.
pub const PICKUP_ITEM: u8 = 32;
/// Explosion about to break blocks.
pub const EXPLODE: u8 = 33;
/// Player finished consuming an item.
pub const CONSUME: u8 = 34;
/// Player is about to start sleeping.
pub const BED_ENTER: u8 = 35;
/// Player started digging a block.
pub const BLOCK_DAMAGE: u8 = 36;
/// Player used an entity.
pub const INTERACT_ENTITY: u8 = 37;
/// Entity spawned.
pub const ENTITY_SPAWN: u8 = 38;
/// Entity died.
pub const ENTITY_DEATH: u8 = 39;
/// World saved.
pub const WORLD_SAVE: u8 = 40;
/// Chunk loaded.
pub const CHUNK_LOAD: u8 = 41;
/// Chunk unloaded.
pub const CHUNK_UNLOAD: u8 = 42;
/// Redstone power changed.
pub const BLOCK_REDSTONE: u8 = 43;
/// Fluid or dragon egg flows to another block.
pub const BLOCK_FROM_TO: u8 = 44;
/// Fire burns a block.
pub const BLOCK_BURN: u8 = 45;
pub const LEAVES_DECAY: u8 = 46;
/// Piston extends or retracts.
pub const PISTON: u8 = 47;
/// Player arrived in another world.
pub const CHANGED_WORLD: u8 = 48;
/// Player is about to use a portal.
pub const PORTAL: u8 = 49;
/// A mob or thing takes damage.
pub const MOB_DAMAGE: u8 = 50;
/// A player takes a crafting result.
pub const CRAFT_ITEM: u8 = 51;
/// A crafting grid changed and the result was computed.
pub const PREPARE_CRAFT: u8 = 52;
/// A furnace finishes smelting one item.
pub const FURNACE_SMELT: u8 = 53;
/// A furnace burns one fuel item.
pub const FURNACE_BURN: u8 = 54;
/// A hopper moves an item between containers.
pub const MOVE_ITEM: u8 = 55;
/// A crafter block crafts an item.
pub const CRAFTER: u8 = 56;
/// A player teleport through a command, an ender pearl, a consumable or the spectator menu.
pub const TELEPORT: u8 = 57;
/// Data packs were reloaded with the reload command.
pub const DATA_RELOAD: u8 = 58;
/// A plugin predicate recipe choice tests a stack, result bit 2 when it matches.
pub const RECIPE_CHOICE: u8 = 59;
/// A chunk generated for the first time loaded, for old block populators and the populate event.
pub const CHUNK_POPULATE: u8 = 60;
/// A command block runs a command, the server command event and Java commands.
pub const BLOCK_COMMAND: u8 = 61;
/// A player answered a resource pack offer while playing.
pub const RESOURCE_PACK_STATUS: u8 = 62;
/// A player clicked a custom click action of a text or a dialog while playing.
pub const CUSTOM_CLICK: u8 = 63;
/// A spawner block or minecart is about to try a spawn, before the entity exists.
pub const PRE_SPAWNER_SPAWN: u8 = 64;
/// A player changes an armor stand slot.
pub const ARMOR_STAND_MANIPULATE: u8 = 65;
/// A player empties a bucket.
pub const BUCKET_EMPTY: u8 = 66;
/// A player fills a bucket from a block or a mob.
pub const BUCKET_FILL: u8 = 67;
/// A player scoops a mob into a bucket.
pub const BUCKET_ENTITY: u8 = 68;
/// A fishing step, cast, bite, catch or reel in.
pub const FISH: u8 = 69;
/// A player gets experience from an orb.
pub const EXP_CHANGE: u8 = 70;
/// The level of a player changed since the last tick.
pub const LEVEL_CHANGE: u8 = 71;
/// The orb pickup cooldown of a player is set.
pub const EXP_COOLDOWN: u8 = 72;
/// A player starts or stops flying.
pub const TOGGLE_FLIGHT: u8 = 73;
/// A player swings an arm.
pub const ANIMATION: u8 = 74;
/// An item of a player takes durability damage.
pub const ITEM_DAMAGE: u8 = 75;
/// An item of a player breaks.
pub const ITEM_BREAK: u8 = 76;
/// An orb mends an item of a player.
pub const ITEM_MEND: u8 = 77;
/// A player finished an advancement.
pub const ADVANCEMENT_DONE: u8 = 78;
/// A statistic of a player goes up.
pub const STATISTIC: u8 = 79;
/// A player edits or signs a book.
pub const EDIT_BOOK: u8 = 80;
/// The server sends a player a velocity.
pub const VELOCITY: u8 = 81;
/// A player discovers a recipe.
pub const RECIPE_DISCOVER: u8 = 82;
/// A player changed the main hand in the client settings.
pub const MAIN_HAND: u8 = 83;
/// A player changed the locale in the client settings.
pub const LOCALE: u8 = 84;
/// A player enchants an item at an enchanting table.
pub const ENCHANT_ITEM: u8 = 85;
/// The enchanting table offers were computed.
pub const PREPARE_ENCHANT: u8 = 86;
/// An anvil, smithing table or grindstone result was computed.
pub const PREPARE_RESULT: u8 = 87;
/// A player takes a merchant trade.
pub const TRADE: u8 = 88;
/// A player is about to pick up an experience orb.
pub const PICKUP_EXP: u8 = 89;
/// A block spreads to another block.
pub const BLOCK_SPREAD: u8 = 100;
/// A block forms by itself or through an entity.
pub const BLOCK_FORM: u8 = 101;
/// A block grows.
pub const BLOCK_GROW: u8 = 102;
/// A block fades, melts or dies.
pub const BLOCK_FADE: u8 = 103;
/// A block catches fire.
pub const BLOCK_IGNITE: u8 = 104;
/// A block gets a neighbour update, single or batched.
pub const BLOCK_PHYSICS: u8 = 105;
/// A dispenser or dropper dispenses an item.
pub const BLOCK_DISPENSE: u8 = 106;
/// Bone meal grows a block.
pub const BLOCK_FERTILIZE: u8 = 107;
/// A player may place a block here.
pub const BLOCK_CAN_BUILD: u8 = 108;
/// A fluid changes its level.
pub const FLUID_LEVEL: u8 = 109;
/// A sponge soaks up water.
pub const SPONGE_ABSORB: u8 = 110;
/// Farmland changes its moisture.
pub const MOISTURE_CHANGE: u8 = 111;
/// A note block plays.
pub const NOTE_PLAY: u8 = 112;
/// A mob picks or drops its target.
pub const ENTITY_TARGET: u8 = 113;
/// An entity changes a block.
pub const ENTITY_CHANGE_BLOCK: u8 = 114;
/// An entity regains health.
pub const REGAIN_HEALTH: u8 = 115;
/// An entity shoots a bow or crossbow.
pub const SHOOT_BOW: u8 = 116;
/// A projectile is launched.
pub const PROJECTILE_LAUNCH: u8 = 117;
/// A projectile hits a block or an entity.
pub const PROJECTILE_HIT: u8 = 118;
/// A non player entity teleports.
pub const ENTITY_TELEPORT: u8 = 119;
/// An entity catches fire.
pub const COMBUST: u8 = 120;
/// A potion effect is added, changed or removed.
pub const POTION_EFFECT: u8 = 121;
/// A splash or lingering potion breaks, or a cloud applies its effects.
pub const POTION_SPLASH: u8 = 122;
/// Two animals breed or an animal is tamed.
pub const BREED_TAME: u8 = 123;
/// An item entity spawns.
pub const ITEM_SPAWN: u8 = 124;
/// An item entity despawns of age.
pub const ITEM_DESPAWN: u8 = 125;
/// Two item entities merge.
pub const ITEM_MERGE: u8 = 126;
/// An explosive is about to explode.
pub const EXPLOSION_PRIME: u8 = 127;
/// A mob picks up or drops an item.
pub const MOB_ITEM: u8 = 128;
/// An entity air supply changes.
pub const AIR_CHANGE: u8 = 129;
/// A villager gets or restocks a trade.
pub const VILLAGER_TRADE: u8 = 130;
/// An entity transforms or a slime splits.
pub const TRANSFORM: u8 = 131;
/// A vehicle is created, destroyed, damaged, entered, left or collides.
pub const VEHICLE: u8 = 132;
/// Vehicles moved, one batch per tick.
pub const VEHICLE_MOVE: u8 = 133;
/// A hanging entity is placed or breaks.
pub const HANGING: u8 = 134;
/// Weather, thunder or a lightning strike.
pub const WEATHER: u8 = 135;
/// A structure grows, a portal forms, the spawn moves or time skips.
pub const WORLD_CHANGE: u8 = 136;
/// A client pings the server list.
pub const SERVER_PING: u8 = 137;
/// A raid starts, spawns a wave, ends or stops.
pub const RAID: u8 = 138;
/// Queued records of batched events, a count then the kind and bytes of each record.
pub const BATCH: u8 = 139;
/// A player sent its client options.
pub const CLIENT_OPTIONS: u8 = 140;
/// The result of a trading menu was worked out again.
pub const TRADE_RESULT: u8 = 141;
/// A player is about to lose an advancement criterion.
pub const ADVANCEMENT_REVOKE: u8 = 142;
/// A player earned an advancement criterion.
pub const ADVANCEMENT_GRANT: u8 = 143;
/// A loot table rolled the items of a container.
pub const LOOT_GENERATE: u8 = 144;
/// A sleeping player is about to get up.
pub const BED_LEAVE: u8 = 145;
/// A player could not fall asleep in a bed.
pub const BED_FAIL: u8 = 146;
/// A player glides, swims or takes another pose.
pub const POSE: u8 = 147;
/// A player clicked an entity id the server has no entity for.
pub const USE_UNKNOWN_ENTITY: u8 = 148;
/// The client of a player shows its world.
pub const CLIENT_LOADED: u8 = 149;
/// A player puts an item in an item frame, turns it or takes it out.
pub const ITEM_FRAME: u8 = 150;
/// The entities of a chunk loaded or are about to unload.
pub const CHUNK_ENTITIES: u8 = 151;
/// A player spreads the carried item over menu slots.
pub const INVENTORY_DRAG: u8 = 152;
/// A connection is about to finish its configuration.
pub const CONFIGURE: u8 = 153;
/// A client answered plugins during configuration, or left it.
pub const CONFIGURE_ANSWER: u8 = 154;
/// First id after the game events.
pub const END: u8 = 155;

/// Result flag, the listener cancelled the event.
pub const CANCELLED: u8 = 1;

/// What Java answered for one event.
#[derive(Debug, Clone, Default)]
pub struct Verdict {
    /// Flag bits, bit 1 is cancelled, the rest depend on the event.
    pub flags: u8,
    rest: Vec<u8>,
}

impl Verdict {
    /// Splits the result bytes of Bridge::event.
    pub fn parse(mut bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            return Self::default();
        }
        let flags = bytes.remove(0);
        Self { flags, rest: bytes }
    }

    /// True when a listener cancelled the event.
    pub fn cancelled(&self) -> bool {
        self.flags & CANCELLED != 0
    }

    /// True when a flag bit above the cancel bit is set.
    pub fn has(&self, bit: u8) -> bool {
        self.flags & bit != 0
    }

    /// Reader over the event specific fields after the flags.
    pub fn reader(&self) -> WireReader<'_> {
        WireReader::new(&self.rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_splits_flags_from_fields() {
        let v = Verdict::parse(vec![3, 1, 0, 0, 0]);
        assert!(v.cancelled());
        assert!(v.has(2));
        assert_eq!(v.reader().int(), Some(1));
        assert!(!Verdict::parse(Vec::new()).cancelled());
    }
}
