package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractWorld;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.registry.Unimplemented;
import dev.magnetite.bridge.server.ServerConfig;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.function.Consumer;
import java.util.function.LongSupplier;
import java.util.function.Predicate;
import java.util.function.Supplier;
import org.bukkit.Chunk;
import org.bukkit.Difficulty;
import org.bukkit.GameRule;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.WorldBorder;
import org.bukkit.WorldType;
import org.bukkit.block.Block;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.metadata.MetadataStoreBase;
import org.bukkit.metadata.MetadataValue;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.plugin.Plugin;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** The single overworld, Rust world 0, with game rules and version 1 table values kept in Java. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteWorld extends AbstractWorld {

    /** Name of the only world, the same as a vanilla level. */
    public static final String NAME = "world";

    private final int id;
    private final String name;
    private final Environment environment;
    private final UUID uid;
    private final NamespacedKey key;
    private final Supplier<? extends Iterable<? extends Player>> players;
    private final ServerConfig config;
    private final LongSupplier ticks;
    private final Map<String, Object> gameRules = new ConcurrentHashMap<>();
    private final MagnetitePersistentDataContainer pdc = new MagnetitePersistentDataContainer();
    private final WorldMetadata metadata = new WorldMetadata();
    private volatile long timeOffset;
    private volatile Difficulty difficulty;
    private volatile boolean pvp;
    private volatile boolean storm;
    private volatile boolean thundering;
    private volatile boolean autoSave = true;
    private volatile Location spawn;
    private final MagnetiteWorldBorder border = new MagnetiteWorldBorder(this);
    private final List<org.bukkit.generator.BlockPopulator> populators =
            new dev.magnetite.bridge.generator.PopulatorList();
    private final Executor serverThread;
    private volatile @Nullable Chunks chunks;
    private volatile @Nullable WorldRecord record;
    private volatile @Nullable Boolean hardcore;

    /** Loaded chunk keys of one tick, sorted. */
    private record Chunks(long tick, long[] keys) {
    }

    /** Metadata on worlds, keyed by world. */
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
        this.uid = UUID.nameUUIDFromBytes(("magnetite:" + name).getBytes(StandardCharsets.UTF_8));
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
        this.pvp = config.bool("pvp", true);
        this.spawn = new Location(this, 0, 64, 0);
    }

    @Override
    public String getName() {
        return name;
    }

    /** Returns the Rust world id, 0 overworld, 1 nether, 2 end, higher for other worlds. */
    public int rustId() {
        return id;
    }

    /** Takes the shape and settings Rust reports for this world. */
    public void apply(WorldRecord r) {
        record = r;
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

    // Blocks

    /** Reads block states, hopping to the Server thread and waiting up to a second elsewhere. */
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

    // Unloaded chunks of a read load outside the leaf call, since a load may call plugins back.
    private int readStates(int[] positions, int[] out) {
        int code = Native.blockStates(id, positions, out);
        if (code == Abi.NOT_NOW && ServerThread.isCurrent() && loadFor(positions)) {
            code = Native.blockStates(id, positions, out);
        }
        return code;
    }

    // Loads the chunks of a read like a Paper sync load, plugin generator worlds through their host.
    private boolean loadFor(int[] positions) {
        if (dev.magnetite.bridge.generator.GeneratorHost.loadChunks(id, positions)) {
            return true;
        }
        java.util.Set<Long> chunks = new java.util.LinkedHashSet<>();
        for (int i = 0; i + 2 < positions.length; i += 3) {
            chunks.add(((long) (positions[i] >> 4) << 32) | ((positions[i + 2] >> 4) & 0xffffffffL));
        }
        boolean any = false;
        for (long key : chunks) {
            any |= loadChunk((int) (key >> 32), (int) key, true);
        }
        return any;
    }

    /** Makes a host call on this world, rerun on the Server thread when Rust cannot answer here. */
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
                && dev.magnetite.bridge.generator.GeneratorHost.loadChunks(id, positions)) {
            r = HostCall.call(op, id, input);
        }
        return r;
    }

    /** Reads the material of one block, AIR when Rust cannot answer. */
    Material blockType(int x, int y, int z) {
        return GameData.get().blockMaterial(blockStates(new int[] {x, y, z})[0]);
    }

    /** Places the default state of a block, applied by Rust next commit phase but read at once. */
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

    /** Places an exact block state, with or without neighbour updates. */
    void setBlockState(int x, int y, int z, int state, boolean physics) {
        if (state < 0) {
            throw new IllegalArgumentException("Unknown block data");
        }
        Native.setBlocks(id, new int[] {x, y, z, state}, physics ? 1 : 0);
    }

    // Entities, players from the player registry and everything else from the Rust entity table.

    private List<Entity> everyone() {
        List<Entity> out = new ArrayList<>(getPlayers());
        out.addAll(dev.magnetite.bridge.entity.MagnetiteMob.list(id));
        return out;
    }

    @Override
    public List<Player> getPlayers() {
        List<Player> out = new ArrayList<>();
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
        BoundingBox box = BoundingBox.of(location, x, y, z);
        return getNearbyEntities(box, filter);
    }

    @Override
    public Collection<Entity> getNearbyEntities(BoundingBox box, @Nullable Predicate<? super Entity> filter) {
        List<Entity> out = new ArrayList<>();
        for (Entity entity : everyone()) {
            if (box.contains(entity.getLocation().toVector()) && (filter == null || filter.test(entity))) {
                out.add(entity);
            }
        }
        return out;
    }

    @Override
    public Entity spawnEntity(Location location, org.bukkit.entity.EntityType type) {
        Location at = location.clone();
        at.setWorld(this);
        Entity e = dev.magnetite.bridge.entity.MagnetiteMob.spawn(at, type);
        if (e == null) {
            throw new IllegalArgumentException("Cannot spawn " + type);
        }
        return e;
    }

    @Override
    public Entity spawnEntity(Location location, org.bukkit.entity.EntityType type,
            org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason reason) {
        return spawnEntity(location, type);
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> cls) {
        for (org.bukkit.entity.EntityType type : org.bukkit.entity.EntityType.values()) {
            if (type != org.bukkit.entity.EntityType.UNKNOWN && type.getEntityClass() == cls) {
                return cls.cast(spawnEntity(location, type));
            }
        }
        throw new IllegalArgumentException("Cannot spawn " + cls);
    }

    @Override
    public int getPlayerCount() {
        return getPlayers().size();
    }

    @Override
    public int getEntityCount() {
        return everyone().size();
    }

    /** Block metadata of one world, keyed by position like CraftBukkit. */
    static final class BlockMetadata extends org.bukkit.metadata.MetadataStoreBase<Block> {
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
    public org.bukkit.block.data.BlockData getBlockData(int x, int y, int z) {
        return getBlockAt(x, y, z).getBlockData();
    }

    @Override
    public org.bukkit.block.BlockState getBlockState(int x, int y, int z) {
        return getBlockAt(x, y, z).getState();
    }

    @Override
    public void setBlockData(int x, int y, int z, org.bukkit.block.data.BlockData blockData) {
        setBlockState(x, y, z, StateBlockData.stateOf(blockData), true);
    }

    @Override
    public int getHighestBlockYAt(int x, int z) {
        return getHighestBlockYAt(x, z, org.bukkit.HeightMap.MOTION_BLOCKING);
    }

    @Override
    public int getHighestBlockYAt(Location location) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ());
    }

    @Override
    public int getHighestBlockYAt(Location location, org.bukkit.HeightMap heightMap) {
        return getHighestBlockYAt(location.getBlockX(), location.getBlockZ(), heightMap);
    }

    // Reads the vanilla heightmap of the chunk, else scans the column top down in one read.
    @Override
    public int getHighestBlockYAt(int x, int z, org.bukkit.HeightMap heightMap) {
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
            org.bukkit.block.data.BlockData data = states[i] < 0 ? null : StateBlockData.ofState(states[i]);
            if (data != null && counts(data, heightMap)) {
                return max - 1 - i;
            }
        }
        return min - 1;
    }

    // Biomes, one per four by four by four cell like vanilla.

    @Override
    public org.bukkit.block.Biome getBiome(int x, int y, int z) {
        return WorldData.biomeAt(this, x, y, z);
    }

    @Override
    public void setBiome(int x, int y, int z, org.bukkit.block.Biome biome) {
        WorldData.setBiomes(this, new int[] {x, y, z, WorldData.settable(biome)});
    }

    // Sets every cell of the column, like the old two dimensional biome API.
    @Override
    public void setBiome(int x, int z, org.bukkit.block.Biome biome) {
        int id = WorldData.settable(biome);
        int min = getMinHeight();
        int cells = (getMaxHeight() - min + 3) >> 2;
        int[] records = new int[cells * 4];
        for (int i = 0; i < cells; i++) {
            records[i * 4] = x;
            records[i * 4 + 1] = min + (i << 2);
            records[i * 4 + 2] = z;
            records[i * 4 + 3] = id;
        }
        WorldData.setBiomes(this, records);
    }

    private static boolean counts(org.bukkit.block.data.BlockData data, org.bukkit.HeightMap map) {
        Material type = data.getMaterial();
        if (type.isAir()) {
            return false;
        }
        boolean fluid = type == Material.WATER || type == Material.LAVA
                || data instanceof org.bukkit.block.data.Waterlogged w && w.isWaterlogged();
        return switch (map) {
            case WORLD_SURFACE, WORLD_SURFACE_WG -> true;
            case OCEAN_FLOOR, OCEAN_FLOOR_WG -> type.isSolid();
            case MOTION_BLOCKING -> type.isSolid() || fluid;
            case MOTION_BLOCKING_NO_LEAVES -> (type.isSolid() || fluid) && !org.bukkit.Tag.LEAVES.isTagged(type);
        };
    }

    @Override
    public org.bukkit.util.@Nullable RayTraceResult rayTraceBlocks(io.papermc.paper.math.Position start,
            org.bukkit.util.Vector direction, double maxDistance, org.bukkit.FluidCollisionMode fluidCollisionMode,
            boolean ignorePassableBlocks, @Nullable Predicate<? super Block> canCollide) {
        return RayTracer.blocks(this, vector(start), direction, maxDistance, fluidCollisionMode,
                ignorePassableBlocks, canCollide);
    }

    private static org.bukkit.util.Vector vector(io.papermc.paper.math.Position p) {
        return new org.bukkit.util.Vector(p.x(), p.y(), p.z());
    }

    @Override
    public org.bukkit.util.@Nullable RayTraceResult rayTraceEntities(io.papermc.paper.math.Position start,
            org.bukkit.util.Vector direction, double maxDistance, double raySize,
            @Nullable Predicate<? super Entity> filter) {
        return RayTracer.entities(everyone(), vector(start), direction, maxDistance, raySize, filter);
    }

    @Override
    public org.bukkit.util.@Nullable RayTraceResult rayTrace(io.papermc.paper.math.Position start,
            org.bukkit.util.Vector direction, double maxDistance, org.bukkit.FluidCollisionMode fluidCollisionMode,
            boolean ignorePassableBlocks, double raySize, @Nullable Predicate<? super Entity> filter,
            @Nullable Predicate<? super Block> canCollide) {
        org.bukkit.util.RayTraceResult block = rayTraceBlocks(start, direction, maxDistance, fluidCollisionMode,
                ignorePassableBlocks, canCollide);
        double reach = block == null ? maxDistance : block.getHitPosition().distance(vector(start));
        org.bukkit.util.RayTraceResult entity = rayTraceEntities(start, direction, reach, raySize, filter);
        return RayTracer.nearest(vector(start), block, entity);
    }

    @Override
    public boolean lineOfSightExists(Location from, Location to) {
        org.bukkit.util.Vector dir = to.toVector().subtract(from.toVector());
        double length = dir.length();
        return length == 0 || rayTraceBlocks((io.papermc.paper.math.Position) from, dir, length,
                org.bukkit.FluidCollisionMode.NEVER, true, null) == null;
    }

    @Override
    public boolean hasCollisionsIn(org.bukkit.util.BoundingBox box) {
        for (int x = (int) Math.floor(box.getMinX()); x < Math.ceil(box.getMaxX()); x++) {
            for (int y = (int) Math.floor(box.getMinY()); y < Math.ceil(box.getMaxY()); y++) {
                for (int z = (int) Math.floor(box.getMinZ()); z < Math.ceil(box.getMaxZ()); z++) {
                    org.bukkit.block.data.BlockData data = getBlockData(x, y, z);
                    for (org.bukkit.util.BoundingBox shape : data.getCollisionShape(new Location(this, x, y, z))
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
        for (Entity e : everyone()) {
            if (e.getUniqueId().equals(uuid)) {
                return e;
            }
        }
        return null;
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
    public Entity spawnEntity(Location loc, org.bukkit.entity.EntityType type, boolean randomizeData) {
        return spawnEntity(loc, type);
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> clazz, boolean randomizeData,
            java.util.function.@Nullable Consumer<? super T> function) {
        T entity = spawn(location, clazz);
        if (function != null) {
            function.accept(entity);
        }
        return entity;
    }

    @Override
    public org.bukkit.entity.Item dropItem(Location location, org.bukkit.inventory.ItemStack item,
            java.util.function.@Nullable Consumer<? super org.bukkit.entity.Item> function) {
        if (location == null || item == null) {
            throw new IllegalArgumentException("Location and ItemStack cannot be null");
        }
        // Like CraftWorld dropItem, a tossed item that waits ten ticks.
        java.util.concurrent.ThreadLocalRandom r = java.util.concurrent.ThreadLocalRandom.current();
        Map<String, Object> stone = dev.magnetite.bridge.nbt.Nbt.compound();
        stone.put("id", "minecraft:stone");
        stone.put("count", 1);
        Map<String, Object> tag = dev.magnetite.bridge.nbt.Nbt.compound();
        tag.put("Item", stone);
        tag.put("PickupDelay", (short) 10);
        tag.put("Motion", List.of(r.nextDouble() * 0.2 - 0.1, 0.2, r.nextDouble() * 0.2 - 0.1));
        Location at = location.clone();
        at.setWorld(this);
        if (!(dev.magnetite.bridge.entity.MagnetiteMob.spawn(at, "minecraft:item",
                dev.magnetite.bridge.nbt.Nbt.encode(tag)) instanceof org.bukkit.entity.Item dropped)) {
            throw new IllegalArgumentException("Cannot drop " + item);
        }
        dropped.setItemStack(item);
        if (function != null) {
            function.accept(dropped);
        }
        return dropped;
    }

    // Like vanilla, natural drops land at a random spot within a quarter block of the center.
    @Override
    public org.bukkit.entity.Item dropItemNaturally(Location location, org.bukkit.inventory.ItemStack item,
            java.util.function.@Nullable Consumer<? super org.bukkit.entity.Item> function) {
        java.util.concurrent.ThreadLocalRandom r = java.util.concurrent.ThreadLocalRandom.current();
        Location at = location.clone().add(r.nextDouble(0.25, 0.75), r.nextDouble(0.25, 0.75), r.nextDouble(0.25, 0.75));
        return dropItem(at, item, function);
    }

    @Override
    public Collection<Player> getPlayersSeeingChunk(Chunk chunk) {
        return getPlayersSeeingChunk(chunk.getX(), chunk.getZ());
    }

    @Override
    public Collection<Player> getPlayersSeeingChunk(int x, int z) {
        List<Player> out = new ArrayList<>();
        int view = getViewDistance();
        for (Player p : getPlayers()) {
            Location l = p.getLocation();
            if (Math.abs((l.getBlockX() >> 4) - x) <= view && Math.abs((l.getBlockZ() >> 4) - z) <= view) {
                out.add(p);
            }
        }
        return out;
    }

    // Sounds and particles go out through Rust to the players in range.

    @Override
    public void playSound(Location location, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume,
            float pitch) {
        playSound(location, Effects.name(sound), category, volume, pitch,
                java.util.concurrent.ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Location location, String sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        playSound(location, sound, category, volume, pitch, java.util.concurrent.ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Location location, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(location, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Location location, String sound, org.bukkit.SoundCategory category, float volume, float pitch,
            long seed) {
        Effects.sound(id, Effects.WORLD, sound, Effects.source(category), location.getX(), location.getY(),
                location.getZ(), volume, pitch, seed);
    }

    @Override
    public void playSound(Entity entity, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume,
            float pitch) {
        playSound(entity, Effects.name(sound), category, volume, pitch,
                java.util.concurrent.ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Entity entity, String sound, org.bukkit.SoundCategory category, float volume, float pitch) {
        playSound(entity, sound, category, volume, pitch, java.util.concurrent.ThreadLocalRandom.current().nextLong());
    }

    @Override
    public void playSound(Entity entity, org.bukkit.Sound sound, org.bukkit.SoundCategory category, float volume,
            float pitch, long seed) {
        playSound(entity, Effects.name(sound), category, volume, pitch, seed);
    }

    @Override
    public void playSound(Entity entity, String sound, org.bukkit.SoundCategory category, float volume, float pitch,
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
                sound.pitch(), sound.seed().orElse(java.util.concurrent.ThreadLocalRandom.current().nextLong()));
    }

    @Override
    public <T> void spawnParticle(org.bukkit.Particle particle, @Nullable List<Player> receivers,
            @Nullable Player source, double x, double y, double z, int count, double offsetX, double offsetY,
            double offsetZ, double speedX, double speedY, double speedZ, @Nullable T data, boolean force,
            org.bukkit.Particle.RandomizationType randomizationType) {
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
    public List<org.bukkit.Raid> getRaids() {
        return MagnetiteRaid.all(this);
    }

    @Override
    public org.bukkit.@Nullable Raid locateNearestRaid(Location location, int radius) {
        return MagnetiteRaid.nearest(this, location, radius);
    }

    @Override
    public org.bukkit.@Nullable Raid getRaid(int id) {
        return MagnetiteRaid.byId(this, id);
    }

    @Override
    public boolean hasBonusChest() {
        return false;
    }

    @Override
    public io.papermc.paper.world.MoonPhase getMoonPhase() {
        return io.papermc.paper.world.MoonPhase.getPhase(getFullTime() / 24000L);
    }

    // Like Paper 26.x, every world lives in its dimension folder of the level folder.
    @Override
    public java.nio.file.Path getWorldPath() {
        java.nio.file.Path level = org.bukkit.Bukkit.getServer().getLevelDirectory();
        WorldRecord r = record;
        String folder = r != null ? r.folder() : "dimensions/" + key.getNamespace() + "/" + key.getKey();
        return level.resolve(folder);
    }

    @Override
    public int getSendViewDistance() {
        int[] d = WorldQueries.distances(this);
        return d == null ? getViewDistance() : d[2];
    }

    // Distances of this world, enforced by Rust for the players in it like the Paper chunk loader.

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

    // Void damage, like the fields Paper keeps on each world.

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
    public Collection<org.bukkit.generator.structure.GeneratedStructure> getStructures(int x, int z) {
        return WorldQueries.structures(this, x, z, null);
    }

    @Override
    public Collection<org.bukkit.generator.structure.GeneratedStructure> getStructures(int x, int z,
            org.bukkit.generator.structure.Structure structure) {
        if (structure == null) {
            throw new IllegalArgumentException("Structure cannot be null");
        }
        return WorldQueries.structures(this, x, z, structure);
    }

    @Override
    public boolean hasStructureAt(io.papermc.paper.math.Position position,
            org.bukkit.generator.structure.Structure structure) {
        if (position == null || structure == null) {
            throw new IllegalArgumentException("Position and structure cannot be null");
        }
        return WorldQueries.structureAt(this, position.blockX(), position.blockY(), position.blockZ(), structure);
    }

    // The dragon fight of an end world.

    @Override
    public org.bukkit.boss.@Nullable DragonBattle getEnderDragonBattle() {
        return MagnetiteDragonBattle.of(this);
    }

    // Entities a plugin builds before they join, like the unspawned entities of Paper.

    @Override
    public <T extends Entity> T createEntity(Location location, Class<T> clazz) {
        if (location == null || clazz == null) {
            throw new IllegalArgumentException("Location and entity class cannot be null");
        }
        for (org.bukkit.entity.EntityType type : org.bukkit.entity.EntityType.values()) {
            if (type != org.bukkit.entity.EntityType.UNKNOWN && type.getEntityClass() == clazz) {
                return clazz.cast(dev.magnetite.bridge.generator.GenEntity.unspawned(this, type, location));
            }
        }
        throw new IllegalArgumentException("Cannot create an entity of " + clazz);
    }

    @Override
    public <T extends Entity> T addEntity(T entity) {
        if (entity == null) {
            throw new IllegalArgumentException("Entity cannot be null");
        }
        if (!dev.magnetite.bridge.generator.GenEntity.isUnspawned(entity)) {
            throw new IllegalArgumentException("Entity has already been added to a world");
        }
        if (dev.magnetite.bridge.generator.GenEntity.add(entity, this) == null) {
            throw new IllegalArgumentException("Could not add " + entity.getType() + " to " + name);
        }
        return entity;
    }

    @Override
    public Spigot spigot() {
        return new Spigot() {
        };
    }

    // Chunks, which Rust owns.

    // Rust refreshes the list once per tick, so one read per tick is enough.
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
        return 0;
    }

    @Override
    public int getTickableTileEntityCount() {
        return 0;
    }

    @Override
    public boolean isChunkLoaded(int x, int z) {
        long[] keys = loadedKeys();
        if (keys != null) {
            return Arrays.binarySearch(keys, chunkKey(x, z)) >= 0;
        }
        // Version 1 fallback, chunks near players count as loaded.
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

    // Loaded chunks and chunks saved on disk were generated, like Paper.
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
        dev.magnetite.bridge.server.SyncLoadFinder.check(this, x, z);
        return new MagnetiteChunk(this, x, z);
    }

    @Override
    public Chunk getChunkAt(int x, int z, boolean generate) {
        return getChunkAt(x, z);
    }

    @Override
    public Chunk getChunkAt(Location location) {
        return getChunkAt(location.getBlockX() >> 4, location.getBlockZ() >> 4);
    }

    @Override
    public void getChunkAtAsync(int x, int z, boolean gen, boolean urgent, Consumer<? super Chunk> callback) {
        callback.accept(getChunkAt(x, z));
    }

    // Loads the chunk now like a Paper sync load. Without generation only saved chunks load.
    @Override
    public boolean loadChunk(int x, int z, boolean generate) {
        dev.magnetite.bridge.server.SyncLoadFinder.check(this, x, z);
        if (isChunkLoaded(x, z)) {
            return true;
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_LOAD, x, z, new Wire.Writer().i32(generate ? 1 : 0));
        // The loaded list of this tick is stale now.
        chunks = null;
        return r.ok() && r.reader().i32() != 0;
    }

    @Override
    public void loadChunk(Chunk chunk) {
        loadChunk(chunk.getX(), chunk.getZ(), true);
    }

    // Unloads a chunk that no player, forced chunk or ticket holds, like Paper unloadChunk.
    @Override
    public boolean unloadChunk(int x, int z, boolean save) {
        if (!isChunkLoaded(x, z)) {
            return true;
        }
        HostCall.Result r = LevelCalls.chunk(this, LevelCalls.C_UNLOAD, x, z, new Wire.Writer().i32(save ? 1 : 0));
        chunks = null;
        return r.ok() && r.reader().i32() != 0;
    }

    // Rust unloads chunks nothing holds on its own, so a request only asks for that.
    @Override
    public boolean unloadChunkRequest(int x, int z) {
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
                out.add(getChunkAt(c[0], c[1]));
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
        return r.ok() && r.reader().i32() != 0;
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

    // Every ticket of the world, its chunk and the plugin holding it.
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
            Plugin plugin = org.bukkit.Bukkit.getPluginManager().getPlugin(in.text());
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
        Map<Plugin, Collection<Chunk>> out = new java.util.HashMap<>();
        for (Map.Entry<Chunk, Plugin> t : tickets()) {
            out.computeIfAbsent(t.getValue(), k -> new ArrayList<>()).add(t.getKey());
        }
        return out;
    }

    // A chunk is in use while a player sees it, like the player tickets of Paper.
    @Override
    public boolean isChunkInUse(int x, int z) {
        return isChunkLoaded(x, z) && !getPlayersSeeingChunk(x, z).isEmpty();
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

    // Loads every chunk of the area, then runs the callback on the Server thread.
    @Override
    public void getChunksAtAsync(int minX, int minZ, int maxX, int maxZ, boolean urgent, Runnable callback) {
        Runnable load = () -> {
            for (int x = minX; x <= maxX; x++) {
                for (int z = minZ; z <= maxZ; z++) {
                    loadChunk(x, z, true);
                }
            }
            callback.run();
        };
        if (ServerThread.isCurrent()) {
            load.run();
        } else {
            serverThread.execute(load);
        }
    }

    // Rust already sends every block and biome change to the players that see the chunk.
    @Override
    public boolean refreshChunk(int x, int z) {
        return true;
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
    public org.bukkit.generator.@Nullable ChunkGenerator getGenerator() {
        dev.magnetite.bridge.generator.WorldGeneration g = dev.magnetite.bridge.generator.GeneratorHost.of(id);
        return g == null ? null : g.generator();
    }

    @Override
    public org.bukkit.generator.@Nullable BiomeProvider getBiomeProvider() {
        dev.magnetite.bridge.generator.WorldGeneration g = dev.magnetite.bridge.generator.GeneratorHost.of(id);
        return g == null ? null : g.provider();
    }

    @Override
    public List<org.bukkit.generator.BlockPopulator> getPopulators() {
        return populators;
    }

    @Override
    public org.bukkit.generator.BiomeProvider vanillaBiomeProvider() {
        return new dev.magnetite.bridge.generator.VanillaBiomes(id);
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

    // World info from Rust, null on a version 1 table.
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
        long[] info = info();
        return info != null ? info[Abi.WORLD_FULL_TIME] : ticks.getAsLong() + timeOffset;
    }

    @Override
    public void setFullTime(long time) {
        timeOffset = time - ticks.getAsLong();
        setInfo(Abi.WORLD_FULL_TIME, time);
    }

    @Override
    public long getGameTime() {
        return getFullTime();
    }

    @Override
    public long getTime() {
        long[] info = info();
        return Math.floorMod(info != null ? info[Abi.WORLD_DAY_TIME] : getFullTime(), 24000L);
    }

    @Override
    public void setTime(long time) {
        long[] info = info();
        if (info != null) {
            long day = info[Abi.WORLD_DAY_TIME];
            setInfo(Abi.WORLD_DAY_TIME, day - Math.floorMod(day, 24000L) + time);
            return;
        }
        long full = getFullTime();
        setFullTime(full - Math.floorMod(full, 24000L) + time);
    }

    @Override
    public boolean isDayTime() {
        long time = getTime();
        return time < 12300 || time > 23850;
    }

    // Weather bits, 1 rain and 2 thunder.
    private boolean weather(long bit, boolean fallback) {
        long[] info = info();
        return info != null ? (info[Abi.WORLD_WEATHER] & bit) != 0 : fallback;
    }

    private void setWeather(long bit, boolean on) {
        long[] info = info();
        if (info != null) {
            long bits = info[Abi.WORLD_WEATHER];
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
        // Like Paper, the rain and the forced clear weather start over.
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

    // The clear, rain and thunder timers of the weather data, zeros when Rust cannot answer.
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
        this.difficulty = difficulty;
        setInfo(Abi.WORLD_DIFFICULTY, difficulty.getValue());
    }

    @Override
    public boolean getPVP() {
        return pvp;
    }

    @Override
    public void setPVP(boolean pvp) {
        this.pvp = pvp;
    }

    @Override
    public boolean isAutoSave() {
        return autoSave;
    }

    @Override
    public void setAutoSave(boolean value) {
        autoSave = value;
    }

    // Game rules

    // The rule text from Rust, null when Rust has no such rule or the table is old.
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

    @Override
    public <T> boolean setGameRule(GameRule<T> rule, T newValue) {
        if (HostCall.available()) {
            byte[] input = new Wire.Writer().text(rule.getKey().getKey()).text(String.valueOf(newValue)).toBytes();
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
        GameRule<?> gameRule = Registry.GAME_RULE.get(NamespacedKey.minecraft(rule));
        return gameRule == null ? null : String.valueOf(getGameRuleValue(gameRule));
    }

    @Override
    public boolean setGameRuleValue(String rule, String value) {
        if (!HostCall.available()) {
            return false;
        }
        byte[] input = new Wire.Writer().text(rule).text(value).toBytes();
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
        return ruleText(rule) != null || Registry.GAME_RULE.get(NamespacedKey.minecraft(rule)) != null;
    }

    // Lightning, explosions and falling blocks, run by Rust like the vanilla calls.

    @Override
    public org.bukkit.entity.LightningStrike strikeLightning(Location loc) {
        return strike(loc, false);
    }

    @Override
    public org.bukkit.entity.LightningStrike strikeLightningEffect(Location loc) {
        return strike(loc, true);
    }

    private org.bukkit.entity.LightningStrike strike(Location loc, boolean visual) {
        if (loc == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        Entity bolt = LevelCalls.lightning(this, loc, visual);
        if (!(bolt instanceof org.bukkit.entity.LightningStrike strike)) {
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

    // A falling block entity with the block data, at the exact location like Paper.
    @Override
    public org.bukkit.entity.FallingBlock spawnFallingBlock(Location location, org.bukkit.block.data.BlockData data) {
        if (location == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        if (data == null) {
            throw new IllegalArgumentException("BlockData cannot be null");
        }
        Map<String, Object> tag = dev.magnetite.bridge.nbt.Nbt.compound();
        tag.put("BlockState", LevelCalls.stateTag(data));
        tag.put("Time", 1);
        Location at = location.clone();
        at.setWorld(this);
        Entity e = dev.magnetite.bridge.entity.MagnetiteMob.spawn(at, "minecraft:falling_block",
                dev.magnetite.bridge.nbt.Nbt.encode(tag));
        if (!(e instanceof org.bukkit.entity.FallingBlock falling)) {
            throw new IllegalArgumentException("Cannot spawn a falling block of " + data.getMaterial());
        }
        return falling;
    }

    @Override
    public org.bukkit.entity.FallingBlock spawnFallingBlock(Location location, org.bukkit.material.MaterialData data) {
        if (data == null) {
            throw new IllegalArgumentException("MaterialData cannot be null");
        }
        return spawnFallingBlock(location, data.getItemType(), data.getData());
    }

    @Override
    public org.bukkit.entity.FallingBlock spawnFallingBlock(Location location, Material material, byte data) {
        if (material == null || !material.isBlock()) {
            throw new IllegalArgumentException("Material " + material + " must be a block");
        }
        return spawnFallingBlock(location, material.createBlockData());
    }

    // An arrow shot from the location like AbstractArrow shoot, with a half degree spread.
    @Override
    @SuppressWarnings("unchecked")
    public <T extends org.bukkit.entity.AbstractArrow> T spawnArrow(Location location, org.bukkit.util.Vector direction,
            float speed, float spread, Class<T> clazz) {
        if (location == null || direction == null || clazz == null) {
            throw new IllegalArgumentException("Location, direction and class cannot be null");
        }
        String type;
        if (org.bukkit.entity.SpectralArrow.class.isAssignableFrom(clazz)) {
            type = "minecraft:spectral_arrow";
        } else if (org.bukkit.entity.Trident.class.isAssignableFrom(clazz)) {
            type = "minecraft:trident";
        } else {
            type = "minecraft:arrow";
        }
        java.util.concurrent.ThreadLocalRandom r = java.util.concurrent.ThreadLocalRandom.current();
        org.bukkit.util.Vector dir = direction.clone();
        if (dir.lengthSquared() > 0) {
            dir.normalize();
        }
        double deviation = 0.0172275 * spread;
        dir.add(new org.bukkit.util.Vector(deviation * (r.nextDouble() - r.nextDouble()),
                deviation * (r.nextDouble() - r.nextDouble()), deviation * (r.nextDouble() - r.nextDouble())));
        dir.multiply(speed);
        double horizontal = Math.sqrt(dir.getX() * dir.getX() + dir.getZ() * dir.getZ());
        float yaw = (float) Math.toDegrees(Math.atan2(dir.getX(), dir.getZ()));
        float pitch = (float) Math.toDegrees(Math.atan2(dir.getY(), horizontal));
        Map<String, Object> tag = dev.magnetite.bridge.nbt.Nbt.compound();
        tag.put("Motion", new ArrayList<Object>(List.of(dir.getX(), dir.getY(), dir.getZ())));
        tag.put("Rotation", new ArrayList<Object>(List.of(yaw, pitch)));
        Location at = location.clone();
        at.setWorld(this);
        Entity e = dev.magnetite.bridge.entity.MagnetiteMob.spawn(at, type, dev.magnetite.bridge.nbt.Nbt.encode(tag));
        if (!clazz.isInstance(e)) {
            throw new IllegalArgumentException("Cannot spawn " + clazz.getSimpleName());
        }
        return (T) e;
    }

    // Level events, the effects of the Effect enum, for the players in range like CraftWorld.

    @Override
    public void playEffect(Location location, org.bukkit.Effect effect, int data, int radius) {
        if (location == null || effect == null) {
            throw new IllegalArgumentException("Location and effect cannot be null");
        }
        LevelCalls.levelEvent(id, effect.getId(), location.getBlockX(), location.getBlockY(), location.getBlockZ(),
                data, radius, -1, "");
    }

    @Override
    public <T> void playEffect(Location location, org.bukkit.Effect effect, @Nullable T data, int radius) {
        if (location == null || effect == null) {
            throw new IllegalArgumentException("Location and effect cannot be null");
        }
        if (data != null ? !effect.isApplicable(data)
                : effect.getData() != null && effect != org.bukkit.Effect.ELECTRIC_SPARK) {
            throw new IllegalArgumentException("Wrong kind of data for the " + effect + " effect");
        }
        LevelCalls.levelEvent(id, effect.getId(), location.getBlockX(), location.getBlockY(), location.getBlockZ(),
                LevelCalls.effectData(effect, data), radius, -1, LevelCalls.effectSong(effect, data));
    }

    @Override
    public void sendGameEvent(@Nullable Entity sourceEntity, org.bukkit.GameEvent gameEvent,
            org.bukkit.util.Vector position) {
        LevelCalls.gameEvent(this, gameEvent.getKey().toString(), position.getX(), position.getY(), position.getZ(),
                sourceEntity == null ? -1 : sourceEntity.getEntityId());
    }

    // Structures and biomes, searched by Rust like the locate command.

    private org.bukkit.util.@Nullable StructureSearchResult structureFound(LevelCalls.@Nullable Found found) {
        if (found == null) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(found.name());
        org.bukkit.generator.structure.Structure structure = key == null ? null
                : Registry.STRUCTURE.get(key);
        if (structure == null) {
            return null;
        }
        Location at = new Location(this, found.x(), found.y(), found.z());
        return new org.bukkit.util.StructureSearchResult() {
            @Override
            public org.bukkit.generator.structure.Structure getStructure() {
                return structure;
            }

            @Override
            public Location getLocation() {
                return at.clone();
            }
        };
    }

    @Override
    public org.bukkit.util.@Nullable StructureSearchResult locateNearestStructure(Location origin,
            org.bukkit.generator.structure.Structure structure, int radius, boolean findUnexplored) {
        NamespacedKey key = Registry.STRUCTURE.getKey(structure);
        if (key == null) {
            return null;
        }
        return structureFound(LevelCalls.locate(this, LevelCalls.L_STRUCTURES, origin, radius,
                new int[] {findUnexplored ? 1 : 0}, List.of(key.toString())));
    }

    @Override
    public org.bukkit.util.@Nullable StructureSearchResult locateNearestStructure(Location origin,
            org.bukkit.generator.structure.StructureType structureType, int radius, boolean findUnexplored) {
        return structureFound(LevelCalls.locate(this, LevelCalls.L_STRUCTURE_TYPE, origin, radius,
                new int[] {findUnexplored ? 1 : 0}, List.of(structureType.getKey().toString())));
    }

    // The old structure types map to the new ones like CraftWorld does.
    @Override
    public @Nullable Location locateNearestStructure(Location origin, org.bukkit.StructureType structureType,
            int radius, boolean findUnexplored) {
        String name = structureType.getName();
        List<String> structures = switch (name) {
            case "village" -> List.of("minecraft:village_desert", "minecraft:village_plains",
                    "minecraft:village_savanna", "minecraft:village_snowy", "minecraft:village_taiga");
            case "pillager_outpost", "bastion_remnant" -> List.of("minecraft:" + name);
            default -> null;
        };
        LevelCalls.Found found;
        if (structures != null) {
            found = LevelCalls.locate(this, LevelCalls.L_STRUCTURES, origin, radius,
                    new int[] {findUnexplored ? 1 : 0}, structures);
        } else {
            String type = switch (name) {
                case "jungle_pyramid" -> "jungle_temple";
                case "monument" -> "ocean_monument";
                case "mansion" -> "woodland_mansion";
                default -> name;
            };
            found = LevelCalls.locate(this, LevelCalls.L_STRUCTURE_TYPE, origin, radius,
                    new int[] {findUnexplored ? 1 : 0}, List.of("minecraft:" + type));
        }
        return found == null ? null : new Location(this, found.x(), found.y(), found.z());
    }

    @Override
    public org.bukkit.util.@Nullable BiomeSearchResult locateNearestBiome(Location origin, int radius,
            int horizontalInterval, int verticalInterval, org.bukkit.block.Biome... biomes) {
        if (origin == null) {
            throw new IllegalArgumentException("Location cannot be null");
        }
        if (horizontalInterval <= 0 || verticalInterval <= 0) {
            throw new IllegalArgumentException("Intervals must be greater than 0");
        }
        List<String> names = new ArrayList<>();
        for (org.bukkit.block.Biome biome : biomes) {
            names.add(biome.getKey().toString());
        }
        LevelCalls.Found found = LevelCalls.locate(this, LevelCalls.L_BIOME, origin, radius,
                new int[] {horizontalInterval, verticalInterval}, names);
        if (found == null) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(found.name());
        org.bukkit.block.Biome biome = key == null ? null
                : io.papermc.paper.registry.RegistryAccess.registryAccess()
                        .getRegistry(io.papermc.paper.registry.RegistryKey.BIOME).get(key);
        if (biome == null) {
            return null;
        }
        Location at = new Location(this, found.x(), found.y(), found.z());
        return new org.bukkit.util.BiomeSearchResult() {
            @Override
            public org.bukkit.block.Biome getBiome() {
                return biome;
            }

            @Override
            public Location getLocation() {
                return at.clone();
            }
        };
    }

    // Biome climate, from the noise cell like CraftWorld.

    @Override
    public double getTemperature(int x, int y, int z) {
        double[] c = LevelCalls.climate(this, x, y, z, false);
        return c == null ? 0.8 : c[1];
    }

    @Override
    public double getHumidity(int x, int y, int z) {
        double[] c = LevelCalls.climate(this, x, y, z, false);
        return c == null ? 0.4 : c[2];
    }

    @Override
    public org.bukkit.block.Biome getComputedBiome(int x, int y, int z) {
        double[] c = LevelCalls.climate(this, x, y, z, true);
        org.bukkit.block.Biome biome = c == null ? null : WorldData.biome((int) c[0]);
        return biome != null ? biome : getBiome(x, y, z);
    }

    // Blocks that burn forever here, the infiniburn tag of the dimension type.
    @Override
    public Collection<Material> getInfiniburn() {
        String tag = switch (environment) {
            case NETHER -> "infiniburn_nether";
            case THE_END -> "infiniburn_end";
            default -> "infiniburn_overworld";
        };
        org.bukkit.Tag<Material> set = org.bukkit.Bukkit.getTag(org.bukkit.Tag.REGISTRY_BLOCKS,
                NamespacedKey.minecraft(tag), Material.class);
        return set == null ? new java.util.HashSet<>() : new java.util.HashSet<>(set.getValues());
    }

    @Override
    public io.papermc.paper.block.fluid.FluidData getFluidData(int x, int y, int z) {
        return MagnetiteFluidData.of(this, x, y, z);
    }

    @Override
    public java.util.Set<org.bukkit.FeatureFlag> getFeatureFlags() {
        return java.util.Set.of(org.bukkit.FeatureFlag.VANILLA);
    }

    // Saving, spawn limits and plugin messages.

    @Override
    public void save(boolean flush) {
        LevelCalls.save(this, flush);
    }

    // Category index of the spawning module, minus one for misc which has no limit.
    private static int category(org.bukkit.entity.SpawnCategory category) {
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

    private static int validCategory(org.bukkit.entity.SpawnCategory category) {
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
    public int getSpawnLimit(org.bukkit.entity.SpawnCategory spawnCategory) {
        int c = validCategory(spawnCategory);
        LevelCalls.Spawn s = LevelCalls.spawn(this);
        return s.limits()[c] >= 0 ? s.limits()[c] : s.vanilla()[c];
    }

    @Override
    public void setSpawnLimit(org.bukkit.entity.SpawnCategory spawnCategory, int limit) {
        LevelCalls.setSpawn(this, 0, validCategory(spawnCategory), limit);
    }

    @Override
    public long getTicksPerSpawns(org.bukkit.entity.SpawnCategory spawnCategory) {
        return LevelCalls.spawn(this).ticks()[validCategory(spawnCategory)];
    }

    @Override
    public void setTicksPerSpawns(org.bukkit.entity.SpawnCategory spawnCategory, int ticksPerCategorySpawn) {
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
        org.bukkit.plugin.messaging.StandardMessenger.validatePluginMessage(org.bukkit.Bukkit.getMessenger(), source,
                channel, message);
        for (Player player : getPlayers()) {
            player.sendPluginMessage(source, channel, message);
        }
    }

    @Override
    public java.util.Set<String> getListeningPluginChannels() {
        java.util.Set<String> out = new java.util.HashSet<>();
        for (Player player : getPlayers()) {
            out.addAll(player.getListeningPluginChannels());
        }
        return out;
    }

    @Override
    public <T extends Entity> T spawn(Location location, Class<T> clazz, @Nullable Consumer<? super T> function,
            org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason reason) {
        return spawn(location, clazz, true, function);
    }

    @Override
    public <T extends LivingEntity> T spawn(Location location, Class<T> clazz,
            org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason reason, boolean randomizeData,
            @Nullable Consumer<? super T> function) {
        return spawn(location, clazz, randomizeData, function);
    }

    // Trees, grown by Rust from the vanilla configured feature of the tree type.

    @Override
    public boolean generateTree(Location location, org.bukkit.TreeType type) {
        return generateTree(location, java.util.concurrent.ThreadLocalRandom.current(), type);
    }

    @Override
    public boolean generateTree(Location location, java.util.Random random, org.bukkit.TreeType type) {
        return tree(location, random, type, null);
    }

    @Override
    public boolean generateTree(Location location, java.util.Random random, org.bukkit.TreeType type,
            @Nullable Consumer<? super org.bukkit.block.BlockState> stateConsumer) {
        return tree(location, random, type, state -> {
            if (stateConsumer != null) {
                stateConsumer.accept(state);
            }
            return true;
        });
    }

    @Override
    public boolean generateTree(Location location, java.util.Random random, org.bukkit.TreeType type,
            @Nullable Predicate<? super org.bukkit.block.BlockState> statePredicate) {
        return tree(location, random, type, statePredicate == null ? state -> true : statePredicate);
    }

    // Like CraftWorld, the delegate gets every block and the tree itself places nothing.
    @Override
    public boolean generateTree(Location location, org.bukkit.TreeType type, org.bukkit.BlockChangeDelegate delegate) {
        return tree(location, java.util.concurrent.ThreadLocalRandom.current(), type, state -> {
            delegate.setBlockData(state.getX(), state.getY(), state.getZ(), state.getBlockData());
            return false;
        });
    }

    // Without a filter the tree goes into the world, else changed blocks are offered as states.
    private boolean tree(Location location, java.util.Random random, org.bukkit.TreeType type,
            @Nullable Predicate<? super org.bukkit.block.BlockState> keep) {
        if (location == null || type == null) {
            throw new IllegalArgumentException("Location and tree type cannot be null");
        }
        String feature = "minecraft:" + dev.magnetite.bridge.generator.GeneratorHost.treeFeature(type);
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
            org.bukkit.block.BlockState placed = getBlockAt(bx, by, bz).getState();
            org.bukkit.block.data.BlockData data = StateBlockData.ofState(state);
            if (data != null) {
                placed.setBlockData(data);
                if (keep != null && keep.test(placed)) {
                    placed.update(true, true);
                }
            }
        }
        return true;
    }

    // Lightning rods and the strike spot of a thunderstorm, found like the vanilla search.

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

    private List<io.papermc.paper.entity.poi.PoiSearchResult> pois(Location origin, List<String> types, int radius,
            io.papermc.paper.entity.poi.PoiType.Occupancy occupancy, boolean nearest) {
        int occ = io.papermc.paper.entity.poi.PoiType.Occupancy.HAS_SPACE.equals(occupancy) ? 1
                : io.papermc.paper.entity.poi.PoiType.Occupancy.IS_OCCUPIED.equals(occupancy) ? 2 : 0;
        Wire.Writer w = new Wire.Writer().i32(LevelCalls.L_POI).i32(origin.getBlockX()).i32(origin.getBlockY())
                .i32(origin.getBlockZ()).i32(radius).i32(occ).i32(nearest ? 1 : 0).i32(types.size());
        for (String t : types) {
            w.text(t);
        }
        HostCall.Result r = call(HostCall.LOCATE, w.toBytes(),
                new int[] {origin.getBlockX(), origin.getBlockY(), origin.getBlockZ()});
        List<io.papermc.paper.entity.poi.PoiSearchResult> out = new ArrayList<>();
        if (!r.ok()) {
            return out;
        }
        org.bukkit.Registry<io.papermc.paper.entity.poi.PoiType> registry = io.papermc.paper.registry.RegistryAccess
                .registryAccess().getRegistry(io.papermc.paper.registry.RegistryKey.POINT_OF_INTEREST_TYPE);
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            Location at = new Location(this, in.i32(), in.i32(), in.i32());
            NamespacedKey key = NamespacedKey.fromString(in.text());
            in.i32();
            io.papermc.paper.entity.poi.PoiType type = key == null ? null : registry.get(key);
            if (type != null) {
                out.add(new io.papermc.paper.entity.poi.PoiSearchResult() {
                    @Override
                    public io.papermc.paper.entity.poi.PoiType poiType() {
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
    public @Nullable Location locateNearestPoi(Location origin, io.papermc.paper.entity.poi.PoiType poiType, int radius,
            io.papermc.paper.entity.poi.PoiType.Occupancy occupancy) {
        List<io.papermc.paper.entity.poi.PoiSearchResult> found = pois(origin, List.of(poiType.getKey().toString()),
                radius, occupancy, true);
        return found.isEmpty() ? null : found.getFirst().location();
    }

    @Override
    public List<io.papermc.paper.entity.poi.PoiSearchResult> locateAllPoiInRange(Location origin,
            Predicate<io.papermc.paper.entity.poi.PoiType> poiTypePredicate, int radius,
            io.papermc.paper.entity.poi.PoiType.Occupancy occupancy) {
        List<String> types = new ArrayList<>();
        for (io.papermc.paper.entity.poi.PoiType t : io.papermc.paper.registry.RegistryAccess.registryAccess()
                .getRegistry(io.papermc.paper.registry.RegistryKey.POINT_OF_INTEREST_TYPE)) {
            if (poiTypePredicate.test(t)) {
                types.add(t.getKey().toString());
            }
        }
        return pois(origin, types, radius, occupancy, false);
    }

    // The day clock, which Rust shares between the worlds like the default clock.

    @Override
    public io.papermc.paper.world.@Nullable WorldClock getDefaultClock() {
        return switch (environment) {
            case NETHER -> null;
            case THE_END -> io.papermc.paper.world.WorldClocks.THE_END;
            default -> io.papermc.paper.world.WorldClocks.OVERWORLD;
        };
    }

    private void ownClock(io.papermc.paper.world.WorldClock clock) {
        if (clock == null || !clock.equals(getDefaultClock())) {
            throw new IllegalArgumentException("World " + name + " does not keep the clock " + clock);
        }
    }

    @Override
    public long getFullTime(io.papermc.paper.world.WorldClock clock) {
        ownClock(clock);
        long[] info = info();
        return info != null ? info[Abi.WORLD_DAY_TIME] : getFullTime();
    }

    @Override
    public void setFullTime(io.papermc.paper.world.WorldClock clock, long time) {
        ownClock(clock);
        setInfo(Abi.WORLD_DAY_TIME, time);
    }

    @Override
    public boolean isClockPaused(io.papermc.paper.world.WorldClock clock) {
        ownClock(clock);
        long[] info = info();
        return info != null && info[Abi.WORLD_CLOCK_PAUSED] != 0;
    }

    @Override
    public void setClockPaused(io.papermc.paper.world.WorldClock clock, boolean paused) {
        ownClock(clock);
        setInfo(Abi.WORLD_CLOCK_PAUSED, paused ? 1 : 0);
    }

    @Override
    public float getClockRate(io.papermc.paper.world.WorldClock clock) {
        ownClock(clock);
        HostCall.Result r = call(HostCall.WORLD_SETTINGS, new Wire.Writer().i32(LevelCalls.S_CLOCK_RATE).toBytes(),
                new int[0]);
        return r.ok() ? Float.intBitsToFloat(r.reader().i32()) : 1.0f;
    }

    @Override
    public void setClockRate(io.papermc.paper.world.WorldClock clock, float rate) {
        ownClock(clock);
        if (!Float.isFinite(rate) || rate < 0) {
            throw new IllegalArgumentException("Clock rate must be zero or more, not " + rate);
        }
        call(HostCall.WORLD_SETTINGS, new Wire.Writer().i32(LevelCalls.S_SET_CLOCK_RATE)
                .i32(Float.floatToIntBits(rate)).toBytes(), new int[0]);
    }

    // Generation states, generated for loaded and saved chunks like the Paper chunk status.

    @Override
    public io.papermc.paper.world.chunk.ChunkGenerationState getChunkGenerationState(int x, int z) {
        return isChunkGenerated(x, z) ? io.papermc.paper.world.chunk.ChunkGenerationState.GENERATED
                : io.papermc.paper.world.chunk.ChunkGenerationState.NOT_GENERATED;
    }

    @Override
    public CompletableFuture<io.papermc.paper.world.chunk.ChunkGenerationState> getChunkGenerationStateAsync(int x,
            int z) {
        return CompletableFuture.completedFuture(getChunkGenerationState(x, z));
    }

    // Like CraftWorld, an empty snapshot holds air under full sky light with plains biomes.
    @Override
    public org.bukkit.ChunkSnapshot getEmptyChunkSnapshot(int x, int z, boolean includeBiome,
            boolean includeBiomeTemp) {
        return MagnetiteChunkSnapshot.empty(this, x, z, includeBiome || includeBiomeTemp);
    }

    // A ray trace built from a configuration, like CraftWorld.

    @Override
    public org.bukkit.util.@Nullable RayTraceResult rayTrace(
            Consumer<io.papermc.paper.raytracing.PositionedRayTraceConfigurationBuilder> builderConsumer) {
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
        io.papermc.paper.math.Position at = io.papermc.paper.math.Position.fine(c.start.getX(), c.start.getY(),
                c.start.getZ());
        int mode = c.ignorePassable ? WorldQueries.COLLIDER : c.mode;
        if (c.targets.contains(io.papermc.paper.raytracing.RayTraceTarget.ENTITY)) {
            if (c.targets.contains(io.papermc.paper.raytracing.RayTraceTarget.BLOCK)) {
                org.bukkit.util.RayTraceResult block = RayTracer.blocks(this, vector(at), c.direction, c.maxDistance,
                        c.fluids, mode, c.blockFilter);
                double reach = block == null ? c.maxDistance : block.getHitPosition().distance(vector(at));
                org.bukkit.util.RayTraceResult entity = rayTraceEntities(at, c.direction, reach, c.raySize,
                        c.entityFilter);
                return RayTracer.nearest(vector(at), block, entity);
            }
            return rayTraceEntities(at, c.direction, c.maxDistance, c.raySize, c.entityFilter);
        }
        return RayTracer.blocks(this, vector(at), c.direction, c.maxDistance, c.fluids, mode, c.blockFilter);
    }

    /** The configuration a plugin builds for a ray trace. */
    private static final class RayTraceConfig
            implements io.papermc.paper.raytracing.PositionedRayTraceConfigurationBuilder {
        private @Nullable Location start;
        private org.bukkit.util.@Nullable Vector direction;
        private double maxDistance = Double.NaN;
        private org.bukkit.FluidCollisionMode fluids = org.bukkit.FluidCollisionMode.NEVER;
        private boolean ignorePassable;
        private int mode = WorldQueries.OUTLINE;
        private double raySize;
        private @Nullable Predicate<? super Entity> entityFilter;
        private @Nullable Predicate<? super Block> blockFilter;
        private final java.util.EnumSet<io.papermc.paper.raytracing.RayTraceTarget> targets =
                java.util.EnumSet.noneOf(io.papermc.paper.raytracing.RayTraceTarget.class);

        @Override
        public RayTraceConfig start(Location start) {
            this.start = start.clone();
            return this;
        }

        @Override
        public RayTraceConfig direction(org.bukkit.util.Vector direction) {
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
        public RayTraceConfig fluidCollisionMode(org.bukkit.FluidCollisionMode fluidCollisionMode) {
            this.fluids = fluidCollisionMode;
            return this;
        }

        // The shapes blocks are hit with, like the block modes of a vanilla clip context.
        @Override
        public RayTraceConfig blockCollisionMode(io.papermc.paper.raytracing.BlockCollisionMode blockCollisionMode) {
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
        public RayTraceConfig targets(io.papermc.paper.raytracing.RayTraceTarget first,
                io.papermc.paper.raytracing.RayTraceTarget... others) {
            targets.clear();
            targets.add(first);
            targets.addAll(List.of(others));
            return this;
        }
    }

    // Plugin data

    @Override
    public PersistentDataContainer getPersistentDataContainer() {
        return pdc;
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
