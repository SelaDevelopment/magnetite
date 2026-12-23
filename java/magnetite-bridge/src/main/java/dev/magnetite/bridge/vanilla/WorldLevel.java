package dev.magnetite.bridge.vanilla;

import ca.spottedleaf.moonrise.patches.chunk_system.level.entity.EntityLookup;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.saveddata.PaperLevelOverrides;
import java.lang.reflect.Field;
import java.util.List;
import java.util.function.ToIntFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerEntityGetter;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.server.waypoints.ServerWaypointManager;
import net.minecraft.util.RandomSource;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.damagesource.DamageSources;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.entity.PersistentEntitySectionManager;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.ticks.LevelTicks;
import org.bukkit.HeightMap;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.SoundCategory;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.jspecify.annotations.Nullable;

/** The Minecraft level of a world. Plugins make proxies of the interfaces it names. */
public final class WorldLevel extends ServerLevel implements WorldGenLevel, ServerEntityGetter {

    private static final int NO_SIDE = -1;

    private CraftWorld bukkit;
    private RegistryAccess known;
    private LiveChunks chunks;
    private LiveTiles tiles;
    private LiveEntities entities;
    private LiveTicks<Block> blockTicks;
    private LiveTicks<Fluid> fluidTicks;
    private EntityLookup lookup;
    private GameRules rules;
    private volatile @Nullable Thread quiet;

    // Never runs.
    private WorldLevel() {
        super(null, null, null, null, null, null, null, false);
        throw new IllegalStateException();
    }

