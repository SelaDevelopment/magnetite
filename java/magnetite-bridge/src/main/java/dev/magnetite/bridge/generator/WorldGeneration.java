package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.List;
import java.util.Random;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.HeightMap;
import org.bukkit.World;
import org.bukkit.block.Biome;
import org.bukkit.generator.BiomeParameterPoint;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.BlockPopulator;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.generator.WorldInfo;
import org.jspecify.annotations.Nullable;

/** The plugin generator, biome provider and populators of one world, run like Paper does. */
@SuppressWarnings({"deprecation", "removal"})
public final class WorldGeneration {

    /** Plan bit, vanilla noise runs. */
    static final int PLAN_NOISE = 1;
    /** Plan bit, vanilla surface rules run. */
    static final int PLAN_SURFACE = 2;
    /** Plan bit, vanilla carvers run. */
    static final int PLAN_CAVES = 4;
    /** Plan bit, vanilla features and structures run. */
    static final int PLAN_DECORATIONS = 8;
    /** Plan bit of the first vanilla mobs of a new chunk. */
    static final int PLAN_MOBS = 16;

    /** Step bit, generateNoise. */
    static final int STEP_NOISE = 1;
    /** Step bit, generateSurface, generateBedrock and the old whole chunk call. */
    static final int STEP_SURFACE = 2;
    /** Step bit, generateCaves. */
    static final int STEP_CAVES = 4;

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final int LOGGED = 5;

    private final WorldInfo info;
    private final @Nullable World world;
    private final @Nullable ChunkGenerator generator;
    private final @Nullable BiomeProvider provider;
    private final List<BlockPopulator> populators;
    private final BlockMapper blocks;
    private final BiomeMapper biomes;
    private final boolean climate;
    private volatile boolean legacy = true;
    private volatile boolean baseHeight = true;
    private final AtomicInteger failures = new AtomicInteger();

    /** Creates the generation of a world. */
    public WorldGeneration(World world, @Nullable ChunkGenerator generator, @Nullable BiomeProvider provider) {
        this(world, world, generator, provider, world.getPopulators(), BlockMapper.GAME, BiomeMapper.GAME);
    }

    WorldGeneration(WorldInfo info, @Nullable World world, @Nullable ChunkGenerator generator,
            @Nullable BiomeProvider provider, List<BlockPopulator> populators, BlockMapper blocks,
            BiomeMapper biomes) {
        this.info = info;
        this.world = world;
        this.generator = generator;
        this.provider = provider;
        this.populators = populators;
        this.blocks = blocks;
        this.biomes = biomes;
        this.climate = provider != null && readsClimate(provider);
    }

    /** Returns the chunk generator. */
    public @Nullable ChunkGenerator generator() {
        return generator;
    }

    /** Returns the biome provider. */
    public @Nullable BiomeProvider provider() {
        return provider;
    }

    /** Returns the world block populators run in. */
    @Nullable World world() {
        return world;
    }

    /** Returns the Rust id of the world populators run in. */
    int rustId() {
        return world instanceof MagnetiteWorld w ? w.rustId() : -1;
    }

    BlockMapper blocks() {
        return blocks;
    }

    BiomeMapper biomes() {
        return biomes;
    }

    /** Returns the flags Rust builds the world from, see the GeneratorHost FLAG constants. */
    public int flags() {
        return (generator != null ? GeneratorHost.FLAG_GENERATOR : 0)
                | (provider != null ? GeneratorHost.FLAG_PROVIDER : 0)
                | (climate ? GeneratorHost.FLAG_CLIMATE : 0);
    }

    // True when a provider overrides the biome call that takes climate values.
    static boolean readsClimate(BiomeProvider provider) {
        try {
            return provider.getClass().getMethod("getBiome", WorldInfo.class, int.class, int.class, int.class,
                    BiomeParameterPoint.class).getDeclaringClass() != BiomeProvider.class;
        } catch (NoSuchMethodException e) {
            return false;
        }
    }

    /** The random a generator step gets, seeded from the chunk like Paper. */
    static Random random(int x, int z) {
        return new Random(x * 341873128712L + z * 132897987541L);
    }

