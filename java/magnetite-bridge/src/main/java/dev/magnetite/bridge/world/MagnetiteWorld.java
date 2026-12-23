package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.HeldSpawn;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.SpawnTypes;
import dev.magnetite.bridge.entity.Unspawned;
import dev.magnetite.bridge.generator.GeneratorHost;
import dev.magnetite.bridge.generator.PopulatorList;
import dev.magnetite.bridge.generator.VanillaBiomes;
import dev.magnetite.bridge.generator.WorldGeneration;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.server.ServerConfig;
import dev.magnetite.bridge.server.SyncLoadFinder;
import io.papermc.paper.block.fluid.FluidData;
import io.papermc.paper.entity.poi.PoiSearchResult;
import io.papermc.paper.entity.poi.PoiType;
import io.papermc.paper.event.world.StructuresLocateEvent;
import io.papermc.paper.event.world.WorldDifficultyChangeEvent;
import io.papermc.paper.event.world.WorldGameRuleChangeEvent;
import io.papermc.paper.math.Position;
import io.papermc.paper.raytracing.BlockCollisionMode;
import io.papermc.paper.raytracing.PositionedRayTraceConfigurationBuilder;
import io.papermc.paper.raytracing.RayTraceTarget;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.MoonPhase;
import io.papermc.paper.world.WorldClock;
import io.papermc.paper.world.WorldClocks;
import io.papermc.paper.world.chunk.ChunkGenerationState;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.Executor;
import java.util.concurrent.ThreadLocalRandom;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;
import java.util.function.LongSupplier;
import java.util.function.Predicate;
import java.util.function.Supplier;
import java.util.logging.Level;
import net.minecraft.server.level.ServerLevel;
import org.bukkit.BlockChangeDelegate;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.ChunkSnapshot;
import org.bukkit.Difficulty;
import org.bukkit.Effect;
import org.bukkit.FeatureFlag;
import org.bukkit.FluidCollisionMode;
import org.bukkit.GameEvent;
import org.bukkit.GameRule;
import org.bukkit.GameRules;
import org.bukkit.HeightMap;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Particle;
import org.bukkit.Raid;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.SoundCategory;
import org.bukkit.StructureType;
import org.bukkit.Tag;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.WorldBorder;
import org.bukkit.WorldType;
import org.bukkit.block.Biome;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Waterlogged;
import org.bukkit.boss.DragonBattle;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.ComplexEntityPart;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.Item;
import org.bukkit.entity.LightningStrike;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.entity.SpectralArrow;
import org.bukkit.entity.Trident;
import org.bukkit.event.entity.CreatureSpawnEvent;
import org.bukkit.event.world.ClockTimeSkipEvent;
import org.bukkit.event.world.TimeSkipEvent;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.BlockPopulator;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.generator.structure.GeneratedStructure;
import org.bukkit.generator.structure.Structure;
import org.bukkit.inventory.ItemStack;
import org.bukkit.material.MaterialData;
import org.bukkit.metadata.MetadataStoreBase;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.bukkit.util.BiomeSearchResult;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.RayTraceResult;
import org.bukkit.util.StructureSearchResult;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The single overworld. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteWorld extends CraftWorld {

    /** Name of the only world. */
    public static final String NAME = "world";

    private static final int LOAD_GENERATE = 1;
    private static final int LOAD_KEEP = 2;
    private static final int WORLD_DATA = 30;
    private static final int DATA_ID = 0;
    private static final int DATA_VALUES = 1;
    private static final int DATA_SET = 2;

    private final int id;
    private final String name;
    private final Environment environment;
    private volatile UUID uid;
    private final NamespacedKey key;
    private final Supplier<? extends Iterable<? extends Player>> players;
    private final ServerConfig config;
    private final LongSupplier ticks;
    private final Map<String, Object> gameRules = new ConcurrentHashMap<>();
    private final MagnetitePersistentDataContainer pdc = new CraftPersistentDataContainer();
    private final AtomicBoolean valuesChanged = new AtomicBoolean();
    private volatile boolean valuesRead;
    private final WorldMetadata metadata = new WorldMetadata();
    private volatile Difficulty difficulty;
    private volatile boolean storm;
    private volatile boolean thundering;
    private volatile Location spawn;
    private final MagnetiteWorldBorder border = new MagnetiteWorldBorder(this);
    private final List<BlockPopulator> populators =
            new PopulatorList();
    private final Executor serverThread;
    private final ChunkLoads loads = new ChunkLoads(this);
    private volatile @Nullable Chunks chunks;
    private volatile @Nullable WorldRecord record;
    private volatile @Nullable Boolean hardcore;

    /** Loaded chunk keys of one tick. */
    private record Chunks(long tick, long[] keys) {
    }

    /** Metadata on worlds. */
    private static final class WorldMetadata extends MetadataStoreBase<MagnetiteWorld> {
        @Override
        protected String disambiguate(MagnetiteWorld world, String metadataKey) {
            return world.getUID() + ":" + metadataKey;
        }
    }

    /** Creates the world. */
    public MagnetiteWorld(Supplier<? extends Iterable<? extends Player>> players, ServerConfig config, LongSupplier ticks,
            Executor serverThread) {
        this(0, NAME, NamespacedKey.minecraft("overworld"), Environment.NORMAL, players, config, ticks, serverThread);
    }

    /** Creates one of the worlds. */
    public MagnetiteWorld(int id, String name, NamespacedKey key, Environment environment,
            Supplier<? extends Iterable<? extends Player>> players, ServerConfig config, LongSupplier ticks,
            Executor serverThread) {
        this.id = id;
        this.name = name;
        this.key = key;
        this.environment = environment;
        this.uid = nameId(name);
        this.players = players;
        this.config = config;
        this.ticks = ticks;
        this.serverThread = serverThread;
        this.difficulty = switch (config.string("difficulty", "easy").toLowerCase(Locale.ROOT)) {
            case "peaceful", "0" -> Difficulty.PEACEFUL;
            case "normal", "2" -> Difficulty.NORMAL;
            case "hard", "3" -> Difficulty.HARD;
            default -> Difficulty.EASY;
        };
        this.spawn = new Location(this, 0, 64, 0);
    }

    @Override
    public String getName() {
        return name;
    }

    /** The loaded world with this Rust world index. */
    public static @Nullable MagnetiteWorld byRustId(int id) {
        if (Bukkit.getServer() instanceof MagnetiteServer server) {
            return server.shownWorld(id);
        }
        for (var world : Bukkit.getWorlds()) {
            if (world instanceof MagnetiteWorld w && w.rustId() == id) {
                return w;
            }
        }
        return null;
    }

    /** Returns the Rust world id. */
    public int rustId() {
        return id;
    }

    /** Takes the shape and settings Rust reports for this world. */
    public void apply(WorldRecord r) {
        record = r;
        uid = r.uid();
    }

    /** The id of a world that never saved one. */
    public static UUID nameId(String name) {
        return UUID.nameUUIDFromBytes(("magnetite:" + name).getBytes(StandardCharsets.UTF_8));
    }

    /** The id a world has or will have. */
    public static UUID savedId(NamespacedKey key, String name) {
        if (!HostCall.available()) {
            return nameId(name);
        }
        byte[] ask = new Wire.Writer().i32(WORLD_DATA).i32(DATA_ID).text(key.toString()).text(name).toBytes();
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, ask);
        if (!r.ok()) {
            return nameId(name);
        }
        Wire.Reader in = new Wire.Reader(r.data());
        return new UUID(in.i64(), in.i64());
    }

    private boolean flag(int flag, boolean fallback) {
        WorldRecord r = record;
        return r != null ? r.has(flag) : fallback;
    }

    @Override
    public UUID getUID() {
        return uid;
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public Environment getEnvironment() {
        return environment;
    }

    // Plugins look this method up on the class of the world.
    @Override
    public ServerLevel getHandle() {
        return super.getHandle();
    }

    // Blocks

    /** Reads block states. */
    int[] blockStates(int[] positions) {
        int[] out = new int[positions.length / 3];
        int code = readStates(positions, out);
        if (code == 0) {
            return out;
        }
        if (code == Abi.NOT_NOW && !ServerThread.isCurrent()) {
            CompletableFuture<int[]> hop = new CompletableFuture<>();
            serverThread.execute(() -> {
                try {
                    int[] states = new int[out.length];
                    hop.complete(readStates(positions, states) == 0 ? states : null);
                } catch (RuntimeException e) {
                    hop.completeExceptionally(e);
                }
            });
            try {
                int[] states = hop.get(1, TimeUnit.SECONDS);
                if (states != null) {
                    return states;
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            } catch (ExecutionException | TimeoutException e) {
                // Falls back to air below.
            }
        }
        Arrays.fill(out, -1);
        return out;
    }

    // Unloaded chunks of a read load outside the leaf call.
    private int readStates(int[] positions, int[] out) {
        int code = Native.blockStates(id, positions, out);
        if (code == Abi.NOT_NOW && ServerThread.isCurrent() && loadFor(positions)) {
            code = Native.blockStates(id, positions, out);
        }
        return code;
    }

    // Loads the chunks of a read like a Paper sync load.
    private boolean loadFor(int[] positions) {
        if (GeneratorHost.loadChunks(id, positions)) {
            return true;
        }
        Set<Long> chunks = new LinkedHashSet<>();
        for (int i = 0; i + 2 < positions.length; i += 3) {
            chunks.add(((long) (positions[i] >> 4) << 32) | ((positions[i + 2] >> 4) & 0xffffffffL));
        }
        boolean any = false;
        for (long key : chunks) {
            any |= load((int) (key >> 32), (int) key, LOAD_GENERATE);
        }
        return any;
    }

    /** Makes a host call on this world. */
    HostCall.Result call(int op, byte[] input, int[] positions) {
        HostCall.Result r = callHere(op, input, positions);
        if (r.code() != Abi.NOT_NOW || ServerThread.isCurrent()) {
            return r;
        }
        CompletableFuture<HostCall.Result> hop = new CompletableFuture<>();
        serverThread.execute(() -> {
            try {
                hop.complete(callHere(op, input, positions));
            } catch (RuntimeException e) {
                hop.completeExceptionally(e);
            }
        });
        try {
            return hop.get(1, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } catch (ExecutionException | TimeoutException e) {
            // Keeps the first answer below.
        }
        return r;
    }

    private HostCall.Result callHere(int op, byte[] input, int[] positions) {
        HostCall.Result r = HostCall.call(op, id, input);
        if (r.code() == Abi.NOT_NOW && ServerThread.isCurrent()
                && GeneratorHost.loadChunks(id, positions)) {
            r = HostCall.call(op, id, input);
        }
        return r;
    }

    /** Reads the material of one block. */
    Material blockType(int x, int y, int z) {
        return GameData.get().blockMaterial(blockStates(new int[] {x, y, z})[0]);
    }

    /** Places the default state of a block. */
    void setBlockType(int x, int y, int z, Material type, boolean physics) {
        GameData data = GameData.get();
        int state = data.defaultState(type);
        if (state < 0) {
            if (!data.hasBlocks()) {
                throw Unimplemented.of("Block.setType");
            }
            throw new IllegalArgumentException(type + " is not a block");
        }
        Native.setBlocks(id, new int[] {x, y, z, state}, physics ? 1 : 0);
    }

    /** Places an exact block state. */
    void setBlockState(int x, int y, int z, int state, boolean physics) {
        if (state < 0) {
            throw new IllegalArgumentException("Unknown block data");
        }
        Native.setBlocks(id, new int[] {x, y, z, state}, physics ? 1 : 0);
    }

    // Entities.

    private List<Entity> everyone() {
        List<Entity> out = new ArrayList<>(getPlayers());
        out.addAll(MagnetiteMob.list(id));
        return out;
    }

    @Override
    public List<Player> getPlayers() {
        List<Player> out = new ArrayList<>();
        Worlds.learnPlayers();
        for (Player p : players.get()) {
            if (p.getWorld() == this) {
                out.add(p);
            }
        }
        return out;
    }

    @Override
    public List<Entity> getEntities() {
        return everyone();
    }

    @Override
    public List<LivingEntity> getLivingEntities() {
        List<LivingEntity> out = new ArrayList<>();
        for (Entity e : everyone()) {
            if (e instanceof LivingEntity living) {
                out.add(living);
            }
        }
        return out;
    }

    @Override
    @SafeVarargs
    public final <T extends Entity> Collection<T> getEntitiesByClass(Class<T>... classes) {
        List<T> out = new ArrayList<>();
        for (Entity entity : everyone()) {
            for (Class<T> type : classes) {
                if (type.isInstance(entity)) {
                    out.add(type.cast(entity));
                    break;
                }
            }
        }
        return out;
    }

    @Override
    public <T extends Entity> Collection<T> getEntitiesByClass(Class<T> cls) {
        List<T> out = new ArrayList<>();
        for (Entity entity : everyone()) {
            if (cls.isInstance(entity)) {
                out.add(cls.cast(entity));
            }
        }
        return out;
    }

    @Override
    public Collection<Entity> getNearbyEntities(Location location, double x, double y, double z,
            @Nullable Predicate<? super Entity> filter) {
        Preconditions.checkArgument(location != null, "Location cannot be null");
        Preconditions.checkArgument(equals(location.getWorld()), "Location cannot be in a different world");
        BoundingBox box = BoundingBox.of(location, x, y, z);
        return getNearbyEntities(box, filter);
    }

    @Override
    public Collection<Entity> getNearbyEntities(BoundingBox box, @Nullable Predicate<? super Entity> filter) {
        Preconditions.checkArgument(box != null, "BoundingBox cannot be null");
        List<Entity> out = new ArrayList<>();
        MagnetiteMob.Near near = MagnetiteMob.near(id, box);
        if (near == null) {
            return out;
        }
        for (Player player : players.get()) {
            Boolean sure = near.players().get(player.getEntityId());
            if (sure != null && (sure || box.overlaps(player.getBoundingBox()))) {
                out.add(player);
            }
        }
        out.addAll(near.inside());
        for (EnderDragon dragon : near.dragons()) {
            for (ComplexEntityPart part : dragon.getParts()) {
                if (box.overlaps(part.getBoundingBox())) {
                    out.add(part);
                }
            }
        }
        if (filter != null) {
            out.removeIf(entity -> !filter.test(entity));
        }
        return out;
    }

    @Override
    public Entity spawnEntity(Location location, EntityType type) {
        return spawnEntity(location, type, CreatureSpawnEvent.SpawnReason.CUSTOM);
    }

    @Override
    public Entity spawnEntity(Location location, EntityType type,
            CreatureSpawnEvent.SpawnReason reason) {
        return spawnEntity(location, type, reason, true);
    }

    private Entity spawnEntity(Location location, EntityType type, CreatureSpawnEvent.SpawnReason reason,
            boolean randomizeData) {
        Location at = location.clone();
        at.setWorld(this);
        Entity e = MagnetiteMob.spawn(at, type, reason, randomizeData);
        if (e == null) {
            throw new IllegalArgumentException("Cannot spawn " + type);
        }
        return e;
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> cls) {
        return spawnAs(location, cls, CreatureSpawnEvent.SpawnReason.CUSTOM, true, null);
    }

    private <T extends Entity> T spawnAs(Location location, Class<T> cls,
            CreatureSpawnEvent.SpawnReason reason, boolean randomizeData, @Nullable Consumer<? super T> function) {
        Supplier<T> make = () -> cls.cast(spawnEntity(location, SpawnTypes.of(cls), reason, randomizeData));
        return function == null ? make.get() : HeldSpawn.spawn(make, function);
    }

    @Override
    public int getPlayerCount() {
        return getPlayers().size();
    }

    @Override
    public int getEntityCount() {
        return everyone().size();
    }

    /** Block metadata of one world. */
    static final class BlockMetadata extends MetadataStoreBase<Block> {
        @Override
        protected String disambiguate(Block block, String metadataKey) {
            return block.getX() + ":" + block.getY() + ":" + block.getZ() + ":" + metadataKey;
        }
    }

    private final BlockMetadata blockMetadata = new BlockMetadata();

    BlockMetadata blockMetadata() {
        return blockMetadata;
    }

    // Blocks by coordinates, ray traces and heights.

    @Override
    public Material getType(int x, int y, int z) {
        return blockType(x, y, z);
    }

    @Override
    public BlockData getBlockData(int x, int y, int z) {
        return getBlockAt(x, y, z).getBlockData();
    }

    @Override
    public BlockState getBlockState(int x, int y, int z) {
        return getBlockAt(x, y, z).getState();
    }

    @Override
    public void setBlockData(int x, int y, int z, BlockData blockData) {
        setBlockState(x, y, z, StateBlockData.stateOf(blockData), true);
    }

    @Override
    public int getHighestBlockYAt(int x, int z) {
        return getHighestBlockYAt(x, z, HeightMap.MOTION_BLOCKING);
    }

    @Override
    public int getHighestBlockYAt(Location location) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ());
    }

    @Override
    public int getHighestBlockYAt(Location location, HeightMap heightMap) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ(), heightMap);
    }

    // Reads the vanilla heightmap of the chunk.
    @Override
    public int getHighestBlockYAt(int x, int z, HeightMap heightMap) {
        int min = getMinHeight();
        int[][] maps = WorldData.heightmaps(this, x >> 4, z >> 4);
        if (maps != null) {
            int map = switch (heightMap) {
                case WORLD_SURFACE, WORLD_SURFACE_WG -> 0;
                case OCEAN_FLOOR, OCEAN_FLOOR_WG -> 1;
                case MOTION_BLOCKING -> 2;
                case MOTION_BLOCKING_NO_LEAVES -> 3;
            };
            return min + maps[map][(x & 15) | ((z & 15) << 4)] - 1;
        }
        int max = getMaxHeight();
        int[] positions = new int[(max - min) * 3];
        for (int y = max - 1, i = 0; y >= min; y--, i += 3) {
            positions[i] = x;
            positions[i + 1] = y;
            positions[i + 2] = z;
        }
        int[] states = blockStates(positions);
        for (int i = 0; i < states.length; i++) {
            BlockData data = states[i] < 0 ? null : StateBlockData.ofState(states[i]);
            if (data != null && counts(data, heightMap)) {
                return max - 1 - i;
            }
        }
        return min - 1;
    }

    // Biomes.

    @Override
    public Biome getBiome(int x, int y, int z) {
        return WorldData.biomeAt(this, x, y, z);
    }

    @Override
    public void setBiome(int x, int y, int z, Biome biome) {
        WorldData.setBiomes(this, new int[] {x, y, z, WorldData.settable(biome)});
    }

    // Sets every block of the column.
    @Override
    public void setBiome(int x, int z, Biome biome) {
        int id = WorldData.settable(biome);
        int min = getMinHeight();
        int height = getMaxHeight() - min;
        int[] records = new int[height * 4];
        for (int i = 0; i < height; i++) {
            records[i * 4] = x;
            records[i * 4 + 1] = min + i;
            records[i * 4 + 2] = z;
            records[i * 4 + 3] = id;
        }
        WorldData.setBiomes(this, records);
    }

    private static boolean counts(BlockData data, HeightMap map) {
        Material type = data.getMaterial();
        if (type.isAir()) {
            return false;
        }
        boolean fluid = type == Material.WATER || type == Material.LAVA
                || data instanceof Waterlogged w && w.isWaterlogged();
        return switch (map) {
            case WORLD_SURFACE, WORLD_SURFACE_WG -> true;
            case OCEAN_FLOOR, OCEAN_FLOOR_WG -> type.isSolid();
            case MOTION_BLOCKING -> type.isSolid() || fluid;
            case MOTION_BLOCKING_NO_LEAVES -> (type.isSolid() || fluid) && !Tag.LEAVES.isTagged(type);
        };
    }

    @Override
    public @Nullable RayTraceResult rayTraceBlocks(Position start,
            Vector direction, double maxDistance, FluidCollisionMode fluidCollisionMode,
            boolean ignorePassableBlocks, @Nullable Predicate<? super Block> canCollide) {
        return RayTracer.blocks(this, vector(start), direction, maxDistance, fluidCollisionMode,
                ignorePassableBlocks, canCollide);
    }

    private static Vector vector(Position p) {
        return new Vector(p.x(), p.y(), p.z());
    }

    @Override
    public @Nullable RayTraceResult rayTraceEntities(Position start,
            Vector direction, double maxDistance, double raySize,
            @Nullable Predicate<? super Entity> filter) {
        return RayTracer.entities(everyone(), vector(start), direction, maxDistance, raySize, filter);
    }

    @Override
    public @Nullable RayTraceResult rayTrace(Position start,
            Vector direction, double maxDistance, FluidCollisionMode fluidCollisionMode,
            boolean ignorePassableBlocks, double raySize, @Nullable Predicate<? super Entity> filter,
            @Nullable Predicate<? super Block> canCollide) {
        RayTraceResult block = rayTraceBlocks(start, direction, maxDistance, fluidCollisionMode,
                ignorePassableBlocks, canCollide);
        double reach = block == null ? maxDistance : block.getHitPosition().distance(vector(start));
        RayTraceResult entity = rayTraceEntities(start, direction, reach, raySize, filter);
        return RayTracer.nearest(vector(start), block, entity);
    }

    @Override
    public boolean lineOfSightExists(Location from, Location to) {
        Vector dir = to.toVector().subtract(from.toVector());
        double length = dir.length();
        return length == 0 || rayTraceBlocks((Position) from, dir, length,
                FluidCollisionMode.NEVER, true, null) == null;
    }

    @Override
    public boolean hasCollisionsIn(BoundingBox box) {
        for (int x = (int) Math.floor(box.getMinX()); x < Math.ceil(box.getMaxX()); x++) {
            for (int y = (int) Math.floor(box.getMinY()); y < Math.ceil(box.getMaxY()); y++) {
                for (int z = (int) Math.floor(box.getMinZ()); z < Math.ceil(box.getMaxZ()); z++) {
                    BlockData data = getBlockData(x, y, z);
                    for (BoundingBox shape : data.getCollisionShape(new Location(this, x, y, z))
                            .getBoundingBoxes()) {
                        if (shape.clone().shift(x, y, z).overlaps(box)) {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }

    // Entities by id and kind.

    @Override
    public @Nullable Entity getEntity(UUID uuid) {
        Entity found = Bukkit.getEntity(uuid);
        return found != null && found.getWorld() == this ? found : null;
    }

    @Override
    public Collection<Entity> getEntitiesByClasses(Class<?>... classes) {
        List<Entity> out = new ArrayList<>();
        for (Entity e : everyone()) {
            for (Class<?> c : classes) {
                if (c.isInstance(e)) {
                    out.add(e);
                    break;
                }
            }
        }
        return out;
    }

    @Override
    public Entity spawnEntity(Location loc, EntityType type, boolean randomizeData) {
        return spawnEntity(loc, type, CreatureSpawnEvent.SpawnReason.CUSTOM, randomizeData);
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> clazz, boolean randomizeData,
            @Nullable Consumer<? super T> function) {
        return spawnAs(location, clazz, CreatureSpawnEvent.SpawnReason.CUSTOM, randomizeData, function);
    }

    @Override
    public Item dropItem(Location location, ItemStack item,
            @Nullable Consumer<? super Item> function) {
        if (location == null || item == null) {
            throw new IllegalArgumentException("Location and ItemStack cannot be null");
        }
        // A tossed item that waits ten ticks.
        ThreadLocalRandom r = ThreadLocalRandom.current();
        Map<String, Object> stone = Nbt.compound();
        stone.put("id", "minecraft:stone");
        stone.put("count", 1);
        Map<String, Object> tag = Nbt.compound();
        tag.put("Item", stone);
        tag.put("PickupDelay", (short) 10);
        tag.put("Motion", List.of(r.nextDouble() * 0.2 - 0.1, 0.2, r.nextDouble() * 0.2 - 0.1));
        Location at = location.clone();
        at.setWorld(this);
        return HeldSpawn.spawn(() -> {
            if (!(MagnetiteMob.spawn(at, "minecraft:item",
                    Nbt.encode(tag)) instanceof Item dropped)) {
                throw new IllegalArgumentException("Cannot drop " + item);
            }
            return dropped;
        }, dropped -> {
            dropped.setItemStack(item);
            if (function != null) {
                function.accept(dropped);
            }
        });
    }

    // Natural drops land at a random spot within a quarter block of the center.
    @Override
    public Item dropItemNaturally(Location location, ItemStack item,
            @Nullable Consumer<? super Item> function) {
        ThreadLocalRandom r = ThreadLocalRandom.current();
        Location at = location.clone().add(r.nextDouble(0.25, 0.75), r.nextDouble(0.25, 0.75), r.nextDouble(0.25, 0.75));
        return dropItem(at, item, function);
    }

    @Override
    public Collection<Player> getPlayersSeeingChunk(Chunk chunk) {
        return getPlayersSeeingChunk(chunk.getX(), chunk.getZ());
    }

    @Override
    public Collection<Player> getPlayersSeeingChunk(int x, int z) {
        long key = Chunk.getChunkKey(x, z);
        List<Player> out = new ArrayList<>();
        for (Player p : getPlayers()) {
            if (p.isChunkSent(key)) {
                out.add(p);
            }
        }
        return out;
    }

    // Sounds and particles go out through Rust to the players in range.

    @Override
    public void playSound(Location location, Sound sound, SoundCategory category, float volume,
            float pitch) {
        playSound(location, Effects.name(sound), category, volume, pitch,
                ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Location location, String sound, SoundCategory category, float volume, float pitch) {
        playSound(location, sound, category, volume, pitch, ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Location location, Sound sound, SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(location, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Location location, String sound, SoundCategory category, float volume, float pitch,
            long seed) {
        Effects.sound(id, Effects.WORLD, sound, Effects.source(category), location.getX(), location.getY(),
                location.getZ(), volume, pitch, seed);
    }

    @Override
    public void playSound(Entity entity, Sound sound, SoundCategory category, float volume,
            float pitch) {
        playSound(entity, Effects.name(sound), category, volume, pitch,
                ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Entity entity, String sound, SoundCategory category, float volume, float pitch) {
        playSound(entity, sound, category, volume, pitch, ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Entity entity, Sound sound, SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(entity, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Entity entity, String sound, SoundCategory category, float volume, float pitch,
            long seed) {
        Location at = entity.getLocation();
        Effects.soundAt(id, Effects.WORLD, sound, Effects.source(category), entity.getEntityId(), at.getX(), at.getY(),
                at.getZ(), volume, pitch, seed);
    }

    @Override
    public void playSound(net.kyori.adventure.sound.Sound sound) {
        Location at = getSpawnLocation();
        playSound(sound, at.getX(), at.getY(), at.getZ());
    }

    @Override
    public void playSound(net.kyori.adventure.sound.Sound sound, double x, double y, double z) {
        Effects.sound(id, Effects.WORLD, sound.name().asString(), sound.source().ordinal(), x, y, z, sound.volume(),
                sound.pitch(), sound.seed().orElse(ThreadLocalRandom.current().nextLong()));
    }

    @Override
    public <T> void spawnParticle(Particle particle, @Nullable List<Player> receivers,
            @Nullable Player source, double x, double y, double z, int count, double offsetX, double offsetY,
            double offsetZ, double speedX, double speedY, double speedZ, @Nullable T data, boolean force,
            Particle.RandomizationType randomizationType) {
        double[] offsets = {offsetX, offsetY, offsetZ};
        double[] speeds = {speedX, speedY, speedZ};
        if (receivers == null) {
            Effects.particle(id, Effects.WORLD, particle, x, y, z, count, offsets, speeds, data, force,
                    randomizationType.ordinal());
            return;
        }
        for (Player receiver : receivers) {
            if (source != null && !receiver.canSee(source)) {
                continue;
            }
            Effects.particle(id, receiver.getEntityId(), particle, x, y, z, count, offsets, speeds, data, force,
                    randomizationType.ordinal());
        }
    }

    // Dimension facts of the vanilla dimension types.

    @Override
    public double getCoordinateScale() {
        return getEnvironment() == Environment.NETHER ? 8.0 : 1.0;
    }

    @Override
    public boolean hasCeiling() {
        return flag(WorldRecord.FLAG_CEILING, getEnvironment() == Environment.NETHER);
    }

    @Override
    public boolean isPiglinSafe() {
        return flag(WorldRecord.FLAG_PIGLIN_SAFE, getEnvironment() == Environment.NETHER);
    }

    @Override
    public boolean isBedWorks() {
        return flag(WorldRecord.FLAG_NATURAL, getEnvironment() == Environment.NORMAL);
    }

    @Override
    public boolean isRespawnAnchorWorks() {
        return flag(WorldRecord.FLAG_ANCHOR, getEnvironment() == Environment.NETHER);
    }

    @Override
    public boolean isFixedTime() {
        return flag(WorldRecord.FLAG_FIXED_TIME, getEnvironment() != Environment.NORMAL);
    }

    @Override
    public boolean hasRaids() {
        return flag(WorldRecord.FLAG_RAIDS, getEnvironment() == Environment.NORMAL);
    }

    @Override
    public List<Raid> getRaids() {
        return MagnetiteRaid.all(this);
    }

    @Override
    public @Nullable Raid locateNearestRaid(Location location, int radius) {
        return MagnetiteRaid.nearest(this, location, radius);
    }

    @Override
    public @Nullable Raid getRaid(int id) {
        return MagnetiteRaid.byId(this, id);
    }

    @Override
    public boolean hasBonusChest() {
        return false;
    }

    @Override
    public MoonPhase getMoonPhase() {
        return MoonPhase.getPhase(getFullTime() / 24000L);
    }

    // Every world lives in its dimension folder of the level folder.
    @Override
    public Path getWorldPath() {
        Path level = Bukkit.getServer().getLevelDirectory();
        WorldRecord r = record;
        String folder = r != null ? r.folder() : "dimensions/" + key.getNamespace() + "/" + key.getKey();
        return level.resolve(folder);
    }

    @Override
    public int getSendViewDistance() {
        int[] d = WorldQueries.distances(this);
        return d == null ? getViewDistance() : d[2];
    }

    // Distances of this world.

    @Override
    public void setViewDistance(int viewDistance) {
        if (viewDistance < 2 || viewDistance > 32) {
            throw new IllegalArgumentException("View distance " + viewDistance + " is out of range of [2, 32]");
        }
        WorldQueries.setDistance(this, WorldQueries.VIEW, viewDistance);
    }

    @Override
    public void setSimulationDistance(int simulationDistance) {
        if (simulationDistance < 2 || simulationDistance > 32) {
            throw new IllegalArgumentException("Simulation distance " + simulationDistance
                    + " is out of range of [2, 32]");
        }
        WorldQueries.setDistance(this, WorldQueries.SIMULATION, simulationDistance);
    }

    @Override
    public void setSendViewDistance(int viewDistance) {
        if (viewDistance != -1 && (viewDistance < 2 || viewDistance > 32)) {
            throw new IllegalArgumentException("Send view distance " + viewDistance
                    + " is out of range of [2, 32]");
        }
        WorldQueries.setDistance(this, WorldQueries.SEND, viewDistance);
    }

    // Void damage.

    @Override
    public boolean isVoidDamageEnabled() {
        return WorldQueries.voidOf(this).enabled();
    }

    @Override
    public void setVoidDamageEnabled(boolean enabled) {
        WorldQueries.setVoid(this, WorldQueries.VOID_ENABLED, enabled ? 1 : 0);
    }

    @Override
    public float getVoidDamageAmount() {
        return WorldQueries.voidOf(this).amount();
    }

    @Override
    public void setVoidDamageAmount(float voidDamageAmount) {
        WorldQueries.setVoid(this, WorldQueries.VOID_AMOUNT, Float.floatToRawIntBits(voidDamageAmount));
    }

    @Override
    public double getVoidDamageMinBuildHeightOffset() {
        return WorldQueries.voidOf(this).offset();
    }

    @Override
    public void setVoidDamageMinBuildHeightOffset(double minBuildHeightOffset) {
        WorldQueries.setVoid(this, WorldQueries.VOID_OFFSET, Double.doubleToRawLongBits(minBuildHeightOffset));
    }

    // Generated structures from the saved structure starts of the chunks.

    @Override
    public Collection<GeneratedStructure> getStructures(int x, int z) {
        return WorldQueries.structures(this, x, z, null);
    }

    @Override
    public Collection<GeneratedStructure> getStructures(int x, int z,
            Structure structure) {
        if (structure == null) {
            throw new IllegalArgumentException("Structure cannot be null");
        }
        return WorldQueries.structures(this, x, z, structure);
    }

    @Override
    public boolean hasStructureAt(Position position,
            Structure structure) {
        if (position == null || structure == null) {
            throw new IllegalArgumentException("Position and structure cannot be null");
        }
        return WorldQueries.structureAt(this, position.blockX(), position.blockY(), position.blockZ(), structure);
    }

    // The dragon fight of an end world.

    @Override
    public @Nullable DragonBattle getEnderDragonBattle() {
        return MagnetiteDragonBattle.of(this);
    }

    // Entities a plugin builds before they join.

    @Override
    public <T extends Entity> T createEntity(Location location, Class<T> clazz) {
        if (location == null || clazz == null) {
            throw new IllegalArgumentException("Location and entity class cannot be null");
        }
        Location at = location.clone();
        at.setWorld(this);
        Entity made = Unspawned.make(at, SpawnTypes.of(clazz));
        if (made == null) {
            throw new IllegalArgumentException("Cannot spawn an entity for " + clazz.getName());
        }
        return clazz.cast(made);
    }

    @Override
    public <T extends Entity> T addEntity(T entity) {
        if (entity == null) {
            throw new IllegalArgumentException("Entity cannot be null");
        }
        if (entity.isInWorld()) {
            throw new IllegalArgumentException("Entity has already been added to a world");
        }
        if (entity.getWorld() != this) {
            throw new IllegalArgumentException(entity + " wasn't created with this world, you must create the entity"
                    + " with the world you want to add it to.");
        }
        if (Unspawned.waits(entity)) {
            Unspawned.join(entity, CreatureSpawnEvent.SpawnReason.CUSTOM);
        }
        return entity;
    }

    @Override
    public Spigot spigot() {
        return new Spigot() {
            @Override
            public LightningStrike strikeLightning(Location loc, boolean isSilent) {
                return MagnetiteWorld.this.strikeLightning(loc);
            }

            @Override
            public LightningStrike strikeLightningEffect(Location loc, boolean isSilent) {
                return MagnetiteWorld.this.strikeLightningEffect(loc);
            }
        };
    }

    // Chunks.

    // Rust refreshes the list once per tick.
    private long @Nullable [] loadedKeys() {
        long tick = ticks.getAsLong();
        Chunks known = chunks;
        if (known != null && known.tick() == tick) {
            return known.keys();
        }
        long[] keys = Native.loadedChunks(id);
        if (keys == null) {
            return null;
        }
        Arrays.sort(keys);
        chunks = new Chunks(tick, keys);
        return keys;
    }

    // Chunk keys hold x in the low half and z in the high half.
    private static long chunkKey(int x, int z) {
        return (x & 0xFFFFFFFFL) | ((long) z << 32);
    }

    @Override
    public Chunk[] getLoadedChunks() {
        long[] keys = loadedKeys();
        if (keys == null) {
            return new Chunk[0];
        }
        Chunk[] out = new Chunk[keys.length];
        for (int i = 0; i < keys.length; i++) {
            out[i] = new MagnetiteChunk(this, (int) keys[i], (int) (keys[i] >> 32));
        }
        return out;
    }

    @Override
    public int getChunkCount() {
        long[] keys = loadedKeys();
        return keys == null ? 0 : keys.length;
    }

    @Override
    public int getTileEntityCount() {
        return tileCounts()[0];
    }

    // The block entities of the loaded chunks and how many of them tick.
    private int[] tileCounts() {
        HostCall.Result r = call(HostCall.WORLD_SETTINGS, new Wire.Writer().i32(LevelCalls.S_TILES).toBytes(),
                new int[0]);
        if (!r.ok()) {
            return new int[2];
        }
        Wire.Reader in = r.reader();
        return new int[] {in.i32(), in.i32()};
    }

    @Override
    public int getTickableTileEntityCount() {
        return tileCounts()[1];
    }

    @Override
    public boolean isChunkLoaded(int x, int z) {
        long[] keys = loadedKeys();
        if (keys != null) {
            return Arrays.binarySearch(keys, chunkKey(x, z)) >= 0;
        }
        // Chunks near players count as loaded.
        int range = getViewDistance();
        for (Player player : players.get()) {
            Location at = player.getLocation();
            if (Math.abs((at.getBlockX() >> 4) - x) <= range && Math.abs((at.getBlockZ() >> 4) - z) <= range) {
                return true;
            }
        }
        return false;
    }

    @Override
    public boolean isChunkLoaded(Chunk chunk) {
        return isChunkLoaded(chunk.getX(), chunk.getZ());
    }

    @Override
    public Block getBlockAt(int x, int y, int z) {
        return new MagnetiteBlock(this, x, y, z);
    }

    @Override
    public Block getBlockAt(Location location) {
        return getBlockAt(location.getBlockX(), location.getBlockY(), location.getBlockZ());
    }

    // Loaded chunks and chunks saved on disk were generated.
    @Override
    public boolean isChunkGenerated(int x, int z) {
        if (isChunkLoaded(x, z)) {
            return true;
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_GENERATED, x, z, null);
        return !r.ok() || r.reader().i32() != 0;
    }

    @Override
    public Chunk getChunkAt(int x, int z) {
        if (ServerThread.isCurrent()) {
            bring(x, z, LOAD_GENERATE);
        } else {
            SyncLoadFinder.check(this, x, z);
        }
        return new MagnetiteChunk(this, x, z);
    }

    @Override
    public Chunk getChunkAt(int x, int z, boolean generate) {
        return generate ? getChunkAt(x, z) : new MagnetiteChunk(this, x, z);
    }

    @Override
    public Chunk getChunkAt(Location location) {
        return getChunkAt(location.getBlockX() >> 4, location.getBlockZ() >> 4);
    }

    @Override
    public void getChunkAtAsync(int x, int z, boolean gen, boolean urgent, Consumer<? super Chunk> callback) {
        Chunk chunk = new MagnetiteChunk(this, x, z);
        if (ServerThread.isCurrent() && isChunkLoaded(x, z)) {
            callback.accept(chunk);
            return;
        }
        loads.load(x, z, gen).thenAccept(
                found -> ServerThread.callback(() -> callback.accept(found ? chunk : null)));
    }

    /** Forgets the list of loaded chunks. */
    void chunksChanged() {
        chunks = null;
    }

    /** The chunks plugins wait for or keep. */
    ChunkLoads loads() {
        return loads;
    }

    // Loads the chunk now like a Paper sync load. Without generation only saved chunks load.
    @Override
    public boolean loadChunk(int x, int z, boolean generate) {
        // A chunk a plugin loads stays for a while.
        return bring(x, z, generate ? LOAD_GENERATE | LOAD_KEEP : LOAD_KEEP);
    }

    private boolean bring(int x, int z, int flags) {
        SyncLoadFinder.check(this, x, z);
        if ((flags & LOAD_KEEP) == 0 && isChunkLoaded(x, z)) {
            return true;
        }
        return load(x, z, flags);
    }

    private boolean load(int x, int z, int flags) {
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_LOAD, x, z, new Wire.Writer().i32(flags));
        // The loaded list of this tick is stale now.
        chunks = null;
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public void loadChunk(Chunk chunk) {
        loadChunk(chunk.getX(), chunk.getZ(), true);
    }

    // Unloads a chunk that no player.
    @Override
    public boolean unloadChunk(int x, int z, boolean save) {
        if (!isChunkLoaded(x, z)) {
            return true;
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_UNLOAD, x, z, new Wire.Writer().i32(save ? 1 : 0));
        chunks = null;
        return r.ok() && r.reader().i32() != 0;
    }

    // Rust unloads chunks nothing holds on its own.
    @Override
    public boolean unloadChunkRequest(int x, int z) {
        LevelCalls.chunk(this, LevelCalls.C_LET_GO, x, z, null);
        return true;
    }

    @Override
    public boolean isChunkForceLoaded(int x, int z) {
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_FORCED, x, z, null);
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public void setChunkForceLoaded(int x, int z, boolean forced) {
        LevelCalls.chunk(this, LevelCalls.C_SET_FORCED, x, z, new Wire.Writer().i32(forced ? 1 : 0));
    }

    @Override
    public Collection<Chunk> getForceLoadedChunks() {
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_FORCED_LIST, 0, 0, null);
        List<Chunk> out = new ArrayList<>();
        if (r.ok()) {
            for (int[] c : LevelCalls.pairs(r.reader())) {
                out.add(new MagnetiteChunk(this, c[0], c[1]));
            }
        }
        return out;
    }

    // Plugin tickets keep a chunk and two rings around it loaded until the plugin lets go.
    @Override
    public boolean addPluginChunkTicket(int x, int z, Plugin plugin) {
        if (plugin == null) {
            throw new IllegalArgumentException("null plugin");
        }
        if (!plugin.isEnabled()) {
            throw new IllegalStateException("plugin is not enabled");
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_TICKET_ADD, x, z,
                new Wire.Writer().text(plugin.getName()));
        boolean added = r.ok() && r.reader().i32() != 0;
        if (added) {
            getChunkAt(x, z);
        }
        return added;
    }

    @Override
    public boolean removePluginChunkTicket(int x, int z, Plugin plugin) {
        if (plugin == null) {
            throw new IllegalArgumentException("null plugin");
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_TICKET_REMOVE, x, z,
                new Wire.Writer().text(plugin.getName()));
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public void removePluginChunkTickets(Plugin plugin) {
        if (plugin == null) {
            throw new IllegalArgumentException("null plugin");
        }
        LevelCalls.chunk(this, LevelCalls.C_TICKETS_CLEAR, 0, 0, new Wire.Writer().text(plugin.getName()));
    }

    // Every ticket of the world.
    private List<Map.Entry<Chunk, Plugin>> tickets() {
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_TICKET_LIST, 0, 0, null);
        List<Map.Entry<Chunk, Plugin>> out = new ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            int x = in.i32();
            int z = in.i32();
            Plugin plugin = Bukkit.getPluginManager().getPlugin(in.text());
            if (plugin != null) {
                out.add(Map.entry(getChunkAt(x, z), plugin));
            }
        }
        return out;
    }

    @Override
    public Collection<Plugin> getPluginChunkTickets(int x, int z) {
        List<Plugin> out = new ArrayList<>();
        for (Map.Entry<Chunk, Plugin> t : tickets()) {
            if (t.getKey().getX() == x && t.getKey().getZ() == z) {
                out.add(t.getValue());
            }
        }
        return out;
    }

    @Override
    public Map<Plugin, Collection<Chunk>> getPluginChunkTickets() {
        Map<Plugin, Collection<Chunk>> out = new HashMap<>();
        for (Map.Entry<Chunk, Plugin> t : tickets()) {
            out.computeIfAbsent(t.getValue(), k -> new ArrayList<>()).add(t.getKey());
        }
        return out;
    }

    // A chunk is in use while a player sees it.
    @Override
    public boolean isChunkInUse(int x, int z) {
        return isChunkLoaded(x, z);
    }

    @Override
    public Chunk getChunkAt(Block block) {
        return getChunkAt(block.getX() >> 4, block.getZ() >> 4);
    }

    @Override
    public Collection<Chunk> getIntersectingChunks(BoundingBox box) {
        List<Chunk> out = new ArrayList<>();
        int minX = (int) Math.floor(box.getMinX()) >> 4;
        int maxX = (int) Math.floor(box.getMaxX()) >> 4;
        int minZ = (int) Math.floor(box.getMinZ()) >> 4;
        int maxZ = (int) Math.floor(box.getMaxZ()) >> 4;
        for (int x = minX; x <= maxX; x++) {
            for (int z = minZ; z <= maxZ; z++) {
                out.add(getChunkAt(x, z, false));
            }
        }
        return out;
    }

    // Loads every chunk of the area.
    @Override
    public void getChunksAtAsync(int minX, int minZ, int maxX, int maxZ, boolean urgent, Runnable callback) {
        List<CompletableFuture<Boolean>> all = new ArrayList<>();
        for (int x = minX; x <= maxX; x++) {
            for (int z = minZ; z <= maxZ; z++) {
                all.add(loads.load(x, z, true));
            }
        }
        CompletableFuture.allOf(all.toArray(CompletableFuture[]::new))
                .thenRun(() -> ServerThread.callback(callback));
    }

    // Rust already sends every block and biome change to the players that see the chunk.
    @Override
    public boolean refreshChunk(int x, int z) {
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_RESEND, x, z, null);
        return r.ok() && r.reader().i32() != 0;
    }

    // Shape

    @Override
    public int getMinHeight() {
        WorldRecord r = record;
        return r != null ? r.minY() : environment == Environment.NORMAL ? -64 : 0;
    }

    @Override
    public int getMaxHeight() {
        WorldRecord r = record;
        return r != null ? r.minY() + r.height() : environment == Environment.NORMAL ? 320 : 256;
    }

    @Override
    public int getLogicalHeight() {
        WorldRecord r = record;
        return r != null ? r.logicalHeight() : environment == Environment.NETHER ? 128 : getMaxHeight() - getMinHeight();
    }

    @Override
    public int getSeaLevel() {
        WorldRecord r = record;
        return r != null ? r.seaLevel() : environment == Environment.NETHER ? 32 : 63;
    }

    @Override
    public long getSeed() {
        long[] info = info();
        return info != null ? info[Abi.WORLD_SEED] : 0;
    }

    // Generation

    @Override
    public @Nullable ChunkGenerator getGenerator() {
        WorldGeneration g = GeneratorHost.of(id);
        return g == null ? null : g.generator();
    }

    @Override
    public @Nullable BiomeProvider getBiomeProvider() {
        WorldGeneration g = GeneratorHost.of(id);
        return g == null ? null : g.provider();
    }

    @Override
    public List<BlockPopulator> getPopulators() {
        return populators;
    }

    @Override
    public BiomeProvider vanillaBiomeProvider() {
        return new VanillaBiomes(id);
    }

    @Override
    public WorldType getWorldType() {
        WorldRecord r = record;
        return r != null ? r.type() : WorldType.NORMAL;
    }

    @Override
    public boolean canGenerateStructures() {
        WorldRecord r = record;
        return r != null ? r.structures() : config.bool("generate-structures", true);
    }

    @Override
    public boolean isHardcore() {
        Boolean set = hardcore;
        if (set != null) {
            return set;
        }
        WorldRecord r = record;
        return r != null ? r.hardcore() : config.bool("hardcore", false);
    }

    @Override
    public void setHardcore(boolean hardcore) {
        this.hardcore = hardcore;
        LevelCalls.hardcore(this, hardcore);
    }

    @Override
    public boolean hasSkyLight() {
        return flag(WorldRecord.FLAG_SKYLIGHT, environment != Environment.NETHER);
    }

    @Override
    public boolean isNatural() {
        return flag(WorldRecord.FLAG_NATURAL, environment == Environment.NORMAL);
    }

    @Override
    public boolean isUltraWarm() {
        return flag(WorldRecord.FLAG_ULTRAWARM, environment == Environment.NETHER);
    }

    @Override
    public int getViewDistance() {
        int[] d = WorldQueries.distances(this);
        return d == null ? config.integer("view-distance", 10) : d[0];
    }

    @Override
    public int getSimulationDistance() {
        int[] d = WorldQueries.distances(this);
        return d == null ? config.integer("simulation-distance", 10) : d[1];
    }

    @Override
    public WorldBorder getWorldBorder() {
        return border;
    }

    // World info from Rust.
    private long @Nullable [] info() {
        return Native.worldInfo(id);
    }

    private void setInfo(int field, long value) {
        Native.setWorldInfo(id, field, value);
    }

    // Spawn

    @Override
    public Location getSpawnLocation() {
        long[] info = info();
        if (info != null) {
            return new Location(this, info[Abi.WORLD_SPAWN_X], info[Abi.WORLD_SPAWN_Y], info[Abi.WORLD_SPAWN_Z],
                    Float.intBitsToFloat((int) info[Abi.WORLD_SPAWN_YAW]), 0);
        }
        return spawn.clone();
    }

    @Override
    public boolean setSpawnLocation(Location location) {
        spawn = new Location(this, location.getX(), location.getY(), location.getZ(), location.getYaw(),
                location.getPitch());
        setInfo(Abi.WORLD_SPAWN_X, location.getBlockX());
        setInfo(Abi.WORLD_SPAWN_Y, location.getBlockY());
        setInfo(Abi.WORLD_SPAWN_Z, location.getBlockZ());
        return true;
    }

    @Override
    public boolean setSpawnLocation(int x, int y, int z, float angle) {
        return setSpawnLocation(new Location(this, x, y, z, angle, 0));
    }

    // Time and weather

    @Override
    public long getFullTime() {
        if (getDefaultClock() == null) {
            return 0;
        }
        long[] info = info();
        return info != null ? info[Abi.WORLD_DAY_TIME] : ticks.getAsLong();
    }

    @Override
    public void setFullTime(long time) {
        WorldClock clock = getDefaultClock();
        if (clock == null) {
            throw new IllegalArgumentException("Cannot set time in world without world clock");
        }
        setFullTime(clock, time);
    }

    @Override
    public long getGameTime() {
        long[] info = info();
        return info != null ? info[Abi.WORLD_FULL_TIME] : ticks.getAsLong();
    }

    @Override
    public long getTime() {
        return Math.floorMod(getFullTime(), 24000L);
    }

    @Override
    public void setTime(long time) {
        long full = getFullTime();
        setFullTime(full + Math.floorMod(time - full, 24000L));
    }

    @Override
    public boolean isDayTime() {
        long[] info = info();
        return info != null ? (info[Abi.WORLD_WEATHER] & 4) != 0 : !isFixedTime() && getTime() < 12300;
    }

    // 1 rain and 2 thunder.
    private boolean weather(long bit, boolean fallback) {
        long[] info = info();
        return info != null ? (info[Abi.WORLD_WEATHER] & bit) != 0 : fallback;
    }

    private void setWeather(long bit, boolean on) {
        long[] info = info();
        if (info != null) {
            long bits = info[Abi.WORLD_WEATHER] & 3;
            setInfo(Abi.WORLD_WEATHER, on ? bits | bit : bits & ~bit);
        }
    }

    @Override
    public boolean hasStorm() {
        return weather(1, storm);
    }

    @Override
    public void setStorm(boolean hasStorm) {
        storm = hasStorm;
        setWeather(1, hasStorm);
        // The rain and the forced clear weather start over.
        setWeatherDuration(0);
        setClearWeatherDuration(0);
    }

    @Override
    public boolean isThundering() {
        return weather(2, thundering);
    }

    @Override
    public void setThundering(boolean thundering) {
        this.thundering = thundering;
        setWeather(2, thundering);
        setThunderDuration(0);
        setClearWeatherDuration(0);
    }

    // The clear, rain and thunder timers of the weather data.
    private int[] weatherTimes() {
        HostCall.Result r = HostCall.call(HostCall.WORLD_SETTINGS, id,
                new Wire.Writer().i32(LevelCalls.S_WEATHER).toBytes());
        if (!r.ok()) {
            return new int[3];
        }
        Wire.Reader in = r.reader();
        return new int[] {in.i32(), in.i32(), in.i32()};
    }

    private void setWeatherTime(int field, int ticks) {
        HostCall.call(HostCall.WORLD_SETTINGS, id,
                new Wire.Writer().i32(LevelCalls.S_SET_WEATHER_TIME).i32(field).i32(Math.max(0, ticks)).toBytes());
    }

    @Override
    public int getThunderDuration() {
        return weatherTimes()[2];
    }

    @Override
    public void setThunderDuration(int duration) {
        setWeatherTime(2, duration);
    }

    @Override
    public int getClearWeatherDuration() {
        return weatherTimes()[0];
    }

    @Override
    public void setClearWeatherDuration(int duration) {
        setWeatherTime(0, duration);
    }

    @Override
    public boolean isClearWeather() {
        return !hasStorm() && !isThundering();
    }

    @Override
    public int getWeatherDuration() {
        long[] info = info();
        return info != null ? (int) info[Abi.WORLD_WEATHER_DURATION] : 0;
    }

    @Override
    public void setWeatherDuration(int duration) {
        setInfo(Abi.WORLD_WEATHER_DURATION, duration);
    }

    @Override
    public Difficulty getDifficulty() {
        long[] info = info();
        Difficulty known = info != null ? Difficulty.getByValue((int) info[Abi.WORLD_DIFFICULTY]) : null;
        return known != null ? known : difficulty;
    }

    @Override
    public void setDifficulty(Difficulty difficulty) {
        new WorldDifficultyChangeEvent(this, null, difficulty).callEvent();
        this.difficulty = difficulty;
        setInfo(Abi.WORLD_DIFFICULTY, difficulty.getValue());
    }

    @Override
    public boolean getPVP() {
        return !Boolean.FALSE.equals(getGameRuleValue(GameRules.PVP));
    }

    @Override
    public void setPVP(boolean pvp) {
        setGameRule(GameRules.PVP, pvp);
    }

    @Override
    public boolean isAutoSave() {
        HostCall.Result r = call(HostCall.WORLD_SETTINGS, new Wire.Writer().i32(LevelCalls.S_AUTOSAVE).toBytes(),
                new int[0]);
        return !r.ok() || r.reader().i32() != 0;
    }

    @Override
    public void setAutoSave(boolean value) {
        call(HostCall.WORLD_SETTINGS,
                new Wire.Writer().i32(LevelCalls.S_SET_AUTOSAVE).i32(value ? 1 : 0).toBytes(), new int[0]);
    }

    // Game rules

    // The rule text from Rust.
    private @Nullable String ruleText(String rule) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.RULE_GET, id, rule);
        return r.ok() ? r.reader().text() : null;
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T getGameRuleValue(GameRule<T> rule) {
        String text = ruleText(rule.getKey().getKey());
        if (text != null) {
            if (rule.getType() == Boolean.class) {
                return (T) Boolean.valueOf(text);
            }
            if (rule.getType() == Integer.class) {
                try {
                    return (T) Integer.valueOf(text);
                } catch (NumberFormatException e) {
                    return rule.getDefaultValue();
                }
            }
        }
        Object value = gameRules.get(rule.getKey().getKey());
        return rule.getType().isInstance(value) ? rule.getType().cast(value) : rule.getDefaultValue();
    }

    // The value listeners let a plugin set. Null when one refused.
    private @Nullable String chosenValue(GameRule<?> rule, String value) {
        if (WorldGameRuleChangeEvent.getHandlerList().getRegisteredListeners().length == 0) {
            return value;
        }
        WorldGameRuleChangeEvent event = new WorldGameRuleChangeEvent(this, null, rule, value);
        return event.callEvent() ? event.getValue() : null;
    }

    @Override
    public <T> boolean setGameRule(GameRule<T> rule, T newValue) {
        if (rule == null) {
            throw new IllegalArgumentException("GameRule cannot be null");
        }
        if (newValue == null) {
            throw new IllegalArgumentException("GameRule value cannot be null");
        }
        rule.getType().cast(newValue);
        String value = chosenValue(rule, String.valueOf(newValue));
        if (value == null) {
            return false;
        }
        if (HostCall.available()) {
            byte[] input = new Wire.Writer().text(rule.getKey().getKey()).text(value).toBytes();
            return HostCall.call(HostCall.RULE_SET, id, input).ok();
        }
        gameRules.put(rule.getKey().getKey(), newValue);
        return true;
    }

    @Override
    public @Nullable String getGameRuleValue(@Nullable String rule) {
        if (rule == null) {
            return null;
        }
        String text = ruleText(rule);
        if (text != null) {
            return text;
        }
        GameRule<?> gameRule = GameRule.getByName(rule);
        Preconditions.checkArgument(gameRule != null, "Unknown gamerule: %s", rule);
        return String.valueOf(getGameRuleValue(gameRule));
    }

    @Override
    public boolean setGameRuleValue(String rule, String value) {
        GameRule<?> known = GameRule.getByName(rule);
        String chosen = known == null ? value : chosenValue(known, value);
        if (!HostCall.available() || chosen == null) {
            return false;
        }
        byte[] input = new Wire.Writer().text(rule).text(chosen).toBytes();
        return HostCall.call(HostCall.RULE_SET, id, input).ok();
    }

    @Override
    public String[] getGameRules() {
        if (HostCall.available()) {
            HostCall.Result r = HostCall.call(HostCall.RULE_LIST, id, new byte[0]);
            if (r.ok()) {
                List<String> names = new ArrayList<>();
                Wire.Reader in = r.reader();
                while (in.hasMore()) {
                    names.add(in.text());
                    in.i32();
                }
                return names.toArray(String[]::new);
            }
        }
        return Registry.GAME_RULE.keyStream().map(NamespacedKey::getKey).toArray(String[]::new);
    }

    @Override
    public boolean isGameRule(String rule) {
        Preconditions.checkArgument(rule != null, "String rule cannot be null");
        Preconditions.checkArgument(!rule.isEmpty(), "String rule cannot be empty");
        return GameRule.getByName(rule) != null;
    }

    // Lightning, explosions and falling blocks.

    @Override
    public LightningStrike strikeLightning(Location loc) {
        return strike(loc, false);
    }

    @Override
    public LightningStrike strikeLightningEffect(Location loc) {
        return strike(loc, true);
    }

    private LightningStrike strike(Location loc, boolean visual) {
        if (loc == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        Entity bolt = LevelCalls.lightning(this, loc, visual);
        if (!(bolt instanceof LightningStrike strike)) {
            throw new IllegalStateException("Could not strike lightning at " + loc);
        }
        return strike;
    }

    @Override
    public boolean createExplosion(double x, double y, double z, float power, boolean setFire, boolean breakBlocks,
            @Nullable Entity source) {
        return LevelCalls.explode(this, x, y, z, power, setFire, breakBlocks, source == null ? -1
                : source.getEntityId(), true);
    }

    @Override
    public boolean createExplosion(Location loc, float power, boolean setFire, boolean breakBlocks,
            @Nullable Entity source) {
        return createExplosion(source, loc, power, setFire, breakBlocks, true);
    }

    @Override
    public boolean createExplosion(@Nullable Entity source, Location loc, float power, boolean setFire,
            boolean breakBlocks, boolean excludeSourceFromDamage) {
        if (loc == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        if (loc.getWorld() != null && loc.getWorld() != this) {
            throw new IllegalArgumentException("Location not in world");
        }
        return LevelCalls.explode(this, loc.getX(), loc.getY(), loc.getZ(), power, setFire, breakBlocks,
                source == null ? -1 : source.getEntityId(), excludeSourceFromDamage);
    }

    // A falling block entity with the block data.
    @Override
    public FallingBlock spawnFallingBlock(Location location, BlockData data) {
        if (location == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        if (data == null) {
            throw new IllegalArgumentException("BlockData cannot be null");
        }
        Map<String, Object> tag = Nbt.compound();
        tag.put("BlockState", LevelCalls.stateTag(data));
        tag.put("Time", 1);
        Location at = location.clone();
        at.setWorld(this);
        Entity e = MagnetiteMob.spawn(at, "minecraft:falling_block",
                Nbt.encode(tag));
        if (!(e instanceof FallingBlock falling)) {
            throw new IllegalArgumentException("Cannot spawn a falling block of " + data.getMaterial());
        }
        return falling;
    }

    @Override
    public FallingBlock spawnFallingBlock(Location location, MaterialData data) {
        if (data == null) {
            throw new IllegalArgumentException("MaterialData cannot be null");
        }
        return spawnFallingBlock(location, data.getItemType(), data.getData());
    }

    @Override
    public FallingBlock spawnFallingBlock(Location location, Material material, byte data) {
        if (material == null || !material.isBlock()) {
            throw new IllegalArgumentException("Material " + material + " must be a block");
        }
        return spawnFallingBlock(location, LegacyData.blockData(material, data));
    }

    // An arrow shot from the location.
    @Override
    @SuppressWarnings("unchecked")
    public <T extends AbstractArrow> T spawnArrow(Location location, Vector direction,
            float speed, float spread, Class<T> clazz) {
        if (location == null || direction == null || clazz == null) {
            throw new IllegalArgumentException("Location, direction and class cannot be null");
        }
        String type;
        if (SpectralArrow.class.isAssignableFrom(clazz)) {
            type = "minecraft:spectral_arrow";
        } else if (Trident.class.isAssignableFrom(clazz)) {
            type = "minecraft:trident";
        } else {
            type = "minecraft:arrow";
        }
        ThreadLocalRandom r = ThreadLocalRandom.current();
        Vector dir = direction.clone();
        if (dir.lengthSquared() > 0) {
            dir.normalize();
        }
        double deviation = 0.0172275 * spread;
        dir.add(new Vector(deviation * (r.nextDouble() - r.nextDouble()),
                deviation * (r.nextDouble() - r.nextDouble()), deviation * (r.nextDouble() - r.nextDouble())));
        dir.multiply(speed);
        double horizontal = Math.sqrt(dir.getX() * dir.getX() + dir.getZ() * dir.getZ());
        float yaw = (float) Math.toDegrees(Math.atan2(dir.getX(), dir.getZ()));
        float pitch = (float) Math.toDegrees(Math.atan2(dir.getY(), horizontal));
        Map<String, Object> tag = Nbt.compound();
        tag.put("Motion", new ArrayList<Object>(List.of(dir.getX(), dir.getY(), dir.getZ())));
        tag.put("Rotation", new ArrayList<Object>(List.of(yaw, pitch)));
        Location at = location.clone();
        at.setWorld(this);
        Entity e = MagnetiteMob.spawn(at, type, Nbt.encode(tag));
        return (T) e;
    }

    // Level events.

    @Override
    public void playEffect(Location location, Effect effect, int data, int radius) {
        if (location == null || effect == null) {
            throw new IllegalArgumentException("Location and effect cannot be null");
        }
        LevelCalls.levelEvent(id, effect.getId(), location.getBlockX(), location.getBlockY(), location.getBlockZ(),
                data, radius, -1, "");
    }

    @Override
    public <T> void playEffect(Location location, Effect effect, @Nullable T data, int radius) {
        if (location == null || effect == null) {
            throw new IllegalArgumentException("Location and effect cannot be null");
        }
        if (data != null ? !effect.isApplicable(data)
                : effect.getData() != null && effect != Effect.ELECTRIC_SPARK) {
            throw new IllegalArgumentException("Wrong kind of data for the " + effect + " effect");
        }
        LevelCalls.levelEvent(id, effect.getId(), location.getBlockX(), location.getBlockY(), location.getBlockZ(),
                LevelCalls.effectData(effect, data), radius, -1, LevelCalls.effectSong(effect, data));
    }

    @Override
    public void sendGameEvent(@Nullable Entity sourceEntity, GameEvent gameEvent,
            Vector position) {
        LevelCalls.gameEvent(this, gameEvent.getKey().toString(), position.getX(), position.getY(), position.getZ(),
                sourceEntity == null ? -1 : sourceEntity.getEntityId());
    }

    // Structures and biomes.

    private @Nullable StructureSearchResult structureFound(LevelCalls.@Nullable Found found) {
        if (found == null) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(found.name());
        Structure structure = key == null ? null
                : Registry.STRUCTURE.get(key);
        if (structure == null) {
            return null;
        }
        return new FoundStructure(structure, new Location(this, found.x(), found.y(), found.z()));
    }

    private record FoundStructure(Structure structure, Location at) implements StructureSearchResult {
        @Override
        public Structure getStructure() {
            return structure;
        }

        @Override
        public Location getLocation() {
            return at.clone();
        }
    }

    // Looks for structures or structure types after listeners saw the search.
    private @Nullable StructureSearchResult search(int kind, Location origin, int radius, boolean unexplored,
            List<String> names) {
        if (StructuresLocateEvent.getHandlerList().getRegisteredListeners().length == 0) {
            return structureFound(LevelCalls.locate(this, kind, origin, radius, new int[] {unexplored ? 1 : 0}, names));
        }
        List<Structure> structures = Registry.STRUCTURE.stream().filter(s -> names.contains(String.valueOf(
                kind == LevelCalls.L_STRUCTURES ? Registry.STRUCTURE.getKey(s) : s.getStructureType().getKey())))
                .toList();
        StructuresLocateEvent event = new StructuresLocateEvent(this, origin.clone(), structures, radius, unexplored);
        if (!event.callEvent()) {
            return null;
        }
        StructuresLocateEvent.Result given = event.getResult();
        if (given != null) {
            return new FoundStructure(given.structure(), given.pos().toLocation(this));
        }
        List<String> chosen = new ArrayList<>();
        for (Structure structure : event.getStructures()) {
            chosen.add(String.valueOf(Registry.STRUCTURE.getKey(structure)));
        }
        return structureFound(LevelCalls.locate(this, LevelCalls.L_STRUCTURES, event.getOrigin(), event.getRadius(),
                new int[] {event.shouldFindUnexplored() ? 1 : 0}, chosen));
    }

    @Override
    public @Nullable StructureSearchResult locateNearestStructure(Location origin,
            Structure structure, int radius, boolean findUnexplored) {
        NamespacedKey key = Registry.STRUCTURE.getKey(structure);
        if (key == null) {
            return null;
        }
        return search(LevelCalls.L_STRUCTURES, origin, radius, findUnexplored, List.of(key.toString()));
    }

    @Override
    public @Nullable StructureSearchResult locateNearestStructure(Location origin,
            org.bukkit.generator.structure.StructureType structureType, int radius, boolean findUnexplored) {
        return search(LevelCalls.L_STRUCTURE_TYPE, origin, radius, findUnexplored,
                List.of(structureType.getKey().toString()));
    }

    // The old structure types map to the new ones.
    @Override
    public @Nullable Location locateNearestStructure(Location origin, StructureType structureType,
            int radius, boolean findUnexplored) {
        String name = structureType.getName();
        List<String> structures = switch (name) {
            case "village" -> List.of("minecraft:village_desert", "minecraft:village_plains",
                    "minecraft:village_savanna", "minecraft:village_snowy", "minecraft:village_taiga");
            case "pillager_outpost", "bastion_remnant" -> List.of("minecraft:" + name);
            default -> null;
        };
        StructureSearchResult found;
        if (structures != null) {
            found = search(LevelCalls.L_STRUCTURES, origin, radius, findUnexplored, structures);
        } else {
            String type = switch (name) {
                case "jungle_pyramid" -> "jungle_temple";
                case "monument" -> "ocean_monument";
                case "mansion" -> "woodland_mansion";
                default -> name;
            };
            found = search(LevelCalls.L_STRUCTURE_TYPE, origin, radius, findUnexplored,
                    List.of("minecraft:" + type));
        }
        return found == null ? null : found.getLocation();
    }

    @Override
    public @Nullable BiomeSearchResult locateNearestBiome(Location origin, int radius,
            int horizontalInterval, int verticalInterval, Biome... biomes) {
        if (origin == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        if (horizontalInterval <= 0 || verticalInterval <= 0) {
            throw new IllegalArgumentException("Intervals must be greater than 0");
        }
        List<String> names = new ArrayList<>();
        for (Biome biome : biomes) {
            names.add(biome.getKey().toString());
        }
        LevelCalls.Found found = LevelCalls.locate(this, LevelCalls.L_BIOME, origin, radius,
                new int[] {horizontalInterval, verticalInterval}, names);
        if (found == null) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(found.name());
        Biome biome = key == null ? null
                : RegistryAccess.registryAccess()
                        .getRegistry(RegistryKey.BIOME).get(key);
        if (biome == null) {
            return null;
        }
        Location at = new Location(this, found.x(), found.y(), found.z());
        return new BiomeSearchResult() {
            @Override
            public Biome getBiome() {
                return biome;
            }

            @Override
            public Location getLocation() {
                return at.clone();
            }
        };
    }

    // Biome climate of the block biome.

    @Override
    public double getTemperature(int x, int y, int z) {
        double[] c = LevelCalls.climate(this, x, y, z);
        return c == null ? 0.8 : c[1];
    }

    @Override
    public double getHumidity(int x, int y, int z) {
        double[] c = LevelCalls.climate(this, x, y, z);
        return c == null ? 0.4 : c[2];
    }

    // Since 26.4 the computed biome is the stored block biome.
    @Override
    public Biome getComputedBiome(int x, int y, int z) {
        return getBiome(x, y, z);
    }

    // Blocks that burn forever here.
    @Override
    public Collection<Material> getInfiniburn() {
        String tag = switch (environment) {
            case NETHER -> "infiniburn_nether";
            case THE_END -> "infiniburn_end";
            default -> "infiniburn_overworld";
        };
        Tag<Material> set = Bukkit.getTag(Tag.REGISTRY_BLOCKS,
                NamespacedKey.minecraft(tag), Material.class);
        return set == null ? new HashSet<>() : new HashSet<>(set.getValues());
    }

    @Override
    public FluidData getFluidData(int x, int y, int z) {
        return MagnetiteFluidData.of(this, x, y, z);
    }

    @Override
    public Set<FeatureFlag> getFeatureFlags() {
        return Set.of(FeatureFlag.VANILLA);
    }

    // Saving, spawn limits and plugin messages.

    @Override
    public void save(boolean flush) {
        LevelCalls.save(this, flush);
    }

    // Category index of the spawning module.
    private static int category(SpawnCategory category) {
        return switch (category) {
            case MONSTER -> 0;
            case ANIMAL -> 1;
            case AMBIENT -> 2;
            case AXOLOTL -> 3;
            case WATER_UNDERGROUND_CREATURE -> 4;
            case WATER_ANIMAL -> 5;
            case WATER_AMBIENT -> 6;
            default -> -1;
        };
    }

    private static int validCategory(SpawnCategory category) {
        if (category == null) {
            throw new IllegalArgumentException("SpawnCategory cannot be null");
        }
        int c = category(category);
        if (c < 0) {
            throw new IllegalArgumentException("SpawnCategory." + category + " are not supported");
        }
        return c;
    }

    @Override
    public int getSpawnLimit(SpawnCategory spawnCategory) {
        int c = validCategory(spawnCategory);
        LevelCalls.Spawn s = LevelCalls.spawn(this);
        return s.limits()[c] >= 0 ? s.limits()[c] : s.vanilla()[c];
    }

    @Override
    public void setSpawnLimit(SpawnCategory spawnCategory, int limit) {
        LevelCalls.setSpawn(this, 0, validCategory(spawnCategory), limit);
    }

    @Override
    public long getTicksPerSpawns(SpawnCategory spawnCategory) {
        return LevelCalls.spawn(this).ticks()[validCategory(spawnCategory)];
    }

    @Override
    public void setTicksPerSpawns(SpawnCategory spawnCategory, int ticksPerCategorySpawn) {
        LevelCalls.setSpawn(this, 1, validCategory(spawnCategory), ticksPerCategorySpawn);
    }

    @Override
    public boolean getAllowAnimals() {
        return (LevelCalls.spawn(this).flags() & 2) != 0;
    }

    @Override
    public boolean getAllowMonsters() {
        return (LevelCalls.spawn(this).flags() & 1) != 0;
    }

    @Override
    public void setSpawnFlags(boolean allowMonsters, boolean allowAnimals) {
        LevelCalls.setSpawn(this, 2, 0, (allowMonsters ? 1 : 0) | (allowAnimals ? 2 : 0));
    }

    @Override
    public void setAllowMonsterSpawning(boolean allowMonsters) {
        setSpawnFlags(allowMonsters, getAllowAnimals());
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        StandardMessenger.validatePluginMessage(Bukkit.getMessenger(), source,
                channel, message);
        for (Player player : getPlayers()) {
            player.sendPluginMessage(source, channel, message);
        }
    }

    @Override
    public Set<String> getListeningPluginChannels() {
        Set<String> out = new HashSet<>();
        for (Player player : getPlayers()) {
            out.addAll(player.getListeningPluginChannels());
        }
        return out;
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> clazz, @Nullable Consumer<? super T> function,
            CreatureSpawnEvent.SpawnReason reason) {
        return spawnAs(location, clazz, reason, true, function);
    }

    @Override
    public <T extends LivingEntity> T spawn(Location location, Class<T> clazz,
            CreatureSpawnEvent.SpawnReason reason, boolean randomizeData,
            @Nullable Consumer<? super T> function) {
        return spawnAs(location, clazz, reason, randomizeData, function);
    }

    // Trees.

    @Override
    public boolean generateTree(Location location, TreeType type) {
        return generateTree(location, ThreadLocalRandom.current(), type);
    }

    @Override
    public boolean generateTree(Location location, Random random, TreeType type) {
        return tree(location, random, type, null);
    }

    @Override
    public boolean generateTree(Location location, Random random, TreeType type,
            @Nullable Consumer<? super BlockState> stateConsumer) {
        return tree(location, random, type, state -> {
            if (stateConsumer != null) {
                stateConsumer.accept(state);
            }
            return true;
        });
    }

    @Override
    public boolean generateTree(Location location, Random random, TreeType type,
            @Nullable Predicate<? super BlockState> statePredicate) {
        return tree(location, random, type, statePredicate == null ? state -> true : statePredicate);
    }

    // The delegate gets every block and the tree itself places nothing.
    @Override
    public boolean generateTree(Location location, TreeType type, BlockChangeDelegate delegate) {
        return tree(location, ThreadLocalRandom.current(), type, state -> {
            delegate.setBlockData(state.getX(), state.getY(), state.getZ(), state.getBlockData());
            return false;
        });
    }

    // Without a filter the tree goes into the world.
    private boolean tree(Location location, Random random, TreeType type,
            @Nullable Predicate<? super BlockState> keep) {
        if (location == null || type == null) {
            throw new IllegalArgumentException("Location and tree type cannot be null");
        }
        String feature = "minecraft:" + GeneratorHost.treeFeature(type);
        int x = location.getBlockX();
        int y = location.getBlockY();
        int z = location.getBlockZ();
        Wire.Writer w = new Wire.Writer().i32(LevelCalls.ACT_TREE).i32(x).i32(y).i32(z).i32(1).text(feature)
                .i64(random.nextLong()).i32(keep == null ? 0 : 1);
        HostCall.Result r = call(HostCall.BLOCK_ACT, w.toBytes(), new int[] {x, y, z});
        if (!r.ok()) {
            return false;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return false;
        }
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            int bx = in.i32();
            int by = in.i32();
            int bz = in.i32();
            int state = in.i32();
            BlockState placed = getBlockAt(bx, by, bz).getState();
            BlockData data = StateBlockData.ofState(state);
            if (data != null) {
                placed.setBlockData(data);
                if (keep != null && keep.test(placed)) {
                    placed.update(true, true);
                }
            }
        }
        return true;
    }

    // Lightning rods and the strike spot of a thunderstorm.

    private @Nullable Location spot(int kind, Location location) {
        Wire.Writer w = new Wire.Writer().i32(kind).i32(location.getBlockX()).i32(location.getBlockY())
                .i32(location.getBlockZ());
        HostCall.Result r = call(HostCall.WORLD_ACT, w.toBytes(),
                new int[] {location.getBlockX(), location.getBlockY(), location.getBlockZ()});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return in.i32() == 0 ? null : new Location(this, in.i32(), in.i32(), in.i32());
    }

    @Override
    public @Nullable Location findLightningRod(Location location) {
        return spot(LevelCalls.W_LIGHTNING_ROD, location);
    }

    @Override
    public @Nullable Location findLightningTarget(Location location) {
        return spot(LevelCalls.W_LIGHTNING_TARGET, location);
    }

    // Points of interest from the index Rust keeps for villagers.

    private List<PoiSearchResult> pois(Location origin, List<String> types, int radius,
            PoiType.Occupancy occupancy, boolean nearest) {
        int occ = PoiType.Occupancy.HAS_SPACE.equals(occupancy) ? 1
                : PoiType.Occupancy.IS_OCCUPIED.equals(occupancy) ? 2 : 0;
        Wire.Writer w = new Wire.Writer().i32(LevelCalls.L_POI).i32(origin.getBlockX()).i32(origin.getBlockY())
                .i32(origin.getBlockZ()).i32(radius).i32(occ).i32(nearest ? 1 : 0).i32(types.size());
        for (String t : types) {
            w.text(t);
        }
        HostCall.Result r = call(HostCall.LOCATE, w.toBytes(),
                new int[] {origin.getBlockX(), origin.getBlockY(), origin.getBlockZ()});
        List<PoiSearchResult> out = new ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        Registry<PoiType> registry = RegistryAccess
                .registryAccess().getRegistry(RegistryKey.POINT_OF_INTEREST_TYPE);
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            Location at = new Location(this, in.i32(), in.i32(), in.i32());
            NamespacedKey key = NamespacedKey.fromString(in.text());
            in.i32();
            PoiType type = key == null ? null : registry.get(key);
            if (type != null) {
                out.add(new PoiSearchResult() {
                    @Override
                    public PoiType poiType() {
                        return type;
                    }

                    @Override
                    public Location location() {
                        return at.clone();
                    }
                });
            }
        }
        return out;
    }

    @Override
    public @Nullable Location locateNearestPoi(Location origin, PoiType poiType, int radius,
            PoiType.Occupancy occupancy) {
        List<PoiSearchResult> found = pois(origin, List.of(poiType.getKey().toString()),
                radius, occupancy, true);
        return found.isEmpty() ? null : found.getFirst().location();
    }

    @Override
    public List<PoiSearchResult> locateAllPoiInRange(Location origin,
            Predicate<PoiType> poiTypePredicate, int radius,
            PoiType.Occupancy occupancy) {
        List<String> types = new ArrayList<>();
        for (PoiType t : RegistryAccess.registryAccess()
                .getRegistry(RegistryKey.POINT_OF_INTEREST_TYPE)) {
            if (poiTypePredicate.test(t)) {
                types.add(t.getKey().toString());
            }
        }
        return pois(origin, types, radius, occupancy, false);
    }

    // Clocks

    @Override
    public @Nullable WorldClock getDefaultClock() {
        return switch (environment) {
            case NETHER -> null;
            case THE_END -> WorldClocks.THE_END;
            default -> WorldClocks.OVERWORLD;
        };
    }

    // The ticks, pause and rate of a clock this world keeps.
    private record ClockState(long ticks, boolean paused, float rate) {
        private static final ClockState STILL = new ClockState(0, false, 1.0f);
    }

    // Every world keeps every clock.
    private static int clockIndex(WorldClock clock) {
        Preconditions.checkArgument(clock != null, "clock cannot be null");
        if (clock.equals(WorldClocks.OVERWORLD)) {
            return 0;
        }
        if (clock.equals(WorldClocks.THE_END)) {
            return 1;
        }
        throw new IllegalArgumentException("Unknown clock " + clock.getKey());
    }

    private ClockState clock(WorldClock clock) {
        HostCall.Result r = call(HostCall.WORLD_SETTINGS,
                new Wire.Writer().i32(LevelCalls.S_CLOCK).i32(clockIndex(clock)).toBytes(), new int[0]);
        if (!r.ok()) {
            return ClockState.STILL;
        }
        Wire.Reader in = r.reader();
        return new ClockState(in.i64(), in.i32() != 0, Float.intBitsToFloat(in.i32()));
    }

    private void setClock(WorldClock clock, int field, long value) {
        call(HostCall.WORLD_SETTINGS, new Wire.Writer().i32(LevelCalls.S_SET_CLOCK).i32(clockIndex(clock))
                .i32(field).i64(value).toBytes(), new int[0]);
    }

    @Override
    public long getFullTime(WorldClock clock) {
        return clock(clock).ticks();
    }

    @Override
    public void setFullTime(WorldClock clock, long time) {
        Preconditions.checkArgument(time >= 0, "time cannot be negative, was %s", time);
        long now = getFullTime(clock);
        TimeSkipEvent event = new TimeSkipEvent(this, clock, ClockTimeSkipEvent.SkipReason.CUSTOM, time - now);
        Bukkit.getPluginManager().callEvent(event);
        if (event.isCancelled()) {
            return;
        }
        setClock(clock, 0, Math.max(0, now + event.getSkipAmount()));
    }

    @Override
    public boolean isClockPaused(WorldClock clock) {
        return clock(clock).paused();
    }

    @Override
    public void setClockPaused(WorldClock clock, boolean paused) {
        setClock(clock, 1, paused ? 1 : 0);
    }

    @Override
    public float getClockRate(WorldClock clock) {
        return clock(clock).rate();
    }

    @Override
    public void setClockRate(WorldClock clock, float rate) {
        Preconditions.checkArgument(clock != null, "clock cannot be null");
        Preconditions.checkArgument(Float.isFinite(rate) && rate > 0.0f,
                "rate must be positive and finite, was %s", rate);
        setClock(clock, 2, Float.floatToIntBits(rate) & 0xFFFFFFFFL);
    }

    // Generation states, generated for loaded and saved chunks.

    @Override
    public ChunkGenerationState getChunkGenerationState(int x, int z) {
        return isChunkGenerated(x, z) ? ChunkGenerationState.GENERATED
                : ChunkGenerationState.NOT_GENERATED;
    }

    @Override
    public CompletableFuture<ChunkGenerationState> getChunkGenerationStateAsync(int x,
            int z) {
        return CompletableFuture.completedFuture(getChunkGenerationState(x, z));
    }

    // An empty snapshot holds air under full sky light with plains biomes.
    @Override
    public ChunkSnapshot getEmptyChunkSnapshot(int x, int z, boolean includeBiome,
            boolean includeBiomeTemp) {
        return MagnetiteChunkSnapshot.empty(this, x, z, includeBiome || includeBiomeTemp);
    }

    // A ray trace built from a configuration.

    @Override
    public @Nullable RayTraceResult rayTrace(
            Consumer<PositionedRayTraceConfigurationBuilder> builderConsumer) {
        RayTraceConfig c = new RayTraceConfig();
        builderConsumer.accept(c);
        if (c.start == null) {
            throw new IllegalArgumentException("Start location cannot be null");
        }
        if (c.direction == null) {
            throw new IllegalArgumentException("Direction vector cannot be null");
        }
        if (Double.isNaN(c.maxDistance)) {
            throw new IllegalArgumentException("Max distance must be set");
        }
        if (c.targets.isEmpty()) {
            throw new IllegalArgumentException("At least one target");
        }
        Position at = Position.fine(c.start.getX(), c.start.getY(),
                c.start.getZ());
        int mode = c.ignorePassable ? WorldQueries.COLLIDER : c.mode;
        if (c.targets.contains(RayTraceTarget.ENTITY)) {
            if (c.targets.contains(RayTraceTarget.BLOCK)) {
                RayTraceResult block = RayTracer.blocks(this, vector(at), c.direction, c.maxDistance,
                        c.fluids, mode, c.blockFilter);
                double reach = block == null ? c.maxDistance : block.getHitPosition().distance(vector(at));
                RayTraceResult entity = rayTraceEntities(at, c.direction, reach, c.raySize,
                        c.entityFilter);
                return RayTracer.nearest(vector(at), block, entity);
            }
            return rayTraceEntities(at, c.direction, c.maxDistance, c.raySize, c.entityFilter);
        }
        return RayTracer.blocks(this, vector(at), c.direction, c.maxDistance, c.fluids, mode, c.blockFilter);
    }

    /** The configuration a plugin builds for a ray trace. */
    private static final class RayTraceConfig
            implements PositionedRayTraceConfigurationBuilder {
        private @Nullable Location start;
        private @Nullable Vector direction;
        private double maxDistance = Double.NaN;
        private FluidCollisionMode fluids = FluidCollisionMode.NEVER;
        private boolean ignorePassable;
        private int mode = WorldQueries.OUTLINE;
        private double raySize;
        private @Nullable Predicate<? super Entity> entityFilter;
        private @Nullable Predicate<? super Block> blockFilter;
        private final EnumSet<RayTraceTarget> targets =
                EnumSet.noneOf(RayTraceTarget.class);

        @Override
        public RayTraceConfig start(Location start) {
            this.start = start.clone();
            return this;
        }

        @Override
        public RayTraceConfig direction(Vector direction) {
            this.direction = direction.clone();
            return this;
        }

        @Override
        public RayTraceConfig maxDistance(double maxDistance) {
            if (maxDistance < 0) {
                throw new IllegalArgumentException("Max distance must be zero or more");
            }
            this.maxDistance = maxDistance;
            return this;
        }

        @Override
        public RayTraceConfig fluidCollisionMode(FluidCollisionMode fluidCollisionMode) {
            this.fluids = fluidCollisionMode;
            return this;
        }

        // The shapes blocks are hit with.
        @Override
        public RayTraceConfig blockCollisionMode(BlockCollisionMode blockCollisionMode) {
            this.mode = switch (blockCollisionMode) {
                case COLLIDER -> WorldQueries.COLLIDER;
                case OUTLINE -> WorldQueries.OUTLINE;
                case VISUAL -> WorldQueries.VISUAL;
            };
            return this;
        }

        @Override
        public RayTraceConfig ignorePassableBlocks(boolean ignorePassableBlocks) {
            this.ignorePassable = ignorePassableBlocks;
            return this;
        }

        @Override
        public RayTraceConfig raySize(double raySize) {
            if (raySize < 0) {
                throw new IllegalArgumentException("Ray size must be zero or more");
            }
            this.raySize = raySize;
            return this;
        }

        @Override
        public RayTraceConfig entityFilter(Predicate<? super Entity> entityFilter) {
            this.entityFilter = entityFilter;
            return this;
        }

        @Override
        public RayTraceConfig blockFilter(Predicate<? super Block> blockFilter) {
            this.blockFilter = blockFilter;
            return this;
        }

        @Override
        public RayTraceConfig targets(RayTraceTarget first,
                RayTraceTarget... others) {
            targets.clear();
            targets.add(first);
            targets.addAll(List.of(others));
            return this;
        }
    }

    // Plugin data

    @Override
    public PersistentDataContainer getPersistentDataContainer() {
        readValues();
        return pdc;
    }

    // Reads the data plugins stored on the world on first use.
    private void readValues() {
        if (valuesRead) {
            return;
        }
        synchronized (pdc) {
            if (valuesRead) {
                return;
            }
            if (HostCall.available()) {
                byte[] ask = new Wire.Writer().i32(WORLD_DATA).i32(DATA_VALUES).i32(id).toBytes();
                HostCall.Result r = HostCall.call(HostCall.SERVER, 0, ask);
                byte[] saved = r.ok() ? new Wire.Reader(r.data()).bytes() : new byte[0];
                try {
                    if (saved.length > 0) {
                        pdc.readFromBytes(saved, true);
                    }
                } catch (IOException e) {
                    Bukkit.getLogger().log(Level.WARNING, "Could not read the plugin data of " + name, e);
                }
            }
            pdc.onChange(() -> valuesChanged.set(true));
            valuesRead = true;
        }
    }

    /** Saves the data plugins stored on the world when it changed. */
    public void saveValues() {
        if (valuesChanged.getAndSet(false) && HostCall.available()) {
            byte[] bytes = pdc.serializeToBytes();
            HostCall.call(HostCall.SERVER, 0,
                    new Wire.Writer().i32(WORLD_DATA).i32(DATA_SET).i32(id).bytes(bytes).toBytes());
        }
    }

    @Override
    public void setMetadata(String metadataKey, MetadataValue newMetadataValue) {
        metadata.setMetadata(this, metadataKey, newMetadataValue);
    }

    @Override
    public List<MetadataValue> getMetadata(String metadataKey) {
        return metadata.getMetadata(this, metadataKey);
    }

    @Override
    public boolean hasMetadata(String metadataKey) {
        return metadata.hasMetadata(this, metadataKey);
    }

    @Override
    public void removeMetadata(String metadataKey, Plugin owningPlugin) {
        metadata.removeMetadata(this, metadataKey, owningPlugin);
    }

    @Override
    public String toString() {
        return "MagnetiteWorld{name=" + name + "}";
    }
}