    /** Returns the level of a world. */
    public static ServerLevel current(CraftWorld world, @Nullable ServerLevel last) {
        RegistryAccess registries = VanillaRuntime.registries();
        if (last instanceof WorldLevel level && level.known == registries) {
            return level;
        }
        WorldLevel level = Players.allocate(WorldLevel.class);
        level.bukkit = world;
        level.known = registries;
        NamespacedKey key = world.getKey();
        set(Level.class, "dimension", level, ResourceKey.create(Registries.DIMENSION,
                Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey())));
        set(Level.class, "dimensionTypeRegistration", level,
                registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(switch (world.getEnvironment()) {
                    case NETHER -> BuiltinDimensionTypes.NETHER;
                    case THE_END -> BuiltinDimensionTypes.END;
                    default -> BuiltinDimensionTypes.OVERWORLD;
                }));
        set(Level.class, "registryAccess", level, registries);
        set(Level.class, "damageSources", level, new DamageSources(registries));
        set(Level.class, "palettedContainerFactory", level, PalettedContainerFactory.create(registries));
        set(Level.class, "random", level, RandomSource.create());
        set(Level.class, "soundSeedGenerator", level, new XoroshiroRandomSource(world.getSeed()));
        set(ServerLevel.class, "waypointManager", level, new ServerWaypointManager());
        set(ServerLevel.class, "server", level, MinecraftServer.getServer());
        set(ServerLevel.class, "environmentAttributes", level, EnvironmentAttributeSystem.builder()
                .addConstantLayer(level.dimensionType().attributes()).build());
        PaperLevelOverrides data = new PaperLevelOverrides(world);
        set(Level.class, "levelData", level, data);
        TemporaryLevels.describe(level, data, world);
        Captures.prepare(level);
        level.chunks = LiveChunks.of(level);
        level.tiles = new LiveTiles(level);
        level.entities = new LiveEntities(world);
        level.rules = new LiveRules(world);
        level.lookup = new EntityLookup(level, world, level.entities);
        PersistentEntitySectionManager<?> manager = Players.allocate(PersistentEntitySectionManager.class);
        set(PersistentEntitySectionManager.class, "entityGetter", manager, level.entities);
        set(ServerLevel.class, "entityManager", level, manager);
        level.blockTicks = new LiveTicks<>(level, new TickTarget<>(world, false,
                block -> Block.getId(block.defaultBlockState())));
        level.fluidTicks = new LiveTicks<>(level, new TickTarget<>(world, true,
                fluid -> Block.getId(fluid.defaultFluidState().createLegacyBlock())));
        set(ServerLevel.class, "chunkSource", level, level.chunks);
        set(ServerLevel.class, "structureManager", level,
                new StructureManager(level, new WorldOptions(world.getSeed(), true, false), null));
        if (WorldField.added()) {
            set(Level.class, WorldField.NAME, level, world);
        }
        return level;
    }

    /** Sets a field Minecraft keeps private. */
    static void set(Class<?> owner, String name, Object target, Object value) {
        try {
            Field field = owner.getDeclaredField(name);
            field.setAccessible(true);
            field.set(target, value);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot set " + name + " of " + owner.getName(), e);
        }
    }

    /** Reads a field Minecraft keeps private. */
    static Object get(Class<?> owner, String name, Object from) {
        try {
            Field field = owner.getDeclaredField(name);
            field.setAccessible(true);
            return field.get(from);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot read " + name + " of " + owner.getName(), e);
        }
    }

    /** Returns the Bukkit world. */
    public CraftWorld getWorld() {
        return bukkit;
    }

    @Override
    public GameRules getGameRules() {
        return rules;
    }

    @Override
    public FeatureFlagSet enabledFeatures() {
        return FeatureFlags.DEFAULT_FLAGS;
    }

    /** Returns an id from the counter of Rust. */
    @Override
    public int getNextEntityId() {
        return CraftMagicNumbers.INSTANCE.nextEntityId(bukkit);
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        BlockState kept = Captures.state(this, pos);
        if (kept != null) {
            return kept;
        }
        chunks.settle(pos);
        return Blocks.state(bukkit.getBlockData(pos.getX(), pos.getY(), pos.getZ()));
    }

    // Blocks

    private static int[] at(BlockPos pos) {
        return new int[] {pos.getX(), pos.getY(), pos.getZ()};
    }

    private boolean write(BlockPos pos, BlockState state, int flags) {
        BlockState old = isOutsideBuildHeight(pos) ? state : getBlockState(pos);
        if (old == state) {
            return false;
        }
        if (Captures.grows(this)) {
            Captures.keep(this, pos, state, flags);
            return true;
        }
        Captures.before(this, pos, old, flags);
        tiles.gone(pos);
        LevelAccess.set(bukkit, pos.getX(), pos.getY(), pos.getZ(), Block.getId(state), flags);
        return true;
    }

    /** Sets a block that tells no other. */
    void setAlone(BlockPos pos, BlockState state) {
        write(pos, state, Block.UPDATE_CLIENTS | Block.UPDATE_KNOWN_SHAPE | Block.UPDATE_SKIP_ON_PLACE);
    }

    /** Sets a block the way a chunk does. Returns the old state when it changed. */
    @Nullable BlockState setInChunk(BlockPos pos, BlockState state, int flags) {
        BlockState old = getBlockState(pos);
        int alone = flags & ~Block.UPDATE_NEIGHBORS | Block.UPDATE_CLIENTS | Block.UPDATE_KNOWN_SHAPE;
        return write(pos, state, alone) ? old : null;
    }

    @Override
    public boolean setBlock(BlockPos pos, BlockState state, int flags, int limit) {
        return write(pos, state, flags);
    }

    @Override
    public boolean destroyBlock(BlockPos pos, boolean drop, @Nullable Entity by, int limit) {
        if (getBlockState(pos).isAir()) {
            return false;
        }
        if (Captures.grows(this)) {
            return write(pos, getFluidState(pos).createLegacyBlock(), Block.UPDATE_ALL);
        }
        tiles.gone(pos);
        return drop ? bukkit.getBlockAt(pos.getX(), pos.getY(), pos.getZ()).breakNaturally()
                : write(pos, getFluidState(pos).createLegacyBlock(), Block.UPDATE_ALL);
    }

    @Override
    public void updateNeighborsAt(BlockPos pos, Block changed) {
        updateNeighborsAt(pos, changed, null);
    }

    @Override
    public void updateNeighborsAt(BlockPos pos, Block changed, @Nullable Orientation orientation) {
        LevelAccess.tellAround(bukkit, pos.getX(), pos.getY(), pos.getZ(), Block.getId(changed.defaultBlockState()),
                NO_SIDE);
    }

    @Override
    public void updateNeighborsAtExceptFromFacing(BlockPos pos, Block changed, Direction skipped,
            @Nullable Orientation orientation) {
        LevelAccess.tellAround(bukkit, pos.getX(), pos.getY(), pos.getZ(), Block.getId(changed.defaultBlockState()),
                skipped.get3DDataValue());
    }

    @Override
    public void neighborChanged(BlockPos pos, Block changed, @Nullable Orientation orientation) {
        LevelAccess.tell(bukkit, pos.getX(), pos.getY(), pos.getZ(), Block.getId(changed.defaultBlockState()));
    }

    @Override
    public void neighborChanged(BlockState state, BlockPos pos, Block changed, @Nullable Orientation orientation,
            boolean moved) {
        neighborChanged(pos, changed, orientation);
    }

    @Override
    public void neighborShapeChanged(Direction side, BlockPos pos, BlockPos changed, BlockState state, int flags,
            int limit) {
        LevelAccess.fit(bukkit, at(pos), side.get3DDataValue(), at(changed), Block.getId(state), flags, limit);
    }

    // Ticks of one kind in the lists of Rust.
    private record TickTarget<T>(World world, boolean fluid, ToIntFunction<T> state) implements LiveTicks.Target<T> {

        @Override
        public void schedule(BlockPos pos, T type, int delay, int priority) {
            LevelAccess.schedule(world, at(pos), state.applyAsInt(type), fluid, delay, priority);
        }

        @Override
        public boolean waits(BlockPos pos, T type) {
            return LevelAccess.scheduled(world, at(pos), state.applyAsInt(type), fluid);
        }
    }

    @Override
    public LevelTicks<Block> getBlockTicks() {
        return blockTicks;
    }

    @Override
    public LevelTicks<Fluid> getFluidTicks() {
        return fluidTicks;
    }

    @Override
    public void blockEvent(BlockPos pos, Block block, int kind, int value) {
        if (!Captures.grows(this)) {
            LevelAccess.blockEvent(bukkit, at(pos), Block.getId(block.defaultBlockState()), kind, value);
        }
    }

    @Override
    public void sendBlockUpdated(BlockPos pos, BlockState old, BlockState now, int flags) {
        if (!Captures.grows(this)) {
            tiles.flush(pos);
            LevelAccess.resend(bukkit, pos.getX(), pos.getY(), pos.getZ());
        }
    }

    @Override
    public void updatePOIOnBlockStateChange(BlockPos pos, BlockState old, BlockState now) {
        // Rust knows the points of interest.
    }

    // Block entities

    @Override
    public @Nullable BlockEntity getBlockEntity(BlockPos pos) {
        if (Captures.state(this, pos) != null) {
            return Captures.entity(this, pos);
        }
        // Other threads ask the chunk.
        return ServerThread.isCurrent() ? blockEntity(pos) : null;
    }

    /** Returns the block entity of a block to any thread. */
    @Nullable BlockEntity blockEntity(BlockPos pos) {
        chunks.settle(pos);
        return isOutsideBuildHeight(pos) ? null : tiles.get(pos);
    }

    @Override
    public void setBlockEntity(BlockEntity made) {
        tiles.put(made);
    }

    @Override
    public void removeBlockEntity(BlockPos pos) {
        tiles.gone(pos);
    }

    /** Gives a block a new block entity. */
    void clearBlockEntity(BlockPos pos) {
        chunks.settle(pos);
        tiles.clear(pos);
    }

    /** Lets the block entities plugins hold in a section go. */
    void releaseTiles(int chunkX, int chunkZ, int minY) {
        tiles.gone(chunkX, chunkZ, minY);
    }

    @Override
    public void blockEntityChanged(BlockPos pos) {
        tiles.flush(pos);
    }

    @Override
    public void onBlockEntityAdded(BlockEntity made) {
        // Rust runs the block entities.
    }

    // Chunks

    @Override
    public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
        return chunks.getChunk(x, z, status, load);
    }

    @Override
    public boolean isLoaded(BlockPos pos) {
        return chunks.hasChunk(pos.getX() >> 4, pos.getZ() >> 4);
    }

    @Override
    public int getHeight(Heightmap.Types type, int x, int z) {
        return bukkit.getHighestBlockYAt(x, z, HeightMap.valueOf(type.name())) + 1;
    }

    @Override
    public Holder<Biome> getBiome(BlockPos pos) {
        NamespacedKey key = bukkit.getBiome(pos.getX(), pos.getY(), pos.getZ()).getKey();
        return known.lookupOrThrow(Registries.BIOME).getOrThrow(ResourceKey.create(Registries.BIOME,
                Identifier.fromNamespaceAndPath(key.getNamespace(), key.getKey())));
    }

    /** Sets the biome of a block. */
    void setBiome(BlockPos pos, Holder<Biome> biome) {
        bukkit.setBiome(pos.getX(), pos.getY(), pos.getZ(),
                io.papermc.paper.registry.RegistryAccess.registryAccess().getRegistry(RegistryKey.BIOME)
                        .getOrThrow(SectionCells.key(biome)));
    }

    @Override
    public Holder<Biome> getUncachedBiome(int x, int y, int z) {
        return getBiome(new BlockPos(x, y, z));
    }

    @Override
    public int getBrightness(LightLayer layer, BlockPos pos) {
        org.bukkit.block.Block block = bukkit.getBlockAt(pos.getX(), pos.getY(), pos.getZ());
        return layer == LightLayer.SKY ? block.getLightFromSky() : block.getLightFromBlocks();
    }

    @Override
    public int getRawBrightness(BlockPos pos, int darkening) {
        return Math.max(getBrightness(LightLayer.BLOCK, pos), getBrightness(LightLayer.SKY, pos) - darkening);
    }

    // Entities

    @Override
    protected LevelEntityGetter<Entity> getEntities() {
        return entities;
    }

    /** Runs a task without the sounds it makes. */
    void quietly(Runnable task) {
        quiet = Thread.currentThread();
        try {
            task.run();
        } finally {
            quiet = null;
        }
    }

    /** Returns the entities by chunk. */
    EntityLookup entityLookup() {
        return lookup;
    }

    @Override
    public @Nullable Entity getEntity(int id) {
        return entities.get(id);
    }

    @Override
    public Iterable<Entity> getAllEntities() {
        return entities.getAll();
    }

    @Override
    public boolean addFreshEntity(Entity entity) {
        return LiveEntity.add(this, entity, SpawnReason.DEFAULT);
    }

    @Override
    public boolean addWithUUID(Entity entity) {
        return LiveEntity.add(this, entity, SpawnReason.DEFAULT);
    }

    @Override
    public void addFreshEntityWithPassengers(Entity entity) {
        LiveEntity.addAll(this, entity, SpawnReason.DEFAULT);
    }

    @Override
    public boolean tryAddFreshEntityWithPassengers(Entity entity) {
        return LiveEntity.add(this, entity, SpawnReason.DEFAULT);
    }

    // World

    @Override
    public Difficulty getDifficulty() {
        return Difficulty.valueOf(bukkit.getDifficulty().name());
    }

    @Override
    public DifficultyInstance getCurrentDifficultyAt(BlockPos pos) {
        return new DifficultyInstance(getDifficulty(), bukkit.getFullTime(), 0, 0);
    }

    @Override
    public boolean isRaining() {
        return bukkit.hasStorm();
    }

    @Override
    public boolean isThundering() {
        return bukkit.isThundering();
    }

    @Override
    public WorldBorder getWorldBorder() {
        org.bukkit.WorldBorder shown = bukkit.getWorldBorder();
        WorldBorder border = new WorldBorder();
        border.setCenter(shown.getCenter().getX(), shown.getCenter().getZ());
        border.setSize(shown.getSize());
        return border;
    }

    @Override
    public void gameEvent(Holder<GameEvent> event, Vec3 at, GameEvent.Context context) {
        if (!Captures.grows(this)) {
            Entity source = context.sourceEntity();
            event.unwrapKey().ifPresent(key -> LevelAccess.gameEvent(bukkit, key.identifier().toString(), at.x, at.y,
                    at.z, source == null ? -1 : source.getId()));
        }
    }

    @Override
    public void levelEvent(@Nullable Entity but, int event, BlockPos pos, int data) {
        if (!Captures.grows(this)) {
            LevelAccess.levelEvent(bukkit, event, at(pos), data);
        }
    }

    @Override
    public void playSeededSound(@Nullable Entity but, double x, double y, double z, Holder<SoundEvent> sound,
            SoundSource source, float volume, float pitch, long seed) {
        if (quiet == Thread.currentThread()) {
            return;
        }
        bukkit.playSound(new Location(bukkit, x, y, z), sound.value().location().toString(),
                SoundCategory.valueOf(source.name()), volume, pitch);
    }

    @Override
    public void playSeededSound(@Nullable Entity but, Entity at, Holder<SoundEvent> sound, SoundSource source,
            float volume, float pitch, long seed) {
        playSeededSound(but, at.getX(), at.getY(), at.getZ(), sound, source, volume, pitch, seed);
    }

    @Override
    public StructureTemplateManager getStructureTemplateManager() {
        return MinecraftServer.getServer().getStructureManager();
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return getBlockState(pos).getFluidState();
    }

    @Override
    public List<ServerPlayer> players() {
        return bukkit.getPlayers().stream().map(p -> ((CraftPlayer) p).getHandle()).toList();
    }

    /** Returns the map data plugins share with the server. */
    @Override
    public @Nullable MapItemSavedData getMapData(MapId id) {
        return SharedMaps.get(id.id());
    }

    @Override
    public void setMapData(MapId id, MapItemSavedData data) {
        SharedMaps.put(id.id(), data);
    }

    @Override
    public long getGameTime() {
        return bukkit.getGameTime();
    }

    @Override
    public int getSeaLevel() {
        return bukkit.getSeaLevel();
    }

    @Override
    public long getSeed() {
        return bukkit.getSeed();
    }

    @Override
    public String toString() {
        return "ServerLevel[" + bukkit.getName() + "]";
    }
}