    /** The random a should generate question gets, seeded from chunk, question and world seed. */
    static Random questionRandom(long seed, int x, String question, int z) {
        long l = (long) (x * 3129871) ^ (long) z * 116129781L ^ (long) question.hashCode();
        l = l * l * 42317861L + l * 11L;
        return new Random((l >> 16) ^ seed);
    }

    /** The random a block populator gets, the vanilla decoration seed of the chunk like Paper. */
    static Random decorationRandom(long seed, int x, int z) {
        Random r = new Random(seed);
        long a = r.nextLong() | 1L;
        long b = r.nextLong() | 1L;
        r.setSeed(x * a + z * b ^ seed);
        return r;
    }

    /** Logs a failed plugin call, the first few in full. */
    void failed(String what, Throwable t) {
        int n = failures.incrementAndGet();
        if (n <= LOGGED) {
            LOGGER.log(Level.SEVERE, "Plugin generator of " + info.getName() + " failed in " + what, t);
        } else if (n % 1000 == 0) {
            LOGGER.severe("Plugin generator of " + info.getName() + " failed " + n + " times, last in " + what
                    + ": " + t);
        }
    }

    /** The vanilla stages a chunk keeps. */
    int plan(int x, int z) {
        ChunkGenerator g = generator;
        if (g == null) {
            return PLAN_NOISE | PLAN_SURFACE | PLAN_CAVES | PLAN_DECORATIONS | PLAN_MOBS;
        }
        long seed = info.getSeed();
        int bits = 0;
        if (g.shouldGenerateNoise(info, questionRandom(seed, x, "should-noise", z), x, z)) {
            bits |= PLAN_NOISE;
        }
        if (g.shouldGenerateSurface(info, questionRandom(seed, x, "should-surface", z), x, z)) {
            bits |= PLAN_SURFACE;
        }
        if (g.shouldGenerateCaves(info, questionRandom(seed, x, "should-caves", z), x, z)) {
            bits |= PLAN_CAVES;
        }
        if (g.shouldGenerateDecorations(info, questionRandom(seed, x, "should-decoration", z), x, z)) {
            bits |= PLAN_DECORATIONS;
        }
        if (g.shouldGenerateMobs(info, questionRandom(seed, x, "should-mobs", z), x, z)) {
            bits |= PLAN_MOBS;
        }
        return bits;
    }

    /** Tells whether structures may start in a chunk, asked per chunk like Paper. */
    boolean structures(int x, int z) {
        ChunkGenerator g = generator;
        return g == null || g.shouldGenerateStructures(info, questionRandom(info.getSeed(), x, "should-structures", z),
                x, z);
    }

    /** Runs plugin terrain steps on a chunk. */
    boolean terrain(int x, int z, int steps, int[] states, int minY, int maxY, int[] biomeIds) {
        ChunkGenerator g = generator;
        if (g == null) {
            return false;
        }
        GenChunkData data = new GenChunkData(states, minY, maxY, biomeIds, blocks, biomes);
        boolean changed = false;
        try {
            if ((steps & STEP_NOISE) != 0) {
                g.generateNoise(info, random(x, z), x, z, data);
            }
            if ((steps & STEP_SURFACE) != 0) {
                g.generateSurface(info, random(x, z), x, z, data);
                g.generateBedrock(info, random(x, z), x, z, data);
                changed = legacy(g, x, z, states, minY, maxY, biomeIds);
            }
            if ((steps & STEP_CAVES) != 0) {
                g.generateCaves(info, random(x, z), x, z, data);
            }
        } finally {
            data.breakLink();
        }
        return changed;
    }

    // The old whole chunk call, which Paper runs after the bedrock step until it is missing.
    private boolean legacy(ChunkGenerator g, int x, int z, int[] states, int minY, int maxY, int[] biomeIds) {
        World w = world;
        if (!legacy || w == null) {
            return false;
        }
        LegacyBiomeGrid grid = new LegacyBiomeGrid(biomeIds, minY, maxY, biomes);
        ChunkGenerator.ChunkData data;
        try {
            if (g.isParallelCapable()) {
                data = g.generateChunkData(w, random(x, z), x, z, grid);
            } else {
                synchronized (this) {
                    data = g.generateChunkData(w, random(x, z), x, z, grid);
                }
            }
        } catch (UnsupportedOperationException e) {
            legacy = false;
            return false;
        } finally {
            grid.breakLink();
        }
        if (!(data instanceof LegacyChunkData old)) {
            throw new IllegalArgumentException(
                    "Plugins must use createChunkData(World) rather than implementing ChunkData: " + data);
        }
        old.applyTo(states, minY);
        return grid.changed();
    }

