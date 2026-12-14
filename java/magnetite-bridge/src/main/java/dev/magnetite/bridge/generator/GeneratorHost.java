package dev.magnetite.bridge.generator;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_FLOAT;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.world.BiomeRuns;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.io.File;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.Bukkit;
import org.bukkit.Chunk;
import org.bukkit.Location;
import org.bukkit.TreeType;
import org.bukkit.World;
import org.bukkit.configuration.ConfigurationSection;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.BlockPopulator;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The plugin generators of every world and the upcall Rust worldgen threads call them through. */
public final class GeneratorHost {

    /** World flag, a plugin chunk generator. */
    public static final int FLAG_GENERATOR = 1;
    /** World flag, a plugin biome provider. */
    public static final int FLAG_PROVIDER = 2;
    /** World flag, the biome provider reads climate values. */
    public static final int FLAG_CLIMATE = 4;

    /** Upcall, the vanilla stages of a chunk. */
    static final int UP_PLAN = 0;
    /** Upcall, plugin terrain steps on a chunk. */
    static final int UP_TERRAIN = 1;
    /** Upcall, the block populators of a chunk. */
    static final int UP_POPULATE = 2;
    /** Upcall, the biomes of a chunk. */
    static final int UP_BIOMES = 3;
    /** Upcall, the biomes the provider may give. */
    static final int UP_BIOME_LIST = 4;
    /** Upcall, the plugin base height of a column. */
    static final int UP_BASE_HEIGHT = 5;
    /** Upcall, the biome of one quart cell. */
    static final int UP_BIOME_AT = 6;
    /** Upcall, whether structures may start in a chunk. */
    static final int UP_STRUCTURES = 7;

    /** Host call sub operation, hands Rust the upcall. */
    static final int SUB_INSTALL = 0;
    /** Host call sub operation, sets or searches the spawn of a new world. */
    static final int SUB_SPAWN = 1;
    /** Host call sub operation, gives a world that exists a plugin generator. */
    static final int SUB_ATTACH = 2;
    /** Host call sub operation, the vanilla biome of a quart cell. */
    static final int SUB_VANILLA_BIOME = 3;
    /** Host call sub operation, loads chunks a plugin reads. */
    static final int SUB_LOAD = 4;
    /** Host call sub operation, tells Rust whether a world has block populators. */
    static final int SUB_POPULATORS = 5;
    /** Host call sub operation, reads the block entities and entities populators left in chunks. */
    static final int SUB_REGION_READ = 6;
    /** Host call sub operation, replaces the block entities and entities of chunks. */
    static final int SUB_REGION_WRITE = 7;
    /** Host call sub operation, grows a configured feature into the region being populated. */
    static final int SUB_TREE = 8;
    /** Host call sub operation, reads the block biomes of a chunk the running step has. */
    static final int SUB_BIOMES_READ = 9;
    /** Host call sub operation, writes the block biomes of a chunk the running step has. */
    static final int SUB_BIOMES_WRITE = 10;
    /** Schedules a block or fluid tick in the region being populated. */
    static final int SUB_SCHEDULE = 11;

    // Chunks Rust loads per host call, its limit for one sync load.
    private static final int LOAD_BATCH = 16;

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final Map<Integer, WorldGeneration> WORLDS = new ConcurrentHashMap<>();
    private static final AtomicInteger WORKERS = new AtomicInteger();
    private static final ThreadLocal<Boolean> NAMED = ThreadLocal.withInitial(() -> false);
    // Chunk states of the running terrain step, kept per worker so steps make no garbage.
    private static final ThreadLocal<int[]> SCRATCH = ThreadLocal.withInitial(() -> new int[0]);
    private static volatile boolean installed;
    // Worlds Rust was told have block populators, by Rust world id.
    private static final Map<Integer, Boolean> POPULATED = new ConcurrentHashMap<>();
    // Populator classes that override the old whole chunk call.
    private static final ClassValue<Boolean> OLD_POPULATE = new ClassValue<>() {
        @Override
        protected Boolean computeValue(Class<?> type) {
            try {
                return type.getMethod("populate", World.class, Random.class, Chunk.class)
                        .getDeclaringClass() != BlockPopulator.class;
            } catch (NoSuchMethodException e) {
                return false;
            }
        }
    };

