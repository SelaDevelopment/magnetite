// Game event ids for the ABI 3 up_event slot. The payload layouts are in jvm-abi.md.

use crate::wire::WireReader;

/// Block broken by a player.
pub const BLOCK_BREAK: u16 = 16;
/// Block placed by a player.
pub const BLOCK_PLACE: u16 = 17;
/// Player clicked a block or the air.
pub const PLAYER_INTERACT: u16 = 18;
/// Player dropped an item.
pub const DROP_ITEM: u16 = 19;
/// Entity took damage.
pub const ENTITY_DAMAGE: u16 = 20;
/// Player died.
pub const PLAYER_DEATH: u16 = 21;
/// Player clicked in a menu.
pub const INVENTORY_CLICK: u16 = 22;
/// Menu closed.
pub const INVENTORY_CLOSE: u16 = 23;
/// Menu about to open.
pub const INVENTORY_OPEN: u16 = 24;
/// Sign text edited.
pub const SIGN_CHANGE: u16 = 25;
/// Player toggled sneaking.
pub const TOGGLE_SNEAK: u16 = 26;
/// Player toggled sprinting.
pub const TOGGLE_SPRINT: u16 = 27;
/// Player respawned.
pub const RESPAWN: u16 = 28;
/// Player changed the held slot.
pub const ITEM_HELD: u16 = 29;
/// Player swapped hands.
pub const SWAP_HANDS: u16 = 30;
/// Food level changes.
pub const FOOD_LEVEL: u16 = 31;
/// Player picks up an item.
pub const PICKUP_ITEM: u16 = 32;
/// Explosion about to break blocks.
pub const EXPLODE: u16 = 33;
/// Player finished consuming an item.
pub const CONSUME: u16 = 34;
/// Player is about to start sleeping.
pub const BED_ENTER: u16 = 35;
/// Player started digging a block.
pub const BLOCK_DAMAGE: u16 = 36;
/// Player used an entity.
pub const INTERACT_ENTITY: u16 = 37;
/// Entity spawned.
pub const ENTITY_SPAWN: u16 = 38;
/// Entity died.
pub const ENTITY_DEATH: u16 = 39;
/// World saved.
pub const WORLD_SAVE: u16 = 40;
/// Chunk loaded.
pub const CHUNK_LOAD: u16 = 41;
/// Chunk unloaded.
pub const CHUNK_UNLOAD: u16 = 42;
/// Redstone power changed.
pub const BLOCK_REDSTONE: u16 = 43;
/// Fluid or dragon egg flows to another block.
pub const BLOCK_FROM_TO: u16 = 44;
/// Fire burns a block.
pub const BLOCK_BURN: u16 = 45;
pub const LEAVES_DECAY: u16 = 46;
/// Piston extends or retracts.
pub const PISTON: u16 = 47;
/// Player arrived in another world.
pub const CHANGED_WORLD: u16 = 48;
/// Player is about to use a portal.
pub const PORTAL: u16 = 49;
/// A mob or thing takes damage.
pub const MOB_DAMAGE: u16 = 50;
/// A player takes a crafting result.
pub const CRAFT_ITEM: u16 = 51;
/// A crafting grid changed and the result was computed.
pub const PREPARE_CRAFT: u16 = 52;
/// A furnace finishes smelting one item.
pub const FURNACE_SMELT: u16 = 53;
/// A furnace burns one fuel item.
pub const FURNACE_BURN: u16 = 54;
/// A hopper moves an item between containers.
pub const MOVE_ITEM: u16 = 55;
/// A crafter block crafts an item.
pub const CRAFTER: u16 = 56;
/// A player teleport through a command, an ender pearl, a consumable or the spectator menu.
pub const TELEPORT: u16 = 57;
/// Data packs were reloaded with the reload command.
pub const DATA_RELOAD: u16 = 58;
/// A plugin predicate recipe choice tests a stack, result bit 2 when it matches.
pub const RECIPE_CHOICE: u16 = 59;
/// A chunk generated for the first time loaded, for old block populators and the populate event.
pub const CHUNK_POPULATE: u16 = 60;
/// A command block runs a command, the server command event and Java commands.
pub const BLOCK_COMMAND: u16 = 61;
/// A player answered a resource pack offer while playing.
pub const RESOURCE_PACK_STATUS: u16 = 62;
/// A player clicked a custom click action of a text or a dialog while playing.
pub const CUSTOM_CLICK: u16 = 63;
/// A spawner block or minecart is about to try a spawn, before the entity exists.
pub const PRE_SPAWNER_SPAWN: u16 = 64;
/// A player changes an armor stand slot.
pub const ARMOR_STAND_MANIPULATE: u16 = 65;
/// A player empties a bucket.
pub const BUCKET_EMPTY: u16 = 66;
/// A player fills a bucket from a block or a mob.
pub const BUCKET_FILL: u16 = 67;
/// A player scoops a mob into a bucket.
pub const BUCKET_ENTITY: u16 = 68;
/// A fishing step, cast, bite, catch or reel in.
pub const FISH: u16 = 69;
/// A player gets experience from an orb.
pub const EXP_CHANGE: u16 = 70;
/// The level of a player changed since the last tick.
pub const LEVEL_CHANGE: u16 = 71;
/// The orb pickup cooldown of a player is set.
pub const EXP_COOLDOWN: u16 = 72;
/// A player starts or stops flying.
pub const TOGGLE_FLIGHT: u16 = 73;
/// A player swings an arm.
pub const ANIMATION: u16 = 74;
/// An item of a player takes durability damage.
pub const ITEM_DAMAGE: u16 = 75;
/// An item of a player breaks.
pub const ITEM_BREAK: u16 = 76;
/// An orb mends an item of a player.
pub const ITEM_MEND: u16 = 77;
/// A player finished an advancement.
pub const ADVANCEMENT_DONE: u16 = 78;
/// A statistic of a player goes up.
pub const STATISTIC: u16 = 79;
/// A player edits or signs a book.
pub const EDIT_BOOK: u16 = 80;
/// The server sends a player a velocity.
pub const VELOCITY: u16 = 81;
/// A player discovers a recipe.
pub const RECIPE_DISCOVER: u16 = 82;
/// A player changed the main hand in the client settings.
pub const MAIN_HAND: u16 = 83;
/// A player changed the locale in the client settings.
pub const LOCALE: u16 = 84;
/// A player enchants an item at an enchanting table.
pub const ENCHANT_ITEM: u16 = 85;
/// The enchanting table offers were computed.
pub const PREPARE_ENCHANT: u16 = 86;
/// An anvil, smithing table or grindstone result was computed.
pub const PREPARE_RESULT: u16 = 87;
/// A player takes a merchant trade.
pub const TRADE: u16 = 88;
/// A player is about to pick up an experience orb.
pub const PICKUP_EXP: u16 = 89;
/// A block spreads to another block.
pub const BLOCK_SPREAD: u16 = 100;
/// A block forms by itself or through an entity.
pub const BLOCK_FORM: u16 = 101;
/// A block grows.
pub const BLOCK_GROW: u16 = 102;
/// A block fades, melts or dies.
pub const BLOCK_FADE: u16 = 103;
/// A block catches fire.
pub const BLOCK_IGNITE: u16 = 104;
/// A block gets a neighbour update, single or batched.
pub const BLOCK_PHYSICS: u16 = 105;
/// A dispenser or dropper dispenses an item.
pub const BLOCK_DISPENSE: u16 = 106;
/// Bone meal grows a block.
pub const BLOCK_FERTILIZE: u16 = 107;
/// A player may place a block here.
pub const BLOCK_CAN_BUILD: u16 = 108;
/// A fluid changes its level.
pub const FLUID_LEVEL: u16 = 109;
/// A sponge soaks up water.
pub const SPONGE_ABSORB: u16 = 110;
/// Farmland changes its moisture.
pub const MOISTURE_CHANGE: u16 = 111;
/// A note block plays.
pub const NOTE_PLAY: u16 = 112;
/// A mob picks or drops its target.
pub const ENTITY_TARGET: u16 = 113;
/// An entity changes a block.
pub const ENTITY_CHANGE_BLOCK: u16 = 114;
/// An entity regains health.
pub const REGAIN_HEALTH: u16 = 115;
/// An entity shoots a bow or crossbow.
pub const SHOOT_BOW: u16 = 116;
/// A projectile is launched.
pub const PROJECTILE_LAUNCH: u16 = 117;
/// A projectile hits a block or an entity.
pub const PROJECTILE_HIT: u16 = 118;
/// A non player entity teleports.
pub const ENTITY_TELEPORT: u16 = 119;
/// An entity catches fire.
pub const COMBUST: u16 = 120;
/// A potion effect is added, changed or removed.
pub const POTION_EFFECT: u16 = 121;
/// A splash or lingering potion breaks, or a cloud applies its effects.
pub const POTION_SPLASH: u16 = 122;
/// Two animals breed or an animal is tamed.
pub const BREED_TAME: u16 = 123;
/// An item entity spawns.
pub const ITEM_SPAWN: u16 = 124;
/// An item entity despawns of age.
pub const ITEM_DESPAWN: u16 = 125;
/// Two item entities merge.
pub const ITEM_MERGE: u16 = 126;
/// An explosive is about to explode.
pub const EXPLOSION_PRIME: u16 = 127;
/// A mob picks up or drops an item.
pub const MOB_ITEM: u16 = 128;
/// An entity air supply changes.
pub const AIR_CHANGE: u16 = 129;
/// A villager gets or restocks a trade.
pub const VILLAGER_TRADE: u16 = 130;
/// An entity transforms or a slime splits.
pub const TRANSFORM: u16 = 131;
/// A vehicle is created, destroyed, damaged, entered, left or collides.
pub const VEHICLE: u16 = 132;
/// Vehicles moved, one batch per tick.
pub const VEHICLE_MOVE: u16 = 133;
/// A hanging entity is placed or breaks.
pub const HANGING: u16 = 134;
/// Weather, thunder or a lightning strike.
pub const WEATHER: u16 = 135;
/// A structure grows, a portal forms, the spawn moves or time skips.
pub const WORLD_CHANGE: u16 = 136;
/// A client pings the server list.
pub const SERVER_PING: u16 = 137;
/// A raid starts, spawns a wave, ends or stops.
pub const RAID: u16 = 138;
/// Queued records of batched events, a count then the kind and bytes of each record.
pub const BATCH: u16 = 139;
/// A player sent its client options.
pub const CLIENT_OPTIONS: u16 = 140;
/// The result of a trading menu was worked out again.
pub const TRADE_RESULT: u16 = 141;
/// A player is about to lose an advancement criterion.
pub const ADVANCEMENT_REVOKE: u16 = 142;
/// A player earned an advancement criterion.
pub const ADVANCEMENT_GRANT: u16 = 143;
/// A loot table rolled the items of a container.
pub const LOOT_GENERATE: u16 = 144;
/// A sleeping player is about to get up.
pub const BED_LEAVE: u16 = 145;
/// A player could not fall asleep in a bed.
pub const BED_FAIL: u16 = 146;
/// A player glides, swims or takes another pose.
pub const POSE: u16 = 147;
/// A player clicked an entity id the server has no entity for.
pub const USE_UNKNOWN_ENTITY: u16 = 148;
/// The client of a player shows its world.
pub const CLIENT_LOADED: u16 = 149;
/// A player puts an item in an item frame, turns it or takes it out.
pub const ITEM_FRAME: u16 = 150;
/// The entities of a chunk loaded or are about to unload.
pub const CHUNK_ENTITIES: u16 = 151;
/// A player spreads the carried item over menu slots.
pub const INVENTORY_DRAG: u16 = 152;
/// A connection is about to finish its configuration.
pub const CONFIGURE: u16 = 153;
/// A client answered plugins during configuration, or left it.
pub const CONFIGURE_ANSWER: u16 = 154;
/// First id after the game events.
pub const END: u16 = 155;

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
