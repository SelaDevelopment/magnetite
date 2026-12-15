# Events that do not fire yet

Plugins can listen to these events without an error, but Magnetite never sends them. The other events are connected, but not each of them has been checked for every cause yet.

A plugin that loads without errors and still misses a feature often waits for one of these.

## com.destroystokyo.paper.event.block

AnvilDamagedEvent, BeaconEffectEvent, BlockDestroyEvent, TNTPrimeEvent.

## com.destroystokyo.paper.event.brigadier

AsyncPlayerSendSuggestionsEvent, CommandRegisteredEvent.

## com.destroystokyo.paper.event.entity

CreeperIgniteEvent, EnderDragonFireballHitEvent, EnderDragonFlameEvent, EnderDragonShootFireballEvent, EndermanAttackPlayerEvent, EndermanEscapeEvent, EntityJumpEvent, EntityPathfindEvent, EntityTeleportEndGatewayEvent, EntityZapEvent, ExperienceOrbMergeEvent, PhantomPreSpawnEvent, PlayerNaturallySpawnCreaturesEvent, ProjectileCollideEvent, SkeletonHorseTrapEvent, SlimeChangeDirectionEvent, SlimePathfindEvent, SlimeSwimEvent, SlimeTargetLivingEntityEvent, SlimeWanderEvent, ThrownEggHatchEvent, TurtleGoHomeEvent, TurtleLayEggEvent, TurtleStartDiggingEvent, WitchConsumePotionEvent, WitchReadyPotionEvent, WitchThrowPotionEvent.

## com.destroystokyo.paper.event.player

IllegalPacketEvent, PlayerAttackEntityCooldownResetEvent, PlayerConnectionCloseEvent, PlayerElytraBoostEvent, PlayerHandshakeEvent, PlayerLaunchProjectileEvent, PlayerReadyArrowEvent, PlayerRecipeBookClickEvent, PlayerStartSpectatingEntityEvent, PlayerStopSpectatingEntityEvent, PlayerTeleportEndGatewayEvent.

## com.destroystokyo.paper.event.profile

FillProfileEvent, LookupProfileEvent, PreFillProfileEvent, PreLookupProfileEvent, ProfileWhitelistVerifyEvent.

## com.destroystokyo.paper.event.server

GS4QueryEvent, ServerExceptionEvent, WhitelistToggleEvent.

## com.destroystokyo.paper.loottable

LootableInventoryReplenishEvent.

## io.papermc.paper.event.block

BeaconActivatedEvent, BeaconDeactivatedEvent, BellRevealRaiderEvent, BellRingEvent, BlockBreakBlockEvent, BlockBreakProgressUpdateEvent, BlockFailedDispenseEvent, BlockLockCheckEvent, BlockPreDispenseEvent, CompostItemEvent, DragonEggFormEvent, PlayerShearBlockEvent, TargetHitEvent, VaultChangeStateEvent.

## io.papermc.paper.event.connection

PlayerConnectionValidateLoginEvent.

## io.papermc.paper.event.connection.configuration

PlayerCodeOfConductSendEvent, PlayerConnectionInitialConfigureEvent, PlayerConnectionReconfigureEvent.

## io.papermc.paper.event.entity

ElderGuardianAppearanceEvent, EntityAttemptSmashAttackEvent, EntityAttemptSpinAttackEvent, EntityBreakByEntityEvent, EntityBreakEvent, EntityCollideWithEntityEvent, EntityCompostItemEvent, EntityConstructEvent, EntityDamageItemEvent, EntityEffectTickEvent, EntityFertilizeEggEvent, EntityIgniteEvent, EntityInsideBlockEvent, EntityLandEvent, EntityLoadCrossbowEvent, EntityLungeEvent, EntityMoveEvent, EntityPortalReadyEvent, EntityPotentSulfurLaunchEvent, EntityToggleSitEvent, FishHookStateChangeEvent, ItemTransportingEntitySortEvent, ItemTransportingEntityValidateTargetEvent, PufferFishStateChangeEvent, ShulkerDuplicateEvent, SulfurCubeSwallowItemEvent, TameableDeathMessageEvent, WardenAngerChangeEvent, WaterBottleSplashEvent.

## io.papermc.paper.event.inventory

ItemCraftedEvent, PlayerBundleItemSelectEvent, PrepareHopperTransferEvent.