    private GeneratorHost() {
    }

    /** Puts the generation of a world in place before Rust generates its chunks. */
    public static void register(int world, WorldGeneration generation) {
        WORLDS.put(world, generation);
    }

    /** Returns the generation of a world, null for a vanilla world. */
    public static @Nullable WorldGeneration of(int world) {
        return WORLDS.get(world);
    }

    /** Forgets a world that unloaded. */
    public static void forget(int world) {
        WORLDS.remove(world);
        POPULATED.remove(world);
    }

    /** Tells Rust which worlds have block populators, once per tick on the Server thread. */
    public static void syncPopulators() {
        if (!HostCall.available()) {
            return;
        }
        for (World w : Bukkit.getWorlds()) {
            if (!(w instanceof MagnetiteWorld mw)) {
                continue;
            }
            int id = mw.rustId();
            boolean has = !w.getPopulators().isEmpty();
            Boolean known = POPULATED.get(id);
            if (known != null ? known == has : !has) {
                continue;
            }
            if (has) {
                if (!install()) {
                    continue;
                }
                WORLDS.computeIfAbsent(id, k -> new WorldGeneration(w, null, null));
            }
            HostCall.Result r = HostCall.call(HostCall.GENERATOR, id,
                    new Wire.Writer().i32(SUB_POPULATORS).i32(has ? 1 : 0).toBytes());
            if (r.ok()) {
                POPULATED.put(id, has);
            }
        }
    }

    /** Tells whether some world has a block populator with the old whole chunk call. */
    public static boolean oldPopulators() {
        for (World w : Bukkit.getWorlds()) {
            for (BlockPopulator p : w.getPopulators()) {
                if (OLD_POPULATE.get(p.getClass())) {
                    return true;
                }
            }
        }
        return false;
    }

    /** Runs the old whole chunk populator call on a just generated chunk, Server thread only. */
    @SuppressWarnings("deprecation")
    public static void populateLoaded(World world, Chunk chunk) {
        List<BlockPopulator> list = List.copyOf(world.getPopulators());
        if (list.isEmpty()) {
            return;
        }
        Random random = loadedRandom(world.getSeed(), chunk.getX(), chunk.getZ());
        for (BlockPopulator p : list) {
            try {
                p.populate(world, random, chunk);
            } catch (RuntimeException e) {
                LOGGER.log(Level.SEVERE, "Block populator " + p.getClass().getName() + " failed on chunk "
                        + chunk.getX() + " " + chunk.getZ() + " of " + world.getName(), e);
            }
        }
    }

    /** The random the old populator call gets, seeded. */
    static Random loadedRandom(long seed, int x, int z) {
        Random random = new Random(seed);
        long xRand = random.nextLong() / 2L * 2L + 1L;
        long zRand = random.nextLong() / 2L * 2L + 1L;
        random.setSeed((long) x * xRand + (long) z * zRand ^ seed);
        return random;
    }

    /** Returns the flag bits of a generator and a biome provider, zero for a vanilla world. */
    public static int flags(@Nullable ChunkGenerator generator, @Nullable BiomeProvider provider) {
        return (generator != null ? FLAG_GENERATOR : 0) | (provider != null ? FLAG_PROVIDER : 0)
                | (provider != null && WorldGeneration.readsClimate(provider) ? FLAG_CLIMATE : 0);
    }

