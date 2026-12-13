package dev.magnetite.oracle.tools;

import dev.magnetite.extractor.VanillaContext;
import it.unimi.dsi.fastutil.ints.Int2ObjectOpenHashMap;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentLinkedQueue;
import net.minecraft.core.Holder;
import net.minecraft.core.QuartPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.util.context.ContextMap;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.BiomeSource;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LightChunkGetter;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.status.WorldGenContext;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.levelgen.Aquifer;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseColumn;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.WorldGenSettings;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.material.rule.BlockRule;
import net.minecraft.world.level.levelgen.material.rule.MaterialRule;
import net.minecraft.world.level.levelgen.material.rule.SequenceRule;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.WorldData;

/** Shared helpers for the oracle dump tools. */
final class DumpUtil {
    static final long[] SEEDS = {0L, 12345L, -7242911342975122821L};

    private static final Class<?> UNSAFE_CLASS = unsafeClass();
    private static final Object UNSAFE = unsafe();

    private DumpUtil() {}

    /** The ServerLevel stub and the template manager its server holds. */
    record LevelStub(ServerLevel level, StructureTemplateManager templates) {}

    private static Class<?> unsafeClass() {
        try {
            return Class.forName("sun.misc.Unsafe");
        } catch (ClassNotFoundException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    private static Object unsafe() {
        try {
            Field f = UNSAFE_CLASS.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            return f.get(null);
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    private static Object unsafeCall(String name, Class<?>[] types, Object... args) {
        try {
            return UNSAFE_CLASS.getMethod(name, types).invoke(UNSAFE, args);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(name, e);
        }
    }

    private static long offset(Object o, String name) throws NoSuchFieldException {
        return (long) unsafeCall("objectFieldOffset", new Class<?>[] {Field.class}, field(o, name));
    }

    static long floatBits(float f) {
        return Float.floatToRawIntBits(f);
    }

    static long doubleBits(double d) {
        return Double.doubleToRawLongBits(d);
    }

    /** Prints one progress or summary line with the shared prefix. */
    static void log(String line) {
        System.out.println("[oracle] " + line);
    }

    static void write(String name, StringBuilder sb) throws IOException {
        Path p = Path.of("oracle", "worldgen", name);
        Files.createDirectories(p.getParent());
        Files.write(p, sb.toString().getBytes(StandardCharsets.UTF_8));
        log("wrote " + p + " " + sb.length() + " chars");
    }

    private static Field field(Object o, String name) throws NoSuchFieldException {
        for (Class<?> c = o.getClass(); c != null; c = c.getSuperclass()) {
            try {
                return c.getDeclaredField(name);
            } catch (NoSuchFieldException e) {
                // keep looking in the parent
            }
        }
        throw new NoSuchFieldException(name);
    }

    /** Writes an object field without running any constructor or setter. */
    static void set(Object o, String name, Object v) throws NoSuchFieldException {
        unsafeCall("putObject", new Class<?>[] {Object.class, long.class, Object.class}, o, offset(o, name), v);
    }

    static void setInt(Object o, String name, int v) throws NoSuchFieldException {
        unsafeCall("putInt", new Class<?>[] {Object.class, long.class, int.class}, o, offset(o, name), v);
    }

    static void setLong(Object o, String name, long v) throws NoSuchFieldException {
        unsafeCall("putLong", new Class<?>[] {Object.class, long.class, long.class}, o, offset(o, name), v);
    }

    /** Creates an instance of the class without running a constructor. */
    @SuppressWarnings("unchecked")
    static <T> T alloc(Class<T> c) {
        return (T) unsafeCall("allocateInstance", new Class<?>[] {Class.class}, c);
    }

    /** Builds a ServerLevel that features and structures can run against, with an idle light engine. */
    static LevelStub serverLevel(VanillaContext vc, RegistryAccess access, Holder<DimensionType> dimension,
            NoiseBasedChunkGenerator generator, long seed, String tmpPrefix) throws Exception {
        ServerLevel level = alloc(ServerLevel.class);
        set(level, "registryAccess", access);
        set(level, "dimensionTypeRegistration", dimension);
        ServerChunkCache cache = alloc(ServerChunkCache.class);
        ChunkMap map = alloc(ChunkMap.class);
        set(map, "worldGenContext", new WorldGenContext(level, generator, null, null, null, null));
        set(map, "entityMap", new Int2ObjectOpenHashMap<>());
        set(cache, "chunkMap", map);
        Object getter = Proxy.newProxyInstance(DumpUtil.class.getClassLoader(), new Class<?>[] {LightChunkGetter.class},
            (proxy, method, a) -> method.getName().equals("getLevel") ? level : null);
        LevelLightEngine plain = new LevelLightEngine((LightChunkGetter) getter, true, dimension.value().hasSkyLight());
        ThreadedLevelLightEngine threaded = alloc(ThreadedLevelLightEngine.class);
        for (String f : new String[] {"blockEngine", "skyEngine", "levelHeightAccessor"}) {
            Field pf = LevelLightEngine.class.getDeclaredField(f);
            pf.setAccessible(true);
            set(threaded, f, pf.get(plain));
        }
        set(cache, "lightEngine", threaded);
        set(level, "chunkSource", cache);

        Field rm = VanillaContext.class.getDeclaredField("resources");
        rm.setAccessible(true);
        var resources = (ResourceManager) rm.get(vc);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(tmpPrefix)).createAccess("w");
        var templates = new StructureTemplateManager(resources, storage, DataFixers.getDataFixer(), BuiltInRegistries.BLOCK);
        MinecraftServer server = alloc(DedicatedServer.class);
        set(server, "structureTemplateManager", templates);
        set(server, "pendingRunnables", new ConcurrentLinkedQueue<Runnable>());
        WorldGenSettings wgs = alloc(WorldGenSettings.class);
        set(wgs, "options", new WorldOptions(seed, true, false));
        set(server, "worldGenSettings", wgs);
        set(server, "worldData", Proxy.newProxyInstance(DumpUtil.class.getClassLoader(), new Class<?>[] {WorldData.class},
            (px, m, ar) -> switch (m.getName()) {
                case "isFlatWorld" -> false;
                case "enabledFeatures" -> FeatureFlags.VANILLA_SET;
                default -> throw new UnsupportedOperationException("worldData." + m.getName());
            }));
        set(level, "server", server);
        return new LevelStub(level, templates);
    }

    /** The last fallback block of the material rule, which replaced the default block in 26.4. */
    static BlockState solidBlock(NoiseGeneratorSettings settings) {
        MaterialRule rule = settings.materialRule().value();
        while (rule instanceof SequenceRule sequence) {
            rule = sequence.sequence().getLast();
        }
        if (rule instanceof BlockRule block) {
            return block.resultState();
        }
        throw new IllegalStateException("material rule ends without a block " + rule);
    }

    /** Opens the noise chunk of a chunk like the vanilla generator, with the given Beardifier and no blending. */
    static NoiseChunk noiseChunk(NoiseGeneratorSettings settings, RandomState rs, Aquifer.FluidPicker fluidPicker, DensityVolume volume,
            Beardifier beard) {
        ContextMap fields = ContextMap.builder().set(Beardifier.CONTEXT_KEY, beard).build();
        return new NoiseChunk(rs, volume, fields, settings.noiseRouter().finalDensity(), settings.aquifers().orElse(null), fluidPicker);
    }

    /** Writes the bare noise columns into a chunk, solid cells as the given block, like the old doFill. */
    static void fillNoise(ChunkAccess chunk, NoiseChunk nc, BlockState solid) {
        DensityVolume volume = nc.volume();
        for (int z = 0; z < volume.sizeZ(); z++) {
            for (int x = 0; x < volume.sizeX(); x++) {
                NoiseColumn column = nc.prepareColumn(x, z);
                for (int y = column.topIndexY(); y >= 0; y--) {
                    BlockState state = column.getBlockForIndex(y);
                    if (state == NoiseColumn.SOLID) {
                        state = solid;
                    }
                    if (state != NoiseColumn.AIR) {
                        int blockY = column.blockY(y);
                        chunk.getSection(chunk.getSectionIndex(blockY)).setBlockState(x, blockY & 15, z, state, false);
                    }
                }
            }
        }
    }

    /** Runs the vanilla terrain status on a chunk with filled biomes, with carvers when asked. */
    static void buildTerrain(NoiseBasedChunkGenerator generator, NoiseGeneratorSettings settings, RandomState rs, ChunkAccess chunk,
            NoiseChunk nc, boolean carvers) throws ReflectiveOperationException {
        CarvingMask mask = null;
        if (carvers) {
            Climate.Sampler climate = settings.noiseRouter().createClimateSampler(nc.cachingSamplers());
            NoiseBiomeResolver noiseBiomes = generator.getBiomeSource().createResolver(climate);
            Method carve = NoiseBasedChunkGenerator.class.getDeclaredMethod("generateCarvingMask", ChunkAccess.class, Blender.class,
                RandomState.class, WorldGenRegion.class, NoiseBiomeResolver.class, LevelHeightAccessor.class, VerticalAnchor.Context.class);
            carve.setAccessible(true);
            mask = (CarvingMask) carve.invoke(generator, chunk, Blender.empty(), rs, null, noiseBiomes, chunk.getHeightAccessorForGeneration(),
                rs.verticalAnchors());
        }
        new ChunkTerrainBuilder(rs, nc.cachingSamplers(), nc.volumeWithBlocks(), settings.materialRule().value(), chunk, null)
            .fillChunk(chunk, nc, mask);
        // Vanilla primes the final heightmaps and copies two of them into the worldgen ones.
        Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
        Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
        Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
    }

    /** Finds the nearest sampled position of each named biome, logging each hit. */
    static List<int[]> chooseTargets(BiomeSource biomeSource, RandomState rs, int[] ys, String[] names) {
        NoiseBiomeResolver resolver = biomeSource.createUncachedResolver(rs);
        List<int[]> out = new ArrayList<>();
        Set<Long> taken = new LinkedHashSet<>();
        for (String name : names) {
            String full = name.contains(":") ? name : "minecraft:" + name;
            boolean found = false;
            for (int r = 0; r <= 160 && !found; r += 2) {
                for (int dx = -r; dx <= r && !found; dx += 2) {
                    for (int dz = -r; dz <= r && !found; dz += 2) {
                        if (Math.max(Math.abs(dx), Math.abs(dz)) != r) {
                            continue;
                        }
                        for (int y : ys) {
                            String n = resolver.getNoiseBiome(dx * 4 + 2, QuartPos.fromBlock(y), dz * 4 + 2)
                                .unwrapKey().get().identifier().toString();
                            if (n.equals(full)) {
                                if (taken.add(chunkKey(dx, dz))) {
                                    out.add(new int[] {dx, dz});
                                    log("target " + full + " at " + dx + "," + dz + " y " + y);
                                }
                                found = true;
                                break;
                            }
                        }
                    }
                }
            }
            if (!found) {
                log("target " + full + " not found");
            }
        }
        return out;
    }

    /** Picks chunks that cover many distinct biomes, nearest to the origin first. */
    static List<int[]> sampleChunks(BiomeSource biomeSource, RandomState rs, int[] ys, int range, int step, int cap,
            int max, int min) {
        NoiseBiomeResolver resolver = biomeSource.createUncachedResolver(rs);
        Map<String, Integer> counts = new HashMap<>();
        Set<Long> taken = new LinkedHashSet<>();
        List<int[]> out = new ArrayList<>();
        out.add(new int[] {0, 0});
        taken.add(0L);
        List<int[]> candidates = new ArrayList<>();
        for (int r = 0; r <= range; r += step) {
            for (int dx = -r; dx <= r; dx += step) {
                for (int dz = -r; dz <= r; dz += step) {
                    if (Math.max(Math.abs(dx), Math.abs(dz)) == r) {
                        candidates.add(new int[] {dx, dz});
                    }
                }
            }
        }
        for (int[] c : candidates) {
            if (out.size() >= max) {
                break;
            }
            long key = chunkKey(c[0], c[1]);
            if (taken.contains(key)) {
                continue;
            }
            boolean useful = false;
            Set<String> names = new LinkedHashSet<>();
            for (int y : ys) {
                String n = resolver.getNoiseBiome(c[0] * 4 + 2, QuartPos.fromBlock(y), c[1] * 4 + 2).unwrapKey().get().identifier().toString();
                names.add(n);
                if (counts.getOrDefault(n, 0) < cap) {
                    useful = true;
                }
            }
            if (useful) {
                for (String n : names) {
                    counts.merge(n, 1, Integer::sum);
                }
                out.add(c);
                taken.add(key);
            }
        }
        for (int[] c : candidates) {
            if (out.size() >= min) {
                break;
            }
            if (taken.add(chunkKey(c[0], c[1]))) {
                out.add(c);
            }
        }
        log("distinct sampled biomes " + counts.size() + " " + counts.keySet());
        return out;
    }

    static long chunkKey(int x, int z) {
        return ((long) x << 32) ^ (z & 0xffffffffL);
    }
}
