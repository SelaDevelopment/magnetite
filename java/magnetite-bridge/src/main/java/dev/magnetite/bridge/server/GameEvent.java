package dev.magnetite.bridge.server;

import java.util.List;
import java.util.function.Supplier;
import org.bukkit.event.HandlerList;
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.block.BlockDamageEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.block.SignChangeEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.FoodLevelChangeEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryDragEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.player.PlayerDropItemEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerItemConsumeEvent;
import org.bukkit.event.player.PlayerItemHeldEvent;
import org.bukkit.event.player.PlayerRespawnEvent;
import org.bukkit.event.player.PlayerSwapHandItemsEvent;
import org.bukkit.event.player.PlayerToggleSneakEvent;
import org.bukkit.event.player.PlayerToggleSprintEvent;

/** Game events Rust fires through the up_event slot. Ids match the events module in Rust. */
public enum GameEvent {
    /** Block broken by a player. */
    BLOCK_BREAK(16, BlockBreakEvent::getHandlerList),
    /** Block placed by a player. */
    BLOCK_PLACE(17, BlockPlaceEvent::getHandlerList),
    /** Player clicked a block or the air. */
    PLAYER_INTERACT(18, PlayerInteractEvent::getHandlerList),
    /** Player dropped an item. */
    DROP_ITEM(19, PlayerDropItemEvent::getHandlerList),
    /** Entity took damage. */
    ENTITY_DAMAGE(20, EntityDamageEvent::getHandlerList),
    /** Player died. */
    PLAYER_DEATH(21, PlayerDeathEvent::getHandlerList),
    /** Player clicked in a menu. */
    INVENTORY_CLICK(22, InventoryClickEvent::getHandlerList, InventoryDragEvent::getHandlerList),
    /** Menu closed. */
    INVENTORY_CLOSE(23, InventoryCloseEvent::getHandlerList),
    /** Menu about to open. */
    INVENTORY_OPEN(24, InventoryOpenEvent::getHandlerList),
    /** Sign text edited. */
    SIGN_CHANGE(25, SignChangeEvent::getHandlerList),
    /** Sneak toggled. */
    TOGGLE_SNEAK(26, PlayerToggleSneakEvent::getHandlerList),
    /** Sprint toggled. */
    TOGGLE_SPRINT(27, PlayerToggleSprintEvent::getHandlerList),
    /** Player respawned. */
    RESPAWN(28, PlayerRespawnEvent::getHandlerList),
    /** Held slot changed. */
    ITEM_HELD(29, PlayerItemHeldEvent::getHandlerList),
    /** Hands swapped. */
    SWAP_HANDS(30, PlayerSwapHandItemsEvent::getHandlerList),
    /** Food level changes. */
    FOOD_LEVEL(31, FoodLevelChangeEvent::getHandlerList),
    /** Item consumed. */
    CONSUME(34, PlayerItemConsumeEvent::getHandlerList),
    /** Dig started. */
    BLOCK_DAMAGE(36, BlockDamageEvent::getHandlerList),
    /** Player picks up an item. */
    PICKUP_ITEM(32, org.bukkit.event.entity.EntityPickupItemEvent::getHandlerList),
    /** Player about to enter a bed. */
    BED_ENTER(35, org.bukkit.event.player.PlayerBedEnterEvent::getHandlerList),
    /** Player arrived in another world. */
    CHANGED_WORLD(48, org.bukkit.event.player.PlayerChangedWorldEvent::getHandlerList),
    /** Player about to use a portal. */
    PORTAL(49, org.bukkit.event.player.PlayerPortalEvent::getHandlerList),
    /** A mob takes damage. */
    MOB_DAMAGE(50, EntityDamageEvent::getHandlerList),
    /** A mob dies. */
    ENTITY_DEATH(39, org.bukkit.event.entity.EntityDeathEvent::getHandlerList),
    /** World saved. */
    WORLD_SAVE(40, org.bukkit.event.world.WorldSaveEvent::getHandlerList),
    /** Chunk loaded. */
    CHUNK_LOAD(41, org.bukkit.event.world.ChunkLoadEvent::getHandlerList),
    /** Chunk unloaded. */
    CHUNK_UNLOAD(42, org.bukkit.event.world.ChunkUnloadEvent::getHandlerList),
    /** Redstone power changed. */
    BLOCK_REDSTONE(43, org.bukkit.event.block.BlockRedstoneEvent::getHandlerList),
    /** Fluid flows to another block. */
    BLOCK_FROM_TO(44, org.bukkit.event.block.BlockFromToEvent::getHandlerList),
    /** Fire burns a block. */
    BLOCK_BURN(45, org.bukkit.event.block.BlockBurnEvent::getHandlerList),
    /** Leaves decay. */
    LEAVES_DECAY(46, org.bukkit.event.block.LeavesDecayEvent::getHandlerList),
    /** An explosion. */
    EXPLODE(33, org.bukkit.event.entity.EntityExplodeEvent::getHandlerList,
            org.bukkit.event.block.BlockExplodeEvent::getHandlerList),
    /** An entity spawns. */
    ENTITY_SPAWN(38, org.bukkit.event.entity.CreatureSpawnEvent::getHandlerList,
            org.bukkit.event.entity.EntitySpawnEvent::getHandlerList),
    /** A player takes a crafting result. */
    CRAFT_ITEM(51, org.bukkit.event.inventory.CraftItemEvent::getHandlerList),
    /** A crafting grid has a result. */
    PREPARE_CRAFT(52, org.bukkit.event.inventory.PrepareItemCraftEvent::getHandlerList),
    /** A furnace finishes an item. */
    FURNACE_SMELT(53, org.bukkit.event.inventory.FurnaceSmeltEvent::getHandlerList),
    /** A furnace burns fuel. */
    FURNACE_BURN(54, org.bukkit.event.inventory.FurnaceBurnEvent::getHandlerList),
    /** A crafter block crafts. */
    CRAFTER(56, org.bukkit.event.block.CrafterCraftEvent::getHandlerList),
    /** A player teleports through a command, ender pearl, consumable or the spectator menu. */
    TELEPORT(57, org.bukkit.event.player.PlayerTeleportEvent::getHandlerList),
    /** Data packs were reloaded, which also runs the COMMANDS lifecycle event again. */
    DATA_RELOAD(58, io.papermc.paper.event.server.ServerResourcesReloadedEvent::getHandlerList),
    /** A hopper moves an item. */
    MOVE_ITEM(55, org.bukkit.event.inventory.InventoryMoveItemEvent::getHandlerList),
    /** Piston extends or retracts. */
    PISTON(47, org.bukkit.event.block.BlockPistonExtendEvent::getHandlerList,
            org.bukkit.event.block.BlockPistonRetractEvent::getHandlerList),
    /** A plugin predicate recipe choice tests a stack, on while such choices exist. */
    RECIPE_CHOICE(59),
    /** A player uses an entity, the at and plain interact events share one list. */
    INTERACT_ENTITY(37, org.bukkit.event.player.PlayerInteractEntityEvent::getHandlerList),
    /** A player changes an armor stand slot. */
    ARMOR_STAND_MANIPULATE(65, org.bukkit.event.player.PlayerArmorStandManipulateEvent::getHandlerList),
    /** A player empties a bucket. */
    BUCKET_EMPTY(66, org.bukkit.event.player.PlayerBucketEmptyEvent::getHandlerList),
    /** A player fills a bucket. */
    BUCKET_FILL(67, org.bukkit.event.player.PlayerBucketFillEvent::getHandlerList),
    /** A player scoops a mob into a bucket. */
    BUCKET_ENTITY(68, org.bukkit.event.player.PlayerBucketEntityEvent::getHandlerList),
    /** A fishing step. */
    FISH(69, org.bukkit.event.player.PlayerFishEvent::getHandlerList),
    /** A player gets experience from an orb. */
    EXP_CHANGE(70, org.bukkit.event.player.PlayerExpChangeEvent::getHandlerList),
    /** The level of a player changed. */
    LEVEL_CHANGE(71, org.bukkit.event.player.PlayerLevelChangeEvent::getHandlerList),
    /** The orb pickup cooldown is set. */
    EXP_COOLDOWN(72, org.bukkit.event.player.PlayerExpCooldownChangeEvent::getHandlerList),
    /** A player starts or stops flying. */
    TOGGLE_FLIGHT(73, org.bukkit.event.player.PlayerToggleFlightEvent::getHandlerList),
    /** A player swings an arm. */
    ANIMATION(74, io.papermc.paper.event.player.PlayerArmSwingEvent::getHandlerList),
    /** An item takes durability damage. */
    ITEM_DAMAGE(75, org.bukkit.event.player.PlayerItemDamageEvent::getHandlerList),
    /** An item breaks. */
    ITEM_BREAK(76, org.bukkit.event.player.PlayerItemBreakEvent::getHandlerList),
    /** An orb mends an item. */
    ITEM_MEND(77, org.bukkit.event.player.PlayerItemMendEvent::getHandlerList),
    /** A player finished an advancement. */
    ADVANCEMENT_DONE(78, org.bukkit.event.player.PlayerAdvancementDoneEvent::getHandlerList),
    /** A statistic goes up. */
    STATISTIC(79, org.bukkit.event.player.PlayerStatisticIncrementEvent::getHandlerList),
    /** A player edits or signs a book. */
    EDIT_BOOK(80, org.bukkit.event.player.PlayerEditBookEvent::getHandlerList),
    /** The server sends a player a velocity. */
    VELOCITY(81, org.bukkit.event.player.PlayerVelocityEvent::getHandlerList),
    /** A player discovers a recipe. */
    RECIPE_DISCOVER(82, org.bukkit.event.player.PlayerRecipeDiscoverEvent::getHandlerList),
    /** A player changed the main hand. */
    MAIN_HAND(83, org.bukkit.event.player.PlayerChangedMainHandEvent::getHandlerList),
    /** A player changed the locale. */
    LOCALE(84, org.bukkit.event.player.PlayerLocaleChangeEvent::getHandlerList),
    /** A player enchants an item. */
    ENCHANT_ITEM(85, org.bukkit.event.enchantment.EnchantItemEvent::getHandlerList),
    /** The enchanting offers were computed. */
    PREPARE_ENCHANT(86, org.bukkit.event.enchantment.PrepareItemEnchantEvent::getHandlerList),
    /** An anvil, smithing or grindstone result was computed, the three share one list. */
    PREPARE_RESULT(87, org.bukkit.event.inventory.PrepareAnvilEvent::getHandlerList),
    /** A player takes a merchant trade, the trade event shares the purchase list. */
    TRADE(88, io.papermc.paper.event.player.PlayerPurchaseEvent::getHandlerList),
    /** A player is about to pick up an experience orb. */
    PICKUP_EXP(89, com.destroystokyo.paper.event.player.PlayerPickupExperienceEvent::getHandlerList),
    /** A chunk generated just now loaded, for old block populators and the populate event. */
    CHUNK_POPULATE(60, org.bukkit.event.world.ChunkPopulateEvent::getHandlerList),
    /** A command block runs a command, the server command event and Java commands. */
    BLOCK_COMMAND(61, org.bukkit.event.server.ServerCommandEvent::getHandlerList),
    /** A player answered a resource pack offer, always on so pack status and callbacks work. */
    RESOURCE_PACK_STATUS(62, org.bukkit.event.player.PlayerResourcePackStatusEvent::getHandlerList),
    /** A spawner is about to try a spawn, the Paper pre spawner spawn event. */
    PRE_SPAWNER_SPAWN(64, com.destroystokyo.paper.event.entity.PreCreatureSpawnEvent::getHandlerList),
    /** A player clicked a custom click action of a text or a dialog. */
    CUSTOM_CLICK(63, io.papermc.paper.event.player.PlayerCustomClickEvent::getHandlerList),
    /** A block spreads to another block. */
    BLOCK_SPREAD(100, org.bukkit.event.block.BlockSpreadEvent::getHandlerList),
    /** A block forms by itself or through an entity. */
    BLOCK_FORM(101, org.bukkit.event.block.BlockFormEvent::getHandlerList),
    /** A block grows. */
    BLOCK_GROW(102, org.bukkit.event.block.BlockGrowEvent::getHandlerList),
    /** A block fades, melts or dies. */
    BLOCK_FADE(103, org.bukkit.event.block.BlockFadeEvent::getHandlerList),
    /** A block catches fire. */
    BLOCK_IGNITE(104, org.bukkit.event.block.BlockIgniteEvent::getHandlerList),
    /** A block gets a neighbour update. */
    BLOCK_PHYSICS(105, org.bukkit.event.block.BlockPhysicsEvent::getHandlerList),
    /** A dispenser or dropper dispenses an item. */
    BLOCK_DISPENSE(106, org.bukkit.event.block.BlockDispenseEvent::getHandlerList),
    /** Bone meal grows a block. */
    BLOCK_FERTILIZE(107, org.bukkit.event.block.BlockFertilizeEvent::getHandlerList),
    /** A player may place a block here. */
    BLOCK_CAN_BUILD(108, org.bukkit.event.block.BlockCanBuildEvent::getHandlerList),
    /** A fluid changes its level. */
    FLUID_LEVEL(109, org.bukkit.event.block.FluidLevelChangeEvent::getHandlerList),
    /** A sponge soaks up water. */
    SPONGE_ABSORB(110, org.bukkit.event.block.SpongeAbsorbEvent::getHandlerList),
    /** Farmland changes its moisture. */
    MOISTURE_CHANGE(111, org.bukkit.event.block.MoistureChangeEvent::getHandlerList),
    /** A note block plays. */
    NOTE_PLAY(112, org.bukkit.event.block.NotePlayEvent::getHandlerList),
    /** A mob picks or drops its target. */
    ENTITY_TARGET(113, org.bukkit.event.entity.EntityTargetEvent::getHandlerList),
    /** An entity changes a block. */
    ENTITY_CHANGE_BLOCK(114, org.bukkit.event.entity.EntityChangeBlockEvent::getHandlerList),
    /** An entity regains health. */
    REGAIN_HEALTH(115, org.bukkit.event.entity.EntityRegainHealthEvent::getHandlerList),
    /** An entity shoots a bow or crossbow. */
    SHOOT_BOW(116, org.bukkit.event.entity.EntityShootBowEvent::getHandlerList),
    /** A projectile is launched, the spawn event list holds its listeners. */
    PROJECTILE_LAUNCH(117, org.bukkit.event.entity.EntitySpawnEvent::getHandlerList),
    /** A projectile hits a block or an entity. */
    PROJECTILE_HIT(118, org.bukkit.event.entity.ProjectileHitEvent::getHandlerList),
    /** A non player entity teleports. */
    ENTITY_TELEPORT(119, org.bukkit.event.entity.EntityTeleportEvent::getHandlerList),
    /** An entity catches fire. */
    COMBUST(120, org.bukkit.event.entity.EntityCombustEvent::getHandlerList),
    /** A potion effect is added, changed or removed. */
    POTION_EFFECT(121, org.bukkit.event.entity.EntityPotionEffectEvent::getHandlerList),
    /** A splash or lingering potion breaks, or a cloud applies its effects. */
    POTION_SPLASH(122, org.bukkit.event.entity.PotionSplashEvent::getHandlerList,
            org.bukkit.event.entity.LingeringPotionSplashEvent::getHandlerList,
            org.bukkit.event.entity.AreaEffectCloudApplyEvent::getHandlerList),
    /** Two animals breed or an animal is tamed. */
    BREED_TAME(123, org.bukkit.event.entity.EntityBreedEvent::getHandlerList,
            org.bukkit.event.entity.EntityTameEvent::getHandlerList),
    /** An item entity spawns, the spawn event list holds its listeners. */
    ITEM_SPAWN(124, org.bukkit.event.entity.EntitySpawnEvent::getHandlerList),
    /** An item entity despawns of age. */
    ITEM_DESPAWN(125, org.bukkit.event.entity.ItemDespawnEvent::getHandlerList),
    /** Two item entities merge. */
    ITEM_MERGE(126, org.bukkit.event.entity.ItemMergeEvent::getHandlerList),
    /** An explosive is about to explode. */
    EXPLOSION_PRIME(127, org.bukkit.event.entity.ExplosionPrimeEvent::getHandlerList),
    /** A mob picks up or drops an item. */
    MOB_ITEM(128, org.bukkit.event.entity.EntityPickupItemEvent::getHandlerList,
            org.bukkit.event.entity.EntityDropItemEvent::getHandlerList),
    /** An entity air supply changes. */
    AIR_CHANGE(129, org.bukkit.event.entity.EntityAirChangeEvent::getHandlerList),
    /** A villager gets or restocks a trade. */
    VILLAGER_TRADE(130, org.bukkit.event.entity.VillagerAcquireTradeEvent::getHandlerList,
            org.bukkit.event.entity.VillagerReplenishTradeEvent::getHandlerList),
    /** An entity transforms or a slime splits. */
    TRANSFORM(131, org.bukkit.event.entity.EntityTransformEvent::getHandlerList,
            org.bukkit.event.entity.SlimeSplitEvent::getHandlerList),
    /** A vehicle is created, destroyed, damaged, entered, left or collides. */
    VEHICLE(132, org.bukkit.event.vehicle.VehicleCreateEvent::getHandlerList,
            org.bukkit.event.vehicle.VehicleDestroyEvent::getHandlerList,
            org.bukkit.event.vehicle.VehicleEnterEvent::getHandlerList,
            org.bukkit.event.vehicle.VehicleExitEvent::getHandlerList,
            org.bukkit.event.vehicle.VehicleDamageEvent::getHandlerList,
            org.bukkit.event.vehicle.VehicleCollisionEvent::getHandlerList),
    /** Vehicles moved, sent as batches. */
    VEHICLE_MOVE(133, org.bukkit.event.vehicle.VehicleMoveEvent::getHandlerList),
    /** A hanging entity is placed or breaks. */
    HANGING(134, org.bukkit.event.hanging.HangingPlaceEvent::getHandlerList,
            org.bukkit.event.hanging.HangingBreakEvent::getHandlerList),
    /** Weather, thunder or a lightning strike. */
    WEATHER(135, org.bukkit.event.weather.WeatherChangeEvent::getHandlerList,
            org.bukkit.event.weather.ThunderChangeEvent::getHandlerList,
            org.bukkit.event.weather.LightningStrikeEvent::getHandlerList),
    /** A structure grows, a portal forms, the spawn moves or time skips. */
    WORLD_CHANGE(136, org.bukkit.event.world.StructureGrowEvent::getHandlerList,
            org.bukkit.event.world.PortalCreateEvent::getHandlerList,
            org.bukkit.event.world.SpawnChangeEvent::getHandlerList,
            org.bukkit.event.world.ClockTimeSkipEvent::getHandlerList),
    /** A client pings the server list, on a network thread. */
    SERVER_PING(137, org.bukkit.event.server.ServerListPingEvent::getHandlerList),
    /** A raid starts, spawns a wave, ends or stops. */
    RAID(138, org.bukkit.event.raid.RaidTriggerEvent::getHandlerList,
            org.bukkit.event.raid.RaidSpawnWaveEvent::getHandlerList,
            org.bukkit.event.raid.RaidFinishEvent::getHandlerList,
            org.bukkit.event.raid.RaidStopEvent::getHandlerList),
    /** Queued records of batched events, Rust sends it without a flag. */
    BATCH(139),
    /** A player sent its client options. */
    CLIENT_OPTIONS(140, com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent::getHandlerList),
    /** The result of a trading menu was worked out again. */
    TRADE_RESULT(141, io.papermc.paper.event.inventory.TradeResultUpdateEvent::getHandlerList),
    /** A player is about to lose an advancement criterion. */
    ADVANCEMENT_REVOKE(142, io.papermc.paper.event.player.PlayerAdvancementCriterionRevokeEvent::getHandlerList,
            io.papermc.paper.event.player.PlayerAdvancementRevokeEvent::getHandlerList),
    /** A player earned an advancement criterion. */
    ADVANCEMENT_GRANT(143,
            com.destroystokyo.paper.event.player.PlayerAdvancementCriterionGrantEvent::getHandlerList),
    /** A loot table rolled the items of a container. */
    LOOT_GENERATE(144, org.bukkit.event.world.LootGenerateEvent::getHandlerList);

    private final int id;
    private final List<Supplier<HandlerList>> lists;

    @SuppressWarnings("varargs")
    @SafeVarargs
    GameEvent(int id, Supplier<HandlerList>... lists) {
        this.id = id;
        this.lists = List.of(lists);
    }

    /** Returns the flag byte index and event id. */
    public int id() {
        return id;
    }

    /** Returns the handler lists whose listeners make Rust fire this kind. */
    public List<Supplier<HandlerList>> lists() {
        return lists;
    }

    /** Finds a kind by id, or null. */
    public static GameEvent of(int id) {
        for (GameEvent e : values()) {
            if (e.id == id) {
                return e;
            }
        }
        return null;
    }
}