    /** Hands Rust the generator upcall once per process, true when Rust has it. */
    @SuppressWarnings("restricted")
    public static synchronized boolean install() {
        if (installed) {
            return true;
        }
        try {
            FunctionDescriptor descriptor = FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, JAVA_INT, JAVA_INT,
                    ADDRESS, JAVA_INT, ADDRESS, JAVA_INT);
            MethodHandle target = MethodHandles.lookup().findStatic(GeneratorHost.class, "upcall",
                    descriptor.toMethodType());
            MemorySegment stub = Linker.nativeLinker().upcallStub(target, descriptor, Arena.global());
            HostCall.Result r = HostCall.call(HostCall.GENERATOR, 0,
                    new Wire.Writer().i32(SUB_INSTALL).i64(stub.address()).toBytes());
            installed = r.ok();
            if (!installed) {
                LOGGER.warning("Rust did not take the generator upcall, code " + r.code());
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            LOGGER.log(Level.SEVERE, "Could not make the generator upcall", e);
        }
        return installed;
    }

    /** Sets the spawn of a new plugin generator world, its fixed spawn else a vanilla search. */
    public static void spawn(World world, int rustId, @Nullable ChunkGenerator generator) {
        Location fixed = generator == null ? null : generator.getFixedSpawnLocation(world, new Random(world.getSeed()));
        if (fixed != null && fixed.isWorldLoaded() && fixed.getWorld() != null && !fixed.getWorld().equals(world)) {
            throw new IllegalStateException("Cannot set spawn point for " + world.getName()
                    + " to be in another world (" + fixed.getWorld().getName() + ")");
        }
        Wire.Writer w = new Wire.Writer().i32(SUB_SPAWN);
        if (fixed != null) {
            w.i32(1).i32(fixed.getBlockX()).i32(fixed.getBlockY()).i32(fixed.getBlockZ()).f32(fixed.getYaw());
        } else {
            w.i32(0);
        }
        HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, w.toBytes());
        if (!r.ok()) {
            LOGGER.warning("Could not set the spawn of " + world.getName() + ", code " + r.code());
        }
    }

    /** Gives an existing world its plugin generator like bukkit.yml, true when it needs a spawn. */
    public static boolean attach(World world, int rustId, WorldGeneration generation) {
        if (!install()) {
            return false;
        }
        register(rustId, generation);
        HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId,
                new Wire.Writer().i32(SUB_ATTACH).i32(generation.flags()).toBytes());
        if (!r.ok()) {
            LOGGER.warning("Could not give " + world.getName() + " its generator, code " + r.code());
            forget(rustId);
            return false;
        }
        return r.reader().i32() != 0;
    }

    /** Reads the generator and biome provider bukkit.yml names for a main world. */
    public static @Nullable WorldGeneration configured(World world, File bukkitYml) {
        if (!bukkitYml.isFile()) {
            return null;
        }
        YamlConfiguration yml = YamlConfiguration.loadConfiguration(bukkitYml);
        ConfigurationSection worlds = yml.getConfigurationSection("worlds");
        ConfigurationSection section = worlds == null ? null : worlds.getConfigurationSection(world.getName());
        if (section == null) {
            return null;
        }
        ChunkGenerator generator = named(world.getName(), section.getString("generator"), false);
        BiomeProvider provider = named(world.getName(), section.getString("biome-provider"), true);
        if (generator != null && provider == null) {
            provider = generator.getDefaultBiomeProvider(world);
        }
        return generator == null && provider == null ? null : new WorldGeneration(world, generator, provider);
    }

    // Asks the named plugin for its default generator or biome provider, with the Paper messages.
    @SuppressWarnings("unchecked")
    private static <T> @Nullable T named(String world, @Nullable String name, boolean biomes) {
        if (name == null || name.isEmpty()) {
            return null;
        }
        String[] split = name.split(":", 2);
        String id = split.length > 1 ? split[1] : null;
        String what = biomes ? "biome provider" : "generator";
        Plugin plugin = Bukkit.getPluginManager().getPlugin(split[0]);
        if (plugin == null) {
            LOGGER.severe("Could not set " + what + " for default world '" + world + "': Plugin '" + split[0]
                    + "' does not exist");
            return null;
        }
        if (!plugin.isEnabled()) {
            LOGGER.severe("Could not set " + what + " for default world '" + world + "': Plugin '"
                    + plugin.getPluginMeta().getDisplayName() + "' is not enabled yet (is it load:STARTUP?)");
            return null;
        }
        try {
            Object result = biomes ? plugin.getDefaultBiomeProvider(world, id) : plugin.getDefaultWorldGenerator(world, id);
            if (result == null) {
                LOGGER.severe("Could not set " + what + " for default world '" + world + "': Plugin '"
                        + plugin.getPluginMeta().getDisplayName() + "' lacks a default world " + what);
            }
            return (T) result;
        } catch (Throwable t) {
            plugin.getLogger().log(Level.SEVERE, "Could not set " + what + " for default world '" + world
                    + "': Plugin '" + plugin.getPluginMeta().getDisplayName() + "'", t);
            return null;
        }
    }

    /** Loads chunks of block positions in a plugin generator world. */
    public static boolean loadChunks(int rustId, int[] positions) {
        if (!WORLDS.containsKey(rustId)) {
            return false;
        }
        Set<Long> chunks = new LinkedHashSet<>();
        for (int i = 0; i + 2 < positions.length; i += 3) {
            chunks.add(((long) (positions[i] >> 4) << 32) | ((positions[i + 2] >> 4) & 0xffffffffL));
        }
        List<Long> list = new ArrayList<>(chunks);
        for (int from = 0; from < list.size(); from += LOAD_BATCH) {
            List<Long> batch = list.subList(from, Math.min(list.size(), from + LOAD_BATCH));
            Wire.Writer w = new Wire.Writer().i32(SUB_LOAD).i32(batch.size());
            for (long key : batch) {
                w.i32((int) (key >> 32)).i32((int) key);
            }
            if (!HostCall.call(HostCall.GENERATOR, rustId, w.toBytes()).ok()) {
                return false;
            }
        }
        return true;
    }

    /** The vanilla biome of a quart cell in a plugin generator world, or minus one. */
    public static int vanillaBiome(int rustId, int qx, int qy, int qz) {
        HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId,
                new Wire.Writer().i32(SUB_VANILLA_BIOME).i32(qx).i32(qy).i32(qz).toBytes());
        return r.ok() ? r.reader().i32() : -1;
    }

    private static int[] scratch(int length) {
        int[] s = SCRATCH.get();
        if (s.length < length) {
            s = new int[length];
            SCRATCH.set(s);
        }
        return s;
    }

    // Plugins see worker threads named, with the bridge as context loader.
    private static void adoptThread() {
        if (!NAMED.get()) {
            Thread t = Thread.currentThread();
            t.setName("Worldgen Worker #" + WORKERS.incrementAndGet());
            if (t.getContextClassLoader() == null) {
                t.setContextClassLoader(GeneratorHost.class.getClassLoader());
            }
            NAMED.set(true);
        }
    }

    /** Target of the generator upcall on Rust worldgen threads, catching every failure. */
    static int upcall(int op, int world, int x, int z, MemorySegment a, int aLen, MemorySegment b, int bLen) {
        WorldGeneration gen = WORLDS.get(world);
        if (gen == null) {
            return -1;
        }
        try {
            adoptThread();
            return dispatch(gen, op, x, z, a, aLen, b, bLen);
        } catch (Throwable t) {
            gen.failed(name(op), t);
            return -1;
        }
    }

    private static String name(int op) {
        return switch (op) {
            case UP_PLAN -> "shouldGenerate";
            case UP_TERRAIN -> "the terrain steps";
            case UP_POPULATE -> "a block populator";
            case UP_BIOMES, UP_BIOME_AT -> "getBiome";
            case UP_BIOME_LIST -> "getBiomes";
            case UP_STRUCTURES -> "shouldGenerateStructures";
            case UP_BASE_HEIGHT -> "getBaseHeight";
            default -> "operation " + op;
        };
    }

    @SuppressWarnings("restricted")
    private static int dispatch(WorldGeneration gen, int op, int x, int z, MemorySegment a, int aLen,
            MemorySegment b, int bLen) {
        switch (op) {
            case UP_PLAN:
                return gen.plan(x, z);
            case UP_TERRAIN: {
                MemorySegment metaSeg = b.reinterpret(4L * bLen);
                int[] meta = metaSeg.toArray(JAVA_INT);
                int steps = meta[0];
                int minY = meta[1];
                int height = meta[2];
                MemorySegment statesSeg = a.reinterpret(4L * aLen);
                int[] states = scratch(aLen);
                MemorySegment.copy(statesSeg, JAVA_INT, 0, states, 0, aLen);
                int rustId = gen.rustId();
                BiomeColumn biomes = new BiomeColumn(minY, height, () -> readBiomes(rustId, 0, height));
                boolean changed = gen.terrain(x, z, steps, states, minY, minY + height, biomes);
                MemorySegment.copy(states, 0, statesSeg, JAVA_INT, 0, aLen);
                if (changed) {
                    writeBiomes(rustId, 0, biomes.ids());
                    return 1;
                }
                return 0;
            }
            case UP_POPULATE:
                return populate(gen, x, z, a, aLen, b, bLen);
            case UP_BIOMES: {
                MemorySegment outSeg = b.reinterpret(4L * bLen);
                int minQy = outSeg.getAtIndex(JAVA_INT, 0);
                int quartsY = outSeg.getAtIndex(JAVA_INT, 1);
                int[] out = new int[quartsY * 16];
                float[] climate = aLen >= quartsY * 16 * 6 && aLen > 0 ? a.reinterpret(4L * aLen).toArray(JAVA_FLOAT)
                        : null;
                gen.chunkBiomes(x, z, minQy, quartsY, out, 0, climate);
                MemorySegment.copy(out, 0, outSeg, JAVA_INT, 8, Math.min(out.length, bLen - 2));
                return 0;
            }
            case UP_BIOME_LIST: {
                int[] list = gen.biomeList();
                if (list.length <= bLen) {
                    MemorySegment.copy(list, 0, b.reinterpret(4L * bLen), JAVA_INT, 0, list.length);
                }
                return list.length;
            }
            case UP_BASE_HEIGHT:
                return gen.baseHeight(x, z, aLen);
            case UP_BIOME_AT: {
                int[] q = b.reinterpret(4L * Math.max(bLen, 3)).toArray(JAVA_INT);
                float[] climate = aLen >= 6 ? a.reinterpret(4L * aLen).toArray(JAVA_FLOAT) : null;
                return gen.biomeAt(q[0], q[1], q[2], climate);
            }
            case UP_STRUCTURES:
                return gen.structures(x, z) ? 1 : 0;
            default:
                return -1;
        }
    }

    // Runs the populators over the nine chunks Rust lent. The region copies back what they wrote.
    @SuppressWarnings("restricted")
    private static int populate(WorldGeneration gen, int x, int z, MemorySegment a, int aLen, MemorySegment b,
            int bLen) {
        if (!gen.hasPopulators() || aLen < 9 || bLen < 2) {
            return 0;
        }
        World world = gen.world();
        if (world == null) {
            return 0;
        }
        long[] pointers = a.reinterpret(8L * aLen).toArray(JAVA_LONG);
        int[] meta = b.reinterpret(4L * bLen).toArray(JAVA_INT);
        int minY = meta[0];
        int height = meta[1];
        long chunkBytes = 4L * height * 256;
        MemorySegment[] states = new MemorySegment[9];
        for (int i = 0; i < 9; i++) {
            states[i] = MemorySegment.ofAddress(pointers[i]).reinterpret(chunkBytes);
        }
        int rustId = gen.rustId();
        GenLimitedRegion.ChunkIo io = new GenLimitedRegion.ChunkIo() {
            @Override
            public int[] states(int i) {
                return states[i].toArray(JAVA_INT);
            }

            @Override
            public int[] biomes(int i) {
                return readBiomes(rustId, i, height);
            }

            @Override
            public void putStates(int i, int[] s) {
                MemorySegment.copy(s, 0, states[i], JAVA_INT, 0, Math.min(s.length, height * 256));
            }

            @Override
            public void putBiomes(int i, int[] ids) {
                writeBiomes(rustId, i, ids);
            }
        };
        GenLimitedRegion region = new GenLimitedRegion(world, x, z, minY, minY + height, io, gen.blocks(),
                gen.biomes(), rustId < 0 ? RegionStore.memory() : store(rustId));
        try {
            gen.populate(region);
        } finally {
            region.breakLink();
        }
        return region.written();
    }

    // Block biomes of a chunk the running step has, by slot, read from Rust in one host call.
    private static int[] readBiomes(int rustId, int slot, int height) {
        HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId,
                new Wire.Writer().i32(SUB_BIOMES_READ).i32(slot).toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("Could not read the biomes of the chunk, code " + r.code());
        }
        BiomeRuns runs = BiomeRuns.read(r.reader());
        if (runs.height() != height) {
            throw new IllegalStateException("The biomes of the chunk are " + runs.height() + " blocks high");
        }
        return runs.decode();
    }

    // Sends the block biomes a step set back to the chunk Rust lent it.
    private static void writeBiomes(int rustId, int slot, int[] ids) {
        Wire.Writer w = new Wire.Writer().i32(SUB_BIOMES_WRITE).i32(slot);
        BiomeRuns.write(w, ids);
        HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, w.toBytes());
        if (!r.ok()) {
            LOGGER.warning("Could not keep the biomes a generator set, code " + r.code());
        }
    }

    // The store of a world, kept by Rust until the chunks are final.
    private static RegionStore store(int rustId) {
        return new RegionStore() {
            @Override
            public Extras read(int chunkX, int chunkZ) {
                HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId,
                        new Wire.Writer().i32(SUB_REGION_READ).i32(1).i32(chunkX).i32(chunkZ).toBytes());
                if (!r.ok()) {
                    throw new IllegalStateException(
                            "Could not read what chunk " + chunkX + " " + chunkZ + " holds, code " + r.code());
                }
                return extras(r.reader());
            }

            @Override
            public void write(int chunkX, int chunkZ, Extras extras) {
                Wire.Writer w = new Wire.Writer().i32(SUB_REGION_WRITE).i32(1).i32(chunkX).i32(chunkZ);
                w.i32(extras.tiles.size());
                for (Map.Entry<Long, Tile> e : extras.tiles.entrySet()) {
                    int[] p = RegionStore.unkey(e.getKey());
                    Tile t = e.getValue();
                    w.i32(p[0]).i32(p[1]).i32(p[2]).text(t.kind).bytes(Nbt.encode(t.data));
                    if (t.items == null) {
                        w.i32(-1);
                    } else {
                        w.i32(t.items.length);
                        for (ItemStack s : t.items) {
                            w.bytes(ItemCodec.encode(s));
                        }
                    }
                }
                w.i32(extras.entities.size());
                for (Saved s : extras.entities) {
                    w.bytes(Nbt.encode(equipped(s)));
                }
                HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, w.toBytes());
                if (!r.ok()) {
                    LOGGER.warning("Could not keep the block entities and entities of chunk " + chunkX + " "
                            + chunkZ + ", code " + r.code());
                }
            }

            @Override
            public @Nullable Growth tree(int x, int y, int z, String feature, long seed) {
                HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, new Wire.Writer().i32(SUB_TREE)
                        .i32(x).i32(y).i32(z).text(feature).i64(seed).toBytes());
                if (!r.ok()) {
                    return null;
                }
                Wire.Reader in = r.reader();
                return new Growth(in.i32(), List.of(), held(in));
            }

            @Override
            public @Nullable Growth treeChanges(int x, int y, int z, String feature, long seed) {
                HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, new Wire.Writer().i32(SUB_TREE)
                        .i32(x).i32(y).i32(z).text(feature).i64(seed).i32(1).toBytes());
                if (!r.ok()) {
                    return null;
                }
                Wire.Reader in = r.reader();
                int n = in.i32();
                List<int[]> out = new ArrayList<>(n);
                for (int i = 0; i < n; i++) {
                    out.add(new int[] {in.i32(), in.i32(), in.i32(), in.i32()});
                }
                return new Growth(0, out, held(in));
            }

            @Override
            public void schedule(boolean fluid, int x, int y, int z, int state) {
                HostCall.Result r = HostCall.call(HostCall.GENERATOR, rustId, new Wire.Writer().i32(SUB_SCHEDULE)
                        .i32(fluid ? 1 : 0).i32(x).i32(y).i32(z).i32(state).toBytes());
                if (!r.ok()) {
                    LOGGER.warning("Could not schedule a tick at " + x + " " + y + " " + z + ", code " + r.code());
                }
            }
        };
    }

    // Block entities and entities of one chunk as Rust writes them.
    private static RegionStore.Extras extras(Wire.Reader in) {
        RegionStore.Extras out = new RegionStore.Extras();
        int tiles = in.i32();
        for (int i = 0; i < tiles; i++) {
            long key = RegionStore.key(in.i32(), in.i32(), in.i32());
            String kind = in.text();
            Map<String, Object> data = Nbt.decodeCompound(in.bytes());
            int slots = in.i32();
            ItemStack[] items = null;
            if (slots >= 0) {
                items = new ItemStack[slots];
                for (int s = 0; s < slots; s++) {
                    ItemStack stack = ItemCodec.decode(in.bytes());
                    items[s] = stack == null ? ItemStack.empty() : stack;
                }
            }
            out.tiles.put(key, new RegionStore.Tile(kind, data, items));
        }
        int entities = in.i32();
        for (int i = 0; i < entities; i++) {
            out.entities.add(new RegionStore.Saved(Nbt.decodeCompound(in.bytes())));
        }
        return out;
    }

    // What came with a grown feature, chunk by chunk.
    private static List<RegionStore.Held> held(Wire.Reader in) {
        int n = in.i32();
        List<RegionStore.Held> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(new RegionStore.Held(in.i32(), in.i32(), extras(in)));
        }
        return out;
    }

    // Saved data with the equipment slots set in Java.
    private static Map<String, Object> equipped(RegionStore.Saved s) {
        if (s.equipment.isEmpty()) {
            return s.data;
        }
        Map<String, Object> data = new LinkedHashMap<>(s.data);
        Map<String, Object> equipment = data.get("equipment") instanceof Map<?, ?> m
                ? new LinkedHashMap<>(castMap(m)) : Nbt.compound();
        String[] names = {"mainhand", "offhand", "feet", "legs", "chest", "head"};
        for (Map.Entry<Integer, ItemStack> e : s.equipment.entrySet()) {
            String slot = names[e.getKey()];
            ItemStack stack = e.getValue();
            if (stack == null || stack.isEmpty()) {
                equipment.remove(slot);
            } else {
                Map<String, Object> item = Nbt.compound();
                item.put("id", stack.getType().getKey().toString());
                item.put("count", stack.getAmount());
                item.put("magnetite:item", ItemCodec.encode(stack));
                equipment.put(slot, item);
            }
        }
        data.put("equipment", equipment);
        return data;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> castMap(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }

    /** Returns the vanilla configured feature a tree type grows, without its namespace. */
    public static String treeFeature(TreeType type) {
        return GenLimitedRegion.treeFeature(type);
    }
}
