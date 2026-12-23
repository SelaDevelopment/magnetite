package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.registry.GameData;
import java.util.Arrays;
import java.util.function.IntUnaryOperator;
import net.kyori.adventure.key.Key;
import org.bukkit.ChunkSnapshot;
import org.bukkit.HeightMap;
import org.bukkit.Material;
import org.bukkit.block.Biome;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** Blocks, light, heightmap and biomes of a chunk copied at once. */
@SuppressWarnings({"deprecation", "removal"})
class MagnetiteChunkSnapshot implements ChunkSnapshot {

    private static final int SECTION = 4096;
    private static final int LAYER = 2048;

    private final MagnetiteWorld world;
    private final String worldName;
    private final Key worldKey;
    private final int x;
    private final int z;
    private final int minY;
    private final int sections;
    private final int seaLevel;
    // Block states in block order from the lowest.
    private final IntUnaryOperator states;
    private final byte[][] light;
    private final int @Nullable [] heights;
    private final @Nullable BiomeRuns biomes;
    private final long captured;

    /** The copied parts of a chunk. */
    record Copy(int x, int z, int minY, int sections, IntUnaryOperator states, byte[][] light,
            int @Nullable [] heights, @Nullable BiomeRuns biomes, long fullTime) {
    }

    MagnetiteChunkSnapshot(MagnetiteWorld world, Copy copy) {
        this.world = world;
        this.worldName = world.getName();
        this.worldKey = world.getKey();
        this.x = copy.x();
        this.z = copy.z();
        this.minY = copy.minY();
        this.sections = copy.sections();
        this.seaLevel = world.getSeaLevel();
        this.states = copy.states();
        this.light = copy.light();
        this.heights = copy.heights();
        this.biomes = copy.biomes();
        this.captured = copy.fullTime();
    }

    /** Returns how many sections the chunk has. */
    final int sections() {
        return sections;
    }

    /** Copies a chunk. */
    static MagnetiteChunkSnapshot of(MagnetiteWorld world, int x, int z, boolean maxBlockY, boolean biome,
            boolean light) {
        int minY = world.getMinHeight();
        int sections = (world.getMaxHeight() - minY) >> 4;
        int blocks = sections * SECTION;
        int[] positions = new int[blocks * 3];
        for (int i = 0; i < blocks; i++) {
            positions[i * 3] = (x << 4) | (i & 15);
            positions[i * 3 + 1] = minY + (i >> 8);
            positions[i * 3 + 2] = (z << 4) | ((i >> 4) & 15);
        }
        int[] states = world.blockStates(positions);
        byte[][] layers = light ? WorldData.sectionLight(world, x, z) : null;
        if (layers == null || layers.length < sections * 2) {
            layers = new byte[sections * 2][];
        }
        int[] heights = null;
        if (maxBlockY) {
            int[][] maps = WorldData.heightmaps(world, x, z);
            heights = new int[256];
            if (maps != null) {
                heights = maps[2];
            } else {
                for (int c = 0; c < 256; c++) {
                    int top = world.getHighestBlockYAt((x << 4) | (c & 15), (z << 4) | (c >> 4),
                            HeightMap.MOTION_BLOCKING);
                    heights[c] = top + 1 - minY;
                }
            }
        }
        BiomeRuns runs = null;
        if (biome) {
            runs = WorldData.chunkBiomes(world, x, z);
            if (runs == null) {
                runs = BiomeRuns.uniform(minY, sections << 4, -1);
            }
        }
        return new MagnetiteChunkSnapshot(world,
                new Copy(x, z, minY, sections, i -> states[i], layers, heights, runs, world.getFullTime()));
    }

    /** Makes the snapshot of an empty chunk. */
    static MagnetiteChunkSnapshot empty(MagnetiteWorld world, int x, int z, boolean biome) {
        int sections = (world.getMaxHeight() - world.getMinHeight()) >> 4;
        byte[][] layers = new byte[sections * 2][];
        for (int i = 0; i < sections; i++) {
            byte[] sky = new byte[LAYER];
            Arrays.fill(sky, (byte) 0xFF);
            layers[i * 2] = sky;
            layers[i * 2 + 1] = new byte[LAYER];
        }
        BiomeRuns runs = biome ? BiomeRuns.uniform(world.getMinHeight(), sections << 4,
                WorldData.biomeId(Biome.PLAINS)) : null;
        return new MagnetiteChunkSnapshot(world, new Copy(x, z, world.getMinHeight(), sections, i -> 0, layers,
                new int[256], runs, world.getFullTime()));
    }