    /** Tells whether the world has block populators. */
    boolean hasPopulators() {
        return !populators.isEmpty();
    }

    /** Runs the block populators of the world over a region. */
    void populate(GenLimitedRegion region) {
        long seed = info.getSeed();
        int x = region.getCenterChunkX();
        int z = region.getCenterChunkZ();
        for (BlockPopulator p : populators) {
            p.populate(info, decorationRandom(seed, x, z), x, z, region);
        }
    }

    // Network id of a biome a plugin gave.
    private int biomeId(Biome biome) {
        int id = biomes.id(biome);
        if (id < 0) {
            throw new IllegalArgumentException("Cannot set the biome to " + biome);
        }
        return id;
    }

    /** Fills the biomes of a chunk from the provider. */
    void chunkBiomes(int x, int z, int minQy, int quartsY, int[] out, int offset, float @Nullable [] climateValues) {
        BiomeProvider p = provider;
        if (p == null) {
            return;
        }
        int i = 0;
        for (int qy = 0; qy < quartsY; qy++) {
            for (int qz = 0; qz < 4; qz++) {
                for (int qx = 0; qx < 4; qx++) {
                    int bx = (x * 4 + qx) << 2;
                    int by = (minQy + qy) << 2;
                    int bz = (z * 4 + qz) << 2;
                    Biome b = climateValues == null || climateValues.length < (i + 1) * 6
                            ? p.getBiome(info, bx, by, bz)
                            : p.getBiome(info, bx, by, bz, ClimatePoint.of(climateValues, i * 6));
                    out[offset + i] = biomeId(b);
                    i++;
                }
            }
        }
    }

    /** Returns the biome of one quart cell. */
    int biomeAt(int qx, int qy, int qz, float @Nullable [] climateValues) {
        BiomeProvider p = provider;
        if (p == null) {
            return -1;
        }
        Biome b = climateValues == null || climateValues.length < 6
                ? p.getBiome(info, qx << 2, qy << 2, qz << 2)
                : p.getBiome(info, qx << 2, qy << 2, qz << 2, ClimatePoint.of(climateValues, 0));
        return biomeId(b);
    }

    /** Lists the biomes the provider may give. */
    int[] biomeList() {
        BiomeProvider p = provider;
        if (p == null) {
            return new int[0];
        }
        return p.getBiomes(info).stream().mapToInt(biomes::id).filter(id -> id >= 0).distinct().toArray();
    }

    /** Returns the plugin base height of a column. */
    int baseHeight(int x, int z, int kind) {
        ChunkGenerator g = generator;
        if (g == null || !baseHeight) {
            return Integer.MIN_VALUE;
        }
        try {
            return g.getBaseHeight(info, random(x >> 4, z >> 4), x, z,
                    kind == 1 ? HeightMap.OCEAN_FLOOR_WG : HeightMap.WORLD_SURFACE_WG);
        } catch (UnsupportedOperationException e) {
            baseHeight = false;
            return Integer.MIN_VALUE;
        }
    }

    /** The climate values at a quart cell, as Rust sampled them. */
    record ClimatePoint(double temperature, double humidity, double continentalness, double erosion,
            double depth, double weirdness) implements BiomeParameterPoint {

        static ClimatePoint of(float[] v, int at) {
            return new ClimatePoint(v[at], v[at + 1], v[at + 2], v[at + 3], v[at + 4], v[at + 5]);
        }

        @Override
        public double getTemperature() {
            return temperature;
        }

        @Override
        public double getHumidity() {
            return humidity;
        }

        @Override
        public double getContinentalness() {
            return continentalness;
        }

        @Override
        public double getErosion() {
            return erosion;
        }

        @Override
        public double getDepth() {
            return depth;
        }

        @Override
        public double getWeirdness() {
            return weirdness;
        }
    }
}