## io.papermc.paper.event.packet

ClientTickEndEvent, PlayerChunkLoadEvent, PlayerChunkUnloadEvent, UncheckedSignChangeEvent.

## io.papermc.paper.event.player

AsyncChatCommandDecorateEvent, AsyncChatDecorateEvent, AsyncPlayerSpawnLocationEvent, CartographyItemEvent, PlayerChangeBeaconEffectEvent, PlayerDeepSleepEvent, PlayerFailMoveEvent, PlayerFlowerPotManipulateEvent, PlayerInsertLecternBookEvent, PlayerInventorySlotChangeEvent, PlayerLecternPageChangeEvent, PlayerLoomPatternSelectEvent, PlayerMapFilledEvent, PlayerNameEntityEvent, PlayerOpenSignEvent, PlayerServerFullCheckEvent, PlayerShieldDisableEvent, PlayerSignCommandPreprocessEvent, PlayerStonecutterRecipeSelectEvent, PlayerSwapWithEquipmentSlotEvent, PlayerToggleEntityAgeLockEvent, PlayerTrackEntityEvent, PlayerUntrackEntityEvent.

## io.papermc.paper.event.server

AsyncServerDataFixerRemoveBlockEntityEvent, WhitelistStateUpdateEvent.

## io.papermc.paper.event.world

StructuresLocateEvent, WorldDifficultyChangeEvent, WorldGameRuleChangeEvent.

## io.papermc.paper.event.world.border

WorldBorderBoundsChangeEvent, WorldBorderBoundsChangeFinishEvent, WorldBorderCenterChangeEvent.

## io.papermc.paper.threadedregions

RegionizedServerInitEvent.

## org.bukkit.event.block

BellResonateEvent, BellRingEvent, BlockCookEvent, BlockDamageAbortEvent, BlockDispenseArmorEvent, BlockDispenseLootEvent, BlockExpEvent, BlockMultiPlaceEvent, BlockReceiveGameEvent, BlockShearEntityEvent, BrewingStartEvent, CampfireStartEvent, CauldronLevelChangeEvent, InventoryBlockStartEvent, SculkBloomEvent, TNTPrimeEvent, VaultDisplayItemEvent.

## org.bukkit.event.command

UnknownCommandEvent.

## org.bukkit.event.entity

ArrowBodyCountChangeEvent, BatToggleSleepEvent, CreeperPowerEvent, EnderDragonChangePhaseEvent, EntityCreatePortalEvent, EntityEnterBlockEvent, EntityEnterLoveModeEvent, EntityExhaustionEvent, EntityInteractEvent, EntityPlaceEvent, EntityPortalEnterEvent, EntityPortalEvent, EntityPortalExitEvent, EntitySpellCastEvent, ExpBottleEvent, FireworkExplodeEvent, HorseJumpEvent, PigZapEvent, PigZombieAngerEvent, SheepRegrowWoolEvent, StriderTemperatureChangeEvent, TrialSpawnerSpawnEvent, VillagerCareerChangeEvent.

## org.bukkit.event.inventory

BrewEvent, BrewingStandFuelEvent, FurnaceExtractEvent, FurnaceStartSmeltEvent, HopperInventorySearchEvent, InventoryCreativeEvent, InventoryEvent, InventoryPickupItemEvent, PrepareInventoryResultEvent, SmithItemEvent, TradeSelectEvent.

## org.bukkit.event.player

AsyncPlayerChatPreviewEvent, PlayerChatTabCompleteEvent, PlayerEggThrowEvent, PlayerHarvestBlockEvent, PlayerHideEntityEvent, PlayerLinksSendEvent, PlayerPickupArrowEvent, PlayerPreLoginEvent, PlayerRecipeBookClickEvent, PlayerRecipeBookSettingsChangeEvent, PlayerShowEntityEvent, PlayerSignOpenEvent, PlayerTakeLecternBookEvent.

## org.bukkit.event.server

MapInitializeEvent.

## org.bukkit.event.vehicle

VehicleBlockCollisionEvent, VehicleUpdateEvent.

## org.bukkit.event.world

AsyncStructureGenerateEvent, AsyncStructureSpawnEvent, GenericGameEvent.

## org.spigotmc.event.player

PlayerSpawnLocationEvent.
