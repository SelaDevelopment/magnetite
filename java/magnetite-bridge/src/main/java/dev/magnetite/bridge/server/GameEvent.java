package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.PreCreatureSpawnEvent;
import com.destroystokyo.paper.event.player.PlayerAdvancementCriterionGrantEvent;
import com.destroystokyo.paper.event.player.PlayerClientOptionsChangeEvent;
import com.destroystokyo.paper.event.player.PlayerPickupExperienceEvent;
import com.destroystokyo.paper.event.player.PlayerUseUnknownEntityEvent;
import io.papermc.paper.event.connection.configuration.AsyncPlayerConnectionConfigureEvent;
import io.papermc.paper.event.inventory.TradeResultUpdateEvent;
import io.papermc.paper.event.player.PlayerAdvancementCriterionRevokeEvent;
import io.papermc.paper.event.player.PlayerAdvancementRevokeEvent;
import io.papermc.paper.event.player.PlayerArmSwingEvent;
import io.papermc.paper.event.player.PlayerBedFailEnterEvent;
import io.papermc.paper.event.player.PlayerClientLoadedWorldEvent;
import io.papermc.paper.event.player.PlayerCustomClickEvent;
import io.papermc.paper.event.player.PlayerItemFrameChangeEvent;
import io.papermc.paper.event.player.PlayerPurchaseEvent;
import io.papermc.paper.event.server.ServerResourcesReloadedEvent;
import java.util.List;
import java.util.function.Supplier;
import org.bukkit.event.HandlerList;
import org.bukkit.event.block.BlockBreakEvent;
import org.bukkit.event.block.BlockBurnEvent;
import org.bukkit.event.block.BlockCanBuildEvent;
import org.bukkit.event.block.BlockDamageEvent;
import org.bukkit.event.block.BlockDispenseEvent;
import org.bukkit.event.block.BlockExplodeEvent;
import org.bukkit.event.block.BlockFadeEvent;
import org.bukkit.event.block.BlockFertilizeEvent;
import org.bukkit.event.block.BlockFormEvent;
import org.bukkit.event.block.BlockFromToEvent;
import org.bukkit.event.block.BlockGrowEvent;
import org.bukkit.event.block.BlockIgniteEvent;
import org.bukkit.event.block.BlockPhysicsEvent;
import org.bukkit.event.block.BlockPistonExtendEvent;
import org.bukkit.event.block.BlockPistonRetractEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.block.BlockRedstoneEvent;
import org.bukkit.event.block.BlockSpreadEvent;
import org.bukkit.event.block.CrafterCraftEvent;
import org.bukkit.event.block.FluidLevelChangeEvent;
import org.bukkit.event.block.LeavesDecayEvent;
import org.bukkit.event.block.MoistureChangeEvent;
import org.bukkit.event.block.NotePlayEvent;
import org.bukkit.event.block.SignChangeEvent;
import org.bukkit.event.block.SpongeAbsorbEvent;
import org.bukkit.event.enchantment.EnchantItemEvent;
import org.bukkit.event.enchantment.PrepareItemEnchantEvent;
import org.bukkit.event.entity.AreaEffectCloudApplyEvent;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.entity.EntityAirChangeEvent;
import org.bukkit.event.entity.EntityBreedEvent;
import org.bukkit.event.entity.EntityChangeBlockEvent;
import org.bukkit.event.entity.EntityCombustEvent;
import org.bukkit.event.entity.EntityDamageEvent;
import org.bukkit.event.entity.EntityDeathEvent;
import org.bukkit.event.entity.EntityDismountEvent;
import org.bukkit.event.entity.EntityDropItemEvent;
import org.bukkit.event.entity.EntityExplodeEvent;
import org.bukkit.event.entity.EntityMountEvent;
import org.bukkit.event.entity.EntityPickupItemEvent;
import org.bukkit.event.entity.EntityPoseChangeEvent;
import org.bukkit.event.entity.EntityPotionEffectEvent;
import org.bukkit.event.entity.EntityRegainHealthEvent;
import org.bukkit.event.entity.EntityShootBowEvent;
import org.bukkit.event.entity.EntitySpawnEvent;
import org.bukkit.event.entity.EntityTameEvent;
import org.bukkit.event.entity.EntityTargetEvent;
import org.bukkit.event.entity.EntityTeleportEvent;
import org.bukkit.event.entity.EntityToggleGlideEvent;
import org.bukkit.event.entity.EntityToggleSwimEvent;
import org.bukkit.event.entity.EntityTransformEvent;
import org.bukkit.event.entity.ExplosionPrimeEvent;
import org.bukkit.event.entity.FoodLevelChangeEvent;
import org.bukkit.event.entity.ItemDespawnEvent;
import org.bukkit.event.entity.ItemMergeEvent;
import org.bukkit.event.entity.LingeringPotionSplashEvent;
import org.bukkit.event.entity.PiglinBarterEvent;
import org.bukkit.event.entity.PlayerDeathEvent;
import org.bukkit.event.entity.PotionSplashEvent;
import org.bukkit.event.entity.ProjectileHitEvent;
import org.bukkit.event.entity.SlimeSplitEvent;
import org.bukkit.event.entity.VillagerAcquireTradeEvent;
import org.bukkit.event.entity.VillagerReplenishTradeEvent;
import org.bukkit.event.hanging.HangingBreakEvent;
import org.bukkit.event.hanging.HangingPlaceEvent;
import org.bukkit.event.inventory.CraftItemEvent;
import org.bukkit.event.inventory.FurnaceBurnEvent;
import org.bukkit.event.inventory.FurnaceSmeltEvent;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryDragEvent;
import org.bukkit.event.inventory.InventoryMoveItemEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.inventory.PrepareAnvilEvent;
import org.bukkit.event.inventory.PrepareItemCraftEvent;
import org.bukkit.event.player.PlayerAdvancementDoneEvent;
import org.bukkit.event.player.PlayerArmorStandManipulateEvent;
import org.bukkit.event.player.PlayerBedEnterEvent;
import org.bukkit.event.player.PlayerBedLeaveEvent;
import org.bukkit.event.player.PlayerBucketEmptyEvent;
import org.bukkit.event.player.PlayerBucketEntityEvent;
import org.bukkit.event.player.PlayerBucketFillEvent;
import org.bukkit.event.player.PlayerChangedMainHandEvent;
import org.bukkit.event.player.PlayerChangedWorldEvent;
import org.bukkit.event.player.PlayerDropItemEvent;
import org.bukkit.event.player.PlayerEditBookEvent;
import org.bukkit.event.player.PlayerExpChangeEvent;
import org.bukkit.event.player.PlayerExpCooldownChangeEvent;
import org.bukkit.event.player.PlayerFishEvent;
import org.bukkit.event.player.PlayerInteractEntityEvent;
import org.bukkit.event.player.PlayerInteractEvent;
import org.bukkit.event.player.PlayerItemBreakEvent;
import org.bukkit.event.player.PlayerItemConsumeEvent;
import org.bukkit.event.player.PlayerItemDamageEvent;
import org.bukkit.event.player.PlayerItemHeldEvent;
import org.bukkit.event.player.PlayerItemMendEvent;
import org.bukkit.event.player.PlayerLevelChangeEvent;
import org.bukkit.event.player.PlayerLocaleChangeEvent;
import org.bukkit.event.player.PlayerPortalEvent;
import org.bukkit.event.player.PlayerRecipeDiscoverEvent;
import org.bukkit.event.player.PlayerResourcePackStatusEvent;
import org.bukkit.event.player.PlayerRespawnEvent;
import org.bukkit.event.player.PlayerStatisticIncrementEvent;
import org.bukkit.event.player.PlayerSwapHandItemsEvent;
import org.bukkit.event.player.PlayerTeleportEvent;
import org.bukkit.event.player.PlayerToggleFlightEvent;
import org.bukkit.event.player.PlayerToggleSneakEvent;
import org.bukkit.event.player.PlayerToggleSprintEvent;
import org.bukkit.event.player.PlayerVelocityEvent;
import org.bukkit.event.raid.RaidFinishEvent;
import org.bukkit.event.raid.RaidSpawnWaveEvent;
import org.bukkit.event.raid.RaidStopEvent;
import org.bukkit.event.raid.RaidTriggerEvent;
import org.bukkit.event.server.ServerCommandEvent;
import org.bukkit.event.server.ServerListPingEvent;
import org.bukkit.event.vehicle.VehicleCollisionEvent;
import org.bukkit.event.vehicle.VehicleCreateEvent;
import org.bukkit.event.vehicle.VehicleDamageEvent;
import org.bukkit.event.vehicle.VehicleDestroyEvent;
import org.bukkit.event.vehicle.VehicleEnterEvent;
import org.bukkit.event.vehicle.VehicleExitEvent;
import org.bukkit.event.vehicle.VehicleMoveEvent;
import org.bukkit.event.weather.LightningStrikeEvent;
import org.bukkit.event.weather.ThunderChangeEvent;
import org.bukkit.event.weather.WeatherChangeEvent;
import org.bukkit.event.world.ChunkLoadEvent;
import org.bukkit.event.world.ChunkPopulateEvent;
import org.bukkit.event.world.ChunkUnloadEvent;
import org.bukkit.event.world.ClockTimeSkipEvent;
import org.bukkit.event.world.EntitiesLoadEvent;
import org.bukkit.event.world.EntitiesUnloadEvent;
import org.bukkit.event.world.LootGenerateEvent;
import org.bukkit.event.world.PortalCreateEvent;
import org.bukkit.event.world.SpawnChangeEvent;
import org.bukkit.event.world.StructureGrowEvent;
import org.bukkit.event.world.WorldSaveEvent;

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
    INVENTORY_CLICK(22, InventoryClickEvent::getHandlerList),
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
    PICKUP_ITEM(32, EntityPickupItemEvent::getHandlerList),
    /** Player about to enter a bed. */
    BED_ENTER(35, PlayerBedEnterEvent::getHandlerList),
    /** Player arrived in another world. */
    CHANGED_WORLD(48, PlayerChangedWorldEvent::getHandlerList),
    /** Player about to use a portal. */
    PORTAL(49, PlayerPortalEvent::getHandlerList),
    /** A mob takes damage. */
    MOB_DAMAGE(50, EntityDamageEvent::getHandlerList),
    /** A mob dies. */
    ENTITY_DEATH(39, EntityDeathEvent::getHandlerList),
    /** World saved. */
    WORLD_SAVE(40, WorldSaveEvent::getHandlerList),
    /** Chunk loaded. */
    CHUNK_LOAD(41, ChunkLoadEvent::getHandlerList),
    /** Chunk unloaded. */
    CHUNK_UNLOAD(42, ChunkUnloadEvent::getHandlerList),
    /** Redstone power changed. */
    BLOCK_REDSTONE(43, BlockRedstoneEvent::getHandlerList),
    /** Fluid flows to another block. */
    BLOCK_FROM_TO(44, BlockFromToEvent::getHandlerList),
    /** Fire burns a block. */
    BLOCK_BURN(45, BlockBurnEvent::getHandlerList),
    /** Leaves decay. */
    LEAVES_DECAY(46, LeavesDecayEvent::getHandlerList),
    /** An explosion. */
    EXPLODE(33, EntityExplodeEvent::getHandlerList,
            BlockExplodeEvent::getHandlerList),
    /** An entity spawns. */
    ENTITY_SPAWN(38, CreatureSpawnEvent::getHandlerList,
            EntitySpawnEvent::getHandlerList),
    /** A player takes a crafting result. */
    CRAFT_ITEM(51, CraftItemEvent::getHandlerList),
    /** A crafting grid has a result. */
    PREPARE_CRAFT(52, PrepareItemCraftEvent::getHandlerList),
    /** A furnace finishes an item. */
    FURNACE_SMELT(53, FurnaceSmeltEvent::getHandlerList),
    /** A furnace burns fuel. */
    FURNACE_BURN(54, FurnaceBurnEvent::getHandlerList),
    /** A crafter block crafts. */
    CRAFTER(56, CrafterCraftEvent::getHandlerList),
    /** A player teleports through a command, ender pearl, consumable or the spectator menu. */
    TELEPORT(57, PlayerTeleportEvent::getHandlerList),
    /** Data packs were reloaded, which also runs the COMMANDS lifecycle event again. */
    DATA_RELOAD(58, ServerResourcesReloadedEvent::getHandlerList),
    /** A hopper moves an item. */
    MOVE_ITEM(55, InventoryMoveItemEvent::getHandlerList),
    /** Piston extends or retracts. */
    PISTON(47, BlockPistonExtendEvent::getHandlerList,
            BlockPistonRetractEvent::getHandlerList),
    /** A plugin predicate recipe choice tests a stack, on while such choices exist. */
    RECIPE_CHOICE(59),
    /** A player uses an entity, the at and plain interact events share one list. */
    INTERACT_ENTITY(37, PlayerInteractEntityEvent::getHandlerList),
    /** A player changes an armor stand slot. */
    ARMOR_STAND_MANIPULATE(65, PlayerArmorStandManipulateEvent::getHandlerList),
    /** A player empties a bucket. */
    BUCKET_EMPTY(66, PlayerBucketEmptyEvent::getHandlerList),
    /** A player fills a bucket. */
    BUCKET_FILL(67, PlayerBucketFillEvent::getHandlerList),
    /** A player scoops a mob into a bucket. */
    BUCKET_ENTITY(68, PlayerBucketEntityEvent::getHandlerList),
    /** A fishing step. */
    FISH(69, PlayerFishEvent::getHandlerList),
    /** A player gets experience from an orb. */
    EXP_CHANGE(70, PlayerExpChangeEvent::getHandlerList),
    /** The level of a player changed. */
    LEVEL_CHANGE(71, PlayerLevelChangeEvent::getHandlerList),
    /** The orb pickup cooldown is set. */
    EXP_COOLDOWN(72, PlayerExpCooldownChangeEvent::getHandlerList),
    /** A player starts or stops flying. */
    TOGGLE_FLIGHT(73, PlayerToggleFlightEvent::getHandlerList),
    /** A player swings an arm. */
    ANIMATION(74, PlayerArmSwingEvent::getHandlerList),
    /** An item takes durability damage. */
    ITEM_DAMAGE(75, PlayerItemDamageEvent::getHandlerList),
    /** An item breaks. */
    ITEM_BREAK(76, PlayerItemBreakEvent::getHandlerList),
    /** An orb mends an item. */
    ITEM_MEND(77, PlayerItemMendEvent::getHandlerList),
    /** A player finished an advancement. */
    ADVANCEMENT_DONE(78, PlayerAdvancementDoneEvent::getHandlerList),
    /** A statistic goes up. */
    STATISTIC(79, PlayerStatisticIncrementEvent::getHandlerList),
    /** A player edits or signs a book. */
    EDIT_BOOK(80, PlayerEditBookEvent::getHandlerList),
    /** The server sends a player a velocity. */
    VELOCITY(81, PlayerVelocityEvent::getHandlerList),
    /** A player discovers a recipe. */
    RECIPE_DISCOVER(82, PlayerRecipeDiscoverEvent::getHandlerList),
    /** A player changed the main hand. */
    MAIN_HAND(83, PlayerChangedMainHandEvent::getHandlerList),
    /** A player changed the locale. */
    LOCALE(84, PlayerLocaleChangeEvent::getHandlerList),
    /** A player enchants an item. */
    ENCHANT_ITEM(85, EnchantItemEvent::getHandlerList),
    /** The enchanting offers were computed. */
    PREPARE_ENCHANT(86, PrepareItemEnchantEvent::getHandlerList),
    /** An anvil, smithing or grindstone result was computed, the three share one list. */
    PREPARE_RESULT(87, PrepareAnvilEvent::getHandlerList),
    /** A player takes a merchant trade, the trade event shares the purchase list. */
    TRADE(88, PlayerPurchaseEvent::getHandlerList),
    /** A player is about to pick up an experience orb. */
    PICKUP_EXP(89, PlayerPickupExperienceEvent::getHandlerList),
    /** A chunk generated just now loaded, for old block populators and the populate event. */
    CHUNK_POPULATE(60, ChunkPopulateEvent::getHandlerList),
    /** A command block runs a command, the server command event and Java commands. */
    BLOCK_COMMAND(61, ServerCommandEvent::getHandlerList),
    /** A player answered a resource pack offer, always on so pack status and callbacks work. */
    RESOURCE_PACK_STATUS(62, PlayerResourcePackStatusEvent::getHandlerList),
    /** A spawner is about to try a spawn, the Paper pre spawner spawn event. */
    PRE_SPAWNER_SPAWN(64, PreCreatureSpawnEvent::getHandlerList),
    /** A player clicked a custom click action of a text or a dialog. */
    CUSTOM_CLICK(63, PlayerCustomClickEvent::getHandlerList),
    /** A block spreads to another block. */
    BLOCK_SPREAD(100, BlockSpreadEvent::getHandlerList),
    /** A block forms by itself or through an entity. */
    BLOCK_FORM(101, BlockFormEvent::getHandlerList),
    /** A block grows. */
    BLOCK_GROW(102, BlockGrowEvent::getHandlerList),
    /** A block fades, melts or dies. */
    BLOCK_FADE(103, BlockFadeEvent::getHandlerList),
    /** A block catches fire. */
    BLOCK_IGNITE(104, BlockIgniteEvent::getHandlerList),
    /** A block gets a neighbour update. */
    BLOCK_PHYSICS(105, BlockPhysicsEvent::getHandlerList),
    /** A dispenser or dropper dispenses an item. */
    BLOCK_DISPENSE(106, BlockDispenseEvent::getHandlerList),
    /** Bone meal grows a block. */
    BLOCK_FERTILIZE(107, BlockFertilizeEvent::getHandlerList),
    /** A player may place a block here. */
    BLOCK_CAN_BUILD(108, BlockCanBuildEvent::getHandlerList),
    /** A fluid changes its level. */
    FLUID_LEVEL(109, FluidLevelChangeEvent::getHandlerList),
    /** A sponge soaks up water. */
    SPONGE_ABSORB(110, SpongeAbsorbEvent::getHandlerList),
    /** Farmland changes its moisture. */
    MOISTURE_CHANGE(111, MoistureChangeEvent::getHandlerList),
    /** A note block plays. */
    NOTE_PLAY(112, NotePlayEvent::getHandlerList),
    /** A mob picks or drops its target. */
    ENTITY_TARGET(113, EntityTargetEvent::getHandlerList),
    /** An entity changes a block. */
    ENTITY_CHANGE_BLOCK(114, EntityChangeBlockEvent::getHandlerList),
    /** An entity regains health. */
    REGAIN_HEALTH(115, EntityRegainHealthEvent::getHandlerList),
    /** An entity shoots a bow or crossbow. */
    SHOOT_BOW(116, EntityShootBowEvent::getHandlerList),
    /** A projectile is launched, the spawn event list holds its listeners. */
    PROJECTILE_LAUNCH(117, EntitySpawnEvent::getHandlerList),
    /** A projectile hits a block or an entity. */
    PROJECTILE_HIT(118, ProjectileHitEvent::getHandlerList),
    /** A non player entity teleports. */
    ENTITY_TELEPORT(119, EntityTeleportEvent::getHandlerList),
    /** An entity catches fire. */
    COMBUST(120, EntityCombustEvent::getHandlerList),
    /** A potion effect is added, changed or removed. */
    POTION_EFFECT(121, EntityPotionEffectEvent::getHandlerList),
    /** A splash or lingering potion breaks, or a cloud applies its effects. */
    POTION_SPLASH(122, PotionSplashEvent::getHandlerList,
            LingeringPotionSplashEvent::getHandlerList,
            AreaEffectCloudApplyEvent::getHandlerList),
    /** Two animals breed or an animal is tamed. */
    BREED_TAME(123, EntityBreedEvent::getHandlerList,
            EntityTameEvent::getHandlerList),
    /** An item entity spawns, the spawn event list holds its listeners. */
    ITEM_SPAWN(124, EntitySpawnEvent::getHandlerList),
    /** An item entity despawns of age. */
    ITEM_DESPAWN(125, ItemDespawnEvent::getHandlerList),
    /** Two item entities merge. */
    ITEM_MERGE(126, ItemMergeEvent::getHandlerList),
    /** An explosive is about to explode. */
    EXPLOSION_PRIME(127, ExplosionPrimeEvent::getHandlerList),
    /** A mob picks up or drops an item or a piglin barters. */
    MOB_ITEM(128, EntityPickupItemEvent::getHandlerList,
            EntityDropItemEvent::getHandlerList, PiglinBarterEvent::getHandlerList),
    /** An entity air supply changes. */
    AIR_CHANGE(129, EntityAirChangeEvent::getHandlerList),
    /** A villager gets or restocks a trade. */
    VILLAGER_TRADE(130, VillagerAcquireTradeEvent::getHandlerList,
            VillagerReplenishTradeEvent::getHandlerList),
    /** An entity transforms or a slime splits. */
    TRANSFORM(131, EntityTransformEvent::getHandlerList,
            SlimeSplitEvent::getHandlerList),
    /** A vehicle is created, destroyed, damaged, entered, left or collides. */
    VEHICLE(132, VehicleCreateEvent::getHandlerList,
            VehicleDestroyEvent::getHandlerList,
            VehicleEnterEvent::getHandlerList,
            VehicleExitEvent::getHandlerList,
            EntityMountEvent::getHandlerList,
            EntityDismountEvent::getHandlerList,
            VehicleDamageEvent::getHandlerList,
            VehicleCollisionEvent::getHandlerList),
    /** Vehicles moved, sent as batches. */
    VEHICLE_MOVE(133, VehicleMoveEvent::getHandlerList),
    /** A hanging entity is placed or breaks. */
    HANGING(134, HangingPlaceEvent::getHandlerList,
            HangingBreakEvent::getHandlerList),
    /** Weather, thunder or a lightning strike. */
    WEATHER(135, WeatherChangeEvent::getHandlerList,
            ThunderChangeEvent::getHandlerList,
            LightningStrikeEvent::getHandlerList),
    /** A structure grows, a portal forms, the spawn moves or time skips. */
    WORLD_CHANGE(136, StructureGrowEvent::getHandlerList,
            PortalCreateEvent::getHandlerList,
            SpawnChangeEvent::getHandlerList,
            ClockTimeSkipEvent::getHandlerList),
    /** A client pings the server list, on a network thread. */
    SERVER_PING(137, ServerListPingEvent::getHandlerList),
    /** A raid starts, spawns a wave, ends or stops. */
    RAID(138, RaidTriggerEvent::getHandlerList,
            RaidSpawnWaveEvent::getHandlerList,
            RaidFinishEvent::getHandlerList,
            RaidStopEvent::getHandlerList),
    /** Queued records of batched events, Rust sends it without a flag. */
    BATCH(139),
    /** A player sent its client options. */
    CLIENT_OPTIONS(140, PlayerClientOptionsChangeEvent::getHandlerList),
    /** The result of a trading menu was worked out again. */
    TRADE_RESULT(141, TradeResultUpdateEvent::getHandlerList),
    /** A player is about to lose an advancement criterion. */
    ADVANCEMENT_REVOKE(142, PlayerAdvancementCriterionRevokeEvent::getHandlerList,
            PlayerAdvancementRevokeEvent::getHandlerList),
    /** A player earned an advancement criterion. */
    ADVANCEMENT_GRANT(143,
            PlayerAdvancementCriterionGrantEvent::getHandlerList),
    /** A loot table rolled the items of a container. */
    LOOT_GENERATE(144, LootGenerateEvent::getHandlerList),
    /** A sleeping player is about to get up. */
    BED_LEAVE(145, PlayerBedLeaveEvent::getHandlerList),
    /** A player could not fall asleep in a bed. */
    BED_FAIL(146, PlayerBedFailEnterEvent::getHandlerList),
    /** A player glides, swims or takes another pose. */
    POSE(147, EntityToggleGlideEvent::getHandlerList, EntityToggleSwimEvent::getHandlerList,
            EntityPoseChangeEvent::getHandlerList),
    /** A player clicked an entity id the server has no entity for. */
    USE_UNKNOWN_ENTITY(148, PlayerUseUnknownEntityEvent::getHandlerList),
    /** The client of a player shows its world. */
    CLIENT_LOADED(149, PlayerClientLoadedWorldEvent::getHandlerList),
    /** A player puts an item in an item frame, turns it or takes it out. */
    ITEM_FRAME(150, PlayerItemFrameChangeEvent::getHandlerList),
    /** The entities of a chunk loaded or are about to unload. */
    CHUNK_ENTITIES(151, EntitiesLoadEvent::getHandlerList, EntitiesUnloadEvent::getHandlerList),
    /** A player spreads the carried item over menu slots. */
    INVENTORY_DRAG(152, InventoryDragEvent::getHandlerList),
    /** A connection is about to finish its configuration, on a network worker. */
    CONFIGURE(153, AsyncPlayerConnectionConfigureEvent::getHandlerList),
    /** A client answered plugins during configuration or left it, Rust sends it without a flag. */
    CONFIGURE_ANSWER(154);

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