    private void check(int bx, int by, int bz) {
        Preconditions.checkArgument(bx >= 0 && bx < 16 && bz >= 0 && bz < 16, "x and z must be 0 to 15");
        Preconditions.checkArgument(by >= minY && by < minY + (sections << 4), "y %s is outside the world", by);
    }

    private int state(int bx, int by, int bz) {
        check(bx, by, bz);
        return states.applyAsInt(((by - minY) << 8) | (bz << 4) | bx);
    }

    // One nibble of a light layer.
    private int nibble(int layer, int bx, int by, int bz) {
        check(bx, by, bz);
        byte[] data = light[((by - minY) >> 4) * 2 + layer];
        if (data == null || data.length < LAYER) {
            return 0;
        }
        int i = ((by & 15) << 8) | (bz << 4) | bx;
        return (data[i >> 1] >> ((i & 1) << 2)) & 15;
    }

    @Override
    public int getX() {
        return x;
    }

    @Override
    public int getZ() {
        return z;
    }

    @Override
    public String getWorldName() {
        return worldName;
    }

    @Override
    public Key getWorldKey() {
        return worldKey;
    }

    @Override
    public Material getBlockType(int bx, int by, int bz) {
        int state = state(bx, by, bz);
        return state < 0 ? Material.AIR : GameData.get().blockMaterial(state);
    }

    @Override
    public BlockData getBlockData(int bx, int by, int bz) {
        int state = state(bx, by, bz);
        BlockData data = state < 0 ? null : StateBlockData.ofState(state);
        return data != null ? data : MaterialBlockData.of(getBlockType(bx, by, bz));
    }

    // The legacy data value of the flattening table.
    @Override
    public int getData(int bx, int by, int bz) {
        return LegacyData.rawData(getBlockData(bx, by, bz));
    }

    @Override
    public int getBlockSkyLight(int bx, int by, int bz) {
        return nibble(0, bx, by, bz);
    }

    @Override
    public int getBlockEmittedLight(int bx, int by, int bz) {
        return nibble(1, bx, by, bz);
    }

    // The highest block of the motion blocking heightmap.
    @Override
    public int getHighestBlockYAt(int bx, int bz) {
        int[] h = heights;
        Preconditions.checkState(h != null, "ChunkSnapshot created without height map. Please call getSnapshot with includeMaxblocky=true");
        check(bx, minY, bz);
        return minY + h[(bz << 4) | bx] - 1;
    }

    @Override
    public Biome getBiome(int bx, int bz) {
        return getBiome(bx, 0, bz);
    }

    @Override
    public Biome getBiome(int bx, int by, int bz) {
        Biome biome = WorldData.biome(biomeId(bx, by, bz));
        return biome != null ? biome : Biome.PLAINS;
    }

    // The biome id stored for a block.
    private int biomeId(int bx, int by, int bz) {
        BiomeRuns runs = biomes;
        Preconditions.checkState(runs != null, "ChunkSnapshot created without biome. Please call getSnapshot with includeBiome=true");
        check(bx, by, bz);
        return runs.get(bx, by, bz);
    }

    @Override
    public double getRawBiomeTemperature(int bx, int bz) {
        return getRawBiomeTemperature(bx, 0, bz);
    }

    @Override
    public double getRawBiomeTemperature(int bx, int by, int bz) {
        int id = biomeId(bx, by, bz);
        double[] c = id < 0 ? null : LevelCalls.climate(world, (x << 4) | bx, by, (z << 4) | bz, id, seaLevel);
        return c == null ? 0.8 : c[1];
    }

    @Override
    public long getCaptureFullTime() {
        return captured;
    }

    @Override
    public boolean isSectionEmpty(int sy) {
        Preconditions.checkArgument(sy >= 0 && sy < sections, "section %s is outside the world", sy);
        GameData data = GameData.get();
        for (int i = sy * SECTION, end = i + SECTION; i < end; i++) {
            int state = states.applyAsInt(i);
            if (state >= 0 && !data.blockMaterial(state).isAir()) {
                return false;
            }
        }
        return true;
    }

    @Override
    public boolean contains(BlockData block) {
        int want = StateBlockData.stateOf(block);
        for (int i = 0, end = sections * SECTION; i < end; i++) {
            if (states.applyAsInt(i) == want) {
                return true;
            }
        }
        return false;
    }

    @Override
    public boolean contains(Biome biome) {
        BiomeRuns runs = biomes;
        Preconditions.checkState(runs != null, "ChunkSnapshot created without biome. Please call getSnapshot with includeBiome=true");
        int want = WorldData.biomeId(biome);
        return want >= 0 && runs.contains(want);
    }
}
